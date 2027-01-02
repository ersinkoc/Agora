//! `agora hub record --takeover MACHINE[,MACHINE…] [--voter MACHINE[,…]] --days N [--yes]` (ADR-0086 Amendment E, t-3558 S3's
//! follow-up, t-6136): the owner turns automatic takeover on, or changes its list or end, from a terminal on the hub's machine, for an
//! owner without a window open there. It is the window's act with this machine's terminal key: the running hub drafts its next record
//! (as `agora hub standby allow` connects, with the hub folder's token), the list (the machines that may take over in the order given,
//! then the ones that only vote), the hub's own machine and the end are set, this machine's terminal key (`tui-device.p8`, one of the
//! owner's devices on this hub, never made here) signs the record's own bytes and its takeover part's bytes (the same
//! `agora_protocol::hub_record` functions the hub verifies with), and the hub checks and publishes it as a window's
//! (`check_publish_with_takeover`). What will be signed is shown first and needs a yes, or `--yes`.

use std::process::ExitCode;
use std::time::{Duration, Instant};

use agora_i18n::{key, Arg};
use agora_protocol::v1::{self, command_ok, command_request::Command, TakeoverMember};

use crate::{home, Opts, Say};

const WAIT: Duration = Duration::from_secs(15);
const DAY_MS: u64 = 86_400_000;
/// The longest permission the hub takes, in days (`agora_hub::hub_record::MAX_TAKEOVER_AHEAD_MS`).
pub const MAX_DAYS: u64 = agora_hub::hub_record::MAX_TAKEOVER_AHEAD_MS / DAY_MS;

/// What the owner asked for: the machines that may take over, in order, the ones that only vote, and for how many days.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Choice {
    pub candidates: Vec<String>,
    pub voters: Vec<String>,
    pub days: u64,
}

/// Why a list is refused before anything is signed (each one a word of its own).
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Refusal {
    /// A name no machine of this Agora has, or one that two machines share.
    Unknown(String),
    Ambiguous(String),
    /// A machine named twice, or the hub's own machine named.
    Twice(String),
    HubMachine(String),
    /// Fewer than two machines, or more than the hub takes.
    Count,
}

/// The choice from the options: at least one machine that may take over, `--days` from 1 to [`MAX_DAYS`]; `None` otherwise.
pub(crate) fn choice(o: &Opts) -> Option<Choice> {
    let split = |v: &[String]| -> Vec<String> {
        v.iter()
            .flat_map(|s| s.split(','))
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_string)
            .collect()
    };
    let candidates = split(&o.takeover_machines);
    let days = o.days.filter(|d| (1..=MAX_DAYS).contains(d))?;
    if candidates.is_empty() || !o.positional.is_empty() || o.takeover_off {
        return None;
    }
    Some(Choice {
        candidates,
        voters: split(&o.voters),
        days,
    })
}

/// Whether `n` matches `name` by its host name or its shown name (any case).
fn name_matches(n: &v1::NodeSnapshot, name: &str) -> bool {
    n.hostname.eq_ignore_ascii_case(name)
        || (!n.display_name.trim().is_empty() && n.display_name.trim().eq_ignore_ascii_case(name))
}

/// Each name as the machine it means: a machine's id exactly, else its host name or the name given to it (any case) when exactly one
/// machine has it.
pub(crate) fn resolve(
    names: &[String],
    nodes: &[v1::NodeSnapshot],
) -> Result<Vec<String>, Refusal> {
    names
        .iter()
        .map(|name| {
            if nodes.iter().any(|n| n.node_id == *name) {
                return Ok(name.clone());
            }
            let mut named = nodes.iter().filter(|n| name_matches(n, name));
            match (named.next(), named.next()) {
                (Some(n), None) => Ok(n.node_id.clone()),
                (Some(_), Some(_)) => Err(Refusal::Ambiguous(name.clone())),
                (None, _) => Err(Refusal::Unknown(name.clone())),
            }
        })
        .collect()
}

