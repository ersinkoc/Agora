//! `agora quota group set|clear` and `agora quota project` (ADR-0156 slice 1, t-2286): the owner's quota groups and a project's quota
//! settings, signed by this machine's owner device (the terminal client's `tui-device.p8`) under `agora-quota-share-v1`, the bytes
//! `agora_protocol::quota_share` builds (the window signs the same, `apps/web/src/net/quotaShare.ts`).
//!
//! It runs on the hub's machine, as its owner, like `agora team` and `agora hub standby`: one session with the hub folder's token, and
//! only against a hub that offers `quota.share.v1` (the unscoped owner's capability).
//! - `agora quota group set MACHINE KIND GROUP [--account ID]`: the group of one kind and account (none: the machine's default login).
//!   The hub passes it to that machine only when the machine agreed on `usage.quota_routes.v1`; the machine checks the signature.
//! - `agora quota group clear MACHINE KIND [--account ID]`: ends it.
//! - `agora quota project PROJECT`: shows the project's settings.
//! - `agora quota project PROJECT --share on|off [--route ROUTE]... [--no-routes]`: turns sharing on or off. `--route` lists the routes
//!   its work may use, replacing the list; `--no-routes` empties it; with neither the routes in force are kept (read from the hub first,
//!   so turning sharing off and on again never drops them). The hub checks the signature and keeps it, and answers the settings now in
//!   force.

use std::process::ExitCode;
use std::time::Duration;

use agora_i18n::{key, Arg};
use agora_tui::client::{ClientError, Hub, Session};

use crate::hubcli::{hub_dir, own_hub_addr, DEFAULT_LISTEN};
use crate::{home, Opts, Say};

use agora_protocol::quota_share::{
    group_clear_message, group_set_message, is_group_name, project_message, route_ok, routes_ok,
};
use agora_protocol::v1::{self, command_ok, command_request::Command as Cmd};

/// What a command line asks for.
#[derive(Debug, PartialEq, Eq)]
pub(crate) enum Ask {
    GroupSet {
        node: String,
        kind: String,
        account: String,
        group: String,
    },
    GroupClear {
        node: String,
        kind: String,
        account: String,
    },
    ProjectGet {
        project: String,
    },
    /// `routes`: `None` keeps the routes in force (the caller reads them first; nothing is signed without a list).
    ProjectSet {
        project: String,
        share: bool,
        routes: Option<Vec<String>>,
    },
}

/// Why a command line was not understood: a Fluent key and the word it is about.
#[derive(Debug, PartialEq, Eq)]
pub(crate) enum Bad {
    /// Not one of the forms above (`cli-bad-arguments`).
    Arguments,
    /// A group name that is not 1 to 64 of `[a-z0-9-]`.
    Group(String),
    /// A route that is neither a group name nor `MACHINE/KIND`.
    Route(String),
}

/// A word without spaces or control characters (a machine, a kind, an account id, a project id).
fn plain(word: &str) -> bool {
    !word.is_empty() && !word.chars().any(|c| c.is_whitespace() || c.is_control())
}

