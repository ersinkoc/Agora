//! `agora hub standby run` (ADR-0086 step 4, t-947 slice 4c1): this machine keeps a standby copy of the hub its node follows, seconds
//! behind, while the owner allows it (docs/specs/protocol.md "Replication"). It dials the hub as its node does (the node's link: its
//! certificate, the pinned CA, the address) on a connection of its own, follows it (`agora_hub::standby_client`), and writes the copy
//! (`agora_hub::standby_copy`) in `<home>/standby`, a folder only this user can enter. It serves nothing. It listens only for a
//! candidate's vote request (UDP 7446, ADR-0086 Amendment E), and only while its machine is listed in a takeover part in force.
//!
//! What ends a conversation decides what comes next:
//! - the connection closed or went silent: dial again, waiting longer each time as the node does;
//! - the owner's signed withdrawal, checked here against this machine's own owner devices: the copy is deleted (`withdrawn`);
//! - this machine's certificate revoked (`auth.device_revoked`, which the hub sends only for a revocation it knows for certain): the copy
//!   is kept, marked `revoked` since then, for the owner to remove by hand (any hub the link points to could say it to every standby;
//!   threat model T109);
//! - any other refusal (no grant in force, a withdrawal that does not verify, another schema, the hub stepped down): the copy is kept,
//!   marked, and the hub asked again every 10 minutes and at the next start (an update fixes another schema at once);
//! - a message the copy did not take: asked again; after 3 in a row the copy is moved aside (one kept, private) and started again.

use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};

use agora_hub::standby_client::{self, Ended, FollowError};
use agora_hub::standby_copy::{self, Copy};
use agora_protocol::v1;

use crate::{key, Opts, Say};

/// How long a refused standby waits before it asks again.
pub const RETRY_REFUSED: Duration = Duration::from_secs(10 * 60);
/// A copy that diverges this many times in a row is moved aside and started again.
pub const DIVERGED_LIMIT: u32 = 3;
/// What the standby is doing, for `agora status`: `<word> <since_ms> <detail>`.
pub const STATE_FILE: &str = "state";
/// The last acknowledgement: `<pos> <feed_seq> <at_ms>`.
pub const ACKED_FILE: &str = "acked";
/// Why the copy was deleted: `withdrawn <at_ms> <signer> <serial>`.
pub const DELETED_FILE: &str = "deleted";
/// This machine's certificate revoked, said by the hub: `revoked <since_ms>`. The copy is kept (agent-113's decision: a hub, a
/// compromised one or an old one with the same CA, can say it to every standby, and a revoked machine's deletion cannot be relied on);
/// the owner removes it by hand.
pub const REVOKED_FILE: &str = "revoked";
/// The run that keeps the copy now: `<pid> <start> <started_ms>` (its process and when it started, on this machine's clock), written
/// as it starts. `agora hub takeover --from-standby` knows how far behind the copy is only when this run was the one running when the
/// takeover began and it started before the head it last learned (it heard every write since, or dialled for it).
pub const SESSION_FILE: &str = "session";
/// The copy was fenced off by the hub it followed (agent-113's review): `<word> <at_ms>`, written whenever the standby is told the hub
/// stepped down for a newer epoch (`hub.superseded`), or follows an older epoch or another group than the copy's (`older_epoch`,
/// `other_group`). Sticky: a later `down` or `connecting` does not clear it; only a welcome at the copy's own group and epoch does
/// (`agora_hub::standby_copy::FENCED_FILE`). A takeover from a fenced copy is refused.
pub const FENCED_FILE: &str = standby_copy::FENCED_FILE;
/// Divergences counted within this long set the copy aside at [`DIVERGED_LIMIT`].
pub const DIVERGED_WINDOW: Duration = Duration::from_secs(10 * 60);
/// A session that ran this long ends the backoff (the next dial waits the least again).
pub const HEALTHY: Duration = Duration::from_secs(60);

/// [`RETRY_REFUSED`], or `AGORA_STANDBY_RETRY_MS` when set (tests; as the hub's `AGORA_RECHECK_MS`).
fn retry_refused() -> Duration {
    std::env::var("AGORA_STANDBY_RETRY_MS")
        .ok()
        .and_then(|v| v.parse::<u64>().ok())
        .map_or(RETRY_REFUSED, Duration::from_millis)
}

/// What a refusal says: the copy is kept only when there is one (a standby refused before it ever held one, or after a withdrawal
/// deleted it, holds none).
fn refused_key(dir: &Path) -> &'static str {
    if dir.join(standby_copy::COPY_FILE).exists() {
        key!("cli-standby-run-refused")
    } else {
        key!("cli-standby-run-refused-no-copy")
    }
}

fn now_ms() -> u64 {
    agora_hub::server::now_ms()
}

/// The standby's folder.
pub fn standby_dir() -> PathBuf {
    crate::home().join("standby")
}

fn write_state(dir: &Path, word: &str, detail: &str) {
    let _ = agora_platform::write_private(
        &dir.join(STATE_FILE),
        format!("{word} {} {detail}\n", now_ms()).as_bytes(),
    );
}

/// Whether `g` is the owner's signed withdrawal of this machine's grant for the copy's group: signed by one of the owner's own devices
/// this machine trusts now (`DeviceTrust::owner_signer`: trusted, alive, marked as the owner's, not limited, never revoked here),
/// naming this machine and the group of the copy, and withdrawing.
fn withdrawal_verifies(
    trust: &agora_node::device_trust::DeviceTrust,
    node_id: &str,
    group: &str,
    g: &v1::StandbyGrant,
    now_ms: u64,
) -> bool {
    if g.allowed || g.node_id != node_id || group.is_empty() || g.group_id != group {
        return false;
    }
    let Ok(key) = trust.owner_signer(&g.signer_device_id, now_ms) else {
        return false;
    };
    ring::signature::UnparsedPublicKey::new(&ring::signature::ECDSA_P256_SHA256_FIXED, key)
        .verify(
            &agora_protocol::standby_grant::signed_message(g),
            &g.signature,
        )
        .is_ok()
}

/// `<path><suffix>`: a SQLite sidecar of the database at `path`.
fn sqlite_beside(path: &Path, suffix: &str) -> PathBuf {
    let mut name = path.as_os_str().to_os_string();
    name.push(suffix);
    PathBuf::from(name)
}

/// Moves the copy aside after it diverged: one kept (an older one deleted first), in the same private folder. When it cannot be moved
/// the copy stays as it is (nothing deleted) and `false` says so.
///
/// Its write-ahead log holds events the database file does not have yet (after a crash or a failed close), so it is folded in first
/// ([`standby_copy::fold_log`]). A log that cannot be folded moves with the copy.
fn move_aside(dir: &Path) -> bool {
    let aside = dir.join(standby_copy::DIVERGED_FILE);
    let moving = dir.join(format!("{}.new", standby_copy::DIVERGED_FILE));
    let copy = dir.join(standby_copy::COPY_FILE);
    let _ = std::fs::remove_file(&moving);
    remove_beside(&moving);
    let _ = standby_copy::fold_log(dir);
    // Moved beside first; only then does it replace the older one, so a move that fails loses nothing.
    if std::fs::rename(&copy, &moving).is_err() {
        return false;
    }
    let mut moved: Vec<&str> = Vec::new();
    let back = |moved: &[&str]| {
        for ext in moved {
            let _ = std::fs::rename(sqlite_beside(&moving, ext), sqlite_beside(&copy, ext));
        }
        let _ = std::fs::rename(&moving, &copy);
        false
    };
    // The third file is only the log's index: SQLite makes it again.
    for ext in ["-wal", "-journal"] {
        let from = sqlite_beside(&copy, ext);
        if !from.exists() {
            continue;
        }
        if std::fs::rename(&from, sqlite_beside(&moving, ext)).is_err() {
            return back(&moved);
        }
        moved.push(ext);
    }
    // Before the new copy takes the older one's name: SQLite would read a log it finds beside it into it, whoever wrote it. A crash
    // here leaves the older copy without its log, and that one was about to go.
    remove_beside(&aside);
    if std::fs::rename(&moving, &aside).is_err() {
        return back(&moved);
    }
    for ext in &moved {
        if let Err(e) = std::fs::rename(sqlite_beside(&moving, ext), sqlite_beside(&aside, ext)) {
            // Operational log, not UI text: the copy did move, and is kept without its newest events.
            agora_node::log_line!("standby: the log of the copy set aside was not kept: {e}");
        }
    }
    standby_copy::delete_copy_only(dir);
    true
}

/// Removes SQLite's files beside the database at `path`.
fn remove_beside(path: &Path) {
    for ext in standby_copy::SQLITE_BESIDE {
        let _ = std::fs::remove_file(sqlite_beside(path, ext));
    }
}

/// The limits on what a hub can make the copy hold, the disk's free space asked of the platform.
fn limits() -> standby_copy::Limits {
    standby_copy::Limits {
        pending_bytes: standby_copy::MAX_PENDING_BYTES,
        snapshot_bytes: std::env::var("AGORA_STANDBY_MAX_SNAPSHOT_BYTES")
            .ok()
            .and_then(|v| v.parse().ok())
            .unwrap_or(standby_copy::MAX_SNAPSHOT_BYTES),
        free_space: Some(Box::new(|p: &Path| agora_platform::free_space(p))),
    }
}

/// Sleeps `d`, or less when a stop is asked for. Returns whether one was.
async fn wait(d: Duration) -> bool {
    let until = Instant::now() + d;
    while Instant::now() < until {
        if agora_platform::stop_requested() {
            return true;
        }
        tokio::time::sleep(Duration::from_millis(200).min(until - Instant::now())).await;
    }
    agora_platform::stop_requested()
}

fn jitter() -> u8 {
    u8::try_from(now_ms() % 256).unwrap_or(0)
}

/// The longest standby file read for `agora status` (each holds one short line).
const MAX_STATE_FILE: u64 = 4096;

/// One of the standby's files, read as any file another process writes: not through a link, bounded, one line.
fn read_line(dir: &Path, name: &str) -> Option<String> {
    let bytes =
        agora_platform::read_small_regular_file_no_follow(&dir.join(name), MAX_STATE_FILE).ok()?;
    let text = String::from_utf8(bytes).ok()?;
    Some(text.lines().next().unwrap_or("").to_string())
}

/// What the standby's files say, parsed (`agora status`, `agora doctor`); never its database.
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct Files {
    /// `state`: what it does, since when, and a detail.
    pub state: Option<(String, u64, String)>,
    /// `acked`: the last position it committed and when.
    pub acked: Option<(u64, u64)>,
    /// `revoked`: since when the hub says this machine was removed.
    pub revoked: Option<u64>,
    /// `deleted`: when the copy was deleted and who signed the withdrawal.
    pub withdrawn: Option<(u64, String)>,
    /// `fenced`: what fenced the copy off (`hub.superseded`, `older_epoch`, `other_group`).
    pub fenced: Option<String>,
    /// `state` is there but is not a state (malformed, too long, a link): not the same as no state.
    pub state_unreadable: bool,
}

impl Files {
    pub fn read(dir: &Path) -> Self {
        let words = |name: &str| {
            read_line(dir, name)
                .map(|l| l.split_whitespace().map(str::to_string).collect::<Vec<_>>())
        };
        let num = |w: Option<&String>| w.and_then(|v| v.parse::<u64>().ok());
        let state = words(STATE_FILE).and_then(|w| {
            let word = w.first()?.clone();
            Some((
                word,
                num(w.get(1))?,
                w.get(2..).map(|d| d.join(" ")).unwrap_or_default(),
            ))
        });
        let acked = words(ACKED_FILE).and_then(|w| Some((num(w.first())?, num(w.get(2))?)));
        let revoked =
            words(REVOKED_FILE).and_then(|w| (w.first()? == "revoked").then(|| num(w.get(1)))?);
        let withdrawn = words(DELETED_FILE).and_then(|w| {
            (w.first()? == "withdrawn").then(|| Some((num(w.get(1))?, w.get(2)?.clone())))?
        });
        let fenced = words(FENCED_FILE)
            .and_then(|w| w.first().cloned())
            .or_else(|| dir.join(FENCED_FILE).exists().then(String::new));
        let state_unreadable = state.is_none()
            && !matches!(std::fs::symlink_metadata(dir.join(STATE_FILE)), Err(e) if e.kind() == std::io::ErrorKind::NotFound);
        Self {
            state,
            acked,
            revoked,
            withdrawn,
            fenced,
            state_unreadable,
        }
    }
}

fn seconds_since(at_ms: u64, now_ms: u64) -> i64 {
    i64::try_from(now_ms.saturating_sub(at_ms) / 1000).unwrap_or(i64::MAX)
}

/// ADR-0086 Amendment E (t-3558 S1): the standby's watch of its hub's silences in `agora status`, from `<standby dir>/silence-observed`;
/// `None` without the file.
pub fn silences_line(say: &Say, dir: &Path, now_ms: u64) -> Option<String> {
    let text = std::fs::read_to_string(dir.join(agora_hub::lease_watch::SILENCE_FILE)).ok()?;
    Some(silences_text(
        say,
        &agora_hub::lease_watch::Silences::parse(&text)?,
        now_ms,
    ))
}

fn silences_text(say: &Say, s: &agora_hub::lease_watch::Silences, now_ms: u64) -> String {
    let n = |v: u64| i64::try_from(v).unwrap_or(i64::MAX);
    let minutes = n(now_ms.saturating_sub(s.since_ms) / 60_000);
    if s.count == 0 {
        return say.text(
            key!("status-standby-silences-none"),
            &[("minutes", minutes.into())],
        );
    }
    let common = [
        ("count", n(s.count).into()),
        ("minutes", minutes.into()),
        ("longest", n(s.longest_ms / 1000).into()),
    ];
    if s.ongoing {
        let mut args = common.to_vec();
        args.push(("seconds", seconds_since(s.last_start_ms, now_ms).into()));
        say.text(key!("status-standby-silences-ongoing"), &args)
    } else {
        let mut args = common.to_vec();
        args.push((
            "ago",
            n(now_ms.saturating_sub(s.last_end_ms) / 60_000).into(),
        ));
        say.text(key!("status-standby-silences"), &args)
    }
}

/// The standby's line in `agora status`, from its files. Its words come from the hub only as a code (`detail`), cleaned of anything
/// that could move the terminal.
pub fn status_line(say: &Say, dir: &Path, running: bool, now_ms: u64) -> String {
    line_of(say, &Files::read(dir), dir, running, now_ms)
}

/// What a manual takeover here would meet ([`readiness`]).
enum Readiness {
    /// The copy cannot be taken, for the takeover's own words ([`unpromotable`]).
    Copy(&'static str),
    /// The folder a takeover fills is in use.
    Folder(PathBuf),
    NoCommit,
    /// No usable saved address of the hub; `Signer`: one was refused, from a device this machine does not trust.
    Address,
    Signer,
    /// The trust records, or this machine's connection details, cannot be read; `Terminal`: no owner's device here.
    Trust,
    Link,
    Terminal,
    /// Ready, with what is known of the updates the copy lacks.
    Ready(Lag),
}

/// Only local prerequisites for a manual takeover. Do not open the live replica, probe the hub,
/// or treat the node's saved address as proof of what the copy contains.
fn readiness(home: &Path, data: &Path, dir: &Path, now: u64) -> Readiness {
    let files = Files::read(dir);
    if let Some(reason) = unpromotable(&files, dir) {
        return Readiness::Copy(reason);
    }
    let target = home.join("hub");
    if destination(&target).is_err() {
        return Readiness::Folder(target);
    }
    if files.acked.is_none() {
        return Readiness::NoCommit;
    }
    // A later refusal does not invalidate a previously accepted record. The node's status
    // names the refusal separately. Only explain it as a missing prerequisite if no record is usable.
    if !agora_node::hub_record::read(data).is_some_and(|r| r.epoch > 0 && !r.addresses.is_empty()) {
        return match agora_node::hub_record::last_untrusted(data) {
            Some((code, ..))
                if code == agora_protocol::ErrorCode::DeviceTrustFileUnreadable.as_str() =>
            {
                Readiness::Trust
            }
            Some(_) => Readiness::Signer,
            None => Readiness::Address,
        };
    }
    if let Err(why) =
        crate::takeovercmd::owner_here(&home.join("tui-device.p8"), &home.join("link"), data, now)
    {
        return match why {
            crate::takeovercmd::Refusal::TrustFileUnreadable(_) => Readiness::Trust,
            crate::takeovercmd::Refusal::OtherGroup => Readiness::Link,
            _ => Readiness::Terminal,
        };
    }
    Readiness::Ready(behind(
        read_head(dir),
        files.acked,
        running_since(dir),
        head_on_stream(dir),
    ))
}

/// [`readiness`] in words, for `agora status`.
pub fn readiness_line(say: &Say, home: &Path, data: &Path, dir: &Path, now: u64) -> String {
    let text = |id| say.text(id, &[]);
    match readiness(home, data, dir, now) {
        Readiness::Copy(reason) => say.text(
            key!("status-takeover-refused"),
            &[("reason", reason.into())],
        ),
        Readiness::Folder(target) => say.text(
            key!("status-takeover-folder"),
            &[("dir", target.display().to_string().into())],
        ),
        Readiness::NoCommit => text(key!("status-takeover-no-commit")),
        Readiness::Address => text(key!("status-takeover-address")),
        Readiness::Signer => text(key!("status-takeover-signer")),
        Readiness::Trust => text(key!("status-takeover-trust")),
        Readiness::Link => text(key!("status-takeover-link")),
        Readiness::Terminal => text(key!("status-takeover-terminal")),
        Readiness::Ready(lag) => match lag {
            Lag::Known { positions: 0, .. } => text(key!("status-takeover-local")),
            Lag::Known { positions, .. } | Lag::AtLeast { positions, .. } if positions > 0 => say
                .text(
                    key!("status-takeover-behind"),
                    &[("count", i64::try_from(positions).unwrap_or(i64::MAX).into())],
                ),
            _ => text(key!("status-takeover-unknown")),
        },
    }
}

/// t-13685: the same for the owner's window (`agora_node::standby_ready`), as a word of `StandbyReadyChanged.reason`: ready where
/// `agora status` says so, whatever the copy lacks. `None`: this machine is no standby.
pub(crate) fn ready_word(
    home: &Path,
    data: &Path,
    dir: &Path,
    now: u64,
) -> agora_node::standby_ready::Found {
    use crate::frontdoor::{holder, load, Role};
    let standby = load(home).is_some_and(|m| m.has(Role::Standby.name()))
        || holder(home, Role::Standby).is_some();
    standby.then(|| {
        Err(match readiness(home, data, dir, now) {
            Readiness::Ready(_) => return Ok(()),
            Readiness::Copy(reason) => copy_word(reason),
            Readiness::Folder(_) => "folder",
            Readiness::NoCommit => "no_commit",
            Readiness::Address => "address",
            Readiness::Signer => "signer",
            Readiness::Trust => "trust",
            Readiness::Link => "link",
            Readiness::Terminal => "terminal",
        })
    })
}

/// The word for one of [`unpromotable`]'s reasons; empty for a copy it is not sure of, which has none.
fn copy_word(reason: &str) -> &'static str {
    match reason.strip_prefix("cli-takeover-standby-") {
        Some("revoked") => "revoked",
        Some("no-copy") => "no_copy",
        Some("diverged") => "diverged",
        Some("broken") => "broken",
        Some("schema") => "schema",
        Some("other-group") => "other_group",
        Some("newer") => "newer",
        _ => "",
    }
}

fn line_of(say: &Say, f: &Files, dir: &Path, running: bool, now_ms: u64) -> String {
    let clean = |t: &str| agora_node::device_trust::shown(t, 64);
    let dir_arg = || ("dir", dir.display().to_string().into());
    if let Some(since) = f.revoked {
        return say.text(
            key!("status-standby-revoked"),
            &[("seconds", seconds_since(since, now_ms).into()), dir_arg()],
        );
    }
    // Stopped: what it last said is no longer so (a withdrawal's deletion still is).
    if !running && f.withdrawn.is_none() {
        return say.text(key!("status-standby-stopped"), &[]);
    }
    let Some((word, since, detail)) = f.state.as_ref() else {
        return say.text(key!("status-standby-not-started"), &[]);
    };
    let ago = seconds_since(*since, now_ms);
    match word.as_str() {
        "following" => match f.acked {
            Some((pos, at)) => say.text(
                key!("status-standby-following"),
                &[
                    ("pos", i64::try_from(pos).unwrap_or(i64::MAX).into()),
                    ("seconds", seconds_since(at, now_ms).into()),
                ],
            ),
            None => say.text(
                key!("status-standby-following-first"),
                &[("seconds", ago.into())],
            ),
        },
        "withdrawn" => {
            let (at, device) = f.withdrawn.clone().unwrap_or((*since, detail.clone()));
            say.text(
                key!("status-standby-withdrawn"),
                &[
                    ("seconds", seconds_since(at, now_ms).into()),
                    ("device", clean(&device).into()),
                ],
            )
        }
        "connecting" | "down" | "no_link" => say.text(
            key!("status-standby-down"),
            &[("seconds", ago.into()), ("detail", clean(word).into())],
        ),
        "diverged" | "diverged_kept" => say.text(
            key!("status-standby-diverged"),
            &[("seconds", ago.into()), ("detail", clean(detail).into())],
        ),
        "copy_unwritable" | "copy_unreadable" => say.text(
            key!("status-standby-copy-broken"),
            &[("seconds", ago.into()), dir_arg()],
        ),
        // A refusal (by its code), another group, an older epoch, too much, a replayed withdrawal: the copy is kept.
        _ => {
            let code = if word == "refused" {
                detail.as_str()
            } else {
                word.as_str()
            };
            say.text(
                key!("status-standby-refused"),
                &[("seconds", ago.into()), ("code", clean(code).into())],
            )
        }
    }
}