/// The list in the owner's order (the machines that may take over first, as given, then the ones that only vote), checked as far as
/// this machine can: at least two and at most the hub's limit, none twice, never the hub's own machine. The hub checks the rest (a
/// standby permission in force, its standby's word, Windows only voting).
pub(crate) fn members(
    candidates: &[String],
    voters: &[String],
    hub_node: &str,
) -> Result<Vec<TakeoverMember>, Refusal> {
    let list: Vec<TakeoverMember> = candidates
        .iter()
        .map(|n| (n, true))
        .chain(voters.iter().map(|n| (n, false)))
        .map(|(n, candidate)| TakeoverMember {
            node_id: n.clone(),
            candidate,
        })
        .collect();
    let mut seen = std::collections::BTreeSet::new();
    for m in &list {
        if m.node_id == hub_node {
            return Err(Refusal::HubMachine(m.node_id.clone()));
        }
        if !seen.insert(m.node_id.as_str()) {
            return Err(Refusal::Twice(m.node_id.clone()));
        }
    }
    if !(agora_core::auto_takeover::MIN_MEMBERS..=agora_hub::hub_record::MAX_TAKEOVER_MEMBERS)
        .contains(&list.len())
    {
        return Err(Refusal::Count);
    }
    Ok(list)
}

/// The hub's draft with the list, the hub's own machine and the end set, to be signed by `signer` (both signatures left empty).
pub(crate) fn with_takeover(
    draft: v1::HubRecord,
    hub_node: &str,
    members: Vec<TakeoverMember>,
    until_ms: u64,
    signer: &str,
) -> v1::HubRecord {
    v1::HubRecord {
        signer_device_id: signer.to_string(),
        signature: Vec::new(),
        takeover_hub_node_id: hub_node.to_string(),
        takeover_members: members,
        auto_takeover_until_ms: until_ms,
        takeover_signature: Vec::new(),
        ..draft
    }
}

/// Signs the record's own bytes and its takeover part's bytes with `sign` (this machine's terminal key), as the owner's window signs
/// them; `None` when the key cannot sign.
pub(crate) fn signed(
    mut r: v1::HubRecord,
    sign: impl Fn(&[u8]) -> Option<Vec<u8>>,
) -> Option<v1::HubRecord> {
    r.signature = sign(&agora_protocol::hub_record::signed_message(&r))?;
    r.takeover_signature = sign(&agora_protocol::hub_record::takeover_signed_message(&r))?;
    Some(r)
}

pub fn set(say: &Say, o: &Opts) -> ExitCode {
    if !crate::hubcli::hub_dir(o).join("hub.db").is_file() {
        return crate::hubcli::not_here(say, o);
    }
    let Some(choice) = choice(o) else {
        say.err(
            key!("cli-hub-record-takeover-usage"),
            &[("days", Arg::Num(i64::try_from(MAX_DAYS).unwrap_or(90)))],
        );
        return ExitCode::from(2);
    };
    // This machine's terminal key, never made here, and one of the owner's devices on this hub (checked again by the hub).
    let Some(device) =
        agora_platform::read_small_regular_file_no_follow(&home().join("tui-device.p8"), 64 * 1024)
            .ok()
            .and_then(|b| agora_tui::device::Device::from_pkcs8(&b))
    else {
        say.err(key!("cli-standby-no-key"), &[]);
        return ExitCode::from(1);
    };
    if !owner_device_here(o, &device) {
        say.err(key!("cli-hub-record-takeover-not-owner"), &[]);
        return ExitCode::from(1);
    }
    let mut session = match crate::standbycmd::connect(say, o) {
        Ok(s) => s,
        Err(code) => return code,
    };
    let Some(snapshot) = first_snapshot(&mut session) else {
        return failed(say, "no snapshot");
    };
    let Some(hub_node) = snapshot
        .nodes
        .iter()
        .find(|n| n.hub_local)
        .map(|n| n.node_id.clone())
    else {
        say.err(key!("cli-hub-record-takeover-no-hub-machine"), &[]);
        return ExitCode::from(1);
    };
    let list = resolve(&choice.candidates, &snapshot.nodes).and_then(|candidates| {
        let voters = resolve(&choice.voters, &snapshot.nodes)?;
        members(&candidates, &voters, &hub_node)
    });
    let list = match list {
        Ok(list) => list,
        Err(r) => {
            refused(say, &r, &snapshot.nodes);
            return ExitCode::from(1);
        }
    };
    let draft = match session.command_info("", Command::HubRecordDraft(v1::HubRecordDraft {}), WAIT)
    {
        Ok(v1::CommandOk {
            result:
                Some(command_ok::Result::HubRecordDraft(v1::HubRecordDraftResult { record: Some(r) })),
        }) => r,
        Ok(_) => return failed(say, "unexpected answer"),
        Err(e) => {
            say.remote_error(&e);
            return ExitCode::from(1);
        }
    };
    let until = agora_node::grants::now_ms().saturating_add(choice.days.saturating_mul(DAY_MS));
    let record = with_takeover(draft, &hub_node, list, until, &device.id);
    show_plan(say, &record, &snapshot.nodes);
    match confirmed(say, o) {
        Some(true) => {}
        Some(false) => {
            say.out(key!("cli-hub-record-takeover-cancelled"), &[]);
            return ExitCode::from(1);
        }
        None => {
            say.err(key!("cli-hub-record-takeover-no-terminal"), &[]);
            return ExitCode::from(1);
        }
    }
    // The session sat unread while the person answered: a fresh one carries the publish (a record that went stale meanwhile is
    // refused by its serial, and said so).
    if !o.yes {
        drop(session);
        session = match crate::standbycmd::connect(say, o) {
            Ok(s) => s,
            Err(code) => return code,
        };
    }
    let Some(record) = signed(record, |m| device.sign(m)) else {
        return failed(say, "the terminal key could not sign");
    };
    let serial = Arg::Num(i64::try_from(record.serial).unwrap_or(i64::MAX));
    match session.command_info(
        "",
        Command::HubRecordPublish(v1::HubRecordPublish {
            record: Some(record),
        }),
        WAIT,
    ) {
        Ok(_) => {
            say.out(
                key!("cli-hub-record-takeover-set"),
                &[
                    ("serial", serial),
                    ("until", crate::hubcli::utc(until).into()),
                ],
            );
            ExitCode::SUCCESS
        }
        Err(e) => {
            hub_refused(say, &e);
            ExitCode::from(1)
        }
    }
}

