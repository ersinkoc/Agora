//! ADR-0086 Amendment E, the plan's S1 (t-3558): the hub only watches its lease and never acts on it.
//!
//! While automatic takeover is off, the hub still counts, on its monotonic clock, how often it would have lost the 60 s lease
//! (`agora_core::auto_takeover::HubLease`) with the machines the owner could list. Those are the machines holding a standby grant in
//! force, since Amendment E lets only such a machine be listed. The counts measure the real network (Wi-Fi, sleep) before anything
//! acts on them. Nothing here refuses, records an event or writes an audit row; the caller writes [`Observer::render`] to
//! [`FILE`] in the hub folder, and `agora status` reads it back with [`Observed::parse`].
//!
//! The file is bounded: counters and the last episode only, never a growing list.
//!
//! The plan's S4: once the record in force has a takeover part in force that names this hub's machine (the owner turned automatic
//! takeover on), the same watch counts that part's members instead, every [`ENFORCED_TICK_MS`], and acts: below a majority the hub
//! serves no window and no machine (`hub.lease_lapsed`) until a majority is back, through [`LeaseGate`], which the serve paths read
//! with no lock. Each change is an audit row (`hub.lease_lapsed[heard=K,of=N]`, `hub.lease_regained`). A standby's replication
//! connection is never refused: it is how the hub hears its members again.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};

use agora_core::auto_takeover::{
    HubLease, LeaseChange, TakeoverMember, TakeoverPart, HUB_SILENCE_MS, MIN_MEMBERS,
};
use agora_core::ids::NodeId;

use crate::hub::Hub;

/// The file in the hub folder.
pub const FILE: &str = "lease-observed";
/// How often the hub looks.
pub const TICK_MS: u64 = 5_000;
/// How often the hub looks while its lease is enforced (S4). With the 60 s lease and the serve paths' 10 s recheck, a hub that lost
/// its majority has stopped serving after at most about 71 s, before a candidate's 90 s of silence end.
pub const ENFORCED_TICK_MS: u64 = 1_000;
/// While the lease is enforced, a look older than this counts as lapsed (fail closed): the watch thread stalled, or the process was
/// suspended and has not looked since it resumed.
pub const STALE_MS: u64 = 5_000;
/// The wall clock ran this much further than the monotonic one between two looks: the process was suspended, and what it heard
/// before does not count (ADR-0070's clock check, as `HubLease::resumed` asks).
pub const RESUME_JUMP_MS: u64 = 10_000;
/// The file is written on each change and at least this often.
pub const WRITE_EVERY_MS: u64 = 60_000;
/// The file's format.
const VERSION: u64 = 1;

/// What the hub watched, as the file holds it.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Observed {
    /// When the watch began (this hub process), wall ms.
    pub since_ms: u64,
    /// When the file was written, wall ms.
    pub updated_ms: u64,
    /// The lease would apply now: at least [`MIN_MEMBERS`] machines hold a grant in force, so three machines with the hub.
    pub applies: bool,
    /// The machines a majority is counted of: those members and the hub.
    pub machines: u64,
    /// The machines heard within the lease window now, the hub included.
    pub heard: u64,
    /// The hub would serve now (always while the lease does not apply).
    pub would_serve: bool,
    /// How many times the lease would have lapsed since `since_ms`.
    pub lapses: u64,
    /// The last lapse began then (wall ms), having heard `last_lapse_heard` of `last_lapse_of`; 0 for none.
    pub last_lapse_ms: u64,
    pub last_lapse_heard: u64,
    pub last_lapse_of: u64,
    /// The last lapse ended then (wall ms); 0 for none yet.
    pub last_regain_ms: u64,
    /// The longest lapse and all lapses together (monotonic ms; an ongoing one counts up to the last look).
    pub longest_lapse_ms: u64,
    pub total_lapsed_ms: u64,
    /// The suspends the hub noticed.
    pub resumes: u64,
    /// The lease is enforced (S4): the record's takeover part is in force, so the hub serves only while `would_serve`.
    pub enforced: bool,
}

impl Observed {
    /// The file's text: one `key=value` per line.
    pub fn render(&self) -> String {
        let b = |v: bool| u64::from(v);
        [
            ("version", VERSION),
            ("since_ms", self.since_ms),
            ("updated_ms", self.updated_ms),
            ("applies", b(self.applies)),
            ("machines", self.machines),
            ("heard", self.heard),
            ("would_serve", b(self.would_serve)),
            ("lapses", self.lapses),
            ("last_lapse_ms", self.last_lapse_ms),
            ("last_lapse_heard", self.last_lapse_heard),
            ("last_lapse_of", self.last_lapse_of),
            ("last_regain_ms", self.last_regain_ms),
            ("longest_lapse_ms", self.longest_lapse_ms),
            ("total_lapsed_ms", self.total_lapsed_ms),
            ("resumes", self.resumes),
            ("enforced", b(self.enforced)),
        ]
        .iter()
        .map(|(k, v)| format!("{k}={v}\n"))
        .collect()
    }