/// `agora doctor`: a standby whose copy the hub said was revoked (kept, for the owner to remove), one refused for another schema (an
/// update fixes it), and one that cannot write its copy.
pub fn doctor_checks(dir: &Path) -> Vec<agora_node::doctor::Check> {
    use agora_node::doctor::{Check, Status};
    let f = Files::read(dir);
    let mut out = Vec::new();
    let check = |id, status, detail: String| Check {
        id,
        status,
        detail,
        args: vec![],
    };
    if f.revoked.is_some() {
        out.push(check(
            "standby-revoked",
            Status::Warn,
            dir.display().to_string(),
        ));
    }
    match f.state.as_ref().map(|(w, _, d)| (w.as_str(), d.as_str())) {
        Some(("refused", code)) if code == agora_protocol::ErrorCode::HubStandbySchema.as_str() => {
            out.push(check("standby-schema", Status::Fail, String::new()));
        }
        Some(("copy_unwritable" | "copy_unreadable", _)) => {
            out.push(check(
                "standby-copy-broken",
                Status::Fail,
                dir.display().to_string(),
            ));
        }
        _ => {}
    }
    out
}

/// `agora hub standby enable`: this machine keeps a standby copy from now on, started now and with Agora (a role of the machine,
/// `machine.toml`). Refused on the hub's own machine, and on a machine whose node has not joined a hub.
pub fn enable(say: &Say, o: &Opts) -> ExitCode {
    let h = crate::home();
    let machine = crate::frontdoor::load(&h);
    if machine.as_ref().is_some_and(|m| m.has("hub")) {
        say.err(key!("cli-standby-enable-hub-here"), &[]);
        return ExitCode::from(1);
    }
    let target = crate::hubcli::hub_dir(o);
    if destination(&target).is_err() {
        say.err(
            key!("cli-standby-enable-folder"),
            &[("dir", target.display().to_string().into())],
        );
        return ExitCode::from(1);
    }
    if !crate::hubcli::link_dir().join("node-id").exists() {
        say.err(key!("cli-standby-enable-not-joined"), &[]);
        return ExitCode::from(1);
    }
    // A machine whose node joined without the front door (`agora node enroll`) has no machine file yet: the one `agora join` writes (it
    // runs the node), with the standby.
    let mut m = machine.unwrap_or_else(|| crate::frontdoor::Machine::joined(&h));
    if !m.has("standby") {
        m.roles.push("standby".into());
        if let Err(e) = crate::frontdoor::save(&h, &m) {
            say.err(
                key!("cli-standby-run-failed"),
                &[("reason", e.to_string().into())],
            );
            return ExitCode::from(1);
        }
    }
    // With Agora started at login, the standby is too: its own service alone (the others stay exactly as they are).
    let code = if crate::servicecmd::any_registered() {
        crate::servicecmd::install_role(say, &h, crate::frontdoor::Role::Standby)
    } else {
        ExitCode::SUCCESS
    };
    // The folders `agora` makes before it starts a role, in Agora's folder made (or closed) as the person's only (t-5219 F2560).
    crate::private_home(&h);
    for d in ["logs", "run"] {
        if let Err(e) = std::fs::create_dir_all(h.join(d)) {
            if crate::storagecheck::say_denied(say, &h.join(d), &e) {
                return ExitCode::from(1);
            }
            say.err(
                key!("cli-standby-run-failed"),
                &[("reason", e.to_string().into())],
            );
            return ExitCode::from(1);
        }
    }
    if let Err(c) = crate::frontdoor::ensure(say, &h, &m, crate::frontdoor::Role::Standby, None) {
        return c;
    }
    say.out(
        key!("cli-standby-enabled"),
        &[("dir", standby_dir().display().to_string().into())],
    );
    code
}

/// The person's yes to deleting the copy: `--yes`, or a yes typed in a terminal (any case). `None`: no terminal to ask in and no
/// `--yes` (nothing may happen then).
fn delete_confirmed(say: &Say, o: &Opts, dir: &Path) -> Option<bool> {
    use std::io::{BufRead, IsTerminal, Write};
    if o.yes {
        return Some(true);
    }
    if !std::io::stdin().is_terminal() {
        return None;
    }
    print!(
        "{} ",
        say.text(
            key!("cli-standby-delete-ask"),
            &[("dir", dir.display().to_string().into())]
        )
    );
    let _ = std::io::stdout().flush();
    let mut answer = String::new();
    let _ = std::io::stdin().lock().read_line(&mut answer);
    Some(matches!(
        answer.trim().to_lowercase().as_str(),
        "y" | "yes" | "e" | "evet"
    ))
}

/// `agora hub standby disable [--delete-copy [--yes]]`: this machine no longer keeps a standby copy: stopped, out of its login service
/// and `machine.toml`. The copy is kept and its folder named, unless `--delete-copy` (the owner's own act on this machine, asked
/// first or `--yes`). When the standby cannot be stopped or its service removed, nothing more changes: the role stays listed and the
/// copy stays (it may still be written).
pub fn disable(say: &Say, o: &Opts, delete_copy: bool) -> ExitCode {
    let h = crate::home();
    let dir = standby_dir();
    let dir_arg = || ("dir", dir.display().to_string().into());
    // The yes first: a refusal (exit 2) means nothing happened.
    let delete = if delete_copy {
        match delete_confirmed(say, o, &dir) {
            None => {
                say.err(key!("cli-standby-delete-needs-yes"), &[]);
                return ExitCode::from(2);
            }
            Some(yes) => yes,
        }
    } else {
        false
    };
    let mut code = ExitCode::SUCCESS;
    if let Some(mut m) = crate::frontdoor::load(&h).filter(|m| m.has("standby")) {
        let removed = crate::servicecmd::remove_own_role(
            say,
            &h,
            &m,
            crate::frontdoor::Role::Standby,
            &mut code,
        );
        let mut stopped = ExitCode::SUCCESS;
        crate::frontdoor::stop_role(
            say,
            &h,
            Some(&m),
            crate::frontdoor::Role::Standby,
            &mut stopped,
        );
        if removed == crate::servicecmd::Removed::Failed || stopped != ExitCode::SUCCESS {
            say.err(key!("cli-standby-disable-incomplete"), &[]);
            return ExitCode::from(1);
        }
        m.roles.retain(|r| r != "standby");
        if let Err(e) = crate::frontdoor::save(&h, &m) {
            say.err(
                key!("cli-standby-run-failed"),
                &[("reason", e.to_string().into())],
            );
            return ExitCode::from(1);
        }
    }
    // The standby's own folder, looked at before anything in it is touched: a real folder, none at all (nothing to clean or delete),
    // or something else (a link, a file), which is never written or deleted through.
    let folder = match std::fs::symlink_metadata(&dir) {
        Ok(m) if m.is_dir() => Some(true),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => None,
        _ => Some(false),
    };
    if folder == Some(true) {
        // What the stopped standby last said would only mislead `agora status` and `agora doctor` from now on.
        for name in [STATE_FILE, ACKED_FILE] {
            let _ = std::fs::remove_file(dir.join(name));
        }
    }
    say.out(key!("cli-standby-disabled"), &[]);
    if !delete {
        if folder == Some(true) && dir.join(standby_copy::COPY_FILE).exists() {
            say.out(key!("cli-standby-copy-kept"), &[dir_arg()]);
        }
        return code;
    }
    match folder {
        None => code,
        Some(false) => {
            say.err(
                key!("cli-standby-run-failed"),
                &[("reason", dir.display().to_string().into())],
            );
            ExitCode::from(1)
        }
        Some(true) => {
            standby_copy::delete(&dir);
            let _ = std::fs::remove_file(dir.join(REVOKED_FILE));
            say.out(key!("cli-standby-copy-deleted"), &[dir_arg()]);
            code
        }
    }
}

/// The hub's head as the standby last learned it (`head`: exactly two integers, its position and when, on this machine's clock), read
/// as the other state files are; anything else is not known.
pub(crate) fn read_head(dir: &Path) -> Option<(u64, u64)> {
    let line = read_line(dir, standby_copy::HEAD_FILE)?;
    let mut w = line.split_whitespace();
    let (pos, at) = (w.next()?.parse().ok()?, w.next()?.parse().ok()?);
    w.next().is_none().then_some((pos, at))
}

/// ADR-0086 Amendment D: whether the conversation that last wrote the head had it on the stream ([`standby_copy::HEAD_STREAM_FILE`], a
/// regular file, never through a link).
pub(crate) fn head_on_stream(dir: &Path) -> bool {
    std::fs::symlink_metadata(dir.join(standby_copy::HEAD_STREAM_FILE)).is_ok_and(|m| m.is_file())
}

/// The run `pid` (started at `start`) of the standby in `dir`: when it says it began, and the state written last (its word, when, and its
/// detail). `None` when `session` names another run or no state is written.
pub(crate) fn state_of_run(
    dir: &Path,
    pid: u32,
    start: u64,
) -> Option<(u64, (String, u64, String))> {
    let session = read_line(dir, SESSION_FILE)?;
    let since = session
        .strip_prefix(&format!("{pid} {start} "))?
        .trim()
        .parse()
        .ok()?;
    let line = read_line(dir, STATE_FILE)?;
    let mut w = line.split_whitespace();
    let state = (
        w.next()?.to_string(),
        w.next()?.parse().ok()?,
        w.next().unwrap_or_default().to_string(),
    );
    Some((since, state))
}

/// When the run named in `session` started, if that process still runs; `None` otherwise (or when the file is not exactly three
/// integers).
fn running_since(dir: &Path) -> Option<u64> {
    let line = read_line(dir, SESSION_FILE)?;
    let w = line
        .split_whitespace()
        .map(|v| v.parse::<u64>().ok())
        .collect::<Option<Vec<_>>>()?;
    let [pid, start, since] = w[..] else {
        return None;
    };
    (agora_platform::process_start_time(u32::try_from(pid).ok()?) == Some(start)).then_some(since)
}

/// How far behind the hub the copy was, from its files (F2403, agent-182's replication audit): the standby learns the hub's head only
/// at a welcome, so what the hub stored after it is never known here and the lag is only ever a lower bound.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Lag {
    /// The copy lacked at least `positions` of the head its last welcome named (learned at `head_at_ms`, the machine's clock); what
    /// the hub stored after that welcome is not known.
    AtLeast { positions: u64, head_at_ms: u64 },
    /// Not even that is known: no head, no run that was running all along since the head was learned (writes made while none ran are
    /// not in the copy and cannot be counted), or nothing committed since the head was learned.
    Unknown,
    /// ADR-0086 Amendment D: the copy lacked exactly `positions` of the hub's head at its last contact (learned at `head_at_ms`): the
    /// conversation that wrote the head agreed on `hub.replica.head.v1`, so the head came with every events frame it got. Exact up to
    /// the stream's latency; what the hub stored after the last contact is not in the copy (the seconds since it are shown).
    Known { positions: u64, head_at_ms: u64 },
}

/// The copy's [`Lag`]: [`Lag::Known`] when the conversation that wrote the head had it on the stream (`head_on_stream`, ADR-0086
/// Amendment D) and the run was running all along since, as below; otherwise known as a lower bound only when `running_since` (the run that was running when the takeover began, and since
/// when) started no later than the head was learned (that run heard every write after it, or kept dialling for it) and the copy committed
/// since then, or reached the head.
pub(crate) fn behind(
    head: Option<(u64, u64)>,
    acked: Option<(u64, u64)>,
    running_since: Option<u64>,
    head_on_stream: bool,
) -> Lag {
    let Some((head_pos, head_at)) = head else {
        return Lag::Unknown;
    };
    if running_since.is_none_or(|since| since > head_at) {
        return Lag::Unknown;
    }
    // ADR-0086 Amendment D: the head came with the events and the run that heard it was running all along since (agent-192's review:
    // without such a run the hub's writes after the last contact were never heard, and the interim stays), so at the last contact it
    // was the hub's head. What the copy acknowledged is at most what it committed, so the lag is never said smaller than it was.
    if head_on_stream {
        return Lag::Known {
            positions: head_pos.saturating_sub(acked.map_or(0, |(pos, _)| pos)),
            head_at_ms: head_at,
        };
    }
    let (pos, at) = acked.unwrap_or((0, 0));
    if pos >= head_pos {
        return Lag::AtLeast {
            positions: 0,
            head_at_ms: head_at,
        };
    }
    if at >= head_at {
        Lag::AtLeast {
            positions: head_pos - pos,
            head_at_ms: head_at,
        }
    } else {
        Lag::Unknown
    }
}

/// Marks the copy fenced off (`FENCED_FILE`) when `word` (a refusal's code or a problem's word) says the hub it followed stepped down
/// for a newer epoch, or follows an older epoch or another group than the copy's; anything else leaves it as it is. `Err` when the
/// mark could not be written: the caller then keeps the copy unpromotable until it is (agent-113's review: a missing mark must never
/// come from a failed write).
fn fence(dir: &Path, word: &str) -> std::io::Result<()> {
    if !fences(word) {
        return Ok(());
    }
    agora_platform::write_private(
        &dir.join(FENCED_FILE),
        format!("{word} {}\n", now_ms()).as_bytes(),
    )
}

/// Whether `word` fences the copy off.
fn fences(word: &str) -> bool {
    word == "older_epoch"
        || word == "other_group"
        || word == agora_protocol::ErrorCode::HubSuperseded.as_str()
}

/// Refusals that say nothing of the copy's group or epoch (agent-113's review): no grant in force now, too many dials.
const NEUTRAL_REFUSALS: [agora_protocol::ErrorCode; 2] = [
    agora_protocol::ErrorCode::HubStandbyNotAllowed,
    agora_protocol::ErrorCode::RateLimited,
];

/// Why the copy cannot be taken over from, as the sentence that says so; `None` when it can. An allow-list (agent-113's review): only
/// a copy whose standby last said it follows, dials, or was refused for a reason that says nothing of its group or epoch is taken over;
/// any other word, one this build does not know included, refuses.
fn unpromotable(f: &Files, dir: &Path) -> Option<&'static str> {
    if f.revoked.is_some() {
        return Some(key!("cli-takeover-standby-revoked"));
    }
    if f.withdrawn.is_some() || !dir.join(standby_copy::COPY_FILE).exists() {
        return Some(key!("cli-takeover-standby-no-copy"));
    }
    // Fenced off by the hub it followed, whatever it said since (a later `down` does not undo it).
    if let Some(why) = f.fenced.as_deref() {
        return Some(if why == "other_group" {
            key!("cli-takeover-standby-other-group")
        } else if why == "older_epoch" || why == agora_protocol::ErrorCode::HubSuperseded.as_str() {
            key!("cli-takeover-standby-newer")
        } else {
            key!("cli-takeover-standby-unsure")
        });
    }
    // A state file that is there but is not a state says nothing of the copy: not the same as none.
    if f.state_unreadable {
        return Some(key!("cli-takeover-standby-unsure"));
    }
    let (word, _, detail) = f.state.as_ref()?;
    let is = |c: agora_protocol::ErrorCode| detail == c.as_str();
    match word.as_str() {
        "following" | "connecting" | "down" | "no_link" => None,
        "refused" if NEUTRAL_REFUSALS.into_iter().any(is) => None,
        "refused" if is(agora_protocol::ErrorCode::HubStandbySchema) => {
            Some(key!("cli-takeover-standby-schema"))
        }
        // The hub stepped down for a newer epoch (or follows one the copy does not): someone took over already.
        "refused" if is(agora_protocol::ErrorCode::HubSuperseded) => {
            Some(key!("cli-takeover-standby-newer"))
        }
        "older_epoch" => Some(key!("cli-takeover-standby-newer")),
        "diverged" | "diverged_kept" => Some(key!("cli-takeover-standby-diverged")),
        "copy_unwritable" | "copy_unreadable" => Some(key!("cli-takeover-standby-broken")),
        "other_group" => Some(key!("cli-takeover-standby-other-group")),
        _ => Some(key!("cli-takeover-standby-unsure")),
    }
}

const STAGE: &str = ".takeover-";

fn reserved(path: &Path) -> bool {
    path.file_name().and_then(|s| s.to_str()).is_some_and(|s| {
        s.len() == STAGE.len() + 32
            && s.get(..STAGE.len())
                .is_some_and(|p| p.eq_ignore_ascii_case(STAGE))
            && s.as_bytes()[STAGE.len()..]
                .iter()
                .all(u8::is_ascii_hexdigit)
    })
}

/// A stopped attempt can contain a signed but unpublished record. Never start, import or take over from it.
pub(crate) fn scratch(path: &Path) -> bool {
    let staged = |p: &Path| p.ancestors().any(reserved);
    staged(path) || path.canonicalize().is_ok_and(|p| staged(&p))
}

/// Shared by the automatic preflight and manual preparation. Resolve an existing link to its
/// directory, but never treat a dangling link as a free name.
pub(crate) fn destination(dest: &Path) -> Result<Option<PathBuf>, Option<String>> {
    match std::fs::symlink_metadata(dest) {
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Ok(_) => {
            let target = dest.canonicalize().map_err(|_| None)?;
            if scratch(&target) || occupied(&target).unwrap_or(true) {
                return Err(None);
            }
            Ok(Some(target))
        }
        Err(e) => Err(Some(format!("{}: {e}", dest.display()))),
    }
}

/// The lock stays in place. Ignore only plain scratch directories. Never reuse any of them.
fn occupied(dir: &Path) -> std::io::Result<bool> {
    for entry in std::fs::read_dir(dir)? {
        let e = entry?;
        if e.file_name() != "hub.db.lock" && !(reserved(&e.path()) && e.file_type()?.is_dir()) {
            return Ok(true);
        }
    }
    Ok(false)
}