/// Reads `agora quota ARGS...`.
pub(crate) fn parse(args: &[String]) -> Result<Ask, Bad> {
    let mut words = Vec::new();
    let mut account = None;
    let mut share = None;
    let mut routes = Vec::new();
    let mut no_routes = false;
    let mut it = args.iter();
    while let Some(a) = it.next() {
        match a.as_str() {
            "--account" => account = Some(it.next().ok_or(Bad::Arguments)?.clone()),
            "--share" => {
                share = Some(match it.next().map(String::as_str) {
                    Some("on") => true,
                    Some("off") => false,
                    _ => return Err(Bad::Arguments),
                })
            }
            "--route" => routes.push(it.next().ok_or(Bad::Arguments)?.clone()),
            "--no-routes" => no_routes = true,
            w if w.starts_with("--") => return Err(Bad::Arguments),
            w => words.push(w.to_string()),
        }
    }
    let account = account.unwrap_or_default();
    if !account.is_empty() && !plain(&account) {
        return Err(Bad::Arguments);
    }
    let words: Vec<&str> = words.iter().map(String::as_str).collect();
    match (words.as_slice(), share) {
        (["group", "set", node, kind, group], None) if routes.is_empty() && !no_routes => {
            if !route_ok(&format!("{node}/{kind}")) {
                return Err(Bad::Arguments);
            }
            if !is_group_name(group) {
                return Err(Bad::Group((*group).to_string()));
            }
            Ok(Ask::GroupSet {
                node: (*node).into(),
                kind: (*kind).into(),
                account,
                group: (*group).into(),
            })
        }
        (["group", "clear", node, kind], None) if routes.is_empty() && !no_routes => {
            if !route_ok(&format!("{node}/{kind}")) {
                return Err(Bad::Arguments);
            }
            Ok(Ask::GroupClear {
                node: (*node).into(),
                kind: (*kind).into(),
                account,
            })
        }
        (["project", project], None)
            if routes.is_empty() && !no_routes && account.is_empty() && plain(project) =>
        {
            Ok(Ask::ProjectGet {
                project: (*project).into(),
            })
        }
        (["project", project], Some(share))
            if account.is_empty() && plain(project) && !(no_routes && !routes.is_empty()) =>
        {
            if let Some(bad) = routes.iter().find(|r| !route_ok(r)) {
                return Err(Bad::Route(bad.clone()));
            }
            // Sorted by their bytes and without repeats, as the hub requires and the signature binds them.
            routes.sort();
            routes.dedup();
            // The hub's own rule for the whole list (sorted, no repeats, at most 64).
            if !routes_ok(&routes) {
                return Err(Bad::Arguments);
            }
            Ok(Ask::ProjectSet {
                project: (*project).into(),
                share,
                routes: (no_routes || !routes.is_empty()).then_some(routes),
            })
        }
        _ => Err(Bad::Arguments),
    }
}

/// Signs `message` with the owner device, or `None` when the key cannot sign.
pub(crate) trait Signer {
    fn device_id(&self) -> &str;
    fn sign(&self, message: &[u8]) -> Option<Vec<u8>>;
}

impl Signer for agora_tui::device::Device {
    fn device_id(&self) -> &str {
        &self.id
    }
    fn sign(&self, message: &[u8]) -> Option<Vec<u8>> {
        agora_tui::device::Device::sign(self, message)
    }
}

/// The request `ask` sends, signed at `now_ms` with `nonce` (32 lowercase hex characters). A group goes to its machine through the hub
/// (`target_node`); a project's settings to the hub itself.
pub(crate) fn request(
    ask: &Ask,
    signer: &dyn Signer,
    now_ms: u64,
    nonce: &str,
) -> Option<v1::CommandRequest> {
    // 32 lowercase hex characters, fresh for each signature (the caller draws it from the system's random source).
    if nonce.len() != 32
        || !nonce
            .bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
    {
        return None;
    }
    let (target_node, command) = match ask {
        Ask::GroupSet {
            node,
            kind,
            account,
            group,
        } => {
            let message = group_set_message(node, kind, account, group, now_ms, nonce);
            (
                node.clone(),
                Cmd::QuotaGroupSet(v1::QuotaGroupSet {
                    kind: kind.clone(),
                    account: account.clone(),
                    group: group.clone(),
                    signed_at_ms: now_ms,
                    nonce: nonce.into(),
                    signer_device_id: signer.device_id().into(),
                    signature: signer.sign(&message)?,
                }),
            )
        }
        Ask::GroupClear {
            node,
            kind,
            account,
        } => {
            let message = group_clear_message(node, kind, account, now_ms, nonce);
            (
                node.clone(),
                Cmd::QuotaGroupClear(v1::QuotaGroupClear {
                    kind: kind.clone(),
                    account: account.clone(),
                    signed_at_ms: now_ms,
                    nonce: nonce.into(),
                    signer_device_id: signer.device_id().into(),
                    signature: signer.sign(&message)?,
                }),
            )
        }
        Ask::ProjectGet { project } => (
            String::new(),
            Cmd::ProjectQuotaSettingsGet(v1::ProjectQuotaSettingsGet {
                project_id: project.clone(),
            }),
        ),
        Ask::ProjectSet {
            project,
            share,
            routes,
        } => {
            let routes = routes.as_ref()?;
            let message = project_message(project, *share, routes, now_ms, nonce);
            (
                String::new(),
                Cmd::ProjectQuotaSettingsSet(v1::ProjectQuotaSettingsSet {
                    project_id: project.clone(),
                    share: *share,
                    routes: routes.clone(),
                    signed_at_ms: now_ms,
                    nonce: nonce.into(),
                    signer_device_id: signer.device_id().into(),
                    signature: signer.sign(&message)?,
                }),
            )
        }
    };
    Some(v1::CommandRequest {
        target_node,
        command: Some(command),
        ..Default::default()
    })
}