    /// The file read back; `None` for another version or a file that is not one (a missing key reads as 0).
    pub fn parse(text: &str) -> Option<Self> {
        let values = key_values(text)?;
        let n = |k: &str| values.get(k).copied().unwrap_or(0);
        Some(Self {
            since_ms: n("since_ms"),
            updated_ms: n("updated_ms"),
            applies: n("applies") == 1,
            machines: n("machines"),
            heard: n("heard"),
            would_serve: n("would_serve") == 1,
            lapses: n("lapses"),
            last_lapse_ms: n("last_lapse_ms"),
            last_lapse_heard: n("last_lapse_heard"),
            last_lapse_of: n("last_lapse_of"),
            last_regain_ms: n("last_regain_ms"),
            longest_lapse_ms: n("longest_lapse_ms"),
            total_lapsed_ms: n("total_lapsed_ms"),
            resumes: n("resumes"),
            enforced: n("enforced") == 1,
        })
    }
}

/// The watch: plain data, fed the time and what the hub heard at each look.
#[derive(Debug, Clone)]
pub struct Observer {
    lease: HubLease,
    seen: Observed,
    /// The last look's clocks (monotonic ms, wall ms).
    last: Option<(u64, u64)>,
    /// Only frames after this monotonic ms count: the last resume from a suspend.
    floor_ms: Option<u64>,
    /// An ongoing lapse began at this monotonic ms.
    lapsed_at: Option<u64>,
    /// The longest lapse that ended, so an ongoing one can be added to it at each look.
    ended_longest_ms: u64,
    ended_total_ms: u64,
    written_ms: Option<u64>,
    /// The last look's change of the lease, if any.
    change: Option<LeaseChange>,
}

impl Observer {
    pub fn new(now_wall_ms: u64) -> Self {
        Self {
            lease: HubLease::new(),
            seen: Observed {
                since_ms: now_wall_ms,
                would_serve: true,
                ..Observed::default()
            },
            last: None,
            floor_ms: None,
            lapsed_at: None,
            ended_longest_ms: 0,
            ended_total_ms: 0,
            written_ms: None,
            change: None,
        }
    }

    /// One look. `members`: the machines holding a standby grant in force. `enforced`: the record's takeover part when it is in
    /// force and names this hub's machine; then its members are counted instead, and the answer is acted on. `heard`: by machine,
    /// the monotonic ms its replication connection last sent a frame. Returns whether the file is due now: something changed, or
    /// [`WRITE_EVERY_MS`] passed.
    pub fn look(
        &mut self,
        members: &[String],
        enforced: Option<&TakeoverPart>,
        heard: &HashMap<String, u64>,
        now_mono_ms: u64,
        now_wall_ms: u64,
    ) -> bool {
        let before = self.seen.clone();
        if let Some((mono, wall)) = self.last {
            let mono_step = now_mono_ms.saturating_sub(mono);
            if now_wall_ms.saturating_sub(wall) > mono_step.saturating_add(RESUME_JUMP_MS) {
                self.lease.resumed();
                self.seen.resumes += 1;
                self.floor_ms = Some(now_mono_ms);
            }
        }
        self.last = Some((now_mono_ms, now_wall_ms));
        for (node, &at) in heard {
            if self.floor_ms.is_none_or(|floor| at > floor) {
                self.lease.heard(&NodeId::new(node.as_str()), at);
            }
        }
        let part = match enforced {
            Some(p) => Some(p.clone()),
            None => (members.len() >= MIN_MEMBERS).then(|| TakeoverPart {
                members: members
                    .iter()
                    .map(|m| TakeoverMember {
                        node_id: NodeId::new(m.as_str()),
                        candidate: false,
                    })
                    .collect(),
                until_ms: u64::MAX,
                signature_verified: true,
            }),
        };
        let check = self.lease.check(part.as_ref(), now_mono_ms);
        self.change = check.change;
        self.seen.enforced = enforced.is_some();
        self.seen.applies = part.is_some();
        self.seen.machines = part.as_ref().map_or(0, |p| p.machines() as u64);
        self.seen.heard = part
            .as_ref()
            .map_or(0, |p| self.lease.count(p, now_mono_ms) as u64);
        self.seen.would_serve = check.serves;
        match check.change {
            Some(LeaseChange::Lapsed { heard, of }) => {
                self.seen.lapses += 1;
                self.seen.last_lapse_ms = now_wall_ms;
                self.seen.last_lapse_heard = heard as u64;
                self.seen.last_lapse_of = of as u64;
                self.lapsed_at = Some(now_mono_ms);
            }
            Some(LeaseChange::Regained) => {
                self.seen.last_regain_ms = now_wall_ms;
                if let Some(at) = self.lapsed_at.take() {
                    let lasted = now_mono_ms.saturating_sub(at);
                    self.ended_longest_ms = self.ended_longest_ms.max(lasted);
                    self.ended_total_ms = self.ended_total_ms.saturating_add(lasted);
                }
            }
            None => {}
        }
        let ongoing = self
            .lapsed_at
            .map_or(0, |at| now_mono_ms.saturating_sub(at));
        self.seen.longest_lapse_ms = self.ended_longest_ms.max(ongoing);
        self.seen.total_lapsed_ms = self.ended_total_ms.saturating_add(ongoing);
        // The durations grow while a lapse goes on; that alone is no change worth a write before the next minute's.
        let changed = Observed {
            longest_lapse_ms: before.longest_lapse_ms,
            total_lapsed_ms: before.total_lapsed_ms,
            ..self.seen.clone()
        } != before;
        // Not applicable (fewer than three machines, almost every hub): written once, then only on a change, so an idle hub writes
        // nothing.
        let due = changed
            || self.written_ms.is_none_or(|w| {
                self.seen.applies && now_wall_ms.saturating_sub(w) >= WRITE_EVERY_MS
            });
        if due {
            self.written_ms = Some(now_wall_ms);
            self.seen.updated_ms = now_wall_ms;
        }
        due
    }