#[inline]
pub(crate) fn checkpoint(_step: &str) {
    #[cfg(debug_assertions)]
    if std::env::var("AGORA_TEST_TAKEOVER_STOP").as_deref() == Ok(_step) {
        std::process::exit(91);
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Install {
    Rename,
    Link,
    Copy,
}

impl Install {
    fn probe(dir: &Path) -> std::io::Result<Self> {
        let a = dir.join("probe");
        let b = dir.join("other");
        agora_platform::create_private_new(&a)?;
        let method = match agora_platform::rename_no_replace(&a, &b) {
            Ok(()) => Self::Rename,
            Err(e) if e.kind() == std::io::ErrorKind::Unsupported => {
                let method = if std::fs::hard_link(&a, &b).is_ok() {
                    Self::Link
                } else {
                    agora_platform::create_private_new(&b)?;
                    Self::Copy
                };
                std::fs::remove_file(a)?;
                method
            }
            Err(e) => return Err(e),
        };
        std::fs::remove_file(b)?;
        Ok(method)
    }
    fn put(self, src: &Path, dest: &Path) -> std::io::Result<()> {
        match self {
            Self::Rename => agora_platform::rename_no_replace(src, dest),
            Self::Link => std::fs::hard_link(src, dest),
            // With neither rename nor links a hard stop can leave a short hub.db at its final name.
            Self::Copy => {
                let mut from = std::fs::File::open(src)?;
                let mut to = agora_platform::create_private_new(dest)?;
                let result = std::io::copy(&mut from, &mut to).and_then(|_| to.sync_all());
                drop(to);
                if result.is_err() {
                    let _ = std::fs::remove_file(dest);
                }
                result
            }
        }
    }
}

/// A new private folder inside an existing destination (which may be a mount), beside an absent one.
pub(crate) struct Made {
    dir: PathBuf,
    id: Option<agora_platform::DirectoryIdentity>,
    created: Vec<PathBuf>,
    existing: Option<agora_platform::DirectoryIdentity>,
    install: Install,
}

impl Made {
    fn prepare(dest: &Path, say: &Say) -> Result<Made, Option<String>> {
        let failed = |e: std::io::Error| Some(format!("{}: {e}", dest.display()));
        let target = destination(dest)?;
        // The parent must be private before it holds an attempt's keys. Check it again at publication.
        if let Some(target) = target.as_deref() {
            agora_platform::restrict_to_owner(target).map_err(failed)?;
        }
        let existing = target
            .as_deref()
            .map(agora_platform::directory_identity)
            .transpose()
            .map_err(failed)?;
        let parent = target.as_deref().unwrap_or_else(|| {
            dest.parent()
                .filter(|p| !p.as_os_str().is_empty())
                .unwrap_or(Path::new("."))
        });
        let mut made = Made {
            dir: PathBuf::new(),
            id: None,
            created: Vec::new(),
            existing,
            install: Install::Rename,
        };
        let mut missing = Vec::new();
        for p in parent.ancestors().take_while(|p| !p.as_os_str().is_empty()) {
            if std::fs::symlink_metadata(p).is_ok() {
                break;
            }
            missing.push(p);
        }
        for p in missing.into_iter().rev() {
            agora_platform::create_private_dir_new(p).map_err(failed)?;
            made.created.push(p.to_owned());
        }
        if let Ok(entries) = std::fs::read_dir(parent) {
            for entry in entries
                .flatten()
                .filter(|e| reserved(&e.path()) && e.file_type().is_ok_and(|t| t.is_dir()))
                .take(3)
            {
                say.err(
                    key!("cli-takeover-scratch"),
                    &[("dir", entry.path().display().to_string().into())],
                );
            }
        }
        let name = crate::hubcli::random_token().ok_or_else(|| Some(dest.display().to_string()))?;
        let dir = parent.join(format!("{STAGE}{name}"));
        agora_platform::create_private_dir_new(&dir).map_err(failed)?;
        made.id = Some(agora_platform::directory_identity(&dir).map_err(failed)?);
        made.dir = dir;
        checkpoint("created");
        made.install = Install::probe(&made.dir).map_err(failed)?;
        Ok(made)
    }

    pub(crate) fn path(&self) -> &Path {
        &self.dir
    }

    pub(crate) fn check(&self, files: &[&str]) -> std::io::Result<()> {
        use std::{fs, io};
        if Some(agora_platform::directory_identity(&self.dir)?) != self.id {
            return Err(io::ErrorKind::InvalidData.into());
        }
        for e in fs::read_dir(&self.dir)? {
            let e = e?;
            if !e.file_type()?.is_file()
                || !(e.file_name() == "hub.db.lock" || files.iter().any(|f| e.file_name() == *f))
            {
                return Err(io::ErrorKind::InvalidData.into());
            }
        }
        for f in files {
            fs::OpenOptions::new()
                .write(true)
                .open(self.dir.join(f))?
                .sync_all()?;
        }
        agora_platform::sync_parent_dir(&self.dir.join("ca.key"));
        Ok(())
    }

    fn install_files(&self, dest: &Path, files: &[&str]) -> std::io::Result<()> {
        for (i, name) in files.iter().enumerate() {
            if let Err(e) = self.install.put(&self.dir.join(name), &dest.join(name)) {
                for prior in files[..i].iter().rev() {
                    let p = dest.join(prior);
                    if self.install == Install::Rename {
                        let _ = agora_platform::rename_no_replace(&p, &self.dir.join(prior));
                    } else {
                        let _ = std::fs::remove_file(p);
                    }
                }
                return Err(e);
            }
            checkpoint(name);
        }
        Ok(())
    }

    /// The closed database is last when an existing lock cannot move. Never overwrite another writer.
    pub(crate) fn publish(&mut self, dest: &Path, record: &str) -> std::io::Result<()> {
        use std::io;
        let files = ["ca.key", "ca.pem", record, "hub.db"];
        self.check(&files)?;
        checkpoint("publish");
        if self.existing.is_none() && self.install == Install::Rename {
            agora_platform::rename_no_replace(&self.dir, dest)?;
            self.id = None;
        } else {
            let dest = if let Some(id) = self.existing {
                let target = self.dir.parent().ok_or(io::ErrorKind::InvalidInput)?;
                if agora_platform::directory_identity(target)? != id
                    || dest.canonicalize()? != target
                {
                    return Err(io::ErrorKind::AlreadyExists.into());
                }
                agora_platform::restrict_to_owner(target)?;
                target
            } else {
                agora_platform::create_private_dir_new(dest)?;
                dest
            };
            let lock = agora_platform::open_lock_private(&dest.join("hub.db.lock"))?;
            lock.try_lock().map_err(io::Error::from)?;
            if occupied(dest)? {
                return Err(io::ErrorKind::AlreadyExists.into());
            }
            self.install_files(dest, &files)?;
            agora_platform::sync_parent_dir(&dest.join("hub.db"));
        }
        agora_platform::sync_parent_dir(dest);
        checkpoint("published");
        Ok(())
    }
}

impl Drop for Made {
    fn drop(&mut self) {
        if self.id.is_some() && agora_platform::directory_identity(&self.dir).ok() == self.id {
            let _ = std::fs::remove_dir_all(&self.dir);
        }
        for d in self.created.iter().rev() {
            let _ = std::fs::remove_dir(d);
        }
    }
}

/// `agora hub takeover --from-standby`: step 3's takeover from this machine's standby copy. The standby is stopped first (and must
/// stay stopped), its files read again, its copy exported (only what it committed, by the export's own allow-list) into a private folder
/// and checked from end to end before anything opens it; then step 3's takeover from that export. Done: the standby role ends here (this
/// machine is the hub now) and the copy is kept. Declined or failed: what this run made in the hub folder goes, and the standby starts
/// again when it was running: the machine is as it was.
pub fn take_over(say: &Say, o: &Opts) -> ExitCode {
    let h = crate::home();
    let dir = standby_dir();
    let refuse = |files: &Files| {
        let why = unpromotable(files, &dir)?;
        let state = files.state.as_ref().map_or(String::new(), |(w, _, _)| {
            agora_node::device_trust::shown(w, 32)
        });
        say.err(
            why,
            &[
                ("dir", dir.display().to_string().into()),
                ("state", state.into()),
            ],
        );
        Some(ExitCode::from(1))
    };
    if let Some(code) = refuse(&Files::read(&dir)) {
        return code;
    }
    // ADR-0086 Amendment E (t-3558 S6b): the takeover a won round started, never typed: unattended, with the old hub named, and with no
    // bound of its own on the lag (a won round's is none).
    let won = if o.auto_takeover {
        if !o.yes || o.old_hub.is_none() || o.accept_unknown_lag || o.max_behind_positions.is_some()
        {
            say.bad_arguments();
            return ExitCode::from(2);
        }
        match auto_ready(o, &dir) {
            Ok(w) => Some(w),
            Err("hub_dir") => {
                say.err(
                    key!("status-takeover-folder"),
                    &[(
                        "dir",
                        crate::hubcli::hub_dir(o).display().to_string().into(),
                    )],
                );
                return ExitCode::from(1);
            }
            Err(why) => {
                say.err(key!("cli-takeover-auto-refused"), &[("reason", why.into())]);
                return ExitCode::from(1);
            }
        }
    } else {
        None
    };
    let machine = crate::frontdoor::load(&h);
    let role = crate::frontdoor::Role::Standby;
    let was_running = crate::frontdoor::holder(&h, role).is_some();
    // Before the stop: the run that keeps the copy, and since when (agent-113's ruling: the lag is known only through a run that was
    // running when the takeover began).
    let since = if was_running {
        running_since(&dir)
    } else {
        None
    };
    if was_running {
        let mut stopped = ExitCode::SUCCESS;
        crate::frontdoor::stop_role(say, &h, machine.as_ref(), role, &mut stopped);
    }
    if crate::frontdoor::holder(&h, role).is_some() {
        say.err(key!("cli-takeover-standby-still-running"), &[]);
        return ExitCode::from(1);
    }
    let restart = |say: &Say| {
        if let Some(m) = machine.as_ref().filter(|m| was_running && m.has("standby")) {
            let _ = crate::frontdoor::ensure(say, &h, m, role, None);
        }
    };
    // Read again now that nothing writes them: a revocation, a withdrawal, a newer epoch or a divergence may have landed during the
    // stop.
    let files = Files::read(&dir);
    let head = read_head(&dir);
    if let Some(code) = refuse(&files) {
        restart(say);
        return code;
    }
    let hub_dir = crate::hubcli::hub_dir(o);
    let mut made = match Made::prepare(&hub_dir, say) {
        Ok(m) => m,
        Err(reason) => {
            match reason {
                None => say.err(
                    key!("cli-takeover-standby-hub-dir-used"),
                    &[("dir", hub_dir.display().to_string().into())],
                ),
                Some(reason) => {
                    say.err(key!("cli-standby-run-failed"), &[("reason", reason.into())])
                }
            }
            restart(say);
            return ExitCode::from(1);
        }
    };
    let export = made.dir.join("hub.db.from-standby");
    let exported = agora_hub::store::open_reader(&dir.join(standby_copy::COPY_FILE))
        .map_err(|e| e.to_string())
        .and_then(|reader| {
            agora_hub::store::export_from(&reader, &export).map_err(|e| e.to_string())
        });
    if let Err(reason) = exported {
        say.err(key!("cli-standby-run-failed"), &[("reason", reason.into())]);
        restart(say);
        return ExitCode::from(1);
    }
    checkpoint("export");
    let last_contact = files.acked.map(|(_, at)| at).max(head.map(|(_, at)| at));
    // The epoch an automatic takeover makes: the one after the record its round was won for.
    let auto_epoch = won.as_ref().map(|w| w.epoch.saturating_add(1));
    let facts = crate::takeovercmd::StandbyFacts {
        won,
        committed_pos: files.acked.map_or(0, |(pos, _)| pos),
        behind: behind(head, files.acked, since, head_on_stream(&dir)),
        heard_s: last_contact.map(|at| now_ms().saturating_sub(at) / 1000),
    };
    match crate::takeovercmd::take_over_from(
        say,
        o,
        &export,
        &crate::takeovercmd::Source::Standby(facts),
        Some(&mut made),
    ) {
        Ok(taken) => {
            drop(made);
            let mut machine = machine;
            // ADR-0086 Amendment F: asked before the standby role goes, so the settings are written once.
            let keep = auto_epoch.is_none() && crate::takeoverkeep::asked(say, &taken);
            if auto_epoch.is_none() && !keep {
                crate::takeoverkeep::say_done(say, &taken);
            }
            // This machine is the hub now: it keeps no standby copy any more (the last one stays, named). A role left registered or
            // listed would start the standby again against the old hub: said, with what is left to do.
            let mut left = false;
            if let Some(m) = machine.as_mut().filter(|m| m.has("standby")) {
                let mut code = ExitCode::SUCCESS;
                let removed = crate::servicecmd::remove_own_role(say, &h, m, role, &mut code);
                m.roles.retain(|r| r != "standby");
                left = removed == crate::servicecmd::Removed::Failed;
                // Kept here: saved below together with the hub role.
                if !keep || left {
                    left |= crate::frontdoor::save(&h, m).is_err();
                }
            }
            say.out(
                key!("cli-takeover-standby-done"),
                &[("dir", dir.display().to_string().into())],
            );
            if left {
                // Nothing more is set up beside a standby that may still start: how to run the hub by hand is said instead.
                if keep {
                    crate::takeoverkeep::say_done(say, &taken);
                }
                say.err(key!("cli-takeover-standby-role-left"), &[]);
                return ExitCode::from(1);
            }
            if keep {
                let code = crate::takeoverkeep::keep(say, o, machine, &taken);
                // Its settings could not be saved, so they still name the standby.
                if crate::frontdoor::load(&h).is_some_and(|m| m.has("standby")) {
                    say.err(key!("cli-takeover-standby-role-left"), &[]);
                }
                return code;
            }
            if let Some(epoch) = auto_epoch {
                if !serve_after_auto(say, o, &hub_dir, epoch) {
                    return ExitCode::from(1);
                }
            }
            ExitCode::SUCCESS
        }
        Err(code) => {
            restart(say);
            code
        }
    }
}

pub fn run(say: &Say, o: &Opts) -> ExitCode {
    crate::raise_open_files("standby");
    let dir = standby_dir();
    if let Err(e) = agora_platform::ensure_private_dir(&dir) {
        say.err(
            key!("cli-standby-run-failed"),
            &[("reason", format!("{}: {e}", dir.display()).into())],
        );
        return ExitCode::from(1);
    }
    // The run the role's lock covers (its supervisor took it before starting this run) is the one a takeover may count on; a run
    // started by hand beside it writes no session.
    let pid = std::process::id();
    let under_lock =
        crate::frontdoor::holder(&crate::home(), crate::frontdoor::Role::Standby).is_some();
    if let Some(start) = agora_platform::process_start_time(pid).filter(|_| under_lock) {
        let _ = agora_platform::write_private(
            &dir.join(SESSION_FILE),
            format!("{pid} {start} {}\n", now_ms()).as_bytes(),
        );
    }
    let _ = agora_platform::catch_stop_requests();
    let data = o.data.clone().unwrap_or_else(|| crate::home().join("data"));
    let socket = crate::socket_path(o);
    let rt = match tokio::runtime::Builder::new_multi_thread()
        .worker_threads(2)
        .enable_all()
        .build()
    {
        Ok(rt) => rt,
        Err(e) => {
            say.err(
                key!("cli-standby-run-failed"),
                &[("reason", e.to_string().into())],
            );
            return ExitCode::from(1);
        }
    };
    say.out(
        key!("cli-standby-run-start"),
        &[("dir", dir.display().to_string().into())],
    );
    let hub_dir = crate::hubcli::hub_dir(o);
    // t-15525: said before the copy is opened. Opening it may move it to this release's store version, which takes as long as the copy is
    // big; from here on no supervisor ends this run for being slow, and none goes back to a program that could not read the result.
    let started = crate::home().join("run");
    crate::supervise::say_started(move || {
        crate::standbymove::write_started(&started, env!("CARGO_PKG_VERSION"), std::process::id())
    });
    rt.block_on(follow_forever(say, &dir, &data, &socket, &hub_dir));
    rt.shutdown_timeout(Duration::from_secs(2));
    ExitCode::SUCCESS
}

/// [`follow_forever`]'s mark for "no frame from the hub yet".
const NOT_HEARD: u64 = u64::MAX;

/// Monotonic ms since `base`, never [`NOT_HEARD`]. With `--features test-seams` and `AGORA_TEST_CLOCK_SCALE=N` (a whole number, 2 to
/// 1000), time counts N times faster, so a drill's 90 s of silence is seconds ([`seams`]); every reading of it (the stamp of a frame, the
/// silence measured from it, the silence watch) goes through here, so they agree.
fn mono_ms(base: Instant) -> u64 {
    let ms = u64::try_from(base.elapsed().as_millis()).unwrap_or(u64::MAX);
    ms.saturating_mul(seams::clock_scale()).min(NOT_HEARD - 1)
}

/// The takeover drills' seams (t-6793): built into a program only with `--features test-seams`. Without it there is no variable read
/// here at all: [`vote_port`] is the discovery port and [`clock_scale`] is 1.
mod seams {
    #[cfg(feature = "test-seams")]
    pub(super) fn clock_scale() -> u64 {
        scale_of(std::env::var("AGORA_TEST_CLOCK_SCALE").ok().as_deref())
    }
    /// A whole number from 2 to 1000, else 1.
    #[cfg(feature = "test-seams")]
    pub(super) fn scale_of(v: Option<&str>) -> u64 {
        v.and_then(|v| v.parse::<u64>().ok())
            .filter(|n| (2..=1000).contains(n))
            .unwrap_or(1)
    }
    #[cfg(not(feature = "test-seams"))]
    pub(super) const fn clock_scale() -> u64 {
        1
    }

    /// The UDP port votes are answered and asked on: 7446, or `AGORA_VOTE_PORT` in a program built for the drills.
    #[cfg(feature = "test-seams")]
    pub(super) fn vote_port() -> u16 {
        port_of(std::env::var("AGORA_VOTE_PORT").ok().as_deref())
    }
    #[cfg(feature = "test-seams")]
    pub(super) fn port_of(v: Option<&str>) -> u16 {
        v.and_then(|v| v.parse::<u16>().ok())
            .filter(|p| *p != 0)
            .unwrap_or(agora_hub::discovery::DISCOVERY_PORT)
    }
    #[cfg(not(feature = "test-seams"))]
    pub(super) const fn vote_port() -> u16 {
        agora_hub::discovery::DISCOVERY_PORT
    }

    /// The ports a candidate's requests go to on this host's loopback (`AGORA_VOTE_PEERS=7101,7102`), in place of the LAN: machines of
    /// one host cannot all be on 7446. `None` without the feature or the variable: the LAN, as always.
    #[cfg(feature = "test-seams")]
    pub(super) fn vote_peers() -> Option<Vec<u16>> {
        peers_of(std::env::var("AGORA_VOTE_PEERS").ok().as_deref())
    }
    #[cfg(feature = "test-seams")]
    pub(super) fn peers_of(v: Option<&str>) -> Option<Vec<u16>> {
        let list: Vec<u16> = v?
            .split(',')
            .filter_map(|p| p.trim().parse().ok())
            .collect();
        (!list.is_empty()).then_some(list)
    }
    #[cfg(not(feature = "test-seams"))]
    pub(super) const fn vote_peers() -> Option<Vec<u16>> {
        None
    }
}

/// A task that ends with the value holding it.
struct AbortOnDrop(tokio::task::JoinHandle<()>);

impl Drop for AbortOnDrop {
    fn drop(&mut self) {
        self.0.abort();
    }
}

/// ADR-0086 Amendment E (t-3558 S5a): the vote book, `<epoch> <candidate>` per line, written durably before a first vote leaves.
pub const VOTES_FILE: &str = "votes";
/// How often the vote listener reads its facts again (and opens or closes its sockets).
const VOTE_SYNC: Duration = Duration::from_secs(5);

/// ADR-0086 Amendment E (t-3558 S5a): what this machine's vote rests on, read again every [`VOTE_SYNC`]: the record its node follows,
/// its takeover part checked against the owner's devices this node trusts (never the hub's word), this machine's certificate and the
/// hub it follows. `None` without a record with a takeover part (checked first, so a standby without one reads nothing else), a link,
/// or a part that names this machine.
fn vote_facts(data: &Path, socket: &Path) -> Option<agora_hub::vote_answer::Facts> {
    let record =
        agora_node::hub_record::read(data).filter(agora_hub::hub_record::has_takeover_part)?;
    let (node_id, link) = crate::hubcli::load_link(socket.to_path_buf()).ok()??;
    vote_facts_of(
        &record,
        &node_id,
        &link.cert_pem,
        &data.join(agora_node::approvals::TRUSTED_DEVICES_FILE),
        now_ms(),
    )
}

/// [`vote_facts`] from what it read: the kept `record`, this machine's `node_id` and certificate, and the node's trusted-devices file.
fn vote_facts_of(
    record: &v1::HubRecord,
    node_id: &str,
    cert_pem: &str,
    trusted_devices: &Path,
    now_ms: u64,
) -> Option<agora_hub::vote_answer::Facts> {
    let devices = agora_node::device_trust::DeviceTrust::new(node_id, trusted_devices);
    let signer = devices.owner_signer(&record.signer_device_id, now_ms).ok();
    let part = agora_hub::hub_record::takeover_part(record, signer.as_deref())?;
    Some(agora_hub::vote_answer::Facts {
        group_id: record.group_id.clone(),
        ca_pem: record.ca_cert_pem.clone(),
        node_id: node_id.to_string(),
        cert_der: agora_hub::vote_answer::pem_der(cert_pem)?,
        hub: agora_core::ids::NodeId::new(&record.takeover_hub_node_id),
        epoch: record.epoch,
        record_hash: agora_hub::hub_record::takeover_hash(record),
        part,
    })
}

/// This machine's node key's ES256 signature of `bytes`, read from the link at the moment it signs.
fn node_sign(socket: &Path, bytes: &[u8]) -> Option<Vec<u8>> {
    let (_, link) = crate::hubcli::load_link(socket.to_path_buf()).ok()??;
    sign_with(&link.key_pem, bytes)
}

/// The ES256 signature of `bytes` with the PKCS#8 P-256 key in `key_pem` (a node's `key.pem`, as `agora join` and a renewal make it).
fn sign_with(key_pem: &str, bytes: &[u8]) -> Option<Vec<u8>> {
    use ring::signature::{EcdsaKeyPair, ECDSA_P256_SHA256_FIXED_SIGNING};
    let rng = ring::rand::SystemRandom::new();
    let key = EcdsaKeyPair::from_pkcs8(
        &ECDSA_P256_SHA256_FIXED_SIGNING,
        &agora_hub::vote_answer::pem_der(key_pem)?,
        &rng,
    )
    .ok()?;
    Some(key.sign(&rng, bytes).ok()?.as_ref().to_vec())
}

fn vote_log(line: &str) {
    eprintln!("{line}");
}

/// How long this machine's standby has not heard its hub, in monotonic ms (since the run's start before the first frame).
fn silent_for(base: Instant, heard_at: &AtomicU64) -> u64 {
    let now = mono_ms(base);
    match heard_at.load(Ordering::SeqCst) {
        NOT_HEARD => now,
        at => now.saturating_sub(at),
    }
}

/// ADR-0086 Amendment E (t-3558 S5a): this machine's vote listener on 7446 (`agora_hub::vote_answer`), shared by its answers to other
/// candidates and by its own candidacy (S6a), which keeps its own vote in the same book.
fn vote_listener(
    dir: &Path,
    data: &Path,
    socket: &Path,
    base: Instant,
    heard_at: Arc<AtomicU64>,
) -> Arc<agora_hub::vote_answer::Listener> {
    let facts = (data.to_path_buf(), socket.to_path_buf());
    let sign_socket = socket.to_path_buf();
    let copy = dir.join(standby_copy::COPY_FILE);
    agora_hub::vote_answer::Listener::new(agora_hub::vote_answer::Config {
        port: seams::vote_port(),
        bind: std::net::Ipv4Addr::UNSPECIFIED,
        ipv6: Some(crate::hubcli::discovery_ipv6()),
        facts: Box::new(move || vote_facts(&facts.0, &facts.1)),
        silent_for_ms: Box::new(move || silent_for(base, &heard_at)),
        enrolled: Box::new(move |serial: &str, node: &str, key: &[u8; 32]| {
            agora_hub::vote_answer::copy_holds(&copy, serial, node, key)
        }),
        sign: Box::new(move |bytes: &[u8]| node_sign(&sign_socket, bytes)),
        book: dir.join(VOTES_FILE),
        write: agora_platform::write_private_durable,
        log: vote_log,
    })
}

/// ADR-0086 Amendment E (t-3558 S5a): this machine's answers to candidates' vote requests on 7446, with its sockets open only while it
/// is listed in a takeover part in force. A port it cannot bind or a book it cannot read is said once.
async fn listen_for_votes(listener: Arc<agora_hub::vote_answer::Listener>) {
    let mut said = false;
    loop {
        let l = Arc::clone(&listener);
        match tokio::task::spawn_blocking(move || l.sync()).await {
            Ok(Err(e)) if !said => {
                said = true;
                vote_log(&format!("standby: cannot listen for vote requests: {e}"));
            }
            Ok(Ok(())) => said = false,
            _ => {}
        }
        tokio::time::sleep(VOTE_SYNC).await;
    }
}

/// The copy's side of the takeover's refusals, kept while the copy is as it was when it was looked at (the hub is silent while a
/// candidate asks, so the copy does not change): what it was looked at under, and what it came to.
type CopyLook = Option<(String, Result<crate::takeovercmd::CopyLooked, &'static str>)>;

/// What the takeover's checks read now, for [`CopyLook`]: the copy's acknowledged position and head, and the size and time of the
/// copy and of each file they read (the node's trusted devices and kept record, the terminal key, the link), and the hub folder's.
fn look_key(look: &crate::takeovercmd::AutoLook<'_>) -> String {
    let stamp = |p: &Path| {
        std::fs::metadata(p)
            .ok()
            .map(|m| (m.len(), m.modified().ok()))
    };
    let dir = look.standby_dir;
    let files = [
        dir.join(standby_copy::COPY_FILE),
        look.data.join(agora_node::approvals::TRUSTED_DEVICES_FILE),
        // The owner's mark is kept beside that file, not in it: confirming a device as the owner's changes this one alone.
        agora_node::device_trust::owners_path(
            &look.data.join(agora_node::approvals::TRUSTED_DEVICES_FILE),
        ),
        look.data.join(agora_node::hub_record::FILE),
        look.device_key.to_path_buf(),
        look.link_dir.join("node-id"),
        look.link_dir.join("ca.pem"),
        look.link_dir.join("url"),
        look.hub_dir.to_path_buf(),
    ];
    // t-6190: a folder emptied within one tick of the file system's clock keeps its size and time, so whether the hub folder holds
    // anything is read each time, never inferred from its stamp.
    let hub_holds = occupied(look.hub_dir);
    format!(
        "{:?} {:?} {:?} {:?}",
        read_line(dir, ACKED_FILE),
        read_line(dir, standby_copy::HEAD_FILE),
        files.iter().map(|f| stamp(f)).collect::<Vec<_>>(),
        hub_holds.map_err(|e| e.kind()),
    )
}

/// ADR-0086 Amendment E (t-3558 S6a, agent-224's answer 2): whether the takeover this machine would run once it won a vote passes
/// every refusal that can be known before it runs, since the votes of an epoch are given once and must not be spent on a takeover that
/// would refuse. Here: a copy a takeover takes (not revoked, withdrawn, fenced, diverged or unsure) and its lag known and none at the
/// last contact (the unattended takeover's own bound); then the takeover's own checks (`takeovercmd::auto_refusal`): a hub folder
/// absent or empty, the terminal key `look.device_key` one of the owner's devices both the node and the copy hold, the copy's record
/// there, of this machine's group, not older than the record its node keeps, and the old hub's addresses silent; and first of all a
/// takeover started from here able to outlive the stop of the standby's login service (`look.scoped`, S6b), as one that cannot is
/// refused ("scope") only after its round is won. `Err` names which, for the log. What only the takeover can know (its new CA, its
/// certificate's names) is not checked.
fn could_take_over(
    look: &crate::takeovercmd::AutoLook<'_>,
    cache: &mut CopyLook,
) -> Result<(), &'static str> {
    if !look.scoped {
        return Err("scope");
    }
    let dir = look.standby_dir;
    let files = Files::read(dir);
    if unpromotable(&files, dir).is_some() {
        return Err("copy");
    }
    let lag = behind(
        read_head(dir),
        files.acked,
        running_since(dir),
        head_on_stream(dir),
    );
    if !matches!(lag, Lag::Known { positions: 0, .. }) {
        // Waiting for the copy cannot make an occupied destination usable.
        destination(look.hub_dir).map_err(|_| "hub_dir")?;
        return Err("lag");
    }
    let key = look_key(look);
    if cache.as_ref().is_none_or(|(k, _)| *k != key) {
        *cache = Some((key, crate::takeovercmd::auto_refusal_copy(look)));
    }
    match cache
        .as_ref()
        .map(|(_, c)| crate::takeovercmd::auto_refusal(c, look.names))
    {
        Some(Some(why)) => Err(why),
        _ => Ok(()),
    }
}

/// Log lines of the candidate, each kind at most once a minute.
struct CandidateLog {
    last: Option<(String, Instant)>,
}

impl CandidateLog {
    fn say(&mut self, kind: &str, line: &str) {
        let again = self
            .last
            .as_ref()
            .is_some_and(|(k, at)| k == kind && at.elapsed() < Duration::from_secs(60));
        if !again {
            vote_log(line);
            self.last = Some((kind.to_string(), Instant::now()));
        }
    }
}

/// What one look of the candidate came to.
#[derive(Debug, PartialEq, Eq)]
enum Step {
    /// Nothing to do: not listed as a candidate of a part in force, its wait not over, the copy fenced, a round too recent, or this
    /// epoch already won.
    Idle,
    /// Amendment E lets it ask, but the takeover would refuse (the word): no vote is asked, its own included.
    Refused(&'static str),
    /// A round ran.
    Ran(Result<agora_hub::vote_ask::Round, agora_hub::vote_ask::NotRun>),
}

/// The candidate's state between its looks.
#[derive(Default)]
struct Candidacy {
    last_round: Option<Instant>,
    won: Option<u64>,
    copy: CopyLook,
}

impl Candidacy {
    /// ADR-0086 Amendment E (t-3558 S6a): one look, in this order: Amendment E lets it ask (`may_ask`: a candidate of the part in force
    /// the listener keeps, the copy not fenced, silent for its wait), the last round at least [`agora_hub::vote_ask::ROUND_EVERY`]
    /// ago, the takeover it would run passes its refusals ([`could_take_over`]); only then a round (its own vote, the requests, the
    /// count). Blocking: the round waits for its answers.
    #[allow(clippy::too_many_arguments)]
    fn step(
        &mut self,
        listener: &agora_hub::vote_answer::Listener,
        look: &crate::takeovercmd::AutoLook<'_>,
        standing: agora_core::auto_takeover::Standing,
        targets: &dyn Fn() -> agora_hub::vote_ask::Targets,
        enrolled: &dyn Fn(&str, &str, &[u8; 32]) -> bool,
        sign: &dyn Fn(&[u8]) -> Option<Vec<u8>>,
        wait: Duration,
    ) -> Step {
        let Some(facts) = listener.facts() else {
            return Step::Idle;
        };
        let me = agora_core::ids::NodeId::new(&facts.node_id);
        if self.won == Some(facts.epoch)
            || !agora_core::auto_takeover::may_ask(&facts.part, &facts.hub, &me, now_ms(), standing)
            || self
                .last_round
                .is_some_and(|at| at.elapsed() < agora_hub::vote_ask::ROUND_EVERY)
        {
            return Step::Idle;
        }
        if let Err(why) = could_take_over(look, &mut self.copy) {
            return Step::Refused(why);
        }
        self.last_round = Some(Instant::now());
        let r = agora_hub::vote_ask::round(listener, &targets(), enrolled, sign, wait);
        if let Ok(won) = r.as_ref() {
            if won.reached() {
                self.won = Some(won.epoch);
            }
        }
        Step::Ran(r)
    }
}

/// `<standby dir>/auto-takeover` (ADR-0086 Amendment E, t-3558 S6b): what a won round leaves for the takeover it starts, which takes it
/// once ([`take_won`]) and goes ahead only when it is fresh ([`WON_FRESH_MS`]) and of the copy and record it would take over from.
pub(crate) const WON_FILE: &str = "auto-takeover";
/// How old a won round may be when its takeover reads it: the votes were for a silence seen then.
pub(crate) const WON_FRESH_MS: u64 = 30_000;
/// The largest the file may be: a few lines and the voters' names.
const WON_MAX_BYTES: u64 = 16 * 1024;

/// A round this machine won: the epoch of the record its votes were for and that record's takeover hash, this machine, its voters
/// (itself among them) and when.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Won {
    pub epoch: u64,
    pub record_hash: String,
    pub candidate: String,
    pub voters: Vec<String>,
    pub at_ms: u64,
}

impl Won {
    fn render(&self) -> String {
        format!(
            "epoch {}\nrecord {}\ncandidate {}\nvoters {}\nat {}\n",
            self.epoch,
            self.record_hash,
            self.candidate,
            self.voters.join(" "),
            self.at_ms
        )
    }

    fn parse(text: &str) -> Option<Self> {
        let mut lines = text.lines();
        let mut field = |name: &str| {
            lines
                .next()
                .and_then(|l| l.strip_prefix(name))
                .and_then(|l| l.strip_prefix(' '))
                .map(str::to_string)
        };
        let epoch = field("epoch")?.parse().ok()?;
        let record_hash = field("record")?;
        let candidate = field("candidate")?;
        let voters: Vec<String> = field("voters")?.split(' ').map(str::to_string).collect();
        let at_ms = field("at")?.parse().ok()?;
        let word =
            |w: &str| !w.is_empty() && !w.chars().any(|c| c.is_whitespace() || c.is_control());
        (word(&record_hash)
            && word(&candidate)
            && voters.iter().all(|v| word(v))
            && lines.next().is_none())
        .then_some(Won {
            epoch,
            record_hash,
            candidate,
            voters,
            at_ms,
        })
    }

    /// Whether the takeover may start on it: at most [`WON_FRESH_MS`] old (and not from the future), and [`Won::is_for`].
    pub(crate) fn holds(
        &self,
        me: &str,
        record: &agora_protocol::v1::HubRecord,
        now_ms: u64,
    ) -> bool {
        now_ms >= self.at_ms && now_ms - self.at_ms <= WON_FRESH_MS && self.is_for(me, record)
    }

    /// Won by this machine (among its own voters) for `record`, the one the copy holds: its epoch and takeover hash.
    pub(crate) fn is_for(&self, me: &str, record: &agora_protocol::v1::HubRecord) -> bool {
        self.candidate == me
            && self.epoch == record.epoch
            && self.record_hash == agora_hub::hub_record::takeover_hash(record)
            && self.voters.iter().any(|v| v == me)
    }
}

/// ADR-0086 Amendment E (t-3558 S6b): the takeover a won round started, checked while the standby still runs, since stopped and
/// started again it would not know its lag for the rest of the outage, so a takeover that refused after the stop could never be tried
/// again: the round's own file, taken once, fresh, for this machine and the record the copy holds; every refusal the candidate checked
/// ([`could_take_over`]) once more; and the old hub named as the copy's record names it. `Err` names which, for the log.
fn auto_ready(o: &Opts, dir: &Path) -> Result<Won, &'static str> {
    let won = take_won(dir).ok_or("round")?;
    let data = o.data.clone().unwrap_or_else(|| crate::home().join("data"));
    let hub_dir = crate::hubcli::hub_dir(o);
    let (device_key, link_dir) = (
        crate::home().join("tui-device.p8"),
        crate::hubcli::link_dir(),
    );
    let look = crate::takeovercmd::AutoLook {
        standby_dir: dir,
        data: &data,
        hub_dir: &hub_dir,
        device_key: &device_key,
        link_dir: &link_dir,
        names: &o.names,
        scoped: true,
    };
    let mut cache: CopyLook = None;
    could_take_over(&look, &mut cache)?;
    let Some((_, Ok(copy))) = cache else {
        return Err("copy");
    };
    let me = std::fs::read_to_string(link_dir.join("node-id")).map_err(|_| "other_group")?;
    if !won.holds(me.trim(), &copy.before, now_ms()) {
        return Err("round");
    }
    if o.old_hub.as_deref() != Some(copy.before.hub_name.as_str()) {
        return Err("old_hub");
    }
    if o.listen != crate::takeovercmd::auto_listen(&copy.before).map(|a| a.to_string()) {
        return Err("listen");
    }
    Ok(won)
}

/// ADR-0086 Amendment E (t-3558 S6b): starts the takeover a won round leads to, `agora hub takeover --from-standby --yes --old-hub NAME
/// --auto --listen ADDR [--name N]...`, outside this run: it stops this run's role, and under a login service a stop ends every process
/// of that service, so it runs in a scope of its own where the system has them ([`agora_platform::in_own_scope`]), detached from this
/// process; refused where it would not outlive the stop ([`agora_platform::detached_outlives_service`]). Its output goes to
/// `<Agora folder>/logs/takeover-auto.log`. Its process id, or what stopped it.
fn start_takeover(won: &Won, args: Vec<String>) -> Result<u32, &'static str> {
    if !agora_platform::detached_outlives_service() {
        return Err("scope");
    }
    let exe = agora_platform::own_program().map_err(|_| "start")?;
    let argv: Vec<String> = std::iter::once(exe.to_string_lossy().into_owned())
        .chain(args)
        .collect();
    let argv = agora_platform::in_own_scope(
        argv,
        &format!("agora-takeover-{}-{}", std::process::id(), won.at_ms),
    );
    let (program, args) = argv.split_first().ok_or("start")?;
    let logs = crate::home().join("logs");
    agora_platform::ensure_private_dir(&logs).map_err(|_| "start")?;
    let mut cmd = std::process::Command::new(program);
    cmd.args(args);
    agora_platform::spawn_detached(&mut cmd, &logs.join("takeover-auto.log"))
        .map(|d| d.pid)
        .map_err(|_| "start")
}