/// Whether `device` is one of the owner's devices on the hub of this folder, not removed (read from its database, as `--takeover-off`
/// reads it), so a key that is not is refused before anything is sent.
fn owner_device_here(o: &Opts, device: &agora_tui::device::Device) -> bool {
    let db = crate::hubcli::hub_dir(o).join("hub.db");
    agora_hub::store::SqliteStore::open_as_it_is(&db)
        .ok()
        .and_then(|store| {
            agora_hub::devices::Devices::new(&store)
                .list_for("owner")
                .ok()
        })
        .is_some_and(|owners| {
            owners.iter().any(|k| {
                k.device_id == device.id && k.revoked_ms == 0 && k.public_key == device.public_key()
            })
        })
}

/// The hub's first snapshot of this session (its machines, with its own marked).
fn first_snapshot(session: &mut agora_tui::client::Session) -> Option<v1::Snapshot> {
    let until = Instant::now() + WAIT;
    while Instant::now() < until {
        match session.next(Duration::from_millis(500)) {
            agora_tui::client::Update::Snapshot(s) => return Some(*s),
            agora_tui::client::Update::Closed => return None,
            _ => {}
        }
    }
    None
}

/// What will be signed: the record's number, the end, and the list in order with each machine's name and role.
fn show_plan(say: &Say, r: &v1::HubRecord, nodes: &[v1::NodeSnapshot]) {
    let count = |n: usize| Arg::Num(i64::try_from(n).unwrap_or(i64::MAX));
    let shown = |s: &str| Arg::from(agora_node::device_trust::shown(s, 255));
    let machines = r.takeover_members.len() + 1;
    // The whole record is signed, not only its takeover part: its name, addresses and CA as the hub drafted them are shown too.
    say.out(
        key!("cli-hub-record-takeover-plan"),
        &[
            (
                "serial",
                Arg::Num(i64::try_from(r.serial).unwrap_or(i64::MAX)),
            ),
            (
                "epoch",
                Arg::Num(i64::try_from(r.epoch).unwrap_or(i64::MAX)),
            ),
        ],
    );
    say.out(key!("cli-hub-record-name"), &[("name", shown(&r.hub_name))]);
    for a in &r.addresses {
        say.out(key!("cli-hub-record-address"), &[("address", shown(a))]);
    }
    say.out(
        key!("cli-hub-record-fingerprint"),
        &[(
            "fingerprint",
            crate::hubcli::fingerprint_text(&r.ca_fingerprint).into(),
        )],
    );
    say.out(
        key!("cli-hub-record-takeover"),
        &[
            ("until", crate::hubcli::utc(r.auto_takeover_until_ms).into()),
            ("machines", count(machines)),
            ("majority", count(machines / 2 + 1)),
        ],
    );
    for (i, m) in r.takeover_members.iter().enumerate() {
        say.out(
            key!("cli-hub-record-takeover-member"),
            &[
                ("position", count(i + 1)),
                ("machine", member_label(&m.node_id, nodes).into()),
                (
                    "role",
                    if m.candidate { "candidate" } else { "voter" }.into(),
                ),
            ],
        );
    }
}