    /// What the file holds after the last look.
    pub fn observed(&self) -> &Observed {
        &self.seen
    }

    /// The last look's change of the lease, if any.
    pub fn change(&self) -> Option<LeaseChange> {
        self.change
    }
}

/// The hub lease's gate (S4): written by the watch after each look, read by the serve paths with no lock and no store read. How old the
/// last look is, is measured on the monotonic clock from the gate's own start (agent-224's S4 review): a wall clock set back by NTP
/// must not keep a stalled watch's look fresh (fail open), nor a jump forward pause the hub for nothing. That clock stands still while a
/// machine on Linux or macOS sleeps, so the age is also measured on one that does not (F518960,
/// [`agora_platform::sleep_counting_ms`]): a hub that wakes serves nothing until the watch has looked again.
#[derive(Debug)]
pub struct LeaseGate {
    enforced: AtomicBool,
    serves: AtomicBool,
    /// When the last look was set, in monotonic ms since `base`.
    looked_ms: AtomicU64,
    /// The same on the clock that counts sleep; 0 when that clock could not be read.
    looked_boot_ms: AtomicU64,
    base: Instant,
}

impl Default for LeaseGate {
    fn default() -> Self {
        Self {
            enforced: AtomicBool::new(false),
            serves: AtomicBool::new(false),
            looked_ms: AtomicU64::new(0),
            looked_boot_ms: AtomicU64::new(0),
            base: Instant::now(),
        }
    }
}

impl LeaseGate {
    fn since_base(&self, at: Instant) -> u64 {
        u64::try_from(at.saturating_duration_since(self.base).as_millis()).unwrap_or(u64::MAX)
    }

    /// The last look: whether the lease is enforced and whether the hub serves, set now by a look that began now.
    pub fn set(&self, enforced: bool, serves: bool) {
        self.set_looked(enforced, serves, agora_platform::sleep_counting_ms());
    }

    /// [`Self::set`] by a look that began at `began_ms` on the clock that counts sleep: a machine that slept during the look heard its
    /// answers before the sleep, so the look is as old as its start.
    fn set_looked(&self, enforced: bool, serves: bool, began_ms: Option<u64>) {
        self.set_with(enforced, serves, Instant::now(), began_ms);
    }

    /// [`Self::set`] at `at` on the monotonic clock and `boot_ms` on the one that counts sleep.
    fn set_with(&self, enforced: bool, serves: bool, at: Instant, boot_ms: Option<u64>) {
        self.looked_boot_ms
            .store(boot_ms.unwrap_or(0), Ordering::Release);
        self.serves.store(serves, Ordering::Release);
        self.looked_ms.store(self.since_base(at), Ordering::Release);
        self.enforced.store(enforced, Ordering::Release);
    }

    /// What the last look set: (enforced, serves).
    pub fn state(&self) -> (bool, bool) {
        (
            self.enforced.load(Ordering::Acquire),
            self.serves.load(Ordering::Acquire),
        )
    }

    /// Whether the hub serves no window and no machine now (`hub.lease_lapsed`): the lease is enforced, and the last look heard
    /// less than a majority or is older than [`STALE_MS`] on the monotonic clock or on the one that counts sleep.
    /// When that second clock cannot be read, the monotonic one alone decides, so a sleep goes unseen for up to one look.
    pub fn lapsed(&self) -> bool {
        self.lapsed_with(Instant::now(), agora_platform::sleep_counting_ms)
    }

    /// [`Self::lapsed`] at `now` on the monotonic clock (tests).
    pub fn lapsed_at(&self, now: Instant) -> bool {
        self.lapsed_with(now, || None)
    }

    /// Whether the last look is too old on the clock that counts sleep. A clock that cannot be read says nothing.
    fn slept_past(&self, boot_ms: Option<u64>) -> bool {
        let looked = self.looked_boot_ms.load(Ordering::Acquire);
        looked > 0 && boot_ms.is_some_and(|now| now.saturating_sub(looked) > STALE_MS)
    }

    /// `boot_ms` is read only while the lease is enforced.
    fn lapsed_with(&self, now: Instant, boot_ms: impl FnOnce() -> Option<u64>) -> bool {
        self.enforced.load(Ordering::Acquire)
            && (!self.serves.load(Ordering::Acquire)
                || self
                    .since_base(now)
                    .saturating_sub(self.looked_ms.load(Ordering::Acquire))
                    > STALE_MS
                || self.slept_past(boot_ms()))
    }
}