/// The command line of the takeover a won round starts, after the program: with the candidate's own node and hub folders, so it checks
/// what the candidate checked.
fn takeover_args(
    old_hub: &str,
    listen: &str,
    names: &[String],
    data: &Path,
    hub_dir: &Path,
) -> Vec<String> {
    let mut args: Vec<String> = [
        "hub",
        "takeover",
        "--from-standby",
        "--yes",
        "--old-hub",
        old_hub,
        "--auto",
        "--listen",
        listen,
    ]
    .iter()
    .map(|a| a.to_string())
    .collect();
    for n in names {
        args.push("--name".into());
        args.push(n.clone());
    }
    for (flag, path) in [("--data", data), ("--hub-dir", hub_dir)] {
        args.push(flag.into());
        args.push(path.display().to_string());
    }
    args
}

/// ADR-0086 Amendment E (t-3558 S6b): after an automatic takeover nobody is there to start the hub or to follow it, so: this machine's
/// roles name the hub, on the takeover's listen and folder; the hub starts as the machine's other roles do (its login service when it
/// has them, else under its own supervisor); and this machine's node follows the new record ([`crate::takeoverkeep::serve`]). Each step
/// that fails is said and audited (`hub.takeover_auto_after[step=…]`); the record stays, since nothing can undo it. `false` when one
/// failed.
fn serve_after_auto(say: &Say, o: &Opts, hub_dir: &Path, epoch: u64) -> bool {
    let h = crate::home();
    let mut m = crate::frontdoor::load(&h).unwrap_or_else(|| crate::frontdoor::Machine::joined(&h));
    if !m.has("hub") {
        m.roles.push("hub".into());
    }
    m.hub_listen = o.listen.clone().unwrap_or_default();
    m.hub_dir = hub_dir.to_path_buf();
    let failed = crate::takeoverkeep::serve(
        say,
        &crate::takeoverkeep::Serve {
            home: &h,
            machine: &m,
            record: &hub_dir.join(format!("hub-record-epoch{epoch}.bin")),
            data: o.data.clone(),
            service: crate::servicecmd::any_registered(),
        },
    );
    if failed.is_empty() {
        return true;
    }
    let store = agora_hub::store::SqliteStore::open(&hub_dir.join("hub.db")).ok();
    let rows = failed
        .iter()
        .map(|step| format!("hub.takeover_auto_after[step={step}]"))
        .collect();
    let unlogged = crate::takeovercmd::unlogged(store.as_ref(), rows, "", "failed");
    crate::takeovercmd::warn_unlogged(say, unlogged);
    say.err(
        key!("cli-takeover-auto-after-failed"),
        &[("steps", failed.join(", ").into())],
    );
    false
}

/// Left by the round's winner, private and durable, before it starts the takeover.
pub(crate) fn write_won(dir: &Path, won: &Won) -> std::io::Result<()> {
    agora_platform::write_private_durable(&dir.join(WON_FILE), won.render().as_bytes())
}

/// The won round, read once: never through a link, only a regular file of this user's that no other can write, and removed as it is
/// read, whatever it holds. `None` when there is none, or it cannot be read or understood.
pub(crate) fn take_won(dir: &Path) -> Option<Won> {
    use std::io::Read;
    let path = dir.join(WON_FILE);
    let file = agora_platform::open_read_no_follow(&path);
    let _ = std::fs::remove_file(&path);
    let file = file.ok()?;
    let meta = file.metadata().ok()?;
    if !meta.is_file() || agora_platform::others_can_write(&meta) || meta.len() > WON_MAX_BYTES {
        return None;
    }
    let mut text = String::new();
    file.take(WON_MAX_BYTES.saturating_add(1))
        .read_to_string(&mut text)
        .ok()?;
    Won::parse(&text)
}

impl Candidacy {
    /// ADR-0086 Amendment E (t-3558 S6b): a won round leads to its takeover: the round's file left ([`write_won`]), then the takeover
    /// started outside this run ([`start_takeover`]), which stops this run. Once only: the round stays won for this run whatever comes of
    /// it, and a run started again after a takeover that refused does not know its lag for the rest of the outage. Its process id, or
    /// what stopped it.
    fn start(
        &self,
        look: &crate::takeovercmd::AutoLook<'_>,
        round: &agora_hub::vote_ask::Round,
        facts: &agora_hub::vote_answer::Facts,
    ) -> Result<u32, &'static str> {
        let dir = look.standby_dir;
        let Some((_, Ok(copy))) = &self.copy else {
            return Err("copy");
        };
        let listen = crate::takeovercmd::auto_listen(&copy.before).ok_or("listen")?;
        let won = Won {
            epoch: facts.epoch,
            record_hash: facts.record_hash.clone(),
            candidate: facts.node_id.clone(),
            voters: round.voters.clone(),
            at_ms: now_ms(),
        };
        write_won(dir, &won).map_err(|_| "round")?;
        let args = takeover_args(
            &copy.before.hub_name,
            &listen.to_string(),
            look.names,
            look.data,
            look.hub_dir,
        );
        let started = start_takeover(&won, args);
        if started.is_err() {
            // Nothing will take it: it goes, so no later takeover finds it.
            let _ = std::fs::remove_file(dir.join(WON_FILE));
        }
        started
    }
}