fn member_label(node_id: &str, nodes: &[v1::NodeSnapshot]) -> String {
    let name = nodes
        .iter()
        .find(|n| n.node_id == node_id)
        .map(agora_tui::split::machine_name)
        .unwrap_or(node_id);
    format!(
        "{} ({})",
        agora_node::device_trust::shown(name, 128),
        agora_node::device_trust::shown(node_id, 128)
    )
}

/// The person's yes: `--yes`, or a yes typed in a terminal. `None`: no terminal to ask in and no `--yes` (nothing is signed then).
fn confirmed(say: &Say, o: &Opts) -> Option<bool> {
    use std::io::{BufRead, IsTerminal, Write};
    if o.yes {
        return Some(true);
    }
    if !std::io::stdin().is_terminal() {
        return None;
    }
    print!("{} ", say.text(key!("cli-hub-record-takeover-ask"), &[]));
    let _ = std::io::stdout().flush();
    let mut answer = String::new();
    let _ = std::io::stdin().lock().read_line(&mut answer);
    Some(matches!(
        answer.trim().to_lowercase().as_str(),
        "y" | "yes" | "e" | "evet"
    ))
}

fn ambiguous_matches(name: &str, nodes: &[v1::NodeSnapshot]) -> String {
    nodes
        .iter()
        .filter(|n| name_matches(n, name))
        .map(|n| member_label(&n.node_id, nodes))
        .collect::<Vec<_>>()
        .join(", ")
}

fn refused(say: &Say, r: &Refusal, nodes: &[v1::NodeSnapshot]) {
    let shown = |s: &str| Arg::from(agora_node::device_trust::shown(s, 128));
    match r {
        Refusal::Unknown(m) => say.err(
            key!("cli-hub-record-takeover-unknown"),
            &[("machine", shown(m))],
        ),
        Refusal::Ambiguous(m) => say.err(
            key!("cli-hub-record-takeover-ambiguous"),
            &[
                ("machine", shown(m)),
                ("matches", Arg::from(ambiguous_matches(m, nodes))),
            ],
        ),
        Refusal::Twice(m) => say.err(
            key!("cli-hub-record-takeover-twice"),
            &[("machine", shown(m))],
        ),
        Refusal::HubMachine(m) => say.err(
            key!("cli-hub-record-takeover-hub-machine"),
            &[("machine", shown(m))],
        ),
        Refusal::Count => say.err(
            key!("cli-hub-record-takeover-count"),
            &[(
                "most",
                Arg::Num(i64::try_from(agora_hub::hub_record::MAX_TAKEOVER_MEMBERS).unwrap_or(16)),
            )],
        ),
    }
}

/// The hub's refusal: its own words for a takeover part's field, as the owner's window says them, else the error's words.
fn hub_refused(say: &Say, e: &v1::ErrorInfo) {
    let field = e.params.get("field").and_then(|v| match &v.value {
        Some(v1::param_value::Value::Str(s)) => Some(s.as_str()),
        _ => None,
    });
    let reason = match (e.code.as_str(), field) {
        ("hub.record_invalid", Some("takeover_member_standby")) => "standby",
        ("hub.record_invalid", Some("takeover_member_windows")) => "windows",
        ("hub.record_invalid", Some("takeover_members")) => "members",
        ("hub.record_invalid", Some("takeover_hub_node_id")) => "hub",
        ("hub.record_invalid", Some("auto_takeover_until_ms")) => "end",
        ("hub.record_stale" | "hub.record_conflict", _) => "changed",
        _ => {
            say.remote_error(e);
            return;
        }
    };
    say.err(
        key!("cli-hub-record-takeover-refused"),
        &[("reason", reason.into())],
    );
}

