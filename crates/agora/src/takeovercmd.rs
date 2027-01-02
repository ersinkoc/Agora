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

use crate::takeoverkeep::Taken;
use crate::{home, Opts, Say};

fn bad(say: &Say) -> ExitCode {
    say.bad_arguments();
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

/// A refusal of the checks [`take_over_from`] and [`auto_refusal_copy`] share (ADR-0086 Amendment E, t-3558 S6b): one list in one
/// order, so what a candidate checks before it asks for votes is what its takeover checks.
#[derive(Debug, PartialEq, Eq)]
pub(crate) enum Refusal {
    /// The terminal key: missing or unreadable (named by its file), or not the owner's on this machine's node or in the copy.
    NotOwner(String),
    /// This machine's node has not joined (no pinned CA or node id), or the copy is of another Agora than the one it joined.
    OtherGroup,
    /// The copy holds no hub record.
    NoRecord,
    /// The node's kept record is there but cannot be read: it could be a newer one.
    KeptUnreadable(std::path::PathBuf),
    /// t-11955: the terminal key is the owner's as far as the trusted devices go, but this machine's trust file (its name) cannot be
    /// read whole, so whether the key was revoked is not known.
    TrustFileUnreadable(String),
    /// The node keeps a record of a newer epoch than the copy's: someone took over already.
    Newer,
}

impl Refusal {
    /// The word a candidate's log gives it.
    pub(crate) fn word(&self) -> &'static str {
        match self {
            Refusal::NotOwner(_) => "owner_key",
            Refusal::OtherGroup => "other_group",
            Refusal::NoRecord => "no_record",
            Refusal::KeptUnreadable(_) => "kept_record",
            Refusal::TrustFileUnreadable(_) => "trust_file",
            Refusal::Newer => "newer",
        }
    }

    /// Said as the takeover at a terminal says it.
    fn said(&self, say: &Say) -> ExitCode {
        match self {
            Refusal::NotOwner(id) => refused(
                say,
                Error::new(ErrorCode::HubTakeoverNotOwner).with("device_id", id.as_str()),
            ),
            Refusal::OtherGroup => refused(say, Error::new(ErrorCode::HubTakeoverOtherGroup)),
            Refusal::NoRecord => refused(say, Error::new(ErrorCode::HubTakeoverNoRecord)),
            Refusal::KeptUnreadable(path) => {
                say.err(
                    key!("cli-takeover-standby-record-unreadable"),
                    &[("path", path.display().to_string().into())],
                );
                ExitCode::from(1)
            }
            Refusal::Newer => {
                say.err(key!("cli-takeover-standby-newer"), &[]);
                ExitCode::from(1)
            }
            Refusal::TrustFileUnreadable(file) => {
                say.err(
                    key!("cli-trust-file-unreadable"),
                    &[("file", file.as_str().into())],
                );
                ExitCode::from(1)
            }
        }
    }
}

/// This machine's terminal key, never made here, and the CA its node pinned: the key must be one its node trusts as the owner's.
pub(crate) struct Owner {
    pub device: agora_tui::device::Device,
    pinned: String,
    node_id: String,
}

pub(crate) fn owner_here(
    device_key: &Path,
    link: &Path,
    data: &Path,
    now_ms: u64,
) -> Result<Owner, Refusal> {
    let device = std::fs::read(device_key)
        .ok()
        .and_then(|b| agora_tui::device::Device::from_pkcs8(&b))
        .ok_or_else(|| Refusal::NotOwner("tui-device.p8".into()))?;
    let read = |name: &str| std::fs::read_to_string(link.join(name)).ok();
    let (Some(pinned), Some(node_id)) = (read("ca.pem"), read("node-id")) else {
        return Err(Refusal::OtherGroup);
    };
    let devices = agora_node::device_trust::DeviceTrust::new(
        node_id.trim(),
        &data.join(agora_node::approvals::TRUSTED_DEVICES_FILE),
    );
    match devices.owner_signer_checked(&device.id, now_ms) {
        Ok(key) if key == device.public_key() => Ok(Owner {
            device,
            pinned,
            node_id: node_id.trim().to_string(),
        }),
        Err(agora_node::device_trust::OwnerSignerRefusal::TrustFileUnreadable {
            key,
            file,
            ..
        }) if key == device.public_key() => Err(Refusal::TrustFileUnreadable(file)),
        _ => Err(Refusal::NotOwner(device.id.clone())),
    }
}