/// ADR-0086 Amendment E (t-3558 S6a): this machine as a candidate, a [`Candidacy::step`] every [`VOTE_SYNC`], each kind of line logged
/// at most once a minute. Inert until S6b: a won round is logged, and nothing is taken over.
async fn ask_for_votes(
    listener: Arc<agora_hub::vote_answer::Listener>,
    dir: PathBuf,
    data: PathBuf,
    socket: PathBuf,
    hub_dir: PathBuf,
    base: Instant,
    heard_at: Arc<AtomicU64>,
) {
    use agora_hub::vote_ask::{NotRun, ANSWER_WAIT};
    let mut log = CandidateLog { last: None };
    // Whether a takeover started later can run in a scope of its own is checked now, off this task, long before a round can be won.
    agora_platform::prepare_own_scopes();
    let scoped = agora_platform::detached_outlives_service();
    let mut candidacy = Some(Candidacy::default());
    loop {
        tokio::time::sleep(VOTE_SYNC).await;
        let Some(mut c) = candidacy.take() else {
            return;
        };
        let standing = agora_core::auto_takeover::Standing {
            silent_for_ms: silent_for(base, &heard_at),
            fenced: Files::read(&dir).fenced.is_some(),
        };
        let (l, dir, data, socket, hub_dir) = (
            Arc::clone(&listener),
            dir.clone(),
            data.clone(),
            socket.clone(),
            hub_dir.clone(),
        );
        let looked = tokio::task::spawn_blocking(move || {
            let (device_key, link_dir) = (
                crate::home().join("tui-device.p8"),
                crate::hubcli::link_dir(),
            );
            let names = crate::frontdoor::load(&crate::home())
                .map(|m| m.hub_names)
                .unwrap_or_default();
            let look = crate::takeovercmd::AutoLook {
                standby_dir: &dir,
                data: &data,
                hub_dir: &hub_dir,
                device_key: &device_key,
                link_dir: &link_dir,
                names: &names,
                scoped,
            };
            let copy = dir.join(standby_copy::COPY_FILE);
            let step = c.step(
                &l,
                &look,
                standing,
                &|| targets(&dir),
                &|serial: &str, node: &str, key: &[u8; 32]| {
                    agora_hub::vote_answer::copy_holds(&copy, serial, node, key)
                },
                &|bytes: &[u8]| node_sign(&socket, bytes),
                ANSWER_WAIT,
            );
            let facts = l.facts();
            let started = match (&step, facts.as_deref()) {
                (Step::Ran(Ok(r)), Some(f)) if r.reached() => Some(c.start(&look, r, f)),
                _ => None,
            };
            (c, step, facts.map(|f| f.epoch), started)
        })
        .await;
        let Ok((c, step, epoch, started)) = looked else {
            return;
        };
        candidacy = Some(c);
        let epoch = epoch.unwrap_or(0);
        match step {
            Step::Idle => {}
            Step::Refused(why) => log.say(
                why,
                &format!(
                    "standby: may ask for votes to take over epoch {epoch}, but its takeover would refuse ({why}): not asking"
                ),
            ),
            Step::Ran(Ok(r)) if r.reached() => {
                vote_log(&format!(
                    "standby: {} of {} voted for this machine to take over epoch {} ({})",
                    r.granted,
                    r.needed,
                    r.epoch,
                    r.voters.join(", ")
                ));
                match started {
                    Some(Ok(pid)) => vote_log(&format!(
                        "standby: started the takeover of epoch {} (process {pid}); it stops this run",
                        r.epoch
                    )),
                    Some(Err(why)) => vote_log(&format!(
                        "standby: could not start the takeover of epoch {} ({why}); not asking again in this run",
                        r.epoch
                    )),
                    None => {}
                }
            }
            Step::Ran(Ok(r)) => {
                let refused: Vec<String> =
                    r.refused.iter().map(|(v, c)| format!("{v}: {c}")).collect();
                log.say(
                    "short",
                    &format!(
                        "standby: {} of {} votes to take over epoch {} (refused: {})",
                        r.granted,
                        r.needed,
                        r.epoch,
                        refused.join(", ")
                    ),
                );
            }
            Step::Ran(Err(NotRun::OwnVote)) => log.say(
                "own_vote",
                &format!(
                    "standby: not asking for votes at epoch {epoch}: its own vote is not for itself"
                ),
            ),
            Step::Ran(Err(NotRun::NotCandidate)) => {}
        }
    }
}

/// Where a candidate's round asks: the LAN as `AGORA-FIND1` reaches it (IPv4 limited and directed broadcast from each interface, the
/// IPv6 group on each interface), and (t-3558) each machine at the address the hub last saw it at (`dir`: the standby's folder), on 7446.
fn targets(dir: &Path) -> agora_hub::vote_ask::Targets {
    if let Some(ports) = seams::vote_peers() {
        let lo = std::net::Ipv4Addr::LOCALHOST;
        return agora_hub::vote_ask::Targets {
            v4: vec![(
                lo,
                ports
                    .into_iter()
                    .map(|p| std::net::SocketAddr::from((lo, p)))
                    .collect(),
            )],
            v6: Vec::new(),
            port: seams::vote_port(),
            direct: Vec::new(),
        };
    }
    let list = agora_platform::interface_addresses().unwrap_or_default();
    agora_hub::vote_ask::Targets {
        v4: crate::joincmd::queries(),
        v6: agora_hub::discovery::askable(&crate::joincmd::ipv6_interfaces(&list)),
        port: seams::vote_port(),
        direct: standby_copy::members(dir)
            .into_iter()
            .map(|(node, ip)| (node, std::net::SocketAddr::new(ip, seams::vote_port())))
            .collect(),
    }
}

/// ADR-0086 Amendment E (t-3558 S1): every few seconds, how long the hub has been silent; each silence of 90 s or more is counted in
/// `<standby dir>/silence-observed` (`agora status` says it). Observe only: nothing is asked or changed.
async fn watch_silences(dir: PathBuf, base: Instant, heard_at: Arc<AtomicU64>) {
    use agora_hub::lease_watch::{SilenceWatch, SILENCE_FILE, TICK_MS};
    let mut watch = SilenceWatch::new(mono_ms(base), now_ms());
    loop {
        let at = heard_at.load(Ordering::Relaxed);
        let heard = (at != NOT_HEARD).then_some(at);
        if watch.look(heard, mono_ms(base), now_ms())
            && agora_platform::write_private(
                &dir.join(SILENCE_FILE),
                watch.silences().render().as_bytes(),
            )
            .is_err()
        {
            watch.unwritten();
        }
        tokio::time::sleep(Duration::from_millis(TICK_MS)).await;
    }
}

async fn follow_forever(say: &Say, dir: &Path, data: &Path, socket: &Path, hub_dir: &Path) {
    let replace: fn() -> Box<standby_copy::Replace> =
        || Box::new(|from: &Path, to: &Path| agora_platform::rename_replace_durable(from, to));
    let mut attempt = 0u32;
    let mut diverged: std::collections::VecDeque<Instant> = std::collections::VecDeque::new();
    let mut away_since = Instant::now();
    // A fence mark that could not be written: until it is, the standby dials no hub and says `copy_unwritable`, so no later word
    // (`connecting`, `down`) makes the copy look promotable.
    let mut unfenced: Option<String> = None;
    // ADR-0086 Amendment E (t-3558 S1): when the hub last sent a frame, in monotonic ms from `base` (`NOT_HEARD` before the first), for
    // the watch of its silences, which only writes them down.
    let base = Instant::now();
    let heard_at = Arc::new(AtomicU64::new(NOT_HEARD));
    let _watch = AbortOnDrop(tokio::spawn(watch_silences(
        dir.to_path_buf(),
        base,
        Arc::clone(&heard_at),
    )));
    // ADR-0086 Amendment E (t-3558 S5a): this machine's vote, asked by a candidate on 7446, while it is listed in a takeover part in
    // force; the silence it votes on is the one counted above. S6a: its own candidacy, on the same listener and book.
    let listener = vote_listener(dir, data, socket, base, Arc::clone(&heard_at));
    let _votes = AbortOnDrop(tokio::spawn(listen_for_votes(Arc::clone(&listener))));
    let _candidacy = AbortOnDrop(tokio::spawn(ask_for_votes(
        listener,
        dir.to_path_buf(),
        data.to_path_buf(),
        socket.to_path_buf(),
        hub_dir.to_path_buf(),
        base,
        Arc::clone(&heard_at),
    )));
    loop {
        if agora_platform::stop_requested() {
            return;
        }
        if let Some(word) = unfenced.as_deref() {
            if fence(dir, word).is_err() {
                write_state(dir, "copy_unwritable", "fence");
                if wait(retry_refused()).await {
                    return;
                }
                continue;
            }
            unfenced = None;
        }
        // The node's link, read again each time: a renewed certificate, a new hub after a takeover.
        let (node_id, link) = match crate::hubcli::load_link(socket.to_path_buf()) {
            Ok(Some(found)) => found,
            _ => {
                write_state(dir, "no_link", "");
                if wait(retry_refused()).await {
                    return;
                }
                continue;
            }
        };
        let mut copy = match Copy::open(dir, replace()) {
            Ok(mut c) => {
                c.set_limits(limits());
                // The group and epoch this machine's node follows: no hub of another group or an older epoch feeds the copy.
                if let Some(r) = agora_node::hub_record::read(data) {
                    c.expect(r.group_id, r.epoch);
                }
                // The floor a withdrawal must reach: raised from every grant of this machine the copy holds and applies.
                if let Err(e) = c.watch_grants(&node_id) {
                    say.err(
                        key!("cli-standby-run-failed"),
                        &[("reason", e.to_string().into())],
                    );
                }
                c
            }
            Err(e) => {
                say.err(
                    key!("cli-standby-run-failed"),
                    &[("reason", e.to_string().into())],
                );
                write_state(dir, "copy_unreadable", "");
                if wait(retry_refused()).await {
                    return;
                }
                continue;
            }
        };
        write_state(dir, "connecting", &link.url);
        // A silent peer can keep the handshake pending past the supervisor's stop deadline.
        // Honor the same stop request while connecting as while following the stream.
        let opened = tokio::select! {
            result = agora_node::uplink_client::open_conn(&link, "standby") => result,
            () = stopped() => return,
        };
        let mut conn = match opened {
            Ok(c) => c,
            Err(e) => {
                write_state(dir, "down", &format!("{e:?}"));
                attempt = attempt.saturating_add(1);
                let d =
                    agora_node::uplink_client::redial_wait(attempt, away_since.elapsed(), jitter());
                if wait(d).await {
                    return;
                }
                continue;
            }
        };
        write_state(dir, "following", &link.url);
        let acked_dir = dir.to_path_buf();
        let mut first = true;
        let mut on_ack = move |ack: &v1::ReplicaAck| {
            if first {
                // Served again: a deletion's marker no longer says what the copy is.
                let _ = std::fs::remove_file(acked_dir.join(DELETED_FILE));
                let _ = std::fs::remove_file(acked_dir.join(REVOKED_FILE));
                first = false;
            }
            let _ = agora_platform::write_private(
                &acked_dir.join(ACKED_FILE),
                format!("{} {} {}\n", ack.pos, ack.feed_seq, now_ms()).as_bytes(),
            );
        };
        let session = Instant::now();
        let stamp = Arc::clone(&heard_at);
        let mut on_heard = move || stamp.store(mono_ms(base), Ordering::Relaxed);
        let ended = tokio::select! {
            r = standby_client::follow_heard(
                &mut conn,
                &mut copy,
                standby_client::Timing::default(),
                &mut on_ack,
                &mut on_heard,
            ) => r,
            () = stopped() => return,
        };
        let group = copy.group().unwrap_or_default();
        drop(copy);
        if session.elapsed() >= HEALTHY {
            attempt = 0;
            away_since = Instant::now();
        }
        let next = match ended {
            Ok(Ended::Closed | Ended::Silent) | Err(FollowError::Transport(_)) => {
                write_state(dir, "down", "closed");
                attempt = attempt.saturating_add(1);
                agora_node::uplink_client::redial_wait(attempt, away_since.elapsed(), jitter())
            }
            Err(FollowError::Store(e)) => {
                say.err(
                    key!("cli-standby-run-failed"),
                    &[("reason", e.to_string().into())],
                );
                write_state(dir, "copy_unwritable", "");
                retry_refused()
            }
            // A hub of another group or an older epoch, or one that sends too much: refused, the copy kept as it is.
            Ok(Ended::Problem(p)) if !p.diverged() => {
                say.out(refused_key(dir), &[("code", p.word().into())]);
                if fence(dir, p.word()).is_err() {
                    unfenced = Some(p.word().to_string());
                    write_state(dir, "copy_unwritable", "fence");
                } else {
                    write_state(dir, p.word(), "");
                }
                retry_refused()
            }
            Ok(Ended::Problem(p)) => {
                // Divergences counted within the window; at the limit the copy is set aside (kept, one) and made again.
                let now = Instant::now();
                diverged.push_back(now);
                while diverged
                    .front()
                    .is_some_and(|t| now.duration_since(*t) > DIVERGED_WINDOW)
                {
                    diverged.pop_front();
                }
                say.err(
                    key!("cli-standby-run-diverged"),
                    &[
                        ("reason", p.word().into()),
                        (
                            "count",
                            i64::try_from(diverged.len()).unwrap_or(i64::MAX).into(),
                        ),
                    ],
                );
                write_state(dir, "diverged", p.word());
                if diverged.len() >= usize::try_from(DIVERGED_LIMIT).unwrap_or(3) {
                    diverged.clear();
                    if !move_aside(dir) {
                        write_state(dir, "diverged_kept", p.word());
                    }
                }
                attempt = attempt.saturating_add(1);
                agora_node::uplink_client::redial_wait(attempt, away_since.elapsed(), jitter())
            }
            Ok(Ended::Refused { code, withdrawal }) => {
                attempt = 0;
                away_since = Instant::now();
                let trust = agora_node::device_trust::DeviceTrust::new(
                    &node_id,
                    &data.join(agora_node::approvals::TRUSTED_DEVICES_FILE),
                );
                let verified = withdrawal
                    .as_ref()
                    .filter(|g| withdrawal_verifies(&trust, &node_id, &group, g, now_ms()));
                // Taken only at or above the floor: every grant and withdrawal of this machine ever seen (`grant-serial`, never lowered).
                let replayed = verified
                    .is_some_and(|g| g.serial < standby_copy::grant_floor(dir, &g.group_id));
                if let Some(g) = verified.filter(|_| !replayed) {
                    standby_copy::delete(dir);
                    let _ =
                        standby_copy::raise_grant_floor(dir, &g.group_id, g.serial, &*replace());
                    let _ = agora_platform::write_private(
                        &dir.join(DELETED_FILE),
                        format!(
                            "withdrawn {} {} {}\n",
                            now_ms(),
                            g.signer_device_id,
                            g.serial
                        )
                        .as_bytes(),
                    );
                    say.out(
                        key!("cli-standby-run-withdrawn"),
                        &[("device", g.signer_device_id.clone().into())],
                    );
                    write_state(dir, "withdrawn", &g.signer_device_id);
                } else if replayed {
                    // An older withdrawal than this machine's grants: an old one sent again. The copy is kept.
                    say.out(refused_key(dir), &[("code", "withdrawal_replayed".into())]);
                    write_state(dir, "withdrawal_replayed", "");
                } else if code == agora_protocol::ErrorCode::AuthDeviceRevoked.as_str() {
                    // Kept, marked since when; the owner removes it by hand (`agora status` says so).
                    if !dir.join(REVOKED_FILE).exists() {
                        let _ = agora_platform::write_private(
                            &dir.join(REVOKED_FILE),
                            format!("revoked {}\n", now_ms()).as_bytes(),
                        );
                    }
                    say.out(key!("cli-standby-run-revoked"), &[]);
                    write_state(dir, "revoked", "");
                } else {
                    say.out(refused_key(dir), &[("code", code.clone().into())]);
                    if fence(dir, &code).is_err() {
                        unfenced = Some(code.clone());
                        write_state(dir, "copy_unwritable", "fence");
                    } else {
                        write_state(dir, "refused", &code);
                    }
                }
                if code == agora_protocol::ErrorCode::RateLimited.as_str() {
                    Duration::from_secs(60).min(retry_refused())
                } else {
                    retry_refused()
                }
            }
        };
        if wait(next).await {
            return;
        }
    }
}

