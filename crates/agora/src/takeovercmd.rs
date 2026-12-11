//! `agora hub takeover --from EXPORT [--listen ADDR] [--name N]... [--replace] [--yes]` (ADR-0086 step 3, `docs/design/hub-takeover.md`
//! section 1): this machine becomes the hub of its Agora, from the last `agora hub export` of the old one, with its own new CA. The
//! next epoch's record is signed with this machine's terminal key (`tui-device.p8`), which must be one of the hub owner's own devices
//! (trusted and marked as the owner's on this machine's node, and the owner's in the export). Everything that can be checked is checked
//! before anything changes; the person at the terminal then confirms by typing the old hub's name. The record is also written to
//! `<hub dir>/hub-record-epoch<E>.bin` for `agora node follow` on machines that cannot find the new hub.

use std::io::IsTerminal;
use std::path::Path;
use std::process::ExitCode;

use agora_hub::hub::Hub;
use agora_hub::store::SqliteStore;
use agora_i18n::key;
use agora_protocol::{Error, ErrorCode};

use crate::{home, Opts, Say};

fn bad(say: &Say) -> ExitCode {
    say.err(key!("cli-bad-arguments"), &[]);
    say.err(key!("cli-usage"), &[]);
    ExitCode::from(2)
}

fn refused(say: &Say, e: Error) -> ExitCode {
    say.remote_error(&e.to_info());
    ExitCode::from(1)
}

/// A copy of the export in the hub folder, opened as a hub to look at (never the one put in place), removed when dropped.
struct Look {
    path: std::path::PathBuf,
}

impl Drop for Look {
    fn drop(&mut self) {
        for suffix in ["", "-wal", "-shm"] {
            let _ = std::fs::remove_file(format!("{}{suffix}", self.path.display()));
        }
    }
}

/// Where the state taken over comes from: the last `agora hub export` (step 3), or this machine's standby copy (ADR-0086 step 4), with
/// what the standby knew of the hub at its last contact.
pub(crate) enum Source {
    Export,
    Standby(StandbyFacts),
}

/// What a standby copy is, as its files say (`standbyrun::take_over`).
pub(crate) struct StandbyFacts {
    /// The last position the copy committed.
    pub committed_pos: u64,
    /// How far behind the hub the copy was (F2403): exactly the positions it lacked at its last contact when the hub's head came on the
    /// stream (ADR-0086 Amendment D); otherwise at least the positions it lacked of the head its last welcome named, or not known at all.
    /// A `--yes` takeover refuses a lag beyond `--max-behind-positions` (0 by default) and an unknown one; a lower bound within it goes
    /// ahead only with `--accept-unknown-lag`, a known lag within it without.
    pub behind: crate::standbyrun::Lag,
    /// How long ago the hub was last heard from, in seconds: shown, never refused for (a takeover an hour after the hub died is normal).
    pub heard_s: Option<u64>,
}

pub fn hub_takeover(say: &Say, o: &Opts) -> ExitCode {
    if o.from_standby {
        // A standby machine has no hub of its own to replace (agent-113's review: `--replace` there could lose the only backup); a hub
        // folder in use takes `--from EXPORT` instead.
        if o.from.is_some() || o.replace {
            return bad(say);
        }
        return crate::standbyrun::take_over(say, o);
    }
    let Some(src) = o.from.as_deref().map(Path::new) else {
        return bad(say);
    };
    match take_over_from(say, o, src, &Source::Export) {
        Ok(()) => ExitCode::SUCCESS,
        Err(code) => code,
    }
}

/// What asking the old hub's addresses found.
#[derive(Debug, PartialEq, Eq)]
enum Probe {
    /// Something answered at one of them.
    Answers,
    /// Nothing answered, and every name resolved (or was refused as no such name) in time.
    Silent,
    /// A name did not resolve in time: whether it answers cannot be told.
    Unknown,
}