/// How long the hub (and, for a group, the machine behind it) may take to answer.
pub(crate) const WAIT: Duration = Duration::from_secs(15);

/// `agora quota group|project ...`: `word` is the second command word, the rest comes from the options.
pub(crate) fn quota(say: &Say, o: &Opts, word: &str) -> ExitCode {
    let mut args = vec![word.to_string()];
    args.extend(o.positional.iter().cloned());
    if let Some(a) = &o.account {
        args.extend(["--account".to_string(), a.clone()]);
    }
    if let Some(v) = &o.share {
        args.extend(["--share".to_string(), v.clone()]);
    }
    for r in &o.routes {
        args.extend(["--route".to_string(), r.clone()]);
    }
    if o.no_routes {
        args.push("--no-routes".to_string());
    }
    let mut ask = match parse(&args) {
        Ok(a) => a,
        Err(Bad::Arguments) => {
            say.bad_arguments();
            return ExitCode::from(2);
        }
        Err(Bad::Group(g)) => {
            say.err(key!("cli-quota-bad-group"), &[("group", g.into())]);
            return ExitCode::from(2);
        }
        Err(Bad::Route(r)) => {
            say.err(key!("cli-quota-bad-route"), &[("route", r.into())]);
            return ExitCode::from(2);
        }
    };
    // This machine's terminal key, never made here: it must already be one of the owner's devices (the hub, or the machine, checks).
    // A read signs nothing and needs none.
    let device = match ask {
        Ask::ProjectGet { .. } => None,
        _ => match agora_platform::read_small_regular_file_no_follow(
            &home().join("tui-device.p8"),
            64 * 1024,
        )
        .ok()
        .and_then(|b| agora_tui::device::Device::from_pkcs8(&b))
        {
            Some(d) => Some(d),
            None => {
                say.err(key!("cli-quota-no-key"), &[]);
                return ExitCode::from(1);
            }
        },
    };
    let mut session = match connect(say, o) {
        Ok(s) => s,
        Err(code) => return code,
    };
    if !session.supports(agora_protocol::handshake::QUOTA_SHARE_V1) {
        say.err(key!("cli-quota-not-supported"), &[]);
        return ExitCode::from(1);
    }
    // Neither `--route` nor `--no-routes`: the routes in force, as the hub keeps them, go into the new signed settings.
    if let Ask::ProjectSet {
        project,
        routes: routes @ None,
        ..
    } = &mut ask
    {
        let get = Cmd::ProjectQuotaSettingsGet(v1::ProjectQuotaSettingsGet {
            project_id: project.clone(),
        });
        match session.command_info("", get, WAIT) {
            Ok(v1::CommandOk {
                result: Some(command_ok::Result::ProjectQuotaSettings(s)),
            }) => *routes = Some(s.routes),
            Ok(_) => {
                say.err(
                    key!("cli-hub-failed"),
                    &[(
                        "reason",
                        say.text(key!("cli-reason-unexpected-answer"), &[]).into(),
                    )],
                );
                return ExitCode::from(1);
            }
            Err(e) => {
                say.remote_error(&e);
                return ExitCode::from(1);
            }
        }
    }
    let Some(nonce) = fresh_nonce() else {
        say.err(
            key!("cli-hub-failed"),
            &[("reason", say.text(key!("cli-reason-no-random"), &[]).into())],
        );
        return ExitCode::from(1);
    };
    let signer: &dyn Signer = match &device {
        Some(d) => d,
        None => &NoKey,
    };
    let Some(req) = request(&ask, signer, now_ms(), &nonce) else {
        say.err(
            key!("cli-hub-failed"),
            &[(
                "reason",
                say.text(key!("cli-reason-sign-failed"), &[]).into(),
            )],
        );
        return ExitCode::from(1);
    };
    let (Some(command), target) = (req.command, req.target_node) else {
        return ExitCode::from(1);
    };
    match session.command_info(&target, command, WAIT) {
        Ok(ok) => answered(say, &ask, ok),
        // The machine is not connected, or did not agree to take groups (its own `quota.share_to_projects` is off): said with the
        // machine's name and its setting, as the hub's code alone names only the capability.
        Err(e)
            if !target.is_empty()
                && e.code == "protocol.capability_missing"
                && matches!(ask, Ask::GroupSet { .. } | Ask::GroupClear { .. }) =>
        {
            say.err(
                key!("cli-quota-machine-not-sharing"),
                &[("machine", target.as_str().into())],
            );
            ExitCode::from(1)
        }
        Err(e) => {
            say.remote_error(&e);
            ExitCode::from(1)
        }
    }
}

