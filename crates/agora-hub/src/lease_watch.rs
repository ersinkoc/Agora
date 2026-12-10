//! ADR-0086 Amendment E, the plan's S1 (t-3558): the hub only watches its lease and never acts on it.
//!
//! While automatic takeover is off, the hub still counts, on its monotonic clock, how often it would have lost the 60 s lease
//! (`agora_core::auto_takeover::HubLease`) with the machines the owner could list. Those are the machines holding a standby grant in
//! force, since Amendment E lets only such a machine be listed. The counts measure the real network (Wi-Fi, sleep) before anything
//! acts on them. Nothing here refuses, records an event or writes an audit row; the caller writes [`Observer::render`] to
//! [`FILE`] in the hub folder, and `agora status` reads it back with [`Observed::parse`].
//!
//! The file is bounded: counters and the last episode only, never a growing list.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};

use agora_core::auto_takeover::{HubLease, LeaseChange, TakeoverMember, TakeoverPart, MIN_MEMBERS};
use agora_core::ids::NodeId;

use crate::hub::Hub;

/// The file in the hub folder.
pub const FILE: &str = "lease-observed";
/// How often the hub looks.
pub const TICK_MS: u64 = 5_000;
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
        ]
        .iter()
        .map(|(k, v)| format!("{k}={v}\n"))
        .collect()
    }

    /// The file read back; `None` for another version or a file that is not one (a missing key reads as 0).
    pub fn parse(text: &str) -> Option<Self> {
        let mut values: HashMap<&str, u64> = HashMap::new();
        for line in text.lines() {
            let (k, v) = line.split_once('=')?;
            values.insert(k, v.parse().ok()?);
        }
        if values.get("version") != Some(&VERSION) {
            return None;
        }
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
        }
    }

    /// One look. `members`: the machines holding a standby grant in force. `heard`: by machine, the monotonic ms its replication
    /// connection last sent a frame. Returns whether the file is due now: something changed, or [`WRITE_EVERY_MS`] passed.
    pub fn look(
        &mut self,
        members: &[String],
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
        let part = (members.len() >= MIN_MEMBERS).then(|| TakeoverPart {
            members: members
                .iter()
                .map(|m| TakeoverMember {
                    node_id: NodeId::new(m.as_str()),
                    candidate: false,
                })
                .collect(),
            until_ms: u64::MAX,
            signature_verified: true,
        });
        let check = self.lease.check(part.as_ref(), now_mono_ms);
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
}

/// One look at `hub`: the machines holding a grant in force now, and when each one's replication connection last sent a frame, on the
/// monotonic clock counted from `base`. Reads the store (the grants' certificates and signers): off the runtime.
pub fn look(hub: &Hub, observer: &mut Observer, base: Instant, now_wall_ms: u64) -> bool {
    let now = Instant::now();
    let mono = |at: Instant| {
        u64::try_from(at.saturating_duration_since(base).as_millis()).unwrap_or(u64::MAX)
    };
    let mut members: Vec<String> = hub
        .standby_grants()
        .into_iter()
        .map(|k| k.grant.node_id)
        .filter(|node| hub.standby_in_force(node, now_wall_ms))
        .collect();
    members.sort();
    members.dedup();
    let heard: HashMap<String, u64> = hub
        .replication()
        .last_heard()
        .into_iter()
        .map(|(node, at)| (node, mono(at)))
        .collect();
    observer.look(&members, &heard, mono(now), now_wall_ms)
}

/// How the file is written: the caller's private, atomic write (`agora_platform::write_private`; this crate has no platform code).
pub type Write = fn(&Path, &[u8]) -> std::io::Result<()>;

/// Watches `hub` on a thread of its own for as long as the process runs, writing [`FILE`] in `dir` when [`Observer::look`] says so. A
/// write that fails is tried again at the next look.
pub fn spawn(dir: PathBuf, hub: Arc<Hub>, write: Write) {
    let _ = std::thread::Builder::new()
        .name("agora-lease-watch".into())
        .spawn(move || {
            let base = Instant::now();
            let mut observer = Observer::new(crate::server::now_ms());
            loop {
                if look(&hub, &mut observer, base, crate::server::now_ms())
                    && write(&dir.join(FILE), observer.observed().render().as_bytes()).is_err()
                {
                    observer.written_ms = None;
                }
                std::thread::sleep(Duration::from_millis(TICK_MS));
            }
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
            o.look(&members(&["mac"]), &heard(&[]), 0, WALL),
            "the first look writes"
        );
        let seen = o.observed();
        assert!(!seen.applies && seen.would_serve);
        assert_eq!((seen.machines, seen.heard, seen.lapses), (0, 0, 0));
        assert!(!o.look(&members(&["mac"]), &heard(&[]), 5 * S, WALL + 5 * S));
        // Not even each minute: an idle hub writes nothing.
        assert!(!o.look(&members(&["mac"]), &heard(&[]), 3_600 * S, WALL + 3_600 * S));
    }

    #[test]
    fn the_hub_alone_of_three_would_lapse_and_a_member_back_regains() {
        let m = members(&["gmk", "mac"]);
        let mut o = Observer::new(WALL);
        // Both heard just now: 3 of 3.
        o.look(&m, &heard(&[("gmk", 0), ("mac", 0)]), 0, WALL);
        assert!(o.observed().applies && o.observed().would_serve);
        assert_eq!((o.observed().machines, o.observed().heard), (3, 3));
        // mac stays heard, gmk goes silent: 2 of 3 is still a majority.
        o.look(
            &m,
            &heard(&[("gmk", 0), ("mac", 60 * S)]),
            61 * S,
            WALL + 61 * S,
        );
        assert!(o.observed().would_serve);
        assert_eq!(o.observed().heard, 2);
        // Both silent past 60 s: the hub alone would lapse.
        assert!(o.look(
            &m,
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
            &heard(&[("gmk", 0), ("mac", 60 * S)]),
            131 * S,
            WALL + 131 * S
        ));
        assert_eq!(o.observed().longest_lapse_ms, 10 * S);
        // mac is heard again: regained after 20 s.
        assert!(o.look(
            &m,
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
        o.look(&m, &heard(&[("gmk", 0), ("mac", 0)]), 0, WALL);
        // The monotonic clock moved 5 s, the wall clock an hour: suspended. Frames before it no longer count.
        o.look(
            &m,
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
        o.look(&m, &heard(&[]), 0, WALL);
        assert!(!o.observed().would_serve);
        // A grant withdrawn: two machines, nothing counted, and the lapse ends.
        o.look(&members(&["mac"]), &heard(&[]), 30 * S, WALL + 30 * S);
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
        assert!(o.look(&m, &both, 0, WALL));
        assert!(!o.look(&m, &both, 5 * S, WALL + 5 * S));
        assert!(o.look(
            &m,
            &heard(&[("gmk", 55 * S), ("mac", 55 * S)]),
            60 * S,
            WALL + 60 * S
        ));
        let text = o.observed().render();
        assert_eq!(Observed::parse(&text).as_ref(), Some(o.observed()));
        assert_eq!(o.observed().updated_ms, WALL + 60 * S);
        assert!(
            text.lines().count() == 15,
            "a fixed set of lines, never a list"
        );
        assert_eq!(Observed::parse("version=2\n"), None);
        assert_eq!(Observed::parse("garbage"), None);
    }
}