/// One look at `hub`: the machines holding a grant in force now, and when each one's replication connection last sent a frame, on the
/// monotonic clock counted from `base`. Reads the store (the grants' certificates and signers): off the runtime.
pub fn look(hub: &Hub, observer: &mut Observer, base: Instant, now_wall_ms: u64) -> bool {
    // Before anything is read: see `LeaseGate::set_looked`.
    let began_ms = agora_platform::sleep_counting_ms();
    let now = Instant::now();
    let mono = |at: Instant| {
        u64::try_from(at.saturating_duration_since(base).as_millis()).unwrap_or(u64::MAX)
    };
    let enforced = enforced_part(hub, now_wall_ms);
    let mut members: Vec<String> = match enforced {
        Some(_) => Vec::new(),
        None => hub
            .standby_grants()
            .into_iter()
            .map(|k| k.grant.node_id)
            .filter(|node| hub.standby_in_force(node, now_wall_ms))
            .collect(),
    };
    members.sort();
    members.dedup();
    let heard: HashMap<String, u64> = hub
        .replication()
        .last_heard()
        .into_iter()
        .map(|(node, at)| (node, mono(at)))
        .collect();
    let due = observer.look(&members, enforced.as_ref(), &heard, mono(now), now_wall_ms);
    let seen = observer.observed();
    let before = hub.lease_gate().state();
    hub.lease_gate()
        .set_looked(seen.enforced, seen.would_serve, began_ms);
    if let Some(change) = audited_change(before, seen, observer.change()) {
        hub.record_lease_change(change, now_wall_ms);
    }
    due
}

/// The change of what the hub serves that goes to the audit trail and the log, from the gate `before` the look (enforced, serves),
/// what the look saw, and the lease's own change. Only an enforced lease is audited; switching between watching and enforcing is
/// audited by what it does: a hub that starts enforcing below a majority (one restarted alone, say) is paused from then on, and one
/// that stops enforcing while paused serves again.
pub fn audited_change(
    before: (bool, bool),
    seen: &Observed,
    change: Option<LeaseChange>,
) -> Option<LeaseChange> {
    let (was_enforced, was_serving) = before;
    match (was_enforced, seen.enforced) {
        (true, true) => change,
        (false, true) => (!seen.would_serve).then(|| LeaseChange::Lapsed {
            heard: usize::try_from(seen.heard).unwrap_or(usize::MAX),
            of: usize::try_from(seen.machines).unwrap_or(usize::MAX),
        }),
        (true, false) => (!was_serving).then_some(LeaseChange::Regained),
        (false, false) => None,
    }
}

/// The record in force's takeover part when it is in force (signed whole by one of the owner's devices that is not revoked, before
/// its end, by this machine's clock) and names this hub's own machine: the lease is enforced. Anything else: `None`.
fn enforced_part(hub: &Hub, now_wall_ms: u64) -> Option<TakeoverPart> {
    let record = hub.hub_record()?;
    // Most hubs: no part, nothing more is read.
    if !crate::hub_record::has_takeover_part(&record) {
        return None;
    }
    let key = hub.owner_device_key(&record.signer_device_id);
    crate::hub_record::lease_part(
        &record,
        hub.local_node().as_deref(),
        key.as_deref(),
        now_wall_ms,
    )
}

/// The standby's file, in its standby folder.
pub const SILENCE_FILE: &str = "silence-observed";

/// What a standby watched: how often its hub went silent for [`HUB_SILENCE_MS`] or more, as the file holds it. A standby that may
/// ask for votes after that silence (Amendment E) would have asked this often.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Silences {
    /// When the watch began (this standby run), wall ms.
    pub since_ms: u64,
    /// When the file was written, wall ms.
    pub updated_ms: u64,
    /// The silences of [`HUB_SILENCE_MS`] or more since `since_ms`.
    pub count: u64,
    /// The last one began then (wall ms: the hub's last frame before it, or the run's start); 0 for none.
    pub last_start_ms: u64,
    /// The last one ended then (wall ms, a frame came again); 0 while it goes on or for none.
    pub last_end_ms: u64,
    /// The longest one (monotonic ms; an ongoing one counts up to the last look).
    pub longest_ms: u64,
    /// One goes on now.
    pub ongoing: bool,
}

impl Silences {
    /// The file's text: one `key=value` per line.
    pub fn render(&self) -> String {
        [
            ("version", VERSION),
            ("since_ms", self.since_ms),
            ("updated_ms", self.updated_ms),
            ("count", self.count),
            ("last_start_ms", self.last_start_ms),
            ("last_end_ms", self.last_end_ms),
            ("longest_ms", self.longest_ms),
            ("ongoing", u64::from(self.ongoing)),
        ]
        .iter()
        .map(|(k, v)| format!("{k}={v}\n"))
        .collect()
    }

    /// The file read back; `None` for another version or a file that is not one (a missing key reads as 0).
    pub fn parse(text: &str) -> Option<Self> {
        let values = key_values(text)?;
        let n = |k: &str| values.get(k).copied().unwrap_or(0);
        Some(Self {
            since_ms: n("since_ms"),
            updated_ms: n("updated_ms"),
            count: n("count"),
            last_start_ms: n("last_start_ms"),
            last_end_ms: n("last_end_ms"),
            longest_ms: n("longest_ms"),
            ongoing: n("ongoing") == 1,
        })
    }
}

/// A standby's watch of its hub's silences: plain data, fed the time and when the hub last sent a frame.
#[derive(Debug, Clone)]
pub struct SilenceWatch {
    seen: Silences,
    /// The monotonic ms the watch began: a silence counts from it until the first frame.
    start_mono_ms: u64,
    /// An ongoing silence counts from this monotonic ms (the last frame before it, or the start).
    silent_from: Option<u64>,
    ended_longest_ms: u64,
    written_ms: Option<u64>,
}