/// A read's signer: never asked to sign.
struct NoKey;
impl Signer for NoKey {
    fn device_id(&self) -> &str {
        ""
    }
    fn sign(&self, _: &[u8]) -> Option<Vec<u8>> {
        None
    }
}

fn now_ms() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| u64::try_from(d.as_millis()).unwrap_or(u64::MAX))
}

/// 32 lowercase hex characters from the system's random source.
fn fresh_nonce() -> Option<String> {
    let mut b = [0u8; 16];
    getrandom::getrandom(&mut b).ok()?;
    Some(b.iter().map(|x| format!("{x:02x}")).collect())
}

/// What the hub answered, said.
fn answered(say: &Say, ask: &Ask, ok: v1::CommandOk) -> ExitCode {
    match ask {
        Ask::GroupSet {
            node,
            kind,
            account,
            group,
        } => {
            say.out(
                if account.is_empty() {
                    key!("cli-quota-group-set")
                } else {
                    key!("cli-quota-group-set-account")
                },
                &[
                    ("machine", node.as_str().into()),
                    ("kind", kind.as_str().into()),
                    ("account", account.as_str().into()),
                    ("group", group.as_str().into()),
                ],
            );
            ExitCode::SUCCESS
        }
        Ask::GroupClear {
            node,
            kind,
            account,
        } => {
            say.out(
                if account.is_empty() {
                    key!("cli-quota-group-cleared")
                } else {
                    key!("cli-quota-group-cleared-account")
                },
                &[
                    ("machine", node.as_str().into()),
                    ("kind", kind.as_str().into()),
                    ("account", account.as_str().into()),
                ],
            );
            ExitCode::SUCCESS
        }
        Ask::ProjectGet { project } | Ask::ProjectSet { project, .. } => {
            let Some(command_ok::Result::ProjectQuotaSettings(s)) = ok.result else {
                say.err(
                    key!("cli-hub-failed"),
                    &[(
                        "reason",
                        say.text(key!("cli-reason-unexpected-answer"), &[]).into(),
                    )],
                );
                return ExitCode::from(1);
            };
            settings(say, project, &s);
            // Turned on: who sees what from now on (ADR-0156's consequence, said before the window's switch turns it on).
            if matches!(ask, Ask::ProjectSet { share: true, .. }) && s.share {
                say.out(key!("cli-quota-project-disclosure"), &[]);
            }
            ExitCode::SUCCESS
        }
    }
}

/// A project's settings, one line each.
fn settings(say: &Say, project: &str, s: &v1::ProjectQuotaSettings) {
    let project: Arg = project.into();
    say.out(
        if s.share {
            key!("cli-quota-project-on")
        } else {
            key!("cli-quota-project-off")
        },
        &[("project", project)],
    );
    if s.routes.is_empty() {
        say.out(key!("cli-quota-project-no-routes"), &[]);
    } else {
        say.out(
            key!("cli-quota-project-routes"),
            &[("routes", s.routes.join(", ").into())],
        );
    }
    if s.signer_device_id.is_empty() {
        say.out(key!("cli-quota-project-never-set"), &[]);
    } else {
        say.out(
            key!("cli-quota-project-signed"),
            &[("device", s.signer_device_id.as_str().into())],
        );
    }
}