/// `host:port` as addresses: parsed as one when it is, otherwise resolved on a thread of its own and waited for at most `within` (the
/// system's resolver has no bound of its own). `None` when it did not resolve in time or the resolver failed in any way (agent-113's
/// review: std cannot tell "no such name" from "resolver unreachable", so neither may read as a hub that does not answer).
fn resolve(a: &str, within: std::time::Duration) -> Option<Vec<std::net::SocketAddr>> {
    use std::net::ToSocketAddrs;
    if let Ok(sa) = a.parse::<std::net::SocketAddr>() {
        return Some(vec![sa]);
    }
    let (tx, rx) = std::sync::mpsc::channel();
    let name = a.to_string();
    std::thread::Builder::new()
        .spawn(move || {
            let _ = tx.send(name.to_socket_addrs().map(|i| i.collect::<Vec<_>>()));
        })
        .ok()?;
    rx.recv_timeout(within).ok()?.ok()
}

/// The `host:port` of a link's URL (`wss://host:port/path`): scheme and path dropped. A URL without a port takes its scheme's
/// default (443 for `wss`/`https`, 80 for `ws`/`http`), as the node's own dial does; another scheme without one stays without (it
/// resolves to nothing: the probe cannot tell).
fn url_address(url: &str) -> Option<String> {
    let url = url.trim();
    let (scheme, rest) = url.split_once("://").unwrap_or(("", url));
    let host = rest.split('/').next()?;
    if host.is_empty() {
        return None;
    }
    let has_port = if host.starts_with('[') {
        host.contains("]:")
    } else {
        host.contains(':')
    };
    let default = match scheme {
        "wss" | "https" => Some(443),
        "ws" | "http" => Some(80),
        _ => None,
    };
    Some(match default.filter(|_| !has_port) {
        Some(port) => format!("{host}:{port}"),
        None => host.to_string(),
    })
}

/// Whether anything answers at one of `addresses` (`host:port`), a second for each name and each connection.
fn probe(addresses: &[String]) -> Probe {
    let second = std::time::Duration::from_secs(1);
    let mut unknown = false;
    for a in addresses {
        let Some(found) = resolve(a, second) else {
            unknown = true;
            continue;
        };
        if found
            .iter()
            .any(|sa| std::net::TcpStream::connect_timeout(sa, second).is_ok())
        {
            return Probe::Answers;
        }
    }
    if unknown {
        Probe::Unknown
    } else {
        Probe::Silent
    }
}

/// Seconds from `at_ms` (the machine's clock) to now; 0 for a time not yet reached.
fn ago_s(at_ms: u64) -> u64 {
    agora_hub::server::now_ms().saturating_sub(at_ms) / 1000
}