impl SilenceWatch {
    pub fn new(now_mono_ms: u64, now_wall_ms: u64) -> Self {
        Self {
            seen: Silences {
                since_ms: now_wall_ms,
                ..Silences::default()
            },
            start_mono_ms: now_mono_ms,
            silent_from: None,
            ended_longest_ms: 0,
            written_ms: None,
        }
    }

    /// One look. `heard_mono_ms`: when the hub last sent a frame on this standby's replication connection (monotonic), `None` before
    /// the first. Returns whether the file is due now: something changed, or [`WRITE_EVERY_MS`] passed.
    pub fn look(&mut self, heard_mono_ms: Option<u64>, now_mono_ms: u64, now_wall_ms: u64) -> bool {
        let before = self.seen.clone();
        let last = heard_mono_ms
            .unwrap_or(self.start_mono_ms)
            .max(self.start_mono_ms);
        let silent_ms = now_mono_ms.saturating_sub(last);
        // Heard again since the silence began: it ended at that frame.
        if let Some(from) = self.silent_from.filter(|&from| last > from) {
            self.ended_longest_ms = self.ended_longest_ms.max(last - from);
            self.seen.last_end_ms = now_wall_ms.saturating_sub(silent_ms);
            self.seen.ongoing = false;
            self.silent_from = None;
        }
        // Silent for 90 s or more since the last frame (or the start): a silence began then.
        if self.silent_from.is_none() && silent_ms >= HUB_SILENCE_MS {
            self.silent_from = Some(last);
            self.seen.count += 1;
            self.seen.last_start_ms = now_wall_ms.saturating_sub(silent_ms);
            self.seen.last_end_ms = 0;
            self.seen.ongoing = true;
        }
        let ongoing = self
            .silent_from
            .map_or(0, |from| now_mono_ms.saturating_sub(from));
        self.seen.longest_ms = self.ended_longest_ms.max(ongoing);
        let changed = Silences {
            longest_ms: before.longest_ms,
            ..self.seen.clone()
        } != before;
        let due = changed
            || self
                .written_ms
                .is_none_or(|w| now_wall_ms.saturating_sub(w) >= WRITE_EVERY_MS);
        if due {
            self.written_ms = Some(now_wall_ms);
            self.seen.updated_ms = now_wall_ms;
        }
        due
    }

    /// The file is due again at the next look (the last write failed).
    pub fn unwritten(&mut self) {
        self.written_ms = None;
    }

    /// What the file holds after the last look.
    pub fn silences(&self) -> &Silences {
        &self.seen
    }
}

/// `key=value` lines with this file format's version; `None` for anything else.
fn key_values(text: &str) -> Option<HashMap<&str, u64>> {
    let mut values: HashMap<&str, u64> = HashMap::new();
    for line in text.lines() {
        let (k, v) = line.split_once('=')?;
        values.insert(k, v.parse().ok()?);
    }
    (values.get("version") == Some(&VERSION)).then_some(values)
}

/// How the file is written: the caller's private, atomic write (`agora_platform::write_private`; this crate has no platform code).
pub type Write = fn(&Path, &[u8]) -> std::io::Result<()>;