/// The export (or the copy) looked at as a hub: its record, with the owner's key the same in it, of this machine's own joining (its
/// kept record's group, or the CA it pinned).
pub(crate) fn check_copy(
    old: &Hub,
    owner: &Owner,
    data: &Path,
) -> Result<agora_protocol::v1::HubRecord, Refusal> {
    let before = old.hub_record().ok_or(Refusal::NoRecord)?;
    if old.owner_device_key(&owner.device.id) != Some(owner.device.public_key()) {
        return Err(Refusal::NotOwner(owner.device.id.clone()));
    }
    let kept_group = agora_node::hub_record::read(data).map(|r| r.group_id);
    let pinned_ok =
        agora_node::hub_record::fingerprints(&owner.pinned).contains(&before.ca_fingerprint);
    if kept_group.as_deref() != Some(before.group_id.as_str()) && !pinned_ok {
        return Err(Refusal::OtherGroup);
    }
    Ok(before)
}

/// ADR-0086 step 4 (agent-113's review): a hub record newer than the copy's that this machine's node keeps means someone took over
/// already; a takeover from this copy would make a second epoch beside it (two hubs, two CAs). A kept record that is there but cannot be
/// read (damaged, a link, too large), or a node folder that cannot be looked in, could be that newer one: refused too.
pub(crate) fn check_kept(
    data: &Path,
    before: &agora_protocol::v1::HubRecord,
) -> Result<(), Refusal> {
    let kept_file = data.join(agora_node::hub_record::FILE);
    let kept = agora_node::hub_record::read(data);
    let unreadable = match std::fs::symlink_metadata(&kept_file) {
        Ok(_) => kept.is_none(),
        Err(e) => e.kind() != std::io::ErrorKind::NotFound,
    };
    if unreadable {
        return Err(Refusal::KeptUnreadable(kept_file));
    }
    if kept.is_some_and(|r| r.epoch > before.epoch) {
        return Err(Refusal::Newer);
    }
    Ok(())
}

/// Where the old hub is asked: its record's addresses and the URL this machine's node joined at.
fn old_hub_addresses(before: &agora_protocol::v1::HubRecord, link: &Path) -> Vec<String> {
    let mut addresses = before.addresses.clone();
    if let Some(a) = std::fs::read_to_string(link.join("url"))
        .ok()
        .and_then(|u| url_address(&u))
    {
        addresses.push(a);
    }
    addresses
}

/// Where the state taken over comes from: the last `agora hub export` (step 3), or this machine's standby copy (ADR-0086 step 4), with
/// what the standby knew of the hub at its last contact.
pub(crate) enum Source {
    Export,
    Standby(StandbyFacts),
}

/// A standby's copy is this close behind its hub, in seconds since it last heard from it: what it lacks then is what its own log already
/// names (t-15811). One that heard nothing for longer may lack a day of cards.
const FRESH_S: u64 = 5 * 60;

/// t-19147: whether new cards must jump ahead of numbers the taken-over state may not know.
fn numbers(source: &Source) -> crate::hubcli::Numbers {
    match source {
        Source::Standby(StandbyFacts {
            heard_s: Some(0..=FRESH_S),
            ..
        }) => crate::hubcli::Numbers::GoOn,
        _ => crate::hubcli::Numbers::JumpAhead,
    }
}