/// Step 3's takeover from the state at `src` (an export, or the standby copy's export): `Ok` once this machine holds the next epoch's
/// record; `Err` with the exit code otherwise (a decline is `Err(SUCCESS)`: nothing happened, as the person chose).
pub(crate) fn take_over_from(
    say: &Say,
    o: &Opts,
    src: &Path,
    source: &Source,
) -> Result<(), ExitCode> {
    let interactive = std::io::stdin().is_terminal();
    // `--yes` stands for the typed name only where nobody can type it, and names what it takes over (`--old-hub`), as the person types
    // it.
    if (o.yes && interactive) || o.yes != o.old_hub.is_some() {
        return Err(bad(say));
    }
    let dir = crate::hubcli::hub_dir(o);
    // A hub already serving from this folder: refused before anything.
    if let Some(addr) = crate::hubcli::own_hub_addr(&dir) {
        let answers = addr.parse::<std::net::SocketAddr>().is_ok_and(|a| {
            std::net::TcpStream::connect_timeout(&a, std::time::Duration::from_millis(500)).is_ok()
        });
        if answers {
            return Err(refused(say, Error::new(ErrorCode::HubTakeoverServing)));
        }
    }
    if !matches!(agora_hub::store::check_import(src), Ok(())) {
        say.err(
            key!("cli-hub-import-invalid"),
            &[("path", src.display().to_string().into())],
        );
        return Err(ExitCode::from(1));
    }
    let db = dir.join("hub.db");
    if db.exists() && agora_hub::store::has_state(&db) && !o.replace {
        say.err(
            key!("cli-hub-import-has-state"),
            &[("path", db.display().to_string().into())],
        );
        return Err(ExitCode::from(1));
    }
    let listen = o
        .listen
        .clone()
        .unwrap_or_else(|| crate::hubcli::DEFAULT_LISTEN.to_string());
    let Ok(listen_addr) = listen.parse::<std::net::SocketAddr>() else {
        return Err(bad(say));
    };
    // This machine's terminal key, never made here: it must already be one of the owner's devices.
    let Some(device) = std::fs::read(home().join("tui-device.p8"))
        .ok()
        .and_then(|b| agora_tui::device::Device::from_pkcs8(&b))
    else {
        return Err(refused(
            say,
            Error::new(ErrorCode::HubTakeoverNotOwner).with("device_id", "tui-device.p8"),
        ));
    };
    let not_owner =
        || Error::new(ErrorCode::HubTakeoverNotOwner).with("device_id", device.id.as_str());
    // This machine's node: it joined this Agora, and trusts the terminal key as the owner's.
    let data = o.data.clone().unwrap_or_else(|| home().join("data"));
    let link = crate::hubcli::link_dir();
    let read = |name: &str| std::fs::read_to_string(link.join(name)).ok();
    let (Some(pinned), Some(node_id)) = (read("ca.pem"), read("node-id")) else {
        return Err(refused(say, Error::new(ErrorCode::HubTakeoverOtherGroup)));
    };
    let devices = agora_node::device_trust::DeviceTrust::new(
        node_id.trim(),
        &data.join(agora_node::approvals::TRUSTED_DEVICES_FILE),
    );
    let now = agora_hub::server::now_ms();
    match devices.owner_signer(&device.id, now) {
        Ok(key) if key == device.public_key() => {}
        _ => return Err(refused(say, not_owner())),
    }
    if let Err(e) = crate::hubcli::private_hub_dir(&dir) {
        say.err(key!("cli-hub-failed"), &[("reason", e.into())]);
        return Err(ExitCode::from(1));
    }
    // The export, looked at as a hub: its record, its owner's devices, the machines whose keys were never recorded.
    let look = Look {
        path: dir.join("hub.db.takeover-look"),
    };
    let looked = std::fs::copy(src, &look.path)
        .map_err(|e| e.to_string())
        .and_then(|_| SqliteStore::open(&look.path).map_err(|e| e.to_string()))
        .and_then(|store| Hub::open(store).map_err(|e| e.to_string()));
    let old = match looked {
        Ok(h) => h,
        Err(reason) => {
            say.err(key!("cli-hub-failed"), &[("reason", reason.into())]);
            return Err(ExitCode::from(1));
        }
    };
    let Some(before) = old.hub_record() else {
        return Err(refused(say, Error::new(ErrorCode::HubTakeoverNoRecord)));
    };
    if old.owner_device_key(&device.id) != Some(device.public_key()) {
        return Err(refused(say, not_owner()));
    }
    // Bound to this machine's own joining: its kept record's group, or the CA it pinned, is the export's.
    let kept_group = agora_node::hub_record::read(&data).map(|r| r.group_id);
    let pinned_ok = agora_node::hub_record::fingerprints(&pinned).contains(&before.ca_fingerprint);
    if kept_group.as_deref() != Some(before.group_id.as_str()) && !pinned_ok {
        return Err(refused(say, Error::new(ErrorCode::HubTakeoverOtherGroup)));
    }
    let keyless = agora_hub::enroll::Enrollment::new(old.store())
        .keyless_nodes()
        .unwrap_or_default();
    drop(old);
    if let Source::Standby(facts) = source {
        // ADR-0086 step 4 (agent-113's review): a hub record newer than the copy's that this machine's node keeps means someone took
        // over already; a takeover from this copy would make a second epoch beside it (two hubs, two CAs). Refused, nothing changed. A
        // kept record that is there but cannot be read (damaged, a link, too large), or a node folder that cannot be looked in, could be
        // that newer one: refused too. The node's folder is found as the node finds it: `--data`, else `<Agora folder>/data`.
        let kept_file = data.join(agora_node::hub_record::FILE);
        let kept = agora_node::hub_record::read(&data);
        let unreadable = match std::fs::symlink_metadata(&kept_file) {
            Ok(_) => kept.is_none(),
            Err(e) => e.kind() != std::io::ErrorKind::NotFound,
        };
        if unreadable {
            say.err(
                key!("cli-takeover-standby-record-unreadable"),
                &[("path", kept_file.display().to_string().into())],
            );
            return Err(ExitCode::from(1));
        }
        if kept.is_some_and(|r| r.epoch > before.epoch) {
            say.err(key!("cli-takeover-standby-newer"), &[]);
            return Err(ExitCode::from(1));
        }
        // Unattended (F2403, ADR-0086 Amendment D): a copy whose head came on the stream knows its lag at the last contact, and
        // `--max-behind-positions` (0 by default) is the bound that lets it through. Otherwise the lag is only ever a lower bound, since
        // the head moved only at a welcome: not even that known, refused; beyond the bound, refused; within it the true lag is still
        // not proven, so it goes ahead only with `--accept-unknown-lag`, and the takeover's audit says so.
        if o.yes {
            let allowed = o.max_behind_positions.unwrap_or(0);
            let n = |v: u64| i64::try_from(v).unwrap_or(i64::MAX);
            match facts.behind {
                crate::standbyrun::Lag::Unknown => {
                    say.err(key!("cli-takeover-standby-lag-unknown"), &[]);
                    return Err(ExitCode::from(1));
                }
                crate::standbyrun::Lag::AtLeast { positions, .. } if positions > allowed => {
                    say.err(
                        key!("cli-takeover-standby-positions"),
                        &[
                            ("positions", n(positions).into()),
                            ("allowed", n(allowed).into()),
                        ],
                    );
                    return Err(ExitCode::from(1));
                }
                crate::standbyrun::Lag::AtLeast {
                    positions,
                    head_at_ms,
                } if !o.accept_unknown_lag => {
                    say.err(
                        key!("cli-takeover-standby-lag-unproven"),
                        &[
                            ("positions", n(positions).into()),
                            ("seconds", n(ago_s(head_at_ms)).into()),
                        ],
                    );
                    return Err(ExitCode::from(1));
                }
                crate::standbyrun::Lag::AtLeast { .. } => {}
                crate::standbyrun::Lag::Known { positions, .. } if positions > allowed => {
                    say.err(
                        key!("cli-takeover-standby-positions-known"),
                        &[
                            ("positions", n(positions).into()),
                            ("allowed", n(allowed).into()),
                        ],
                    );
                    return Err(ExitCode::from(1));
                }
                crate::standbyrun::Lag::Known { .. } => {}
            }
        }
        // The old hub, asked once: one that still answers is not lost, and one that cannot be asked might not be. Unattended that
        // refuses; at a terminal it is said, and the typed name is the person's decision.
        let mut addresses = before.addresses.clone();
        if let Some(a) = std::fs::read_to_string(link.join("url"))
            .ok()
            .and_then(|u| url_address(&u))
        {
            addresses.push(a);
        }
        match probe(&addresses) {
            Probe::Silent => {}
            Probe::Answers if o.yes => {
                say.err(key!("cli-takeover-old-hub-answers"), &[]);
                return Err(ExitCode::from(1));
            }
            Probe::Answers => say.err(key!("cli-takeover-old-hub-answers-warn"), &[]),
            Probe::Unknown if o.yes => {
                say.err(key!("cli-takeover-old-hub-unknown"), &[]);
                return Err(ExitCode::from(1));
            }
            Probe::Unknown => say.err(key!("cli-takeover-old-hub-unknown-warn"), &[]),
        }
    }
    // This machine's own CA (made now if it has none), never the old hub's, and the names its certificate will carry.
    let ca = match crate::hubcli::load_or_create_ca(&dir) {
        Ok(ca) => ca,
        Err(reason) => {
            say.err(key!("cli-hub-failed"), &[("reason", reason.into())]);
            return Err(ExitCode::from(1));
        }
    };
    let ca_pem = ca.cert_pem().to_string();
    if agora_hub::hub_record::ca_fingerprint(&ca_pem).as_deref()
        == Some(before.ca_fingerprint.as_str())
    {
        return Err(refused(
            say,
            Error::new(ErrorCode::HubRecordInvalid).with("field", "ca_fingerprint"),
        ));
    }
    let names = match crate::hubcli::new_leaf(ca, &dir, listen_addr.ip(), &o.names, false) {
        Ok((leaf, _)) => leaf.names(),
        Err(reason) => {
            say.err(key!("cli-hub-failed"), &[("reason", reason.into())]);
            return Err(ExitCode::from(1));
        }
    };
    let addresses = crate::hubcli::record_addresses(&names, listen_addr.port());
    if addresses.is_empty() {
        say.err(
            key!("cli-takeover-no-address"),
            &[("listen", listen.clone().into())],
        );
        return Err(ExitCode::from(1));
    }
    let name = agora_platform::hostname().unwrap_or_else(|| "agora".to_string());
    let facts = agora_hub::hub_record::Facts {
        name: name.chars().take(agora_hub::hub_record::MAX_NAME).collect(),
        addresses: addresses.clone(),
        ca_pem: ca_pem.clone(),
    };
    let mut record = agora_protocol::v1::HubRecord {
        group_id: before.group_id.clone(),
        epoch: before.epoch.saturating_add(1),
        serial: 1,
        hub_name: facts.name.clone(),
        addresses: addresses.clone(),
        ca_fingerprint: agora_hub::hub_record::ca_fingerprint(&ca_pem).unwrap_or_default(),
        ca_cert_pem: ca_pem.clone(),
        previous_record_hash: agora_hub::hub_record::record_hash(&before),
        issued_at_ms: now,
        signer_device_id: device.id.clone(),
        signature: Vec::new(),
        // ADR-0086 Amendment E: a takeover's record carries no takeover part; the owner signs a list again.
        takeover_members: Vec::new(),
        auto_takeover_until_ms: 0,
        takeover_signature: Vec::new(),
        takeover_hub_node_id: String::new(),
    };
    // What the person confirms: the old hub, how old the state is, the new addresses and the new CA's fingerprint.
    let shown = |s: &str| agora_node::device_trust::shown(s, 64);
    let exported = std::fs::metadata(src)
        .and_then(|m| m.modified())
        .ok()
        .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
        .map_or(0, |d| d.as_millis() as u64);
    match source {
        Source::Export => say.out(
            key!("cli-takeover-offer"),
            &[
                ("old", shown(&before.hub_name).into()),
                ("epoch", (record.epoch as i64).into()),
                ("when", crate::hubcli::utc(exported).into()),
            ],
        ),
        Source::Standby(facts) => {
            say.out(
                key!("cli-takeover-offer-standby"),
                &[
                    ("old", shown(&before.hub_name).into()),
                    ("epoch", (record.epoch as i64).into()),
                    (
                        "pos",
                        i64::try_from(facts.committed_pos)
                            .unwrap_or(i64::MAX)
                            .into(),
                    ),
                ],
            );
            let n = |v: u64| i64::try_from(v).unwrap_or(i64::MAX);
            match facts.behind {
                crate::standbyrun::Lag::AtLeast {
                    positions,
                    head_at_ms,
                } => say.out(
                    key!("cli-takeover-standby-behind"),
                    &[
                        ("positions", n(positions).into()),
                        ("seconds", n(ago_s(head_at_ms)).into()),
                    ],
                ),
                crate::standbyrun::Lag::Known {
                    positions,
                    head_at_ms,
                } => say.out(
                    key!("cli-takeover-standby-behind-known"),
                    &[
                        ("positions", n(positions).into()),
                        ("seconds", n(ago_s(head_at_ms)).into()),
                    ],
                ),
                crate::standbyrun::Lag::Unknown => {
                    say.out(key!("cli-takeover-standby-behind-unknown"), &[])
                }
            }
            if let Some(secs) = facts.heard_s {
                say.out(
                    key!("cli-takeover-standby-heard"),
                    &[("seconds", n(secs).into())],
                );
            }
        }
    }
    for a in &addresses {
        say.out(key!("cli-follow-address"), &[("address", shown(a).into())]);
    }
    say.out(
        key!("cli-follow-fingerprint"),
        &[(
            "fingerprint",
            crate::followcmd::fingerprint_text(&record.ca_fingerprint).into(),
        )],
    );
    for n in &keyless {
        say.out(key!("cli-takeover-keyless"), &[("name", shown(n).into())]);
    }
    if interactive {
        let question = say.text(
            key!("cli-takeover-question"),
            &[("old", shown(&before.hub_name).into())],
        );
        let typed = crate::paircmd::ask_line(say, &question);
        if typed.as_deref().map(str::trim) != Some(before.hub_name.as_str()) {
            say.out(key!("cli-follow-declined"), &[]);
            return Err(ExitCode::SUCCESS);
        }
    } else if !o.yes {
        say.out(key!("cli-takeover-not-asked"), &[]);
        return Err(ExitCode::from(2));
    } else if o.old_hub.as_deref() != Some(before.hub_name.as_str()) {
        say.err(
            key!("cli-takeover-old-hub-mismatch"),
            &[
                (
                    "given",
                    shown(o.old_hub.as_deref().unwrap_or_default()).into(),
                ),
                ("old", shown(&before.hub_name).into()),
            ],
        );
        return Err(ExitCode::from(1));
    }
    let Some(signature) = device.sign(&agora_protocol::hub_record::signed_message(&record)) else {
        say.err(key!("cli-follow-failed"), &[]);
        return Err(ExitCode::from(1));
    };
    record.signature = signature;
    // The state put in place, then the record made the one in force on it.
    let kept = match crate::hubcli::import_db(&dir, src) {
        Ok(kept) => kept,
        Err(reason) => {
            say.err(key!("cli-hub-failed"), &[("reason", reason.into())]);
            return Err(ExitCode::from(1));
        }
    };
    let hub = match SqliteStore::open(&db)
        .map_err(|e| e.to_string())
        .and_then(|s| Hub::open(s).map_err(|e| e.to_string()))
    {
        Ok(h) => h,
        Err(reason) => {
            say.err(key!("cli-hub-failed"), &[("reason", reason.into())]);
            return Err(ExitCode::from(1));
        }
    };
    hub.set_record_facts(Box::new(move || Some(facts.clone())));
    if let Err(e) = hub.take_over(&record, now) {
        return Err(refused(say, e));
    }
    // F2403: a takeover from a standby copy whose head did not come on the stream never knew how far behind the copy was (the head
    // moved only at a welcome): its audit says so, with when the head was learned (0 when not even that is known), next to the
    // takeover's own row. A known lag (ADR-0086 Amendment D) writes no such row.
    let unknown_since = match source {
        Source::Standby(facts) => match facts.behind {
            crate::standbyrun::Lag::AtLeast { head_at_ms, .. } => Some(head_at_ms),
            crate::standbyrun::Lag::Unknown => Some(0),
            crate::standbyrun::Lag::Known { .. } => None,
        },
        Source::Export => None,
    };
    if let Some(since) = unknown_since {
        let _ = agora_hub::audit::Audit::new(hub.store()).record(
            now,
            "hub",
            &format!("hub.takeover_lag_unknown[since={since}]"),
            &record.signer_device_id,
            "accepted",
        );
    }
    let file = dir.join(format!("hub-record-epoch{}.bin", record.epoch));
    if agora_hub::hub_record::encode(&record)
        .map(|bytes| agora_platform::write_private(&file, &bytes))
        .is_none_or(|r| r.is_err())
    {
        say.err(key!("cli-follow-failed"), &[]);
        return Err(ExitCode::from(1));
    }
    if let Some(name) = kept {
        say.out(key!("cli-hub-import-kept"), &[("name", name.into())]);
    }
    say.out(
        key!("cli-takeover-done"),
        &[
            ("epoch", (record.epoch as i64).into()),
            ("file", file.display().to_string().into()),
            ("listen", listen.into()),
        ],
    );
    Ok(())
}