/// Watches `hub` on a thread of its own for as long as the process runs, writing [`FILE`] in `dir` when [`Observer::look`] says so. A
/// write that fails is tried again at the next look.
pub fn spawn(dir: PathBuf, hub: Arc<Hub>, write: Write) {
    let base = Instant::now();
    let mut observer = Observer::new(crate::server::now_ms());
    // S4: the first look is taken before the caller starts the listener, so a hub whose lease is enforced does not serve before it
    // has counted (it hears nobody yet: it starts lapsed until a majority of its members connects).
    let mut due = look(&hub, &mut observer, base, crate::server::now_ms());
    let _ = std::thread::Builder::new()
        .name("agora-lease-watch".into())
        .spawn(move || loop {
            if due && write(&dir.join(FILE), observer.observed().render().as_bytes()).is_err() {
                observer.written_ms = None;
            }
            let tick = if observer.observed().enforced {
                ENFORCED_TICK_MS
            } else {
                TICK_MS
            };
            std::thread::sleep(Duration::from_millis(tick));
            due = look(&hub, &mut observer, base, crate::server::now_ms());
        });
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    const S: u64 = 1_000;
    const WALL: u64 = 1_800_000_000_000;

    fn members(names: &[&str]) -> Vec<String> {
        names.iter().map(|n| (*n).to_string()).collect()
    }

    fn heard(at: &[(&str, u64)]) -> HashMap<String, u64> {
        at.iter().map(|(n, t)| ((*n).to_string(), *t)).collect()
    }

    #[test]
    fn with_fewer_than_three_machines_nothing_is_counted() {
        let mut o = Observer::new(WALL);
        assert!(
            o.look(&members(&["mac"]), None, &heard(&[]), 0, WALL),
            "the first look writes"
        );
        let seen = o.observed();
        assert!(!seen.applies && seen.would_serve);
        assert_eq!((seen.machines, seen.heard, seen.lapses), (0, 0, 0));
        assert!(!o.look(&members(&["mac"]), None, &heard(&[]), 5 * S, WALL + 5 * S));
        // Not even each minute: an idle hub writes nothing.
        assert!(!o.look(
            &members(&["mac"]),
            None,
            &heard(&[]),
            3_600 * S,
            WALL + 3_600 * S
        ));
    }

    fn part(names: &[&str]) -> TakeoverPart {
        TakeoverPart {
            members: names
                .iter()
                .map(|n| TakeoverMember {
                    node_id: NodeId::new(*n),
                    candidate: true,
                })
                .collect(),
            until_ms: u64::MAX,
            signature_verified: true,
        }
    }

    /// S4: with the record's part in force, its members are counted (not the grant holders), and a hub that hears nobody yet starts
    /// lapsed: it serves nothing before a majority has connected.
    #[test]
    fn an_enforced_lease_counts_the_records_members_and_starts_lapsed() {
        let p = part(&["gmk", "mac"]);
        let mut o = Observer::new(WALL);
        // The grant holders say one thing, the record's list another: the list counts.
        assert!(o.look(&members(&["other"]), Some(&p), &heard(&[]), 0, WALL));
        let seen = o.observed().clone();
        assert!(seen.enforced && seen.applies && !seen.would_serve);
        assert_eq!((seen.machines, seen.heard), (3, 1));
        assert_eq!(o.change(), Some(LeaseChange::Lapsed { heard: 1, of: 3 }));
        // One member connects: 2 of 3, it serves again.
        o.look(&[], Some(&p), &heard(&[("gmk", S)]), 2 * S, WALL + 2 * S);
        assert!(o.observed().would_serve);
        assert_eq!(o.change(), Some(LeaseChange::Regained));
        // Nothing changes: no change to write in the audit trail.
        o.look(
            &[],
            Some(&p),
            &heard(&[("gmk", 2 * S)]),
            3 * S,
            WALL + 3 * S,
        );
        assert_eq!(o.change(), None);
        // The part ends (no longer in force): not enforced, and the hub serves.
        o.look(&[], None, &heard(&[]), 120 * S, WALL + 120 * S);
        assert!(!o.observed().enforced && o.observed().would_serve);
        // The file says so.
        let back = Observed::parse(&o.observed().render()).unwrap();
        assert_eq!(&back, o.observed());
    }

    /// S4: after a suspend the enforced lease counts again before it serves: what was heard before it does not count.
    #[test]
    fn an_enforced_lease_lapses_after_a_suspend_until_members_are_heard_again() {
        let p = part(&["gmk", "mac"]);
        let mut o = Observer::new(WALL);
        let both = heard(&[("gmk", 0), ("mac", 0)]);
        o.look(&[], Some(&p), &both, 0, WALL);
        assert!(o.observed().would_serve);
        // Suspended: the wall clock ran 10 minutes, the monotonic one 1 s. The frames from before do not count.
        o.look(&[], Some(&p), &both, S, WALL + 600 * S);
        assert!(!o.observed().would_serve);
        assert_eq!(o.change(), Some(LeaseChange::Lapsed { heard: 1, of: 3 }));
        // Heard again after the resume: served.
        o.look(
            &[],
            Some(&p),
            &heard(&[("gmk", 2 * S), ("mac", 0)]),
            2 * S,
            WALL + 601 * S,
        );
        assert!(o.observed().would_serve);
    }

    /// S4: what is audited: only an enforced lease, and a switch between watching and enforcing by what it does.
    #[test]
    fn only_what_the_enforced_lease_does_is_audited() {
        let lapsed = LeaseChange::Lapsed { heard: 1, of: 3 };
        let seen = |enforced: bool, serves: bool| Observed {
            enforced,
            would_serve: serves,
            heard: 1,
            machines: 3,
            ..Observed::default()
        };
        // Watching only: nothing, whatever the watch saw.
        assert_eq!(
            audited_change((false, false), &seen(false, false), Some(lapsed)),
            None
        );
        // Enforced all along: the lease's own change.
        assert_eq!(
            audited_change((true, true), &seen(true, false), Some(lapsed)),
            Some(lapsed)
        );
        assert_eq!(audited_change((true, true), &seen(true, true), None), None);
        // It starts enforcing below a majority (a hub restarted alone): paused, even with no change of the watch's own.
        assert_eq!(
            audited_change((false, false), &seen(true, false), None),
            Some(lapsed)
        );
        assert_eq!(
            audited_change(
                (false, false),
                &seen(true, true),
                Some(LeaseChange::Regained)
            ),
            None
        );
        // It stops enforcing (the part ended or was taken off): serves again only if it was paused.
        assert_eq!(
            audited_change(
                (true, false),
                &seen(false, true),
                Some(LeaseChange::Regained)
            ),
            Some(LeaseChange::Regained)
        );
        assert_eq!(audited_change((true, true), &seen(false, true), None), None);
    }

    /// S4: the gate the serve paths read fails closed: not enforced never refuses; enforced refuses below a majority and when the
    /// last look is older than STALE_MS on the monotonic clock, whatever the wall clock did (agent-224's review).
    #[test]
    fn the_gate_refuses_only_an_enforced_lease_that_lapsed_or_was_not_looked_at() {
        use std::time::Duration;
        let g = LeaseGate::default();
        let t0 = Instant::now();
        let at = |ms: u64| t0 + Duration::from_millis(ms);
        assert!(
            !g.lapsed_at(t0),
            "a new hub, nothing looked at: not enforced"
        );
        g.set_with(false, false, t0, None);
        assert!(!g.lapsed_at(at(3_600 * S)), "not enforced: never refused");
        g.set_with(true, true, t0, None);
        assert!(!g.lapsed_at(at(STALE_MS)));
        assert!(
            g.lapsed_at(at(STALE_MS + 1)),
            "a stale look counts as lapsed"
        );
        g.set_with(true, false, at(S), None);
        assert!(g.lapsed_at(at(S)));
        g.set_with(true, true, at(2 * S), None);
        assert!(!g.lapsed_at(at(2 * S)));
    }

    /// S4 (agent-224's review): a wall clock set back an hour, or forward a day, changes nothing: a stalled watch's look still goes
    /// stale after STALE_MS of monotonic time, and a fresh look stays fresh. The gate reads no wall clock at all; the watch's own
    /// suspend check (wall ahead of monotonic) makes it count again.
    #[test]
    fn a_stale_look_reads_lapsed_whatever_the_wall_clock_did() {
        use std::time::Duration;
        let g = LeaseGate::default();
        let t0 = Instant::now();
        // The watch looked once and then stalled; whatever the wall clock does meanwhile, the gate never reads it.
        g.set_with(true, true, t0, None);
        assert!(!g.lapsed_at(t0 + Duration::from_millis(STALE_MS)));
        assert!(g.lapsed_at(t0 + Duration::from_millis(STALE_MS + 1)));
        // A fresh look after the wall clock jumped a day ahead is fresh.
        g.set_with(true, true, t0 + Duration::from_millis(10 * S), None);
        assert!(!g.lapsed_at(t0 + Duration::from_millis(10 * S + 1_000)));
    }

    /// F518960: a machine that slept stops the monotonic clock with it, so the last look seems fresh on that one; the clock that counts
    /// sleep says it is not, and the hub serves nothing until the watch looked again.
    #[test]
    fn a_look_from_before_a_sleep_reads_lapsed() {
        let g = LeaseGate::default();
        let t0 = Instant::now();
        let boot = 50 * S;
        g.set_with(true, true, t0, Some(boot));
        assert!(!g.lapsed_with(t0, || Some(boot + STALE_MS)));
        let woke = boot + 8 * 3_600 * S;
        assert!(g.lapsed_with(t0, || Some(woke)), "woken, not looked yet");
        assert!(!g.lapsed_with(t0, || None), "the clock cannot be read");
        g.set_with(true, true, t0, Some(woke + S));
        assert!(!g.lapsed_with(t0, || Some(woke + S)), "looked again");
        // Slept during the look: it began before the sleep and was set after it.
        let now = agora_platform::sleep_counting_ms().unwrap();
        let began = now.saturating_sub(STALE_MS + S).max(1);
        g.set_looked(true, true, Some(began));
        assert!(g.lapsed());
        // Not enforced: never refused, and that clock is not read.
        g.set_with(false, true, t0, Some(boot));
        assert!(!g.lapsed_with(t0, || unreachable!()));
        // The real clocks: a look just now is fresh.
        g.set(true, true);
        assert!(!g.lapsed());
    }

    #[test]
    fn the_hub_alone_of_three_would_lapse_and_a_member_back_regains() {
        let m = members(&["gmk", "mac"]);
        let mut o = Observer::new(WALL);
        // Both heard just now: 3 of 3.
        o.look(&m, None, &heard(&[("gmk", 0), ("mac", 0)]), 0, WALL);
        assert!(o.observed().applies && o.observed().would_serve);
        assert_eq!((o.observed().machines, o.observed().heard), (3, 3));
        // mac stays heard, gmk goes silent: 2 of 3 is still a majority.
        o.look(
            &m,
            None,
            &heard(&[("gmk", 0), ("mac", 60 * S)]),
            61 * S,
            WALL + 61 * S,
        );
        assert!(o.observed().would_serve);
        assert_eq!(o.observed().heard, 2);
        // Both silent past 60 s: the hub alone would lapse.
        assert!(o.look(
            &m,
            None,
            &heard(&[("gmk", 0), ("mac", 60 * S)]),
            121 * S,
            WALL + 121 * S
        ));
        let seen = o.observed().clone();
        assert!(!seen.would_serve);
        assert_eq!(
            (
                seen.lapses,
                seen.last_lapse_ms,
                seen.last_lapse_heard,
                seen.last_lapse_of
            ),
            (1, WALL + 121 * S, 1, 3)
        );
        // The lapse goes on: it grows, but that alone does not write before the minute.
        assert!(!o.look(
            &m,
            None,
            &heard(&[("gmk", 0), ("mac", 60 * S)]),
            131 * S,
            WALL + 131 * S
        ));
        assert_eq!(o.observed().longest_lapse_ms, 10 * S);
        // mac is heard again: regained after 20 s.
        assert!(o.look(
            &m,
            None,
            &heard(&[("gmk", 0), ("mac", 140 * S)]),
            141 * S,
            WALL + 141 * S
        ));
        let seen = o.observed();
        assert!(seen.would_serve);
        assert_eq!(seen.last_regain_ms, WALL + 141 * S);
        assert_eq!(
            (seen.lapses, seen.longest_lapse_ms, seen.total_lapsed_ms),
            (1, 20 * S, 20 * S)
        );
    }

    #[test]
    fn a_suspend_forgets_what_was_heard_before_it() {
        let m = members(&["gmk", "mac"]);
        let mut o = Observer::new(WALL);
        o.look(&m, None, &heard(&[("gmk", 0), ("mac", 0)]), 0, WALL);
        // The monotonic clock moved 5 s, the wall clock an hour: suspended. Frames before it no longer count.
        o.look(
            &m,
            None,
            &heard(&[("gmk", 0), ("mac", 0)]),
            5 * S,
            WALL + 3_600 * S,
        );
        let seen = o.observed();
        assert_eq!(seen.resumes, 1);
        assert!(!seen.would_serve, "it counts again before it would serve");
        assert_eq!(seen.heard, 1);
        // A frame after the resume counts again.
        o.look(
            &m,
            None,
            &heard(&[("gmk", 9 * S), ("mac", 0)]),
            10 * S,
            WALL + 3_605 * S,
        );
        assert!(o.observed().would_serve);
    }

    #[test]
    fn a_lapse_ends_when_the_lease_stops_applying() {
        let m = members(&["gmk", "mac"]);
        let mut o = Observer::new(WALL);
        o.look(&m, None, &heard(&[]), 0, WALL);
        assert!(!o.observed().would_serve);
        // A grant withdrawn: two machines, nothing counted, and the lapse ends.
        o.look(&members(&["mac"]), None, &heard(&[]), 30 * S, WALL + 30 * S);
        let seen = o.observed();
        assert!(!seen.applies && seen.would_serve);
        assert_eq!(
            (seen.lapses, seen.longest_lapse_ms, seen.last_regain_ms),
            (1, 30 * S, WALL + 30 * S)
        );
    }

    #[test]
    fn the_file_is_written_each_minute_and_reads_back() {
        let m = members(&["gmk", "mac"]);
        let both = heard(&[("gmk", 0), ("mac", 0)]);
        let mut o = Observer::new(WALL);
        assert!(o.look(&m, None, &both, 0, WALL));
        assert!(!o.look(&m, None, &both, 5 * S, WALL + 5 * S));
        assert!(o.look(
            &m,
            None,
            &heard(&[("gmk", 55 * S), ("mac", 55 * S)]),
            60 * S,
            WALL + 60 * S
        ));
        let text = o.observed().render();
        assert_eq!(Observed::parse(&text).as_ref(), Some(o.observed()));
        assert_eq!(o.observed().updated_ms, WALL + 60 * S);
        assert!(
            text.lines().count() == 16,
            "a fixed set of lines, never a list"
        );
        assert_eq!(Observed::parse("version=2\n"), None);
        assert_eq!(Observed::parse("garbage"), None);
    }

    #[test]
    fn a_standby_counts_each_silence_of_90_s_once_and_its_length() {
        let mut w = SilenceWatch::new(0, WALL);
        assert!(w.look(None, 0, WALL), "the first look writes");
        // No frame yet: the silence counts from the start.
        w.look(None, 89 * S, WALL + 89 * S);
        assert_eq!(w.silences().count, 0);
        assert!(w.look(None, 90 * S, WALL + 90 * S));
        let seen = w.silences().clone();
        assert!(seen.ongoing);
        assert_eq!(
            (seen.count, seen.last_start_ms, seen.longest_ms),
            (1, WALL, 90 * S)
        );
        // Still silent: no second count, the length grows.
        w.look(None, 120 * S, WALL + 120 * S);
        assert_eq!((w.silences().count, w.silences().longest_ms), (1, 120 * S));
        // A frame at 130 s: it ended there, after 130 s.
        assert!(w.look(Some(130 * S), 131 * S, WALL + 131 * S));
        let seen = w.silences().clone();
        assert!(!seen.ongoing);
        assert_eq!(
            (seen.count, seen.longest_ms, seen.last_end_ms),
            (1, 130 * S, WALL + 130 * S)
        );
        // Frames every few seconds: nothing.
        w.look(Some(200 * S), 205 * S, WALL + 205 * S);
        assert_eq!(w.silences().count, 1);
        // Silent again from 200 s: a second one at 290 s, shorter than the first.
        w.look(Some(200 * S), 290 * S, WALL + 290 * S);
        let seen = w.silences().clone();
        assert_eq!(
            (seen.count, seen.last_start_ms, seen.longest_ms),
            (2, WALL + 200 * S, 130 * S)
        );
        let text = seen.render();
        assert_eq!(Silences::parse(&text), Some(seen));
        assert_eq!(
            text.lines().count(),
            8,
            "a fixed set of lines, never a list"
        );
    }

    #[test]
    fn a_frame_that_ends_a_silence_may_start_the_next_one() {
        let mut w = SilenceWatch::new(0, WALL);
        w.look(None, 100 * S, WALL + 100 * S);
        assert_eq!(w.silences().count, 1);
        // One frame at 101 s, then nothing until 200 s: the first ended, the second began at that frame.
        w.look(Some(101 * S), 200 * S, WALL + 200 * S);
        let seen = w.silences();
        assert!(seen.ongoing);
        assert_eq!((seen.count, seen.last_start_ms), (2, WALL + 101 * S));
        assert_eq!(seen.longest_ms, 101 * S);
    }
}