/// What a standby copy is, as its files say (`standbyrun::take_over`).
pub(crate) struct StandbyFacts {
    /// ADR-0086 Amendment E (t-3558 S6b): the won round an automatic takeover runs on; checked again against the copy's record, and
    /// its voters audited.
    pub won: Option<crate::standbyrun::Won>,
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
    if crate::standbyrun::scratch(&crate::hubcli::hub_dir(o))
        || o.from
            .as_deref()
            .is_some_and(|p| crate::standbyrun::scratch(Path::new(p)))
    {
        return bad(say);
    }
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
    match take_over_from(say, o, src, &Source::Export, None) {
        Ok(taken) if crate::takeoverkeep::asked(say, &taken) => {
            crate::takeoverkeep::keep(say, o, crate::frontdoor::load(&home()), &taken)
        }
        Ok(taken) => {
            crate::takeoverkeep::say_done(say, &taken);
            ExitCode::SUCCESS
        }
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
/// record; `Err` with the exit code otherwise (a decline is `Err(SUCCESS)`: nothing happened, as the person chose). How the hub is
/// started from here is the caller's to say (`takeoverkeep`).
pub(crate) fn take_over_from(
    say: &Say,
    o: &Opts,
    src: &Path,
    source: &Source,
    stage: Option<&mut crate::standbyrun::Made>,
) -> Result<Taken, ExitCode> {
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
            let code = refused(say, Error::new(ErrorCode::HubTakeoverServing));
            // A move back (ADR-0086 Amendment F): the hub that runs here is the one that was taken over.
            if let Some(r) = agora_hub::hub_record::stepped_down_for(&dir) {
                let name = agora_node::device_trust::shown(&r.hub_name, 64);
                say.err(
                    key!("cli-takeover-stepped-down-runs"),
                    &[("name", name.into())],
                );
            }
            return Err(code);
        }
    }
    if !matches!(agora_hub::store::check_import(src), Ok(())) {
        say.err(
            key!("cli-hub-import-invalid"),
            &[("path", src.display().to_string().into())],
        );
        return Err(ExitCode::from(1));
    }
    let target = dir;
    let dir = stage
        .as_ref()
        .map_or_else(|| target.clone(), |m| m.path().to_owned());
    let db = dir.join("hub.db");
    // An import or a restore that was stopped midway: what was there goes back first, or this folder would look empty.
    if let Err(e) = agora_hub::store::settle(&db) {
        say.err(key!("cli-hub-failed"), &[("reason", e.to_string().into())]);
        return Err(ExitCode::from(1));
    }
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
    // This machine's terminal key, never made here: it must already be one of the owner's devices, trusted as such by this machine's
    // node, which joined this Agora.
    let data = o.data.clone().unwrap_or_else(|| home().join("data"));
    let link = crate::hubcli::link_dir();
    let now = agora_hub::server::now_ms();
    let owner =
        owner_here(&home().join("tui-device.p8"), &link, &data, now).map_err(|r| r.said(say))?;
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
    let before = check_copy(&old, &owner, &data).map_err(|r| r.said(say))?;
    let device = &owner.device;
    // An automatic takeover goes ahead only on the record its round was won for (the copy was read again after the standby stopped).
    let won = match source {
        Source::Standby(facts) => facts.won.as_ref(),
        Source::Export => None,
    };
    if won.is_some_and(|w| !w.is_for(&owner.node_id, &before)) {
        say.err(
            key!("cli-takeover-auto-refused"),
            &[("reason", "round".into())],
        );
        return Err(ExitCode::from(1));
    }
    let keyless = agora_hub::enroll::Enrollment::new(old.store())
        .keyless_nodes()
        .unwrap_or_default();
    drop(old);
    drop(look);
    // F517603: an export older than the record this machine's node keeps makes another record of an epoch that is taken, which every
    // machine that kept the newer one refuses. It is only a first step past a newer hub that is lost for good (docs/design/hub-takeover.md),
    // so a person decides, told so before the question; without one it is refused. A kept record that cannot be read is refused for both.
    let mut told = None;
    if matches!(source, Source::Export) {
        match check_kept(&data, &before) {
            Ok(()) => {}
            Err(Refusal::Newer) => {
                let kept = agora_node::hub_record::read(&data);
                let args = [
                    (
                        "name",
                        kept.as_ref()
                            .map(|k| agora_node::device_trust::shown(&k.hub_name, 64))
                            .unwrap_or_default()
                            .into(),
                    ),
                    (
                        "kept",
                        kept.as_ref()
                            .map_or(0, |k| i64::try_from(k.epoch).unwrap_or(i64::MAX))
                            .into(),
                    ),
                    (
                        "epoch",
                        i64::try_from(before.epoch).unwrap_or(i64::MAX).into(),
                    ),
                ];
                if o.yes {
                    say.err(key!("cli-takeover-export-newer"), &args);
                    return Err(ExitCode::from(1));
                }
                say.err(key!("cli-takeover-export-newer-warn"), &args);
                told = kept;
            }
            Err(r) => return Err(r.said(say)),
        }
    }
    if let Source::Standby(facts) = source {
        // Refused, nothing changed, when the node keeps a newer record or one it cannot read ([`check_kept`]). The node's folder is found
        // as the node finds it: `--data`, else `<Agora folder>/data`.
        check_kept(&data, &before).map_err(|r| r.said(say))?;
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
        match probe(&old_hub_addresses(&before, &link)) {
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
    if let Some(made) = stage.as_ref() {
        if let Err(e) = made.check(&["ca.pem", "ca.key", "hub.db.from-standby"]) {
            say.err(key!("cli-hub-failed"), &[("reason", e.to_string().into())]);
            return Err(ExitCode::from(1));
        }
        crate::standbyrun::checkpoint("keys");
    }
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
    let names = if won.is_some() {
        auto_order(names, &o.names)
    } else {
        names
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
    // ADR-0086 Amendment F: whether the person is asked, once this is done, if the hub runs here from now on.
    let mut ask = false;
    if interactive {
        // Not for a first step past a newer hub that is lost (`told`): machines refuse that record, and its hub is not to be started.
        ask = told.is_none() && crate::takeoverkeep::plan(say, &home(), &target, &listen, &o.names);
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
    // Looked at again after the question: another machine may have taken over while the person read it, and this machine's node have
    // taken that record; going on would make a second hub of the same epoch (t-12881).
    let still = || match check_kept(&data, &before) {
        // The one the person was told of before the question, and no other.
        Err(Refusal::Newer) if told.is_some() && agora_node::hub_record::read(&data) == told => {
            Ok(())
        }
        looked => looked.map_err(|r| r.said(say)),
    };
    still()?;
    // The state put in place, then the record signed and made the one in force on it.
    let kept = match crate::hubcli::import_db(&dir, src, numbers(source)) {
        Ok(kept) => kept,
        Err(reason) => {
            say.err(key!("cli-hub-failed"), &[("reason", reason.into())]);
            return Err(ExitCode::from(1));
        }
    };
    if stage.is_some() {
        crate::standbyrun::checkpoint("database");
    }
    // A refusal from here on leaves an export's copy in the hub folder, which the next try takes only with `--replace` (t-16074). A standby's
    // copy goes with its staging folder, and that command takes no `--replace`.
    let left = |next_step: bool| {
        if !matches!(source, Source::Export) {
            return;
        }
        if let Some(name) = &kept {
            say.err(
                key!("cli-hub-import-kept"),
                &[("name", name.as_str().into())],
            );
        }
        if next_step {
            say.err(
                key!("cli-takeover-copy-left"),
                &[("dir", dir.display().to_string().into())],
            );
        }
    };
    let hub = match SqliteStore::open(&db)
        .map_err(|e| e.to_string())
        .and_then(|s| Hub::open(s).map_err(|e| e.to_string()))
    {
        Ok(h) => h,
        Err(reason) => {
            say.err(key!("cli-hub-failed"), &[("reason", reason.into())]);
            left(true);
            return Err(ExitCode::from(1));
        }
    };
    hub.set_record_facts(Box::new(move || Some(facts.clone())));
    // t-15663: and once more after the copy, which can take long, held against the node over the takeover itself; while another
    // process has it nothing is signed and no record is made. One the node takes right after is beyond any lock: the takeover writes
    // nothing the node looks at.
    // Where nobody can have the lock (a data folder that cannot be written), the node can take no record either, and the takeover goes on:
    // such a machine must still be able to bring the hub back.
    let locked = agora_node::hub_record::hold_if_any(&data, agora_node::hub_record::LOCK_WAIT);
    still().inspect_err(|_| left(true))?;
    if locked.is_err() {
        say.err(
            match source {
                Source::Export => key!("cli-takeover-busy"),
                Source::Standby(_) => key!("cli-follow-failed"),
            },
            &[],
        );
        // Its own words say `--replace`.
        left(false);
        return Err(ExitCode::from(1));
    }
    let Some(signature) = device.sign(&agora_protocol::hub_record::signed_message(&record)) else {
        say.err(key!("cli-follow-failed"), &[]);
        left(true);
        return Err(ExitCode::from(1));
    };
    record.signature = signature;
    if let Err(e) = hub.take_over(&record, now) {
        let code = refused(say, e);
        left(true);
        return Err(code);
    }
    drop(locked);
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
    let mut rows = Vec::new();
    if let Some(w) = won {
        rows.push(format!(
            "hub.takeover_auto[epoch={},voters={}]",
            record.epoch,
            w.voters.join("+")
        ));
    }
    if let Some(since) = unknown_since {
        rows.push(format!("hub.takeover_lag_unknown[since={since}]"));
    }
    // Said once the takeover is done, below: one that fails after this changed nothing worth a log entry.
    let unlogged = unlogged(
        Some(hub.store()),
        rows,
        &record.signer_device_id,
        "accepted",
    );
    let record_name = format!("hub-record-epoch{}.bin", record.epoch);
    let file = dir.join(&record_name);
    if agora_hub::hub_record::encode(&record)
        .map(|bytes| agora_platform::write_private(&file, &bytes))
        .is_none_or(|r| r.is_err())
    {
        say.err(key!("cli-follow-failed"), &[]);
        return Err(ExitCode::from(1));
    }
    if let Some(made) = stage {
        drop(hub);
        crate::standbyrun::checkpoint("record");
        if let Err(e) = std::fs::remove_file(src).and_then(|_| made.publish(&target, &record_name))
        {
            say.err(key!("cli-hub-failed"), &[("reason", e.to_string().into())]);
            return Err(ExitCode::from(1));
        }
    }
    let dir = target;
    let file = dir.join(record_name);
    if let Some(name) = kept {
        say.out(key!("cli-hub-import-kept"), &[("name", name.into())]);
    }
    if numbers(source) == crate::hubcli::Numbers::JumpAhead {
        say.out(key!("cli-hub-restored-numbers"), &[]);
    }
    warn_unlogged(say, unlogged);
    // Only an automatic win goes on to configure and start the hub (standbyrun::serve_after_auto).
    if won.is_some() {
        say.out(
            key!("cli-takeover-auto-record"),
            &[
                ("epoch", (record.epoch as i64).into()),
                ("file", file.display().to_string().into()),
            ],
        );
    }
    Ok(Taken {
        epoch: record.epoch,
        file,
        dir,
        listen,
        names: o.names.clone(),
        ask,
    })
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
    /// The owner's names for this machine's hub (`machine.toml`'s `hub_names`), first in the record a takeover would make.
    pub names: &'a [String],
    /// Whether a takeover this process starts would outlive the stop of its login service
    /// ([`agora_platform::detached_outlives_service`]); the takeover itself, already running in its own scope, says yes.
    pub scoped: bool,
}

/// The copy as [`auto_refusal_copy`] found it: the record a takeover would take over from, and where the old hub's probe asks.
pub(crate) struct CopyLooked {
    pub before: agora_protocol::v1::HubRecord,
    pub addresses: Vec<String>,
    /// Whether the copy holds a screen password (`hubcli::hub_run`'s listen rule: never open to the internet without one).
    pub password: bool,
}

/// The copy's side of [`auto_refusal`], which does not change while the hub is silent: what it found, or the first refusal as a word.
pub(crate) fn auto_refusal_copy(a: &AutoLook<'_>) -> Result<CopyLooked, &'static str> {
    // A won round and a hand takeover must accept the same destination.
    crate::standbyrun::destination(a.hub_dir).map_err(|_| "hub_dir")?;
    let owner = owner_here(
        a.device_key,
        a.link_dir,
        a.data,
        agora_hub::server::now_ms(),
    )
    .map_err(|r| r.word())?;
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
    let before = check_copy(&old, &owner, a.data).map_err(|r| r.word())?;
    let password = agora_hub::password::ScreenPassword::new(old.store()).is_set();
    drop(old);
    check_kept(a.data, &before).map_err(|r| r.word())?;
    Ok(CopyLooked {
        addresses: old_hub_addresses(&before, a.link_dir),
        before,
        password,
    })
}

/// ADR-0086 Amendment E (t-3558 S6b): where an automatic takeover's hub listens: every IPv4 address, on the port of the old record's
/// first address that names one (the port the machines' firewalls already let through). `None` when none does.
pub(crate) fn auto_listen(before: &agora_protocol::v1::HubRecord) -> Option<std::net::SocketAddr> {
    let port = before.addresses.iter().find_map(|a| {
        if let Ok(sa) = a.parse::<std::net::SocketAddr>() {
            return (sa.port() != 0).then_some(sa.port());
        }
        if a.parse::<std::net::IpAddr>().is_ok() {
            return None;
        }
        let (host, port) = a.rsplit_once(':')?;
        if host.is_empty() || host.contains(':') || host.contains('[') || host.contains(']') {
            return None;
        }
        port.parse::<u16>().ok().filter(|p| *p != 0)
    })?;
    Some(std::net::SocketAddr::from(([0, 0, 0, 0], port)))
}

/// The names a hub's certificate takes on `listen` with the owner's `names` (`hub_names`), as its leaf works them out: those, the host
/// name, and on a wildcard the interfaces' addresses (`agora_hub::names::select`). Empty when they cannot be worked out.
fn planned_names(names: &[String], listen: std::net::IpAddr) -> Vec<String> {
    let interfaces: Vec<agora_hub::names::Iface> = agora_platform::interface_addresses()
        .map(|v| {
            v.into_iter()
                .map(|a| agora_hub::names::Iface {
                    ip: a.ip,
                    up: a.up,
                    loopback: a.loopback,
                    transient: a.transient,
                })
                .collect()
        })
        .unwrap_or_default();
    agora_hub::names::select(
        names,
        agora_platform::hostname().as_deref(),
        listen,
        &interfaces,
    )
    .map(|n| n.all)
    .unwrap_or_default()
}

/// ADR-0086 Amendment E (t-3558 S6b): the order an automatic takeover's record names its addresses in, since it keeps at most 8: the
/// owner's names (`hub_names`) as given, then host names, then addresses by how likely another machine reaches them: tailnet
/// (100.64/10), 192.168/16, 10/8, 172.16/12 (where Docker's bridges also are), any other IPv4, then IPv6. A takeover at a terminal keeps
/// the certificate's order, and its `--name` values come first there too.
pub(crate) fn auto_order(mut names: Vec<String>, owner: &[String]) -> Vec<String> {
    let rank = |n: &String| -> u8 {
        if owner.iter().any(|o| o.eq_ignore_ascii_case(n)) {
            return 0;
        }
        match n.parse::<std::net::IpAddr>() {
            Err(_) => 1,
            Ok(std::net::IpAddr::V4(a)) => match a.octets() {
                [100, b, ..] if b & 0xc0 == 64 => 2,
                [192, 168, ..] => 3,
                [10, ..] => 4,
                [172, b, ..] if b & 0xf0 == 16 => 5,
                _ => 6,
            },
            Ok(std::net::IpAddr::V6(_)) => 7,
        }
    };
    names.sort_by_key(rank);
    names
}

/// ADR-0086 Amendment E (t-3558 S6a, agent-224's answer 2): the first refusal of an unattended takeover from the standby copy that can
/// be known before a candidate asks for votes, as a word for its log; `None` when none would refuse. The copy's side comes from
/// `copy` ([`auto_refusal_copy`], which the caller may keep while the copy does not change); the old hub is probed each time. The
/// standby's own state and lag are the caller's (`standbyrun::could_take_over`). What only the takeover itself can know (its new CA,
/// its certificate's names, writing its folder) is not checked here.
pub(crate) fn auto_refusal(
    copy: &Result<CopyLooked, &'static str>,
    names: &[String],
) -> Option<&'static str> {
    let looked = match copy {
        Ok(c) => c,
        Err(why) => return Some(why),
    };
    // Where its hub would listen, and the addresses its record would name ([`auto_listen`], [`auto_order`]).
    let Some(listen) = auto_listen(&looked.before) else {
        return Some("listen");
    };
    if crate::remotecmd::exposure(listen.ip()).public && !looked.password {
        return Some("listen");
    }
    let planned = auto_order(planned_names(names, listen.ip()), names);
    if crate::hubcli::record_addresses(&planned, listen.port()).is_empty() {
        return Some("no_address");
    }
    match probe(&looked.addresses) {
        Probe::Silent => None,
        Probe::Answers => Some("old_hub_answers"),
        Probe::Unknown => Some("old_hub_unknown"),
    }
}

/// Writes a takeover's own rows of the activity log and returns those that could not be saved (t-13612): this process is not the running
/// hub, so its count of lost rows misses them, and only the person can be told ([`warn_unlogged`]). `None`: the hub's database did not
/// open, so none of them is saved.
pub(crate) fn unlogged(
    store: Option<&SqliteStore>,
    rows: Vec<String>,
    who: &str,
    outcome: &str,
) -> Vec<String> {
    #[cfg(debug_assertions)]
    let store = store.filter(|_| std::env::var_os("AGORA_TEST_TAKEOVER_UNLOGGED").is_none());
    let audit = store.map(agora_hub::audit::Audit::new);
    let lost = |row: &String| {
        !audit.as_ref().is_some_and(|a| {
            a.record(agora_hub::server::now_ms(), "hub", row, who, outcome)
                .is_ok()
        })
    };
    rows.into_iter().filter(lost).collect()
}

/// A line for each of a takeover's rows that [`unlogged`] could not save. The takeover's result stays what it is.
pub(crate) fn warn_unlogged(say: &Say, rows: Vec<String>) {
    for row in rows {
        say.err(key!("cli-takeover-unlogged"), &[("entry", row.into())]);
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests {
    use super::*;

    /// t-19147: only a standby that heard from its hub within five minutes goes on with the numbers; one that heard longer ago, or does
    /// not know when, and every export jump ahead.
    #[test]
    fn a_takeover_jumps_ahead_in_numbers_unless_its_copy_is_fresh() {
        use crate::hubcli::Numbers;
        let standby = |heard_s| {
            Source::Standby(StandbyFacts {
                won: None,
                committed_pos: 1,
                behind: crate::standbyrun::Lag::Unknown,
                heard_s,
            })
        };
        for (source, expected) in [
            (Source::Export, Numbers::JumpAhead),
            (standby(None), Numbers::JumpAhead),
            (standby(Some(301)), Numbers::JumpAhead),
            (standby(Some(300)), Numbers::GoOn),
            (standby(Some(0)), Numbers::GoOn),
        ] {
            assert!(numbers(&source) == expected);
        }
    }

    /// The old hub's addresses: an IP address is used as it is, a name resolved within the bound; something listening answers, a closed
    /// port is silent.
    /// ADR-0086 Amendment E (t-3558 S6b): an automatic takeover's record names the owner's names first, then host names, then the
    /// addresses another machine most likely reaches, so a Docker host's bridges never push its LAN addresses past the record's 8.
    #[test]
    fn an_automatic_record_names_reachable_addresses_first() {
        let names = |v: &[&str]| v.iter().map(|s| s.to_string()).collect::<Vec<_>>();
        let gmktec = names(&[
            "localhost",
            "gmktec-ubuntu",
            "100.67.78.89",
            "172.17.0.1",
            "172.18.0.1",
            "172.19.0.1",
            "172.20.0.1",
            "172.21.0.1",
            "172.22.0.1",
            "192.168.0.185",
            "192.168.2.84",
            "fd7a:115c:a1e0::372c:4e34",
            "10.0.0.5",
            "8.8.4.4",
        ]);
        let ordered = auto_order(gmktec.clone(), &names(&["box.lan", "172.22.0.1"]));
        assert_eq!(
            ordered[..6],
            names(&[
                "172.22.0.1",
                "localhost",
                "gmktec-ubuntu",
                "100.67.78.89",
                "192.168.0.185",
                "192.168.2.84"
            ])[..]
        );
        let addresses = crate::hubcli::record_addresses(&auto_order(gmktec, &[]), 7444);
        assert_eq!(
            addresses,
            [
                "gmktec-ubuntu:7444",
                "100.67.78.89:7444",
                "192.168.0.185:7444",
                "192.168.2.84:7444",
                "10.0.0.5:7444",
                "172.17.0.1:7444",
                "172.18.0.1:7444",
                "172.19.0.1:7444",
            ]
        );
    }

    /// ADR-0086 Amendment E (t-3558 S6b): an automatic takeover's hub listens on every IPv4 address on the old record's port.
    #[test]
    fn an_automatic_takeover_listens_on_the_old_records_port() {
        let record = |a: &[&str]| agora_protocol::v1::HubRecord {
            addresses: a.iter().map(|s| s.to_string()).collect(),
            ..Default::default()
        };
        assert_eq!(
            auto_listen(&record(&["blackview:7444", "[fd7a::1]:7445"])),
            Some("0.0.0.0:7444".parse().unwrap())
        );
        assert_eq!(
            auto_listen(&record(&["blackview", "[fd7a::1]:7445"])),
            Some("0.0.0.0:7445".parse().unwrap())
        );
        assert_eq!(auto_listen(&record(&["blackview:0"])), None);
        assert_eq!(
            auto_listen(&record(&["fd7a::1", "[fd7a::1]:7445"])),
            Some("0.0.0.0:7445".parse().unwrap())
        );
        assert_eq!(auto_listen(&record(&["2001:db8::42", "[::1]:0"])), None);
        assert_eq!(auto_listen(&record(&[])), None);
    }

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

    /// t-11955: a takeover at a terminal whose key the trusted devices give as the owner's, on a machine that cannot read its
    /// revocations file whole, names that file; a key the file would not matter for (not the owner's) is refused as not the owner's.
    #[test]
    fn a_takeover_on_a_machine_that_cannot_read_its_revocations_names_the_file() {
        let d =
            std::env::temp_dir().join(format!("agora-takeover-revocations-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        let (link, data) = (d.join("link"), d.join("data"));
        std::fs::create_dir_all(&link).unwrap();
        std::fs::create_dir_all(&data).unwrap();
        std::fs::write(link.join("ca.pem"), "pinned").unwrap();
        std::fs::write(link.join("node-id"), "node-a\n").unwrap();
        let (device, p8) = agora_tui::device::Device::generate().unwrap();
        let key = d.join("tui-device.p8");
        std::fs::write(&key, p8).unwrap();
        let trusted = data.join(agora_node::approvals::TRUSTED_DEVICES_FILE);
        agora_node::device_trust::confirm(&trusted, &device.id, &device.public_key(), true)
            .unwrap();
        let now = agora_node::grants::now_ms();
        let here = || owner_here(&key, &link, &data, now).map(|o| o.node_id);
        assert_eq!(here(), Ok("node-a".to_string()));
        std::fs::write(
            data.join(agora_node::device_trust::REVOCATIONS_FILE),
            b"dev-gone 1\n\xff\xfe\n",
        )
        .unwrap();
        assert_eq!(
            here(),
            Err(Refusal::TrustFileUnreadable(
                agora_node::device_trust::REVOCATIONS_FILE.to_string()
            ))
        );
        // Another key under that id: not the owner's, whatever the file says.
        let (other, _) = agora_tui::device::Device::generate().unwrap();
        std::fs::remove_file(&trusted).unwrap();
        agora_node::device_trust::confirm(&trusted, &device.id, &other.public_key(), true).unwrap();
        assert_eq!(here(), Err(Refusal::NotOwner(device.id.clone())));
        let _ = std::fs::remove_dir_all(&d);
    }

    /// t-13612: a row the database refuses is handed back to be said; the others are saved.
    #[test]
    fn a_row_that_cannot_be_saved_is_handed_back() {
        let dir = std::env::temp_dir().join(format!("agora-unlogged-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        agora_platform::ensure_private_dir(&dir).unwrap();
        let db = dir.join("hub.db");
        let store = SqliteStore::open(&db).unwrap();
        rusqlite::Connection::open(&db)
            .unwrap()
            .execute_batch(
                "CREATE TRIGGER refuse BEFORE INSERT ON audit WHEN NEW.action = 'hub.b'
                 BEGIN SELECT RAISE(FAIL, 'audit unavailable'); END;",
            )
            .unwrap();
        let rows = || vec!["hub.a".to_string(), "hub.b".to_string()];
        assert_eq!(unlogged(Some(&store), rows(), "", "accepted"), ["hub.b"]);
        assert_eq!(unlogged(None, rows(), "", "accepted"), rows());
        let saved: Vec<String> = agora_hub::audit::Audit::new(&store)
            .list(0, None, 10)
            .unwrap()
            .into_iter()
            .map(|e| e.action)
            .collect();
        assert_eq!(saved, ["hub.a"]);
        drop(store);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