/// The running hub, as its owner (the hub folder's token, as `agora pair` reads it).
pub(crate) fn connect(say: &Say, o: &Opts) -> Result<Session, ExitCode> {
    let dir = hub_dir(o);
    let file = |name: &str, max: u64| {
        agora_platform::read_small_regular_file_no_follow(&dir.join(name), max)
            .ok()
            .and_then(|b| String::from_utf8(b).ok())
    };
    let (Some(token), Some(ca_pem)) = (file("token", 4096), file("ca.pem", 64 * 1024)) else {
        say.err(
            key!("cli-quota-no-hub"),
            &[("dir", dir.display().to_string().into())],
        );
        return Err(ExitCode::from(1));
    };
    let addr = own_hub_addr(&dir).unwrap_or_else(|| DEFAULT_LISTEN.to_string());
    Session::connect(&Hub { addr, ca_pem }, token.trim()).map_err(|e| {
        let reason = match e {
            ClientError::Unreachable | ClientError::NoRoute => "unreachable",
            ClientError::Refused => "refused",
            ClientError::TooMany => "too_many",
        };
        say.err(
            key!("cli-quota-hub-unreachable"),
            &[("reason", reason.into())],
        );
        ExitCode::from(1)
    })
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests {
    use super::*;

    const NONCE: &str = "00112233445566778899aabbccddeeff";

    fn words(w: &[&str]) -> Vec<String> {
        w.iter().map(|s| (*s).to_string()).collect()
    }

    /// Records what it was asked to sign, and signs it as "sig".
    struct Fake(std::cell::RefCell<Vec<Vec<u8>>>);
    impl Signer for Fake {
        fn device_id(&self) -> &str {
            "tui-owner"
        }
        fn sign(&self, message: &[u8]) -> Option<Vec<u8>> {
            self.0.borrow_mut().push(message.to_vec());
            Some(b"sig".to_vec())
        }
    }

    #[test]
    fn command_lines_are_read_and_a_wrong_one_is_refused() {
        assert_eq!(
            parse(&words(&[
                "group",
                "set",
                "laptop",
                "claude-code",
                "team-max"
            ])),
            Ok(Ask::GroupSet {
                node: "laptop".into(),
                kind: "claude-code".into(),
                account: String::new(),
                group: "team-max".into()
            })
        );
        assert_eq!(
            parse(&words(&[
                "group",
                "clear",
                "laptop",
                "codex",
                "--account",
                "acct-2"
            ])),
            Ok(Ask::GroupClear {
                node: "laptop".into(),
                kind: "codex".into(),
                account: "acct-2".into()
            })
        );
        assert_eq!(
            parse(&words(&["project", "p1"])),
            Ok(Ask::ProjectGet {
                project: "p1".into()
            })
        );
        assert_eq!(
            parse(&words(&[
                "project",
                "p1",
                "--share",
                "on",
                "--route",
                "team-max",
                "--route",
                "build-box/codex",
                "--route",
                "team-max"
            ])),
            Ok(Ask::ProjectSet {
                project: "p1".into(),
                share: true,
                routes: Some(vec!["build-box/codex".into(), "team-max".into()])
            })
        );
        // Neither `--route` nor `--no-routes` keeps the routes in force; `--no-routes` empties them.
        assert_eq!(
            parse(&words(&["project", "p1", "--share", "off"])),
            Ok(Ask::ProjectSet {
                project: "p1".into(),
                share: false,
                routes: None
            })
        );
        assert_eq!(
            parse(&words(&["project", "p1", "--share", "on", "--no-routes"])),
            Ok(Ask::ProjectSet {
                project: "p1".into(),
                share: true,
                routes: Some(Vec::new())
            })
        );
        assert_eq!(
            parse(&words(&[
                "group",
                "set",
                "laptop",
                "claude-code",
                "Me@x.org"
            ])),
            Err(Bad::Group("Me@x.org".into()))
        );
        assert_eq!(
            parse(&words(&[
                "project", "p1", "--share", "on", "--route", "Team"
            ])),
            Err(Bad::Route("Team".into()))
        );
        for bad in [
            &["group", "set", "laptop", "claude-code"][..],
            &["group", "clear", "laptop"],
            &["project", "p1", "--share", "maybe"],
            &["project", "p1", "--route", "solo"],
            &["project", "p1", "--account", "a"],
            &["project", "p1", "--no-routes"],
            &[
                "project",
                "p1",
                "--share",
                "on",
                "--no-routes",
                "--route",
                "g",
            ],
            &["group", "clear", "laptop", "codex", "--no-routes"],
            &[
                "group",
                "set",
                "laptop",
                "claude-code",
                "g",
                "--share",
                "on",
            ],
            &[
                "group",
                "set",
                "laptop",
                "claude-code",
                "g",
                "--color",
                "red",
            ],
            &["quota"],
            &["group", "set", "hub", "claude-code", "g"],
            &["group", "set", "laptop", "Claude", "g"],
            &["group", "clear", "two words", "codex"],
        ] {
            assert_eq!(parse(&words(bad)), Err(Bad::Arguments), "{bad:?}");
        }
    }

    /// The request carries what was signed, and what was signed is the shared bytes for the machine it is sent to.
    #[test]
    fn each_request_signs_the_shared_bytes_and_goes_where_it_belongs() {
        let fake = Fake(Default::default());
        let nonce = NONCE;
        let set = Ask::GroupSet {
            node: "laptop".into(),
            kind: "claude-code".into(),
            account: String::new(),
            group: "team-max".into(),
        };
        let req = request(&set, &fake, 1_796_480_000_000, nonce).unwrap();
        assert_eq!(req.target_node, "laptop");
        let Some(Cmd::QuotaGroupSet(s)) = req.command else {
            panic!("{req:?}");
        };
        assert_eq!(
            (
                s.group.as_str(),
                s.signer_device_id.as_str(),
                s.signature.as_slice()
            ),
            ("team-max", "tui-owner", b"sig".as_slice())
        );
        assert_eq!(
            fake.0.borrow().last().unwrap(),
            &group_set_message(
                "laptop",
                "claude-code",
                "",
                "team-max",
                1_796_480_000_000,
                nonce
            )
        );
        let project = Ask::ProjectSet {
            project: "p1".into(),
            share: true,
            routes: Some(vec!["build-box/codex".into()]),
        };
        let req = request(&project, &fake, 5, nonce).unwrap();
        assert_eq!(req.target_node, "");
        assert_eq!(
            fake.0.borrow().last().unwrap(),
            &project_message("p1", true, &["build-box/codex".to_string()], 5, nonce)
        );
        let get = request(
            &Ask::ProjectGet {
                project: "p1".into(),
            },
            &fake,
            5,
            nonce,
        )
        .unwrap();
        assert!(matches!(get.command, Some(Cmd::ProjectQuotaSettingsGet(_))));
        assert_eq!(fake.0.borrow().len(), 2, "a read signs nothing");
        // Settings whose routes were not read yet sign nothing.
        let unread = Ask::ProjectSet {
            project: "p1".into(),
            share: false,
            routes: None,
        };
        assert!(request(&unread, &fake, 5, nonce).is_none());
        assert_eq!(fake.0.borrow().len(), 2);
        // A nonce not of 32 lowercase hex characters signs nothing.
        for bad in ["n", "00112233445566778899AABBCCDDEEFF", ""] {
            assert!(request(&set, &fake, 5, bad).is_none(), "{bad}");
        }
        assert_eq!(fake.0.borrow().len(), 2);
    }

    /// A real device key signs bytes its public key verifies (the CLI's key, as a machine checks it).
    #[test]
    fn a_device_key_signs_what_its_public_key_verifies() {
        let (device, _) = agora_tui::device::Device::generate().unwrap();
        let ask = Ask::GroupClear {
            node: "laptop".into(),
            kind: "claude-code".into(),
            account: String::new(),
        };
        let req = request(&ask, &device, 7, NONCE).unwrap();
        let Some(Cmd::QuotaGroupClear(c)) = req.command else {
            panic!("{req:?}");
        };
        let key = ring::signature::UnparsedPublicKey::new(
            &ring::signature::ECDSA_P256_SHA256_FIXED,
            device.public_key(),
        );
        assert!(key
            .verify(
                &group_clear_message("laptop", "claude-code", "", 7, NONCE),
                &c.signature
            )
            .is_ok());
        assert!(key
            .verify(
                &group_clear_message("other", "claude-code", "", 7, NONCE),
                &c.signature
            )
            .is_err());
    }
}