async fn stopped() {
    while !agora_platform::stop_requested() {
        tokio::time::sleep(Duration::from_millis(200)).await;
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests {
    use super::*;
    use ring::signature::{EcdsaKeyPair, KeyPair, ECDSA_P256_SHA256_FIXED_SIGNING};

    fn scratch(name: &str) -> PathBuf {
        let d =
            std::env::temp_dir().join(format!("agora-standbyrun-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    fn say(lang: &str) -> Say {
        Say(agora_i18n::Catalog::for_locale(lang))
    }

    /// ADR-0086 Amendment E (t-3558 S1): the standby's watch of its hub's silences in `agora status`.
    #[test]
    fn the_silences_line_counts_and_says_an_ongoing_one() {
        use agora_hub::lease_watch::Silences;
        const NOW: u64 = 1_800_000_000_000;
        let none = Silences {
            since_ms: NOW - 60 * 60_000,
            ..Silences::default()
        };
        let line = silences_text(&say("en"), &none, NOW);
        assert!(line.contains("none in the last 60 min"), "{line}");
        let ended = Silences {
            count: 2,
            last_start_ms: NOW - 20 * 60_000,
            last_end_ms: NOW - 18 * 60_000,
            longest_ms: 140_000,
            ..none.clone()
        };
        let line = silences_text(&say("en"), &ended, NOW);
        assert!(
            line.contains(": 2 in the last 60 min (the longest 140 s, the last ended 18 min ago)"),
            "{line}"
        );
        let ongoing = Silences {
            ongoing: true,
            last_start_ms: NOW - 95_000,
            last_end_ms: 0,
            ..ended.clone()
        };
        let line = silences_text(&say("en"), &ongoing, NOW);
        assert!(line.contains("one has gone on for 95 s now"), "{line}");
        let tr = silences_text(&say("tr"), &ongoing, NOW);
        assert!(tr.contains("95 sn'dir sürüyor"), "{tr}");
        let dir = std::env::temp_dir().join(format!("agora-silences-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        assert_eq!(silences_line(&say("en"), &dir, NOW), None);
        std::fs::write(
            dir.join(agora_hub::lease_watch::SILENCE_FILE),
            ended.render(),
        )
        .unwrap();
        assert!(silences_line(&say("en"), &dir, NOW)
            .unwrap()
            .contains("18 min ago"));
        std::fs::remove_dir_all(&dir).unwrap();
    }

    /// `agora status`'s standby line, from its files only, for each state it can be in; the hub's code is cleaned before it is shown.
    /// Printed with `--nocapture` (the review pastes them).
    #[test]
    fn the_status_line_says_each_state() {
        let dir = scratch("status");
        let now = 1_000_000_000;
        let write = |name: &str, text: &str| std::fs::write(dir.join(name), text).unwrap();
        let clear = || {
            for n in [STATE_FILE, ACKED_FILE, REVOKED_FILE, DELETED_FILE] {
                let _ = std::fs::remove_file(dir.join(n));
            }
        };
        let mut seen = Vec::new();
        for (lang, check) in [("en", true), ("tr", false)] {
            let mut line = |files: &[(&str, &str)], want: &str| {
                clear();
                for (n, t) in files {
                    write(n, t);
                }
                let l = status_line(&say(lang), &dir, true, now);
                println!("STATUS[{lang}] {l}");
                if check {
                    assert!(l.contains(want), "{l}");
                }
                seen.push(l);
            };
            line(&[], "not started");
            line(
                &[
                    (STATE_FILE, "following 999990000 wss://h\n"),
                    (ACKED_FILE, "4242 7 999998000\n"),
                ],
                "position 4242 committed 2 s ago",
            );
            line(
                &[(STATE_FILE, "following 999990000 wss://h\n")],
                "nothing committed yet",
            );
            line(
                &[(STATE_FILE, "down 999940000 closed\n")],
                "not connected for 60 s (down)",
            );
            line(
                &[(STATE_FILE, "refused 999400000 hub.standby_not_allowed\n")],
                "(hub.standby_not_allowed); the copy is kept",
            );
            line(&[(STATE_FILE, "other_group 999400000 \n")], "(other_group)");
            line(
                &[(STATE_FILE, "withdrawal_replayed 999400000 \n")],
                "(withdrawal_replayed)",
            );
            line(
                &[
                    (STATE_FILE, "revoked 999000000 \n"),
                    (REVOKED_FILE, "revoked 999000000\n"),
                ],
                "removed; the copy is kept in",
            );
            line(
                &[
                    (STATE_FILE, "withdrawn 990000000 tui-1\n"),
                    (DELETED_FILE, "withdrawn 990000000 tui-1 2\n"),
                ],
                "deleted 10000 s ago; the owner withdrew",
            );
            line(
                &[(STATE_FILE, "diverged 999999000 digest\n")],
                "did not take what your Agora sent 1 s ago (digest)",
            );
            line(
                &[(STATE_FILE, "copy_unwritable 999999000 \n")],
                "could not be read or written",
            );
            line(&[(STATE_FILE, "refused 999999000 \u{1b}[2Jevil\n")], "evil");
        }
        assert!(
            seen.iter().all(|l| !l.contains('\u{1b}')),
            "the hub's code is cleaned"
        );
        // Not running: what it last said is no longer so; a withdrawal's deletion still is.
        clear();
        write(STATE_FILE, "following 999990000 wss://h\n");
        write(ACKED_FILE, "4242 7 999998000\n");
        assert_eq!(
            status_line(&say("en"), &dir, false, now),
            "Standby copy: not running."
        );
        clear();
        write(STATE_FILE, "withdrawn 990000000 tui-1\n");
        write(DELETED_FILE, "withdrawn 990000000 tui-1 2\n");
        assert!(status_line(&say("en"), &dir, false, now).contains("the owner withdrew"));
        // A file through a link, or too long, says nothing (as when it is missing).
        clear();
        #[cfg(unix)]
        {
            let elsewhere = dir.join("elsewhere");
            std::fs::write(&elsewhere, "following 1 x\n").unwrap();
            std::os::unix::fs::symlink(&elsewhere, dir.join(STATE_FILE)).unwrap();
            assert!(status_line(&say("en"), &dir, true, now).contains("not started"));
            std::fs::remove_file(dir.join(STATE_FILE)).unwrap();
        }
        write(STATE_FILE, &"x".repeat(10_000));
        assert!(status_line(&say("en"), &dir, true, now).contains("not started"));
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// `agora doctor`: a revoked machine's kept copy warns; another schema and an unwritable copy fail; a following standby says nothing.
    #[test]
    fn doctor_names_what_needs_the_owner() {
        use agora_node::doctor::Status;
        let dir = scratch("doctor");
        let ids = |dir: &Path| {
            doctor_checks(dir)
                .into_iter()
                .map(|c| (c.id, c.status))
                .collect::<Vec<_>>()
        };
        assert!(ids(&dir).is_empty());
        std::fs::write(dir.join(STATE_FILE), "following 1 x\n").unwrap();
        assert!(ids(&dir).is_empty());
        std::fs::write(dir.join(REVOKED_FILE), "revoked 5\n").unwrap();
        assert_eq!(ids(&dir), vec![("standby-revoked", Status::Warn)]);
        std::fs::remove_file(dir.join(REVOKED_FILE)).unwrap();
        std::fs::write(dir.join(STATE_FILE), "refused 1 hub.standby_schema\n").unwrap();
        assert_eq!(ids(&dir), vec![("standby-schema", Status::Fail)]);
        std::fs::write(dir.join(STATE_FILE), "copy_unwritable 1 \n").unwrap();
        assert_eq!(ids(&dir), vec![("standby-copy-broken", Status::Fail)]);
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// A copy that diverged is moved aside, one kept: the next one replaces it, and nothing else of the copy stays.
    #[test]
    fn a_diverged_copy_is_moved_aside_and_only_one_is_kept() {
        let dir = scratch("aside");
        for content in [b"first".as_slice(), b"second"] {
            std::fs::write(dir.join(standby_copy::COPY_FILE), content).unwrap();
            std::fs::write(dir.join(standby_copy::POSITION_FILE), b"1 1").unwrap();
            // An older aside's sidecar never belongs beside the new copy.
            std::fs::write(
                dir.join(format!("{}-wal", standby_copy::DIVERGED_FILE)),
                b"old log",
            )
            .unwrap();
            assert!(move_aside(&dir));
            assert!(!dir
                .join(format!("{}-wal", standby_copy::DIVERGED_FILE))
                .exists());
        }
        assert_eq!(
            std::fs::read(dir.join(standby_copy::DIVERGED_FILE)).unwrap(),
            b"second"
        );
        // No copy to move: nothing is deleted, the one set aside stays.
        assert!(!move_aside(&dir));
        assert_eq!(
            std::fs::read(dir.join(standby_copy::DIVERGED_FILE)).unwrap(),
            b"second"
        );
        // Only the owner's withdrawal deletes everything, the copy set aside too, with its sidecars.
        std::fs::write(dir.join(standby_copy::COPY_FILE), b"third").unwrap();
        std::fs::write(
            dir.join(format!("{}.new", standby_copy::POSITION_FILE)),
            b"x",
        )
        .unwrap();
        for ext in ["-wal", "-shm", "-journal"] {
            std::fs::write(
                dir.join(format!("{}{ext}", standby_copy::DIVERGED_FILE)),
                b"old",
            )
            .unwrap();
        }
        // What a move cut short by a crash leaves.
        for ext in ["", "-wal", "-shm", "-journal"] {
            std::fs::write(
                dir.join(format!("{}.new{ext}", standby_copy::DIVERGED_FILE)),
                b"cut short",
            )
            .unwrap();
        }
        standby_copy::delete(&dir);
        for name in [
            standby_copy::COPY_FILE.to_string(),
            standby_copy::DIVERGED_FILE.to_string(),
            format!("{}.new", standby_copy::POSITION_FILE),
            format!("{}-wal", standby_copy::DIVERGED_FILE),
            format!("{}-shm", standby_copy::DIVERGED_FILE),
            format!("{}-journal", standby_copy::DIVERGED_FILE),
            format!("{}.new", standby_copy::DIVERGED_FILE),
            format!("{}.new-wal", standby_copy::DIVERGED_FILE),
            format!("{}.new-shm", standby_copy::DIVERGED_FILE),
            format!("{}.new-journal", standby_copy::DIVERGED_FILE),
        ] {
            assert!(!dir.join(&name).exists(), "{name}");
        }
        assert!(!dir.join(standby_copy::COPY_FILE).exists());
        assert!(!dir.join(standby_copy::POSITION_FILE).exists());
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// A copy set aside after it diverged keeps what its write-ahead log held: SQLite replays that log when the kept copy is opened, so
    /// throwing it away loses the copy's last events.
    #[test]
    fn a_diverged_copy_keeps_the_rows_in_its_write_ahead_log() {
        let rows = |db: &Path| -> i64 {
            let conn = rusqlite::Connection::open(db).unwrap();
            conn.query_row("SELECT COUNT(*) FROM keep WHERE x = 2", [], |r| r.get(0))
                .unwrap()
        };
        let src = scratch("aside-wal-src");
        let src_db = src.join(standby_copy::COPY_FILE);
        let src_wal = src.join(format!("{}-wal", standby_copy::COPY_FILE));
        let conn = rusqlite::Connection::open(&src_db).unwrap();
        conn.pragma_update(None, "journal_mode", "WAL").unwrap();
        conn.pragma_update(None, "wal_autocheckpoint", 0).unwrap();
        conn.execute_batch("CREATE TABLE keep(x INTEGER); INSERT INTO keep VALUES (1);")
            .unwrap();
        conn.query_row("PRAGMA wal_checkpoint(TRUNCATE)", [], |_| Ok(()))
            .unwrap();
        conn.execute("INSERT INTO keep VALUES (2)", []).unwrap();
        assert!(
            src_wal.is_file() && std::fs::metadata(&src_wal).unwrap().len() > 0,
            "fixture must hold row 2 only in the WAL"
        );

        let copy_of = |name: &str| {
            let dir = scratch(name);
            std::fs::copy(&src_db, dir.join(standby_copy::COPY_FILE)).unwrap();
            std::fs::copy(
                &src_wal,
                dir.join(format!("{}-wal", standby_copy::COPY_FILE)),
            )
            .unwrap();
            dir
        };
        // The control reads the same files without move_aside: row 2 is there because SQLite replays the WAL.
        let control = copy_of("aside-wal-control");
        assert_eq!(
            rows(&control.join(standby_copy::COPY_FILE)),
            1,
            "the fixture itself must hold row 2"
        );
        let dir = copy_of("aside-wal");
        drop(conn);
        assert!(move_aside(&dir));
        let kept = dir.join(standby_copy::DIVERGED_FILE);
        assert!(
            !dir.join(format!("{}-wal", standby_copy::DIVERGED_FILE))
                .exists(),
            "the log is folded into the kept copy, one file"
        );
        assert_eq!(
            rows(&kept),
            1,
            "the kept diverged copy lost the row that lived in its write-ahead log"
        );
        // A log that cannot be folded in (the copy is no database SQLite opens) still moves with it, and an older one's log goes.
        std::fs::write(dir.join(standby_copy::COPY_FILE), b"no database").unwrap();
        for (name, log) in [
            (standby_copy::COPY_FILE, "its log"),
            (standby_copy::DIVERGED_FILE, "an older log"),
        ] {
            std::fs::write(dir.join(format!("{name}-wal")), log).unwrap();
        }
        assert!(move_aside(&dir));
        assert_eq!(std::fs::read(&kept).unwrap(), b"no database");
        assert_eq!(
            std::fs::read(dir.join(format!("{}-wal", standby_copy::DIVERGED_FILE))).unwrap(),
            b"its log"
        );
        for d in [&src, &control, &dir] {
            let _ = std::fs::remove_dir_all(d);
        }
    }

    /// A withdrawal deletes the copy only when one of the owner's own devices this machine trusts signed it, for this machine and the
    /// copy's group, and it withdraws.
    #[test]
    fn only_the_owners_signed_withdrawal_of_this_machine_verifies() {
        let dir = scratch("withdrawal");
        let file = dir.join("trusted-devices");
        let rng = ring::rand::SystemRandom::new();
        let key = |rng: &ring::rand::SystemRandom| {
            let p = EcdsaKeyPair::generate_pkcs8(&ECDSA_P256_SHA256_FIXED_SIGNING, rng).unwrap();
            EcdsaKeyPair::from_pkcs8(&ECDSA_P256_SHA256_FIXED_SIGNING, p.as_ref(), rng).unwrap()
        };
        let (owner, other) = (key(&rng), key(&rng));
        agora_node::device_trust::confirm(&file, "tui-owner", owner.public_key().as_ref(), true)
            .unwrap();
        agora_node::device_trust::confirm(&file, "web-other", other.public_key().as_ref(), false)
            .unwrap();
        let trust = agora_node::device_trust::DeviceTrust::new("laptop", &file);
        let group = "0123456789abcdef0123456789abcdef";
        let signed = |k: &EcdsaKeyPair, by: &str, node: &str, group: &str, allowed: bool| {
            let mut g = v1::StandbyGrant {
                group_id: group.into(),
                node_id: node.into(),
                allowed,
                serial: 2,
                issued_at_ms: 1,
                signer_device_id: by.into(),
                signature: vec![],
            };
            g.signature = k
                .sign(&rng, &agora_protocol::standby_grant::signed_message(&g))
                .unwrap()
                .as_ref()
                .to_vec();
            g
        };
        let now = now_ms();
        let ok = |g: &v1::StandbyGrant| withdrawal_verifies(&trust, "laptop", group, g, now);
        assert!(ok(&signed(&owner, "tui-owner", "laptop", group, false)));
        assert!(
            !ok(&signed(&owner, "tui-owner", "laptop", group, true)),
            "a grant, not a withdrawal"
        );
        assert!(
            !ok(&signed(&owner, "tui-owner", "build", group, false)),
            "another machine"
        );
        assert!(
            !ok(&signed(
                &owner,
                "tui-owner",
                "laptop",
                "f".repeat(32).as_str(),
                false
            )),
            "another group"
        );
        assert!(
            !ok(&signed(&other, "web-other", "laptop", group, false)),
            "not the owner's device"
        );
        assert!(
            !ok(&signed(&other, "tui-owner", "laptop", group, false)),
            "signed by another key"
        );
        let mut altered = signed(&owner, "tui-owner", "laptop", group, false);
        altered.serial = 3;
        assert!(!ok(&altered), "altered after signing");
        assert!(
            !withdrawal_verifies(
                &trust,
                "laptop",
                "",
                &signed(&owner, "tui-owner", "laptop", group, false),
                now
            ),
            "a copy with no group: nothing to bind it to"
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// ADR-0086 Amendment E (t-3558 S5a): the vote rests on the node's kept record, its takeover part checked against the owner's device
    /// this node trusts, and this machine's certificate; the key `agora join` makes (`new_device_request`, PKCS#8 P-256) signs it.
    #[test]
    fn the_vote_rests_on_the_kept_record_and_signs_with_the_joined_key() {
        let dir = scratch("vote-facts");
        let file = dir.join(agora_node::approvals::TRUSTED_DEVICES_FILE);
        let rng = ring::rand::SystemRandom::new();
        let p = EcdsaKeyPair::generate_pkcs8(&ECDSA_P256_SHA256_FIXED_SIGNING, &rng).unwrap();
        let owner =
            EcdsaKeyPair::from_pkcs8(&ECDSA_P256_SHA256_FIXED_SIGNING, p.as_ref(), &rng).unwrap();
        let ca = agora_hub::ca::Ca::generate("hub ca").unwrap();
        let (key_pem, csr_pem) = agora_hub::ca::new_device_request().unwrap();
        let cert_pem = ca.issue_node("laptop", &csr_pem).unwrap().cert_pem;
        let now = now_ms();
        let mut record = v1::HubRecord {
            group_id: "0123456789abcdef0123456789abcdef".into(),
            epoch: 3,
            serial: 4,
            ca_cert_pem: ca.cert_pem().to_string(),
            signer_device_id: "tui-owner".into(),
            takeover_members: ["laptop", "mac", "gmktec"]
                .iter()
                .map(|n| v1::TakeoverMember {
                    node_id: (*n).into(),
                    candidate: true,
                })
                .collect(),
            auto_takeover_until_ms: now + 86_400_000,
            takeover_hub_node_id: "hub-box".into(),
            ..Default::default()
        };
        record.takeover_signature = owner
            .sign(
                &rng,
                &agora_protocol::hub_record::takeover_signed_message(&record),
            )
            .unwrap()
            .as_ref()
            .to_vec();
        // The owner's device not trusted here yet: the part reads unsigned, never in force.
        let unsigned = vote_facts_of(&record, "laptop", &cert_pem, &file, now).unwrap();
        assert!(!unsigned.part.signature_verified);
        agora_node::device_trust::confirm(&file, "tui-owner", owner.public_key().as_ref(), true)
            .unwrap();
        let facts = vote_facts_of(&record, "laptop", &cert_pem, &file, now).unwrap();
        assert!(facts.part.signature_verified);
        assert!(facts
            .part
            .in_force(&agora_core::ids::NodeId::new("hub-box"), now));
        assert_eq!(facts.epoch, 3);
        assert_eq!(facts.hub, agora_core::ids::NodeId::new("hub-box"));
        assert_eq!(
            facts.record_hash,
            agora_hub::hub_record::takeover_hash(&record)
        );
        assert_eq!(facts.node_id, "laptop");
        // The certificate as the voter states it: it verifies against the record's CA with this machine's name.
        let c = agora_hub::vote_answer::verify_certificate(
            &facts.cert_der,
            &record.ca_cert_pem,
            i64::try_from(now / 1000).unwrap(),
        )
        .unwrap();
        assert_eq!(c.node_id, "laptop");
        // The joined key signs, and its signature verifies with the certificate's key.
        let signature = sign_with(&key_pem, b"vote").unwrap();
        assert!(agora_hub::devices::verifies(
            &c.public_key,
            b"vote",
            &signature
        ));
        assert_eq!(sign_with("not a key", b"vote"), None);
        // No part, or no certificate: nothing to vote on.
        let plain = v1::HubRecord {
            takeover_members: vec![],
            auto_takeover_until_ms: 0,
            takeover_signature: vec![],
            takeover_hub_node_id: String::new(),
            ..record.clone()
        };
        assert!(vote_facts_of(&plain, "laptop", &cert_pem, &file, now).is_none());
        assert!(vote_facts_of(&record, "laptop", "", &file, now).is_none());
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// A standby of machine `mac` whose copy holds the owner's terminal key and a record of epoch 1 whose hub's address nothing answers,
    /// caught up at its last contact, kept by this very run; its node pinned the record's CA. The owner's key is not trusted by the
    /// node yet.
    struct Standby {
        root: PathBuf,
        dir: PathBuf,
        data: PathBuf,
        hub_dir: PathBuf,
        link: PathBuf,
        key_file: PathBuf,
        device: agora_tui::device::Device,
        ca: agora_hub::ca::Ca,
        old_port: u16,
    }

    impl Standby {
        fn new(name: &str) -> Self {
            let root = scratch(name);
            let (dir, data, hub_dir, link) = (
                root.join("standby"),
                root.join("data"),
                root.join("hub"),
                root.join("link"),
            );
            for f in [&dir, &data, &link] {
                std::fs::create_dir_all(f).unwrap();
            }
            let key_file = root.join("tui-device.p8");
            let (device, pkcs8) = agora_tui::device::Device::generate().unwrap();
            std::fs::write(&key_file, &pkcs8).unwrap();
            let ca = agora_hub::ca::Ca::generate("blackview").unwrap();
            let old_port = {
                let l = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
                l.local_addr().unwrap().port()
            };
            {
                let hub = agora_hub::hub::Hub::open(
                    agora_hub::store::SqliteStore::open(&dir.join(standby_copy::COPY_FILE))
                        .unwrap(),
                )
                .unwrap();
                agora_hub::devices::Devices::new(hub.store())
                    .register("owner", &device.registration("Terminal", 1).unwrap(), 1)
                    .unwrap();
                let mut r = v1::HubRecord {
                    group_id: hub.group_id().unwrap(),
                    epoch: 1,
                    serial: 1,
                    hub_name: "blackview".into(),
                    addresses: vec![format!("127.0.0.1:{old_port}")],
                    ca_fingerprint: agora_hub::hub_record::ca_fingerprint(ca.cert_pem()).unwrap(),
                    ca_cert_pem: ca.cert_pem().to_string(),
                    issued_at_ms: 1,
                    signer_device_id: device.id.clone(),
                    ..Default::default()
                };
                r.signature = device
                    .sign(&agora_protocol::hub_record::signed_message(&r))
                    .unwrap();
                hub.publish_hub_record(r, 1).unwrap();
                // A screen password, so a machine whose interfaces reach the internet may listen on all of them (S6b).
                agora_hub::password::ScreenPassword::with_iterations(hub.store(), 1)
                    .set("a long enough screen password")
                    .unwrap();
            }
            std::fs::write(link.join("node-id"), "mac").unwrap();
            std::fs::write(link.join("ca.pem"), ca.cert_pem()).unwrap();
            write_state(&dir, "down", "");
            let now = now_ms();
            std::fs::write(
                dir.join(standby_copy::HEAD_FILE),
                format!("10 {}\n", now - 1_000),
            )
            .unwrap();
            std::fs::write(dir.join(standby_copy::HEAD_STREAM_FILE), b"").unwrap();
            std::fs::write(dir.join(ACKED_FILE), format!("10 3 {now}\n")).unwrap();
            let pid = std::process::id();
            let start = agora_platform::process_start_time(pid).unwrap();
            std::fs::write(
                dir.join(SESSION_FILE),
                format!("{pid} {start} {}\n", now - 5_000),
            )
            .unwrap();
            Standby {
                root,
                dir,
                data,
                hub_dir,
                link,
                key_file,
                device,
                ca,
                old_port,
            }
        }

        fn look(&self) -> crate::takeovercmd::AutoLook<'_> {
            crate::takeovercmd::AutoLook {
                standby_dir: &self.dir,
                data: &self.data,
                hub_dir: &self.hub_dir,
                device_key: &self.key_file,
                link_dir: &self.link,
                names: &[],
                scoped: true,
            }
        }

        fn trust(&self, owner: bool) {
            agora_node::device_trust::confirm(
                &self.data.join(agora_node::approvals::TRUSTED_DEVICES_FILE),
                &self.device.id,
                &self.device.public_key(),
                owner,
            )
            .unwrap();
        }
    }

    impl Drop for Standby {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.root);
        }
    }

    #[test]
    fn occupied_folder_precedes_address_and_lag_but_does_not_clear_other_refusals() {
        let s = Standby::new("occupied-and-lag");
        s.trust(true);
        write_state(&s.dir, "following", "");
        let line = || readiness_line(&say("en"), &s.root, &s.data, &s.dir, now_ms());
        let mut cache = None;
        for head in [Some(10), Some(11), None] {
            let path = s.dir.join(standby_copy::HEAD_FILE);
            if let Some(pos) = head {
                std::fs::write(&path, format!("{pos} {}\n", now_ms())).unwrap();
            } else {
                std::fs::remove_file(&path).unwrap();
            }
            let previous = could_take_over(&s.look(), &mut cache);
            assert!(line().contains("saved address"));
            std::fs::create_dir_all(&s.hub_dir).unwrap();
            std::fs::write(s.hub_dir.join("ca.pem"), b"keep").unwrap();
            assert!(
                line().contains("--hub-dir DIR") && line().contains(s.hub_dir.to_str().unwrap())
            );
            assert_eq!(could_take_over(&s.look(), &mut cache), Err("hub_dir"));
            std::fs::remove_file(s.hub_dir.join("ca.pem")).unwrap();
            assert_eq!(could_take_over(&s.look(), &mut cache), previous);
            assert!(line().contains("saved address"));
        }
    }

    /// t-13685: the window's word is `agora status`'s answer, only on a machine that is a standby.
    #[test]
    fn the_word_for_the_owners_window_is_what_status_says() {
        use prost::Message;
        let s = Standby::new("ready-word");
        s.trust(true);
        write_state(&s.dir, "following", "");
        let word = || ready_word(&s.root, &s.data, &s.dir, now_ms());
        assert_eq!(word(), None, "no standby");
        std::fs::write(
            s.root.join("machine.toml"),
            "roles = [\"node\", \"standby\"]\n",
        )
        .unwrap();
        assert!(crate::frontdoor::load(&s.root).is_some());
        assert_eq!(word(), Some(Err("address")));
        let record = v1::HubRecord {
            epoch: 1,
            addresses: vec!["desk:7443".to_string()],
            ..Default::default()
        };
        std::fs::write(
            s.data.join(agora_node::hub_record::FILE),
            record.encode_to_vec(),
        )
        .unwrap();
        assert_eq!(word(), Some(Ok(())));
        for (state, want) in [
            ("diverged", "diverged"),
            ("other_group", "other_group"),
            ("older_epoch", "newer"),
            ("copy_unreadable", "broken"),
            ("withdrawal_replayed", ""),
        ] {
            write_state(&s.dir, state, "");
            assert_eq!(word(), Some(Err(want)), "{state}");
        }
        write_state(&s.dir, "following", "");
        std::fs::create_dir_all(&s.hub_dir).unwrap();
        std::fs::write(s.hub_dir.join("ca.pem"), b"keep").unwrap();
        assert_eq!(word(), Some(Err("folder")));
    }

    #[test]
    fn following_alone_does_not_establish_manual_takeover_readiness() {
        use prost::Message;
        let s = Standby::new("local-readiness");
        write_state(&s.dir, "following", "");
        let line = || readiness_line(&say("en"), &s.root, &s.data, &s.dir, now_ms());
        assert!(line().contains("saved address"));
        let record = v1::HubRecord {
            epoch: 1,
            addresses: vec!["desk:7443".to_string()],
            ..Default::default()
        };
        std::fs::write(
            s.data.join(agora_node::hub_record::FILE),
            record.encode_to_vec(),
        )
        .unwrap();
        assert!(line().contains("terminal"));
        s.trust(true);
        assert!(line().contains("Ready to take over by hand"));
        let refused = s.data.join(agora_node::hub_record::UNTRUSTED_FILE);
        std::fs::write(&refused, "hub.record_untrusted 1 2 web-test 10").unwrap();
        assert!(line().contains("Ready to take over by hand"));
        let saved = s.data.join(agora_node::hub_record::FILE);
        std::fs::remove_file(&saved).unwrap();
        assert!(line().contains("signing device"));
        std::fs::write(saved, record.encode_to_vec()).unwrap();
        std::fs::remove_file(refused).unwrap();
        std::fs::write(
            s.dir.join(standby_copy::HEAD_FILE),
            format!("11 {}\n", now_ms()),
        )
        .unwrap();
        assert!(line().contains("behind by at least 1 update."));
        std::fs::remove_file(s.dir.join(standby_copy::HEAD_FILE)).unwrap();
        assert!(line().contains("unknown"));
        std::fs::create_dir_all(&s.hub_dir).unwrap();
        std::fs::write(s.hub_dir.join("mine"), b"x").unwrap();
        assert!(line().contains("--hub-dir"));
        write_state(&s.dir, "diverged", "");
        let reason = line();
        assert!(
            reason.contains("Not ready") && reason.contains("last update"),
            "{reason}"
        );
        assert!(!reason.contains("Nothing was changed"));
    }

    /// t-6190: a hub folder emptied within one tick of the file system's clock (Windows' is about 15.6 ms; Linux' a jiffy) keeps its
    /// size and modified time, so the look kept for an unchanged copy must not keep calling it full. Here the folder's own time is put
    /// back to what it was, as such a tick leaves it.
    #[test]
    fn a_hub_folder_emptied_within_one_clock_tick_is_seen_empty() {
        let s = Standby::new("emptied-in-a-tick");
        s.trust(true);
        let look = s.look();
        let mut cache: CopyLook = None;
        assert_eq!(could_take_over(&look, &mut cache), Ok(()));
        std::fs::create_dir_all(&s.hub_dir).unwrap();
        std::fs::write(s.hub_dir.join("hub.db"), b"").unwrap();
        let full_at = std::fs::metadata(&s.hub_dir).unwrap().modified().unwrap();
        assert_eq!(could_take_over(&look, &mut cache), Err("hub_dir"));
        std::fs::remove_file(s.hub_dir.join("hub.db")).unwrap();
        // A folder opens as a file on Unix; where it does not (Windows), the clock's own tick is what this stands for.
        if let Ok(folder) = std::fs::File::open(&s.hub_dir) {
            folder.set_modified(full_at).unwrap();
        }
        assert_eq!(
            could_take_over(&look, &mut cache),
            Ok(()),
            "an empty hub folder still read as full"
        );
    }

    /// The owner's mark is kept beside the trusted devices, so confirming a device as the owner's within one tick of the file system's
    /// clock (the devices file rewritten with the same size and time) must still change what the candidate's kept look says.
    #[test]
    fn the_owners_mark_alone_changes_a_kept_look_even_within_one_clock_tick() {
        let s = Standby::new("owner-mark-in-a-tick");
        s.trust(false);
        let look = s.look();
        let mut cache: CopyLook = None;
        assert_eq!(could_take_over(&look, &mut cache), Err("owner_key"));
        let devices = s.data.join(agora_node::approvals::TRUSTED_DEVICES_FILE);
        let before = std::fs::metadata(&devices).unwrap().modified().unwrap();
        s.trust(true);
        // As a write in the same tick leaves it: the file's own time put back.
        std::fs::File::options()
            .write(true)
            .open(&devices)
            .unwrap()
            .set_modified(before)
            .unwrap();
        assert_eq!(
            could_take_over(&look, &mut cache),
            Ok(()),
            "the owner's mark was not seen: the look kept the refusal"
        );
    }

    /// ADR-0086 Amendment E (t-3558 S6a, agent-224's answer 2): a candidate asks for votes only when the takeover it would then run
    /// passes each refusal that can be known before it runs, read from the copy as the takeover reads it.
    #[test]
    fn a_candidate_asks_only_when_its_takeover_would_pass() {
        let s = Standby::new("could-take-over");
        let look = s.look();
        let mut cache: CopyLook = None;
        let mut check = || could_take_over(&look, &mut cache);
        // The terminal key is not one of the owner's devices on this machine's node yet.
        assert_eq!(check(), Err("owner_key"));
        s.trust(false);
        assert_eq!(check(), Err("owner_key"), "trusted, but not as the owner's");
        s.trust(true);
        assert_eq!(check(), Ok(()));
        // One position short at the last contact: the unattended takeover refuses, so no vote is asked.
        let now = now_ms();
        std::fs::write(s.dir.join(ACKED_FILE), format!("9 3 {now}\n")).unwrap();
        assert_eq!(check(), Err("lag"));
        std::fs::write(s.dir.join(ACKED_FILE), format!("10 3 {now}\n")).unwrap();
        // No head on the stream: the lag is a lower bound only.
        std::fs::remove_file(s.dir.join(standby_copy::HEAD_STREAM_FILE)).unwrap();
        assert_eq!(check(), Err("lag"));
        std::fs::write(s.dir.join(standby_copy::HEAD_STREAM_FILE), b"").unwrap();
        assert_eq!(check(), Ok(()));
        // A hub folder with anything in it (the takeover takes only an absent or empty one).
        std::fs::create_dir_all(&s.hub_dir).unwrap();
        std::fs::write(s.hub_dir.join("hub.db"), b"").unwrap();
        assert_eq!(check(), Err("hub_dir"));
        std::fs::remove_file(s.hub_dir.join("hub.db")).unwrap();
        // Windows may list a removed file for a moment while another process (a virus scanner) still holds it ("delete pending"):
        // the check is a plain read_dir and rightly refuses then, so the test waits, bounded, until the folder reads as empty.
        let empty_by = std::time::Instant::now() + std::time::Duration::from_secs(10);
        while std::fs::read_dir(&s.hub_dir).unwrap().next().is_some()
            && std::time::Instant::now() < empty_by
        {
            std::thread::sleep(std::time::Duration::from_millis(50));
        }
        assert_eq!(check(), Ok(()), "an empty one");
        std::fs::write(s.hub_dir.join("hub.db.lock"), b"").unwrap();
        assert_eq!(check(), Ok(()), "only the database's lock file");
        std::fs::remove_file(s.hub_dir.join("hub.db.lock")).unwrap();
        std::fs::remove_dir(&s.hub_dir).unwrap();
        // A kept record there that cannot be read could be a newer epoch's.
        let kept = s.data.join(agora_node::hub_record::FILE);
        std::fs::write(&kept, b"not a record").unwrap();
        assert_eq!(check(), Err("kept_record"));
        std::fs::remove_file(&kept).unwrap();
        assert_eq!(check(), Ok(()));
        // The old hub's address answers: it is not lost.
        let answering = std::net::TcpListener::bind(("127.0.0.1", s.old_port)).unwrap();
        assert_eq!(check(), Err("old_hub_answers"));
        drop(answering);
        assert_eq!(check(), Ok(()));
        // The node pinned another CA and keeps no record of this group.
        let other = agora_hub::ca::Ca::generate("elsewhere").unwrap();
        std::fs::write(s.link.join("ca.pem"), other.cert_pem()).unwrap();
        assert_eq!(check(), Err("other_group"));
        std::fs::write(s.link.join("ca.pem"), s.ca.cert_pem()).unwrap();
        assert_eq!(check(), Ok(()));
        // A fenced copy, and a missing key.
        std::fs::write(s.dir.join(FENCED_FILE), format!("older_epoch {now}\n")).unwrap();
        assert_eq!(check(), Err("copy"));
        std::fs::remove_file(s.dir.join(FENCED_FILE)).unwrap();
        std::fs::remove_file(&s.key_file).unwrap();
        assert_eq!(check(), Err("owner_key"));
        // The look at the copy is gone each time.
        assert!(!s.dir.join("takeover-look.db").exists());
        // A takeover that could not outlive the standby's service (S6b's "scope") is known before any vote, and checked first.
        let unscoped = crate::takeovercmd::AutoLook {
            scoped: false,
            ..s.look()
        };
        assert_eq!(could_take_over(&unscoped, &mut None), Err("scope"));
    }

    /// ADR-0086 Amendment E (t-3558 S6b): the command line a won round starts reads, through the program's own parser, as the
    /// unattended `--auto` takeover from the standby with the candidate's names and folders.
    /// t-6793: the drills' seams are read only in a program built with `--features test-seams`. A default build has no code that reads
    /// any of the three variables: its vote port is the discovery port, its clock runs at its own speed and its requests go to the LAN.
    /// (The variables are not set here: the process is shared with other tests, and the default build never looks.)
    #[test]
    fn the_drill_seams_are_not_in_a_default_build() {
        #[cfg(not(feature = "test-seams"))]
        {
            assert_eq!(seams::vote_port(), agora_hub::discovery::DISCOVERY_PORT);
            assert_eq!(seams::clock_scale(), 1);
            assert_eq!(seams::vote_peers(), None);
            let base = Instant::now() - Duration::from_secs(2);
            assert!((2_000..60_000).contains(&mono_ms(base)));
        }
        #[cfg(feature = "test-seams")]
        {
            // With the feature, what the variables say is read as documented, and anything else is the default.
            assert_eq!(seams::port_of(Some("7101")), 7101);
            for bad in [None, Some("0"), Some("x"), Some("70000")] {
                assert_eq!(seams::port_of(bad), agora_hub::discovery::DISCOVERY_PORT);
            }
            assert_eq!(seams::scale_of(Some("50")), 50);
            for bad in [None, Some("1"), Some("1001"), Some("x")] {
                assert_eq!(seams::scale_of(bad), 1);
            }
            assert_eq!(seams::peers_of(Some("7102, 7103")), Some(vec![7102, 7103]));
            assert_eq!(seams::peers_of(Some("")), None);
            assert_eq!(seams::peers_of(None), None);
        }
    }

    #[test]
    fn a_won_rounds_takeover_reads_as_the_auto_takeover() {
        let args = takeover_args(
            "blackview",
            "0.0.0.0:7444",
            &["box.lan".into(), "192.168.1.5".into()],
            Path::new("/home/u/.agora/data"),
            Path::new("/home/u/.agora/hub"),
        );
        let (words, o) = crate::split(&args).expect("parsed");
        assert_eq!(words, ["hub", "takeover"]);
        assert!(o.from_standby && o.yes && o.auto_takeover);
        assert!(!o.accept_unknown_lag && o.max_behind_positions.is_none() && o.from.is_none());
        assert_eq!(o.old_hub.as_deref(), Some("blackview"));
        assert_eq!(o.listen.as_deref(), Some("0.0.0.0:7444"));
        assert_eq!(o.names, ["box.lan", "192.168.1.5"]);
        assert_eq!(o.data.as_deref(), Some(Path::new("/home/u/.agora/data")));
        assert_eq!(o.hub_dir.as_deref(), Some(Path::new("/home/u/.agora/hub")));
        assert!(crate::route(&words, &o).is_some());
    }

    /// ADR-0086 Amendment E (t-3558 S6b): the file a won round leaves is read once, only from this user's own regular file, and holds
    /// only while it is fresh, for this machine among its voters and for the record the copy holds.
    #[test]
    fn a_won_round_is_taken_once_fresh_and_for_this_record() {
        let dir = std::env::temp_dir().join(format!("agora-won-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let record = v1::HubRecord {
            epoch: 3,
            hub_name: "blackview".into(),
            auto_takeover_until_ms: 5,
            ..Default::default()
        };
        let won = Won {
            epoch: 3,
            record_hash: agora_hub::hub_record::takeover_hash(&record),
            candidate: "gmktec".into(),
            voters: vec!["gmktec".into(), "mac".into()],
            at_ms: 1_000_000,
        };
        assert_eq!(take_won(&dir), None, "no file, no round");
        write_won(&dir, &won).unwrap();
        assert_eq!(take_won(&dir), Some(won.clone()));
        assert_eq!(take_won(&dir), None, "taken once");
        let now = won.at_ms + WON_FRESH_MS;
        assert!(won.holds("gmktec", &record, now));
        assert!(!won.holds("gmktec", &record, now + 1), "too old");
        assert!(
            !won.holds("gmktec", &record, won.at_ms - 1),
            "from the future"
        );
        assert!(!won.holds("mac", &record, now), "another machine's round");
        let newer = v1::HubRecord {
            serial: 2,
            ..record.clone()
        };
        assert!(!won.holds("gmktec", &newer, now), "another record");
        let without_me = Won {
            voters: vec!["mac".into()],
            ..won.clone()
        };
        assert!(!without_me.holds("gmktec", &record, now));
        assert!(won.is_for("gmktec", &record), "the stop does not age it");
        // Damaged, or not this user's own.
        for text in [
            "",
            "epoch 3\n",
            &format!("{}extra\n", won.render()),
            &won.render()
                .replace("candidate gmktec", "candidate gm ktec"),
        ] {
            agora_platform::write_private(&dir.join(WON_FILE), text.as_bytes()).unwrap();
            assert_eq!(take_won(&dir), None, "{text:?}");
            assert!(!dir.join(WON_FILE).exists());
        }
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            write_won(&dir, &won).unwrap();
            std::fs::set_permissions(dir.join(WON_FILE), std::fs::Permissions::from_mode(0o622))
                .unwrap();
            assert_eq!(take_won(&dir), None, "others can write it");
            let elsewhere = dir.join("elsewhere");
            agora_platform::write_private(&elsewhere, won.render().as_bytes()).unwrap();
            std::os::unix::fs::symlink(&elsewhere, dir.join(WON_FILE)).unwrap();
            assert_eq!(take_won(&dir), None, "a link");
            assert!(elsewhere.exists(), "only the link goes");
        }
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// ADR-0086 Amendment E (t-3558 S6a): a candidate whose takeover would refuse spends no vote (its own book untouched) and sends
    /// nothing; one that may not ask yet does not even look.
    #[test]
    fn a_refused_takeover_spends_no_vote_and_sends_nothing() {
        use agora_core::auto_takeover::{Standing, TakeoverMember, TakeoverPart, HUB_SILENCE_MS};
        let s = Standby::new("candidacy");
        let (key_pem, csr) = agora_hub::ca::new_device_request().unwrap();
        let cert = s.ca.issue_node("mac", &csr).unwrap().cert_pem;
        let der = agora_hub::vote_answer::pem_der(&cert).unwrap();
        let book = s.dir.join(VOTES_FILE);
        let listener = agora_hub::vote_answer::Listener::new(agora_hub::vote_answer::Config {
            port: 0,
            bind: std::net::Ipv4Addr::LOCALHOST,
            ipv6: None,
            facts: Box::new(move || {
                let m = |n: &str| TakeoverMember {
                    node_id: agora_core::ids::NodeId::new(n),
                    candidate: true,
                };
                Some(agora_hub::vote_answer::Facts {
                    group_id: "0123456789abcdef0123456789abcdef".into(),
                    ca_pem: String::new(),
                    node_id: "mac".into(),
                    cert_der: der.clone(),
                    hub: agora_core::ids::NodeId::new("hub"),
                    epoch: 1,
                    record_hash: "ab".repeat(32),
                    part: TakeoverPart {
                        members: vec![m("mac"), m("gmktec"), m("white")],
                        until_ms: u64::MAX,
                        signature_verified: true,
                    },
                })
            }),
            silent_for_ms: Box::new(|| HUB_SILENCE_MS + 1),
            enrolled: Box::new(|_: &str, _: &str, _: &[u8; 32]| true),
            sign: Box::new(move |b: &[u8]| sign_with(&key_pem, b)),
            book: book.clone(),
            write: agora_platform::write_private_durable,
            log: |_: &str| {},
        });
        listener.sync().unwrap();
        let asked = std::cell::Cell::new(0);
        let targets = || {
            asked.set(asked.get() + 1);
            agora_hub::vote_ask::loopback(&[])
        };
        let mut c = Candidacy::default();
        let step = |c: &mut Candidacy, silent_for_ms: u64| {
            c.step(
                &listener,
                &s.look(),
                Standing {
                    silent_for_ms,
                    fenced: false,
                },
                &targets,
                &|_: &str, _: &str, _: &[u8; 32]| true,
                &|_: &[u8]| None,
                Duration::from_millis(100),
            )
        };
        // Its wait not over: nothing is looked at.
        assert_eq!(step(&mut c, 1_000), Step::Idle);
        // The owner's key not trusted here: refused before any vote, its own included.
        assert_eq!(step(&mut c, HUB_SILENCE_MS + 1), Step::Refused("owner_key"));
        assert!(!book.exists());
        assert_eq!(asked.get(), 0);
        // Trusted: a round runs, its own vote is kept first.
        s.trust(true);
        let ran = step(&mut c, HUB_SILENCE_MS + 1);
        assert!(
            matches!(ran, Step::Ran(Ok(ref r)) if r.granted == 1 && !r.reached()),
            "{ran:?}"
        );
        assert_eq!(std::fs::read_to_string(&book).unwrap(), "1 mac\n");
        assert_eq!(asked.get(), 1);
        // The next round waits its turn.
        assert_eq!(step(&mut c, HUB_SILENCE_MS + 1), Step::Idle);
    }

    /// `head` is exactly two integers; anything else (one, three, a word, a link, too long) is not known.
    #[test]
    fn the_head_is_read_strictly() {
        let dir = scratch("head");
        let head = |text: &str| {
            std::fs::write(dir.join(standby_copy::HEAD_FILE), text).unwrap();
            read_head(&dir)
        };
        assert_eq!(read_head(&dir), None, "no head file");
        assert_eq!(head("120 5000\n"), Some((120, 5000)));
        assert_eq!(head("120 5000"), Some((120, 5000)));
        for bad in [
            "",
            "120\n",
            "120 5000 7\n",
            "x 5000\n",
            "120 -5\n",
            "120 5000x\n",
        ] {
            assert_eq!(head(bad), None, "{bad:?}");
        }
        assert_eq!(head(&"1".repeat(10_000)), None, "too long");
        #[cfg(unix)]
        {
            let elsewhere = dir.join("elsewhere");
            std::fs::write(&elsewhere, "120 5000\n").unwrap();
            std::fs::remove_file(dir.join(standby_copy::HEAD_FILE)).unwrap();
            std::os::unix::fs::symlink(&elsewhere, dir.join(standby_copy::HEAD_FILE)).unwrap();
            assert_eq!(read_head(&dir), None, "through a link");
        }
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// The lag is at least the positions the copy lacked of the head its welcome named; unknown without a head, without a run that was
    /// running all along since the head was learned, or with nothing committed since then.
    #[test]
    fn the_lag_is_measured_from_the_head_and_what_was_committed() {
        let ran = Some(1_000);
        let at_least = |positions: u64| Lag::AtLeast {
            positions,
            head_at_ms: 5_000,
        };
        assert_eq!(
            behind(None, Some((10, 9_000)), ran, false),
            Lag::Unknown,
            "no head"
        );
        assert_eq!(behind(None, None, ran, false), Lag::Unknown);
        assert_eq!(
            behind(Some((100, 5_000)), Some((40, 65_000)), ran, false),
            at_least(60)
        );
        assert_eq!(
            behind(Some((100, 5_000)), Some((40, 5_000)), ran, false),
            at_least(60)
        );
        // agent-113's review: a copy far behind that committed a little a second after the head is behind by its positions.
        assert_eq!(
            behind(Some((1_000_000, 5_000)), Some((40, 6_000)), ran, false),
            at_least(999_960)
        );
        assert_eq!(
            behind(Some((100, 5_000)), Some((40, 4_999)), ran, false),
            Lag::Unknown,
            "committed before the head was learned"
        );
        assert_eq!(
            behind(Some((100, 5_000)), None, ran, false),
            Lag::Unknown,
            "nothing committed"
        );
        // Ruling (a): no run running when the takeover began, or one started after the head was learned: writes made while none ran
        // are not in the copy and cannot be counted.
        assert_eq!(
            behind(Some((10, 5_000)), Some((10, 9_000)), None, false),
            Lag::Unknown,
            "not running"
        );
        assert_eq!(
            behind(Some((10, 5_000)), Some((10, 9_000)), Some(5_001), false),
            Lag::Unknown,
            "started after the head"
        );
        assert_eq!(
            behind(Some((10, 5_000)), Some((10, 9_000)), Some(5_000), false),
            at_least(0),
            "started as the head was learned"
        );
    }

    /// F2403 (agent-182's replication audit): the standby learns the hub's head only at a welcome, so a copy that reached it (a
    /// standby connected and acknowledging, but slower than the hub) is not known to be caught up: the hub may have stored and sent
    /// positions since that the copy lacks. Never "0 behind" from a stale head: at least 0, the rest not known.
    #[test]
    fn a_copy_that_reached_its_welcomes_head_is_not_known_to_be_caught_up() {
        let ran = Some(1_000);
        let past_head = Lag::AtLeast {
            positions: 0,
            head_at_ms: 5_000,
        };
        assert_eq!(
            behind(Some((10, 5_000)), Some((15, 9_000)), ran, false),
            past_head,
            "past the head"
        );
        assert_eq!(
            behind(Some((10, 5_000)), Some((10, 9_000)), ran, false),
            past_head,
            "at the head"
        );
        assert_eq!(
            behind(Some((10, 5_000)), Some((12, 1_000)), ran, false),
            past_head
        );
        assert_eq!(
            behind(Some((0, 5_000)), None, ran, false),
            past_head,
            "an empty hub"
        );
    }

    /// ADR-0086 Amendment D: when the head came on the stream and the run was running all along since it was learned, the lag at the
    /// last contact is known exactly (the head minus what the copy acknowledged), whenever it committed; without a head, or without such
    /// a run (agent-192's review: the hub's writes after the last contact were never heard), the interim stays.
    #[test]
    fn a_head_on_the_stream_makes_the_lag_known() {
        let ran = Some(1_000);
        let known = |positions: u64| Lag::Known {
            positions,
            head_at_ms: 5_000,
        };
        assert_eq!(
            behind(Some((100, 5_000)), Some((40, 4_000)), ran, true),
            known(60)
        );
        assert_eq!(
            behind(Some((100, 5_000)), Some((100, 4_999)), ran, true),
            known(0)
        );
        assert_eq!(behind(Some((100, 5_000)), None, ran, true), known(100));
        // An acknowledgement past the head (written after a later frame than the head's): never below 0.
        assert_eq!(
            behind(Some((100, 5_000)), Some((120, 6_000)), ran, true),
            known(0)
        );
        assert_eq!(
            behind(None, Some((40, 4_000)), Some(1_000), true),
            Lag::Unknown
        );
        // No run running all along since the head was learned: the interim's answer, never a known lag.
        assert_eq!(
            behind(Some((100, 5_000)), Some((40, 6_000)), None, true),
            Lag::Unknown,
            "not running"
        );
        assert_eq!(
            behind(Some((100, 5_000)), Some((40, 6_000)), Some(5_001), true),
            Lag::Unknown,
            "started after the head"
        );
    }

    /// The mark that the head came on the stream is a regular file; a link or a folder in its place is not it.
    #[test]
    fn the_head_on_the_stream_is_marked_by_a_regular_file_only() {
        let dir = scratch("head-stream");
        assert!(!head_on_stream(&dir));
        std::fs::write(dir.join(standby_copy::HEAD_STREAM_FILE), "stream\n").unwrap();
        assert!(head_on_stream(&dir));
        std::fs::remove_file(dir.join(standby_copy::HEAD_STREAM_FILE)).unwrap();
        std::fs::create_dir(dir.join(standby_copy::HEAD_STREAM_FILE)).unwrap();
        assert!(!head_on_stream(&dir));
        std::fs::remove_dir(dir.join(standby_copy::HEAD_STREAM_FILE)).unwrap();
        #[cfg(unix)]
        {
            std::fs::write(dir.join("elsewhere"), "stream\n").unwrap();
            std::os::unix::fs::symlink(
                dir.join("elsewhere"),
                dir.join(standby_copy::HEAD_STREAM_FILE),
            )
            .unwrap();
            assert!(!head_on_stream(&dir), "through a link");
        }
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// `session` names the running run only while its process (pid and start time) runs; anything else is no run.
    #[test]
    fn the_session_names_only_a_live_run() {
        let dir = scratch("session");
        let session = |text: &str| {
            std::fs::write(dir.join(SESSION_FILE), text).unwrap();
            running_since(&dir)
        };
        assert_eq!(running_since(&dir), None, "no session file");
        let pid = std::process::id();
        let start = agora_platform::process_start_time(pid).unwrap();
        assert_eq!(session(&format!("{pid} {start} 1234\n")), Some(1234));
        assert_eq!(
            session(&format!("{pid} {} 1234\n", start + 1)),
            None,
            "another process of that pid"
        );
        assert_eq!(session(&format!("{pid} {start}\n")), None);
        assert_eq!(session(&format!("{pid} {start} 1234 5\n")), None);
        assert_eq!(session(&format!("{pid} {start} x\n")), None);
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// A takeover from the copy is refused for each state that says the copy is not the hub's.
    #[test]
    fn unpromotable_copies_are_named() {
        let dir = scratch("unpromotable");
        let files = |state: Option<&str>| Files {
            state: state.map(|w| {
                let (word, detail) = w.split_once(' ').unwrap_or((w, ""));
                (word.to_string(), 1, detail.to_string())
            }),
            ..Files::default()
        };
        assert_eq!(
            unpromotable(&files(Some("following wss://h")), &dir),
            Some("cli-takeover-standby-no-copy"),
            "no copy file"
        );
        std::fs::write(dir.join(standby_copy::COPY_FILE), b"").unwrap();
        assert_eq!(unpromotable(&files(Some("following wss://h")), &dir), None);
        assert_eq!(unpromotable(&files(None), &dir), None);
        assert_eq!(unpromotable(&files(Some("down closed")), &dir), None);
        let revoked = Files {
            revoked: Some(5),
            ..files(Some("following wss://h"))
        };
        assert_eq!(
            unpromotable(&revoked, &dir),
            Some("cli-takeover-standby-revoked")
        );
        let withdrawn = Files {
            withdrawn: Some((5, "tui-1".into())),
            ..files(None)
        };
        assert_eq!(
            unpromotable(&withdrawn, &dir),
            Some("cli-takeover-standby-no-copy")
        );
        for (state, want) in [
            ("diverged digest", "cli-takeover-standby-diverged"),
            ("diverged_kept digest", "cli-takeover-standby-diverged"),
            ("copy_unwritable", "cli-takeover-standby-broken"),
            ("copy_unreadable", "cli-takeover-standby-broken"),
            ("refused hub.standby_schema", "cli-takeover-standby-schema"),
            ("other_group", "cli-takeover-standby-other-group"),
            ("older_epoch", "cli-takeover-standby-newer"),
            ("refused hub.superseded", "cli-takeover-standby-newer"),
            ("withdrawal_replayed", "cli-takeover-standby-unsure"),
            ("withdrawn tui-1", "cli-takeover-standby-unsure"),
            ("revoked", "cli-takeover-standby-unsure"),
            ("refused internal", "cli-takeover-standby-unsure"),
            ("refused", "cli-takeover-standby-unsure"),
            ("needs_snapshot", "cli-takeover-standby-unsure"),
            ("too_big", "cli-takeover-standby-unsure"),
            ("no_space", "cli-takeover-standby-unsure"),
            ("a_word_of_a_newer_build", "cli-takeover-standby-unsure"),
        ] {
            assert_eq!(
                unpromotable(&files(Some(state)), &dir),
                Some(want),
                "{state}"
            );
        }
        // Fenced off by the hub it followed, whatever it said since (agent-113's review: superseded, then down).
        for (why, want) in [
            ("hub.superseded", "cli-takeover-standby-newer"),
            ("older_epoch", "cli-takeover-standby-newer"),
            ("other_group", "cli-takeover-standby-other-group"),
            ("", "cli-takeover-standby-unsure"),
        ] {
            let fenced = Files {
                fenced: Some(why.into()),
                ..files(Some("down closed"))
            };
            assert_eq!(unpromotable(&fenced, &dir), Some(want), "{why}");
        }
        // A state file that is there but is not a state.
        let unreadable = Files {
            state_unreadable: true,
            ..files(None)
        };
        assert_eq!(
            unpromotable(&unreadable, &dir),
            Some("cli-takeover-standby-unsure")
        );
        for neutral in [
            "refused hub.standby_not_allowed",
            "refused rate.limited",
            "connecting wss://h",
            "no_link",
        ] {
            assert_eq!(unpromotable(&files(Some(neutral)), &dir), None, "{neutral}");
        }
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// What fences the copy off is marked and stays; anything else leaves the mark as it is.
    #[test]
    fn only_a_newer_epoch_or_another_group_fences_the_copy() {
        let dir = scratch("fence");
        for word in [
            "hub.standby_not_allowed",
            "rate.limited",
            "digest",
            "too_big",
            "closed",
        ] {
            fence(&dir, word).unwrap();
            assert!(!dir.join(FENCED_FILE).exists(), "{word}");
        }
        for word in ["hub.superseded", "older_epoch", "other_group"] {
            fence(&dir, word).unwrap();
            assert_eq!(Files::read(&dir).fenced.as_deref(), Some(word));
            // A later word that does not fence leaves it.
            fence(&dir, "closed").unwrap();
            assert_eq!(Files::read(&dir).fenced.as_deref(), Some(word));
            std::fs::remove_file(dir.join(FENCED_FILE)).unwrap();
        }
        // A mark that cannot be written is an error (the caller then says `copy_unwritable`, which refuses), never a silent miss.
        std::fs::create_dir(dir.join(FENCED_FILE)).unwrap();
        assert!(fence(&dir, "older_epoch").is_err());
        assert!(fence(&dir, "closed").is_ok(), "nothing to write");
        std::fs::remove_dir(dir.join(FENCED_FILE)).unwrap();
        std::fs::write(dir.join(standby_copy::COPY_FILE), b"").unwrap();
        let unwritable = Files {
            state: Some(("copy_unwritable".into(), 1, "fence".into())),
            ..Files::default()
        };
        assert_eq!(
            unpromotable(&unwritable, &dir),
            Some("cli-takeover-standby-broken")
        );
        std::fs::remove_file(dir.join(standby_copy::COPY_FILE)).unwrap();
        // A state file that is there but not a state is told apart from none.
        assert!(!Files::read(&dir).state_unreadable);
        std::fs::write(dir.join(STATE_FILE), "\n").unwrap();
        assert!(Files::read(&dir).state_unreadable);
        std::fs::write(dir.join(STATE_FILE), "following 1 x\n").unwrap();
        assert!(!Files::read(&dir).state_unreadable);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn auto_and_manual_takeover_require_the_same_free_folder() {
        let s = Standby::new("same-folder");
        s.trust(true);
        let check = |free| {
            assert_eq!(
                crate::takeovercmd::auto_refusal_copy(&s.look()).is_ok(),
                free
            );
            assert_eq!(Made::prepare(&s.hub_dir, &say("en")).is_ok(), free);
        };
        check(true);
        std::fs::create_dir(&s.hub_dir).unwrap();
        check(true);
        let lock = s.hub_dir.join("hub.db.lock");
        std::fs::write(&lock, b"").unwrap();
        check(true);
        std::fs::remove_file(lock).unwrap();
        std::fs::create_dir(s.hub_dir.join(format!("{STAGE}{}", "a".repeat(32)))).unwrap();
        check(true);
        std::fs::write(s.hub_dir.join("mine"), b"keep").unwrap();
        check(false);
    }

    #[cfg(unix)]
    #[test]
    fn a_linked_empty_destination_is_made_private_before_publication() {
        use std::os::unix::fs::{symlink, PermissionsExt};
        let root = scratch("linked-hub");
        let target = root.join("volume");
        let link = root.join("hub");
        symlink(&target, &link).unwrap();
        assert!(Made::prepare(&link, &say("en")).is_err());
        std::fs::create_dir(&target).unwrap();
        std::fs::set_permissions(&target, std::fs::Permissions::from_mode(0o775)).unwrap();
        let mut m = Made::prepare(&link, &say("en")).unwrap();
        assert_eq!(
            std::fs::metadata(&target).unwrap().permissions().mode() & 0o777,
            0o700
        );
        assert_eq!(
            m.dir.parent(),
            Some(target.canonicalize().unwrap().as_path())
        );
        for name in ["ca.key", "ca.pem", "record", "hub.db"] {
            std::fs::write(m.dir.join(name), name).unwrap();
        }
        m.publish(&link, "record").unwrap();
        drop(m);
        assert!(link.is_symlink() && link.join("hub.db").exists());
        assert_eq!(
            std::fs::metadata(target).unwrap().permissions().mode() & 0o777,
            0o700
        );
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn fallback_publication_keeps_the_lock_and_never_takes_an_occupied_name() {
        let root = scratch("fallback");
        for (i, method) in [Install::Link, Install::Copy, Install::Rename]
            .into_iter()
            .enumerate()
        {
            let dest = root.join(i.to_string());
            let mut m = Made::prepare(&dest, &say("en")).unwrap();
            m.install = method;
            for name in ["ca.key", "ca.pem", "record", "hub.db"] {
                std::fs::write(m.dir.join(name), name).unwrap();
            }
            std::fs::write(m.dir.join("hub.db-wal"), b"uncheckpointed").unwrap();
            assert!(m.publish(&dest, "record").is_err());
            assert!(!dest.exists());
            std::fs::remove_file(m.dir.join("hub.db-wal")).unwrap();
            // A late conflict after two names were installed. Roll back only our own names.
            let conflict = root.join(format!("conflict-{i}"));
            std::fs::create_dir(&conflict).unwrap();
            std::fs::write(conflict.join("record"), b"other").unwrap();
            assert!(m
                .install_files(&conflict, &["ca.key", "ca.pem", "record", "hub.db"])
                .is_err());
            assert_eq!(std::fs::read(conflict.join("record")).unwrap(), b"other");
            assert_eq!(std::fs::read_dir(conflict).unwrap().count(), 1);
            m.publish(&dest, "record").unwrap();
            drop(m);
            for name in ["ca.key", "ca.pem", "record", "hub.db"] {
                let target = dest.join(name);
                let src = root.join("other");
                std::fs::write(&src, "other").unwrap();
                assert!(method.put(&src, &target).is_err());
                assert_eq!(std::fs::read_to_string(target).unwrap(), name);
            }
        }
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn the_hub_folder_loses_only_what_the_takeover_made() {
        let root = scratch("made");
        let s = say("en");
        let deep = root.join("a/b/hub");
        let made = Made::prepare(&deep, &s).unwrap();
        assert!(!deep.exists());
        assert_eq!(made.dir.parent(), deep.parent());
        assert!(super::scratch(&made.dir.join("hub.db")));
        assert!(agora_platform::create_private_dir_new(&made.dir).is_err());
        std::fs::write(made.dir.join("ca.key"), b"x").unwrap();
        drop(made);
        assert!(!root.join("a").exists());
        assert!(root.exists());

        let dest = root.join("hub");
        let fill = |m: &Made| {
            for n in ["ca.key", "ca.pem", "record", "hub.db"] {
                std::fs::write(m.dir.join(n), n).unwrap();
            }
        };
        // A new destination appeared while the person considered the question. Never replace it.
        let mut made = Made::prepare(&dest, &s).unwrap();
        fill(&made);
        std::fs::create_dir(&dest).unwrap();
        assert!(made.publish(&dest, "record").is_err());
        drop(made);
        assert_eq!(std::fs::read_dir(&dest).unwrap().count(), 0);
        // A file added to an initially empty destination survives both refusal and cleanup.
        for n in [
            "mine",
            "hub.db.before-import-20261204",
            "hub.db.log-without-database",
        ] {
            let mut made = Made::prepare(&dest, &s).unwrap();
            assert_eq!(
                made.dir.parent(),
                Some(dest.canonicalize().unwrap().as_path())
            );
            fill(&made);
            std::fs::write(dest.join(n), b"safe").unwrap();
            assert!(made.publish(&dest, "record").is_err());
            drop(made);
            assert_eq!(std::fs::read(dest.join(n)).unwrap(), b"safe");
            assert!(matches!(Made::prepare(&dest, &s), Err(None)));
            std::fs::remove_file(dest.join(n)).unwrap();
        }
        let lock = agora_platform::open_lock_private(&dest.join("hub.db.lock")).unwrap();
        // Another test's child can hold the earlier publish's lock until its exec. Wait only for that brief handoff.
        let until = std::time::Instant::now() + std::time::Duration::from_secs(10);
        while let Err(e) = lock.try_lock() {
            let e = std::io::Error::from(e);
            assert_eq!(e.kind(), std::io::ErrorKind::WouldBlock, "{e}");
            assert!(std::time::Instant::now() < until, "still locked");
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
        let mut made = Made::prepare(&dest, &s).unwrap();
        fill(&made);
        assert!(made.publish(&dest, "record").is_err());
        assert!(!dest.join("ca.key").exists());
        drop(lock);
        // A child that another test of this program is just starting holds the lock too, until its exec.
        let until = std::time::Instant::now() + std::time::Duration::from_secs(10);
        while let Err(e) = made.publish(&dest, "record") {
            assert_eq!(e.kind(), std::io::ErrorKind::WouldBlock, "{e}");
            assert!(std::time::Instant::now() < until, "still locked");
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
        drop(made);
        assert!(dest.join("hub.db.lock").exists());
        assert_eq!(std::fs::read(dest.join("hub.db")).unwrap(), b"hub.db");
        assert!(matches!(Made::prepare(&dest.join("hub.db"), &s), Err(None)));
        let _ = std::fs::remove_dir_all(&root);
    }
}