/// What an unattended takeover from this machine's standby copy reads, for [`auto_refusal`] (ADR-0086 Amendment E, t-3558 S6a).
pub(crate) struct AutoLook<'a> {
    /// The standby folder: the copy, and where the look at it is made (private, removed after).
    pub standby_dir: &'a Path,
    /// The node's folder (its trusted devices, its kept record), the hub folder the takeover would fill, the terminal key that would
    /// sign, and the node's link folder (its node id, the CA it pinned, the hub's URL).
    pub data: &'a Path,
    pub hub_dir: &'a Path,
    pub device_key: &'a Path,
    pub link_dir: &'a Path,
}

/// The copy's side of [`auto_refusal`], which does not change while the hub is silent: the addresses the old hub's probe asks, or the
/// first refusal as a word.
pub(crate) fn auto_refusal_copy(a: &AutoLook<'_>) -> Result<Vec<String>, &'static str> {
    // `standbyrun::take_over`'s folder rule (`Made::prepare`): there, the hub folder is taken only when absent or empty.
    match std::fs::metadata(a.hub_dir) {
        Ok(m) if m.is_dir() => {
            if std::fs::read_dir(a.hub_dir).map_or(true, |mut d| d.next().is_some()) {
                return Err("hub_dir");
            }
        }
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
        _ => return Err("hub_dir"),
    }
    let device = std::fs::read(a.device_key)
        .ok()
        .and_then(|b| agora_tui::device::Device::from_pkcs8(&b))
        .ok_or("owner_key")?;
    let read = |name: &str| std::fs::read_to_string(a.link_dir.join(name)).ok();
    let (Some(pinned), Some(node_id)) = (read("ca.pem"), read("node-id")) else {
        return Err("other_group");
    };
    let devices = agora_node::device_trust::DeviceTrust::new(
        node_id.trim(),
        &a.data.join(agora_node::approvals::TRUSTED_DEVICES_FILE),
    );
    match devices.owner_signer(&device.id, agora_hub::server::now_ms()) {
        Ok(key) if key == device.public_key() => {}
        _ => return Err("owner_key"),
    }
    // The copy, looked at as a hub, as the takeover looks at its export.
    let look = Look {
        path: a.standby_dir.join("takeover-look.db"),
    };
    drop(Look {
        path: look.path.clone(),
    });
    let looked =
        agora_hub::store::open_reader(&a.standby_dir.join(agora_hub::standby_copy::COPY_FILE))
            .and_then(|reader| agora_hub::store::export_from(&reader, &look.path))
            .ok()
            .and_then(|()| SqliteStore::open(&look.path).ok())
            .and_then(|store| Hub::open(store).ok());
    let old = looked.ok_or("copy")?;
    let before = old.hub_record().ok_or("no_record")?;
    if old.owner_device_key(&device.id) != Some(device.public_key()) {
        return Err("owner_key");
    }
    drop(old);
    // The node's kept record: a newer epoch, or one there that cannot be read, means someone took over already.
    let kept_file = a.data.join(agora_node::hub_record::FILE);
    let kept = agora_node::hub_record::read(a.data);
    let unreadable = match std::fs::symlink_metadata(&kept_file) {
        Ok(_) => kept.is_none(),
        Err(e) => e.kind() != std::io::ErrorKind::NotFound,
    };
    if unreadable {
        return Err("kept_record");
    }
    if kept.as_ref().is_some_and(|r| r.epoch > before.epoch) {
        return Err("newer");
    }
    let pinned_ok = agora_node::hub_record::fingerprints(&pinned).contains(&before.ca_fingerprint);
    if kept.map(|r| r.group_id).as_deref() != Some(before.group_id.as_str()) && !pinned_ok {
        return Err("other_group");
    }
    let mut addresses = before.addresses.clone();
    if let Some(u) = read("url").and_then(|u| url_address(&u)) {
        addresses.push(u);
    }
    Ok(addresses)
}

/// ADR-0086 Amendment E (t-3558 S6a, agent-224's answer 2): the first refusal of an unattended takeover from the standby copy that can
/// be known before a candidate asks for votes, as a word for its log; `None` when none would refuse. The copy's side comes from
/// `copy` ([`auto_refusal_copy`], which the caller may keep while the copy does not change); the old hub is probed each time. The
/// standby's own state and lag are the caller's (`standbyrun::could_take_over`). What only the takeover itself can know (its new CA,
/// its certificate's names, writing its folder) is not checked here.
pub(crate) fn auto_refusal(copy: &Result<Vec<String>, &'static str>) -> Option<&'static str> {
    let addresses = match copy {
        Ok(a) => a,
        Err(why) => return Some(why),
    };
    match probe(addresses) {
        Probe::Silent => None,
        Probe::Answers => Some("old_hub_answers"),
        Probe::Unknown => Some("old_hub_unknown"),
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests {
    use super::*;

    /// The old hub's addresses: an IP address is used as it is, a name resolved within the bound; something listening answers, a closed
    /// port is silent.
    #[test]
    fn the_old_hub_is_probed_within_bounds() {
        let second = std::time::Duration::from_secs(1);
        assert_eq!(
            resolve("127.0.0.1:7443", second),
            Some(vec!["127.0.0.1:7443".parse().unwrap()])
        );
        assert_eq!(
            resolve("[::1]:7443", second),
            Some(vec!["[::1]:7443".parse().unwrap()])
        );
        // Any resolver failure is "cannot be told" (agent-113's review), so it is never read as silent.
        assert_eq!(resolve("not-an-address", second), None, "no port");
        assert_eq!(
            resolve("no-such-host.invalid:7443", second),
            None,
            "no such name"
        );
        assert_eq!(
            probe(&["no-such-host.invalid:7443".to_string()]),
            Probe::Unknown
        );
        assert_eq!(
            url_address("wss://localhost:7443\n").as_deref(),
            Some("localhost:7443")
        );
        assert_eq!(
            url_address("wss://host:7443/x/y").as_deref(),
            Some("host:7443")
        );
        assert_eq!(
            url_address("wss://[::1]:7443/").as_deref(),
            Some("[::1]:7443")
        );
        assert_eq!(url_address("wss://"), None);
        // No port: the scheme's default (agent-113's review), so the probe can ask.
        assert_eq!(url_address("wss://host").as_deref(), Some("host:443"));
        assert_eq!(url_address("wss://host/x").as_deref(), Some("host:443"));
        assert_eq!(url_address("ws://host").as_deref(), Some("host:80"));
        assert_eq!(url_address("wss://[::1]").as_deref(), Some("[::1]:443"));
        assert_eq!(url_address("quic://host").as_deref(), Some("host"));
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let open = listener.local_addr().unwrap().to_string();
        let closed = {
            let l = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
            l.local_addr().unwrap().to_string()
        };
        assert_eq!(probe(std::slice::from_ref(&closed)), Probe::Silent);
        assert_eq!(probe(&[closed.clone(), open]), Probe::Answers);
        assert_eq!(probe(&[]), Probe::Silent);
    }
}
