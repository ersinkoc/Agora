//! `agora quota group set|clear` and `agora quota project` (ADR-0156 slice 1, t-2286): the owner's quota groups and a project's quota
//! settings, signed by this machine's owner device (the terminal client's `tui-device.p8`) under `agora-quota-share-v1`, the bytes
//! `agora_protocol::quota_share` builds (the window signs the same, `apps/web/src/net/quotaShare.ts`).
//!
//! This step reads the command line and builds the signed request only; the command is wired once the hub keeps project settings and
//! routes quota groups to a machine (t-2154's hub step).
//!
//! - `agora quota group set MACHINE KIND GROUP [--account ID]`: the group of one kind and account (none: the machine's default login).
//! - `agora quota group clear MACHINE KIND [--account ID]`: ends it.
//! - `agora quota project PROJECT`: shows the project's settings.
//! - `agora quota project PROJECT --share on|off [--route ROUTE]...`: turns sharing on or off and lists the routes its work may use.
#![cfg_attr(not(test), allow(dead_code))]

use agora_protocol::quota_share::{
    group_clear_message, group_set_message, is_group_name, project_message, route_ok, routes_ok,
};
use agora_protocol::v1::{self, command_request::Command as Cmd};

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
    ProjectSet {
        project: String,
        share: bool,
        routes: Vec<String>,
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
        (["group", "set", node, kind, group], None) if routes.is_empty() => {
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
        (["group", "clear", node, kind], None) if routes.is_empty() => {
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
            if routes.is_empty() && account.is_empty() && plain(project) =>
        {
            Ok(Ask::ProjectGet {
                project: (*project).into(),
            })
        }
        (["project", project], Some(share)) if account.is_empty() && plain(project) => {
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
                routes,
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
                routes: vec!["build-box/codex".into(), "team-max".into()]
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
            routes: vec!["build-box/codex".into()],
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