fn failed(say: &Say, reason: &str) -> ExitCode {
    say.err(key!("cli-hub-failed"), &[("reason", reason.into())]);
    ExitCode::from(1)
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests {
    use super::*;

    fn node(id: &str, name: &str) -> v1::NodeSnapshot {
        v1::NodeSnapshot {
            node_id: id.into(),
            hostname: name.into(),
            ..Default::default()
        }
    }

    fn names(v: &[&str]) -> Vec<String> {
        v.iter().map(|s| (*s).to_string()).collect()
    }

    /// A machine is named by its id, or by its name in any case when only one machine has it.
    #[test]
    fn a_machine_is_named_by_its_id_or_its_one_name() {
        let nodes = [
            node("n-mac", "mac"),
            node("n-gm", "gmktec"),
            node("n-a", "twin"),
            node("n-b", "Twin"),
        ];
        assert_eq!(
            resolve(&names(&["MAC", "n-gm"]), &nodes).unwrap(),
            names(&["n-mac", "n-gm"])
        );
        assert_eq!(
            resolve(&names(&["twin"]), &nodes),
            Err(Refusal::Ambiguous("twin".into()))
        );
        assert_eq!(resolve(&names(&["n-a"]), &nodes).unwrap(), names(&["n-a"]));
        assert_eq!(
            resolve(&names(&["white"]), &nodes),
            Err(Refusal::Unknown("white".into()))
        );
    }

    #[test]
    fn a_renamed_machine_is_resolved_by_its_display_name_and_shown_with_it() {
        let mut renamed = node("n-studio", "host-1");
        renamed.display_name = "Studio".into();
        let mut collision = node("n-other", "Studio");
        let nodes = [renamed.clone(), node("n-gm", "gmktec")];
        assert_eq!(
            resolve(&names(&["studio", "n-gm"]), &nodes).unwrap(),
            names(&["n-studio", "n-gm"])
        );
        assert_eq!(member_label("n-studio", &nodes), "Studio (n-studio)");
        assert_eq!(member_label("n-gm", &nodes), "gmktec (n-gm)");
        assert_eq!(member_label("n-missing", &nodes), "n-missing (n-missing)");
        // The OS hostname still resolves when unambiguous.
        assert_eq!(
            resolve(&names(&["host-1"]), &nodes).unwrap(),
            names(&["n-studio"])
        );
        // Two distinct machines matching via display_name and hostname must be refused as ambiguous.
        collision.display_name.clear();
        let both = [renamed, collision];
        assert_eq!(
            resolve(&names(&["studio"]), &both),
            Err(Refusal::Ambiguous("studio".into()))
        );
        let matches = ambiguous_matches("studio", &both);
        assert_eq!(matches, "Studio (n-studio), Studio (n-other)");
        for locale in ["en", "tr"] {
            let msg = agora_i18n::Catalog::for_locale(locale)
                .render(
                    key!("cli-hub-record-takeover-ambiguous"),
                    &[
                        ("machine", Arg::from("studio")),
                        ("matches", Arg::from(matches.as_str())),
                    ],
                )
                .unwrap();
            assert!(msg.contains("Studio (n-studio)"), "{locale}: {msg}");
            assert!(msg.contains("Studio (n-other)"), "{locale}: {msg}");
            assert!(!msg.contains("$matches"), "{locale}: {msg}");
        }
    }

    /// The list: candidates first in the order given, then voters; at least two, none twice, never the hub's machine.
    #[test]
    fn the_list_keeps_the_owners_order_and_is_refused_when_it_cannot_be_one() {
        let list = members(&names(&["b", "a"]), &names(&["c"]), "hub").unwrap();
        let shape: Vec<(&str, bool)> = list
            .iter()
            .map(|m| (m.node_id.as_str(), m.candidate))
            .collect();
        assert_eq!(shape, [("b", true), ("a", true), ("c", false)]);
        assert_eq!(members(&names(&["a"]), &[], "hub"), Err(Refusal::Count));
        assert_eq!(
            members(&names(&["a"]), &names(&["a"]), "hub"),
            Err(Refusal::Twice("a".into()))
        );
        assert_eq!(
            members(&names(&["hub", "a"]), &[], "hub"),
            Err(Refusal::HubMachine("hub".into()))
        );
        let many: Vec<String> = (0..=agora_hub::hub_record::MAX_TAKEOVER_MEMBERS)
            .map(|i| format!("m{i}"))
            .collect();
        assert_eq!(members(&many, &[], "hub"), Err(Refusal::Count));
    }

    /// `--days` from 1 to 90 and at least one machine that may take over; anything else is the usage.
    #[test]
    fn the_options_need_a_machine_that_may_take_over_and_days_in_range() {
        let o = |t: &[&str], v: &[&str], d: Option<u64>| Opts {
            takeover_machines: names(t),
            voters: names(v),
            days: d,
            ..Default::default()
        };
        assert_eq!(
            choice(&o(&["mac,gmktec"], &["white"], Some(30))),
            Some(Choice {
                candidates: names(&["mac", "gmktec"]),
                voters: names(&["white"]),
                days: 30
            })
        );
        assert_eq!(choice(&o(&["mac"], &[], None)), None);
        assert_eq!(choice(&o(&["mac"], &[], Some(0))), None);
        assert_eq!(choice(&o(&["mac"], &[], Some(MAX_DAYS + 1))), None);
        assert_eq!(choice(&o(&[], &["white"], Some(7))), None);
        assert!(choice(&o(&["mac"], &[], Some(MAX_DAYS))).is_some());
        // Turning it on and off at once is the usage too.
        let both = Opts {
            takeover_off: true,
            ..o(&["mac"], &[], Some(7))
        };
        assert_eq!(choice(&both), None);
    }

    /// The record this command signs is the one the hub's own check takes: the draft with the list, the hub's machine and the end,
    /// both signatures by the owner's device (the same bytes as the window's); a key that is not the record's signer fails that check.
    #[test]
    fn what_it_signs_passes_the_hubs_own_check_and_another_key_does_not() {
        use agora_hub::hub_record::{
            check_publish_with_takeover, draft, Facts, MemberFacts, TakeoverFacts,
        };
        let ca = agora_hub::ca::Ca::generate("test hub").unwrap();
        let facts = Facts {
            name: "blackview".into(),
            addresses: vec!["hub.example:7443".into()],
            ca_pem: ca.cert_pem().to_string(),
        };
        let group = "0123456789abcdef0123456789abcdef";
        let now = 1_800_000_000_000;
        let (device, _) = agora_tui::device::Device::generate().unwrap();
        let (other, _) = agora_tui::device::Device::generate().unwrap();
        let list = members(&names(&["n-mac"]), &names(&["n-win"]), "n-hub").unwrap();
        let record = with_takeover(
            draft(group, &facts, None, now).unwrap(),
            "n-hub",
            list,
            now + 30 * DAY_MS,
            &device.id,
        );
        let sure = |grant: bool| MemberFacts {
            grant_in_force: grant,
            stated: true,
            windows: false,
        };
        let takeover = TakeoverFacts {
            hub_node: Some("n-hub".into()),
            members: [
                ("n-mac".to_string(), sure(true)),
                (
                    "n-win".to_string(),
                    MemberFacts {
                        windows: true,
                        ..sure(true)
                    },
                ),
            ]
            .into_iter()
            .collect(),
            now_ms: now,
        };
        let mine = signed(record.clone(), |m| device.sign(m)).unwrap();
        let key = device.public_key();
        assert!(
            check_publish_with_takeover(&mine, group, &facts, None, Some(&key), &takeover).is_ok()
        );
        let field = |r: &v1::HubRecord| {
            let e = check_publish_with_takeover(r, group, &facts, None, Some(&key), &takeover)
                .unwrap_err();
            match e.params.get("field") {
                Some(agora_protocol::error::ParamValue::Str(f)) => f.clone(),
                other => format!("{:?} {other:?}", e.code),
            }
        };
        // Signed by another device than the one it names: the hub's check refuses it.
        let theirs = signed(record.clone(), |m| other.sign(m)).unwrap();
        assert!(
            check_publish_with_takeover(&theirs, group, &facts, None, Some(&key), &takeover)
                .is_err()
        );
        // The record's own signature by the owner's device and its takeover part's by another: refused for the takeover signature.
        let mut mixed = signed(record, |m| device.sign(m)).unwrap();
        mixed.takeover_signature = other
            .sign(&agora_protocol::hub_record::takeover_signed_message(&mixed))
            .unwrap();
        assert_eq!(field(&mixed), "takeover_signature");
        // The list changed after signing: the takeover signature no longer verifies.
        let mut moved = mine.clone();
        moved.takeover_members.reverse();
        assert_eq!(field(&moved), "takeover_signature");
    }
}
