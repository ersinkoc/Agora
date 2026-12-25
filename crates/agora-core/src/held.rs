//! ADR-0173 (t-5974): work a shared folder holds too long. Plain data, no I/O: the node feeds what it looked at
//! (`git status` and `git rev-list --count @{upstream}..HEAD` of one folder, the project's live leases) with its own clock, and reads
//! back what is held and whether an event is due; the hub and the node tell the project's leader with [`NoticeTracker`].
//!
//! - **The clocks** ([`FolderClocks`]): a changed path no lease covers starts its clock when first seen so, and starts over once it is
//!   committed, reverted or covered (it is no longer seen so); editing it again does not reset it. The folder's ahead clock starts when
//!   it is first seen ahead of its upstream and starts over once it is not. Kept in memory only: a node restart starts them again.
//! - **Held:** a clock past the threshold. At most [`MAX_PATHS`] paths are kept; more are counted from when the cap was first reached.
//! - **The event** ([`FolderClocks::due`]): when what is held changes (it starts holding, the held count changes, the oldest age
//!   crosses another multiple of the threshold, the ahead count changes, or it stops holding), at most one per [`EVENT_EVERY_MS`].
//!   A folder that still holds is said again each threshold (the older of its two clocks crosses another multiple), and one no longer
//!   looked at says once that it holds nothing ([`FolderClocks::end`]), so the hub can drop what was not said again in two thresholds.
//! - **Shared folders** ([`SharedFolders`]): a folder two or more agents run in now, or ran in at some time in the last 2 hours.

use std::collections::{BTreeMap, BTreeSet};

/// Paths kept per folder; more are counted, not listed.
pub const MAX_PATHS: usize = 2000;
/// Paths an event and a notice list, the first in byte order.
pub const FIRST_PATHS: usize = 10;
/// A listed path is cut to this many bytes (on a character boundary).
pub const PATH_BYTES: usize = 200;
/// At most one event a folder this often.
pub const EVENT_EVERY_MS: u64 = 5 * 60 * 1000;
/// A folder stays shared this long after two or more agents last ran in it.
pub const SHARED_FOR_MS: u64 = 2 * 60 * 60 * 1000;
/// The threshold when the node's policy names none (`workspace.held_after`), and its bounds.
pub const DEFAULT_THRESHOLD_MS: u64 = 2 * 60 * 60 * 1000;
pub const MIN_THRESHOLD_MS: u64 = 30 * 60 * 1000;
pub const MAX_THRESHOLD_MS: u64 = 24 * 60 * 60 * 1000;
/// The least growth in held paths since the last notice that can bring the next one sooner; the count must also have doubled.
pub const NOTICE_SOONER_PATHS: u32 = 10;

/// What a folder holds past the threshold. All zero: nothing.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Held {
    pub held_paths: u32,
    /// The first [`FIRST_PATHS`] held paths in byte order, each cut to [`PATH_BYTES`].
    pub first_paths: Vec<String>,
    /// When the oldest held path was first seen changed and unleased (the clock's time); 0 when none is held.
    pub oldest_held_ms: u64,
    pub ahead_commits: u32,
    /// When the folder was first seen ahead; 0 when it does not hold commits.
    pub ahead_since_ms: u64,
}

impl Held {
    pub fn is_empty(&self) -> bool {
        self.held_paths == 0 && self.ahead_commits == 0
    }
}

/// One folder's clocks.
#[derive(Debug, Clone, Default)]
pub struct FolderClocks {
    /// Each changed, unleased path kept, with when it was first seen so.
    seen: BTreeMap<String, u64>,
    /// Changed, unleased paths past [`MAX_PATHS`] at the last look, and when the cap was first reached.
    over: u32,
    over_since: u64,
    ahead: u32,
    ahead_since: Option<u64>,
    /// What the last event said, how many thresholds old its oldest was, and when it was recorded.
    reported: Option<(Held, u64)>,
    reported_at: Option<u64>,
}

impl FolderClocks {
    pub fn new() -> Self {
        Self::default()
    }

    /// One look at the folder at `now_ms`: `changed` are the paths `git status` lists, `covered` says whether a live lease of the
    /// project covers a path, `ahead` is the count of commits its upstream lacks (0 when none, or when it has no upstream).
    pub fn look<'a>(
        &mut self,
        now_ms: u64,
        changed: impl IntoIterator<Item = &'a str>,
        covered: impl Fn(&str) -> bool,
        ahead: u32,
    ) {
        let mut now: Vec<&str> = changed.into_iter().filter(|p| !covered(p)).collect();
        now.sort_unstable();
        now.dedup();
        // Gone from the list (committed, reverted, covered): its clock starts over.
        self.seen
            .retain(|p, _| now.binary_search(&p.as_str()).is_ok());
        // Every kept path is gone: the over-cap group went with them (a whole new set, t-11664), so it is not carried on. Its paths
        // are only counted, so a group whose kept paths alone were committed starts its clock again too: it says less, never more.
        if self.seen.is_empty() {
            self.over = 0;
        }
        // The over-cap group's one clock may be carried into a freed slot only while that group still exists. Once the
        // changed set fits under the cap, the group has ended: paths seen now start their own clocks, or a brand-new
        // path would be reported as held for hours it has not been changed.
        let group_continues = self.over > 0 && now.len() > MAX_PATHS;
        let mut over = 0u32;
        for p in now {
            if self.seen.contains_key(p) {
                continue;
            }
            if self.seen.len() < MAX_PATHS {
                self.seen.insert(
                    p.to_string(),
                    if group_continues {
                        self.over_since
                    } else {
                        now_ms
                    },
                );
            } else {
                over = over.saturating_add(1);
            }
        }
        if over == 0 {
            self.over_since = 0;
        } else if self.over == 0 {
            self.over_since = now_ms;
        }
        self.over = over;
        self.ahead = ahead;
        if ahead == 0 {
            self.ahead_since = None;
        } else if self.ahead_since.is_none() {
            self.ahead_since = Some(now_ms);
        }
    }

    /// What the folder holds at `now_ms` past `threshold_ms`.
    pub fn held(&self, now_ms: u64, threshold_ms: u64) -> Held {
        let past = |since: u64| now_ms.saturating_sub(since) >= threshold_ms;
        let mut held_paths = 0u32;
        let mut first_paths = Vec::new();
        let mut oldest = u64::MAX;
        // `seen` is in byte order, so the first listed are the first held.
        for (p, since) in &self.seen {
            if past(*since) {
                held_paths = held_paths.saturating_add(1);
                oldest = oldest.min(*since);
                if first_paths.len() < FIRST_PATHS {
                    first_paths.push(listed(p));
                }
            }
        }
        if self.over > 0 && past(self.over_since) {
            held_paths = held_paths.saturating_add(self.over);
            oldest = oldest.min(self.over_since);
        }
        let (ahead_commits, ahead_since_ms) = match self.ahead_since {
            Some(since) if past(since) => (self.ahead, since),
            _ => (0, 0),
        };
        Held {
            held_paths,
            first_paths,
            oldest_held_ms: if held_paths == 0 { 0 } else { oldest },
            ahead_commits,
            ahead_since_ms,
        }
    }

    /// The event due at `now_ms`, if what is held changed since the last one (see the module) and the last was at least
    /// [`EVENT_EVERY_MS`] ago. Taking it records it as said.
    pub fn due(&mut self, now_ms: u64, threshold_ms: u64) -> Option<Held> {
        let held = self.held(now_ms, threshold_ms);
        let steps = age_steps(now_ms, &held, threshold_ms);
        let changed = match &self.reported {
            None => !held.is_empty(),
            Some((last, last_steps)) => {
                held.held_paths != last.held_paths
                    || held.ahead_commits != last.ahead_commits
                    || steps != *last_steps
            }
        };
        if !changed {
            return None;
        }
        if self
            .reported_at
            .is_some_and(|at| now_ms.saturating_sub(at) < EVENT_EVERY_MS)
        {
            return None;
        }
        self.reported_at = Some(now_ms);
        self.reported = Some((held.clone(), steps));
        Some(held)
    }

    /// The folder is no longer looked at (it stopped being shared, or its agents are gone): the all-zero event once, when the last
    /// one said it held something, so what the hub keeps does not say it holds for ever. Not held to [`EVENT_EVERY_MS`].
    pub fn end(&mut self) -> Option<Held> {
        let held = self
            .reported
            .as_ref()
            .is_some_and(|(last, _)| !last.is_empty());
        self.reported = None;
        self.reported_at = None;
        held.then(Held::default)
    }

    /// A new link to a hub that agreed: nothing was said to it yet, so the next [`Self::due`] says the current state (when it holds
    /// something), at once.
    pub fn forget_reported(&mut self) {
        self.reported = None;
        self.reported_at = None;
    }
}

/// Whether a live lease covers a path: both folded as leases compare ([`crate::lease::fold_path`]), a folder covering what is below
/// it ([`crate::lease::paths_overlap`]). Lease paths and the changed paths are both relative to the folder.
#[derive(Debug, Clone, Default)]
pub struct LeaseCover {
    folded: Vec<String>,
}

impl LeaseCover {
    pub fn new<'a>(leases: impl IntoIterator<Item = &'a str>) -> Self {
        Self {
            folded: leases
                .into_iter()
                .map(|l| crate::lease::fold_path(l).trim_matches('/').to_string())
                .filter(|l| !l.is_empty())
                .collect(),
        }
    }

    pub fn covers(&self, path: &str) -> bool {
        if self.folded.is_empty() {
            return false;
        }
        let path = crate::lease::fold_path(path);
        self.folded
            .iter()
            .any(|l| crate::lease::paths_overlap(l, &path))
    }
}

/// `workspace.held_after` (ADR-0173 decision 4): `<n>m` or `<n>h`, from [`MIN_THRESHOLD_MS`] to [`MAX_THRESHOLD_MS`]; `None` for any
/// other value.
pub fn parse_threshold(v: &str) -> Option<u64> {
    let v = v.trim();
    let (n, unit) = if let Some(n) = v.strip_suffix('h') {
        (n, 60 * 60 * 1000)
    } else {
        (v.strip_suffix('m')?, 60 * 1000)
    };
    if n.is_empty() || !n.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    let ms = n.parse::<u64>().ok()?.checked_mul(unit)?;
    (MIN_THRESHOLD_MS..=MAX_THRESHOLD_MS)
        .contains(&ms)
        .then_some(ms)
}

/// How many thresholds old the older of `held`'s clocks is (0 when it holds nothing): a folder that still holds is said again each
/// time this grows, so what the hub keeps is never older than a threshold and five minutes while the folder holds.
fn age_steps(now_ms: u64, held: &Held, threshold_ms: u64) -> u64 {
    let since = [
        (held.held_paths > 0).then_some(held.oldest_held_ms),
        (held.ahead_commits > 0).then_some(held.ahead_since_ms),
    ]
    .into_iter()
    .flatten()
    .min();
    match since {
        Some(since) if threshold_ms > 0 => now_ms.saturating_sub(since) / threshold_ms,
        _ => 0,
    }
}

/// A path as an event and a notice list it: control characters and hidden ones (bidi overrides, zero-width marks: [`crate::text::is_hidden`])
/// escaped (`\u{1b}`), then cut to [`PATH_BYTES`].
fn listed(path: &str) -> String {
    let unseen = |c: char| c.is_control() || crate::text::is_hidden(c);
    let escaped: String = if path.chars().any(unseen) {
        path.chars()
            .map(|c| {
                if unseen(c) {
                    c.escape_unicode().to_string()
                } else {
                    c.to_string()
                }
            })
            .collect()
    } else {
        path.to_string()
    };
    cut(&escaped, PATH_BYTES).to_string()
}

/// `s` cut to at most `max` bytes, on a character boundary.
fn cut(s: &str, max: usize) -> &str {
    &s[..s.floor_char_boundary(max)]
}

/// Which folders are shared: two or more agents run in one now, or did at some time in the last [`SHARED_FOR_MS`].
#[derive(Debug, Clone, Default)]
pub struct SharedFolders {
    last_two: BTreeMap<String, u64>,
}

impl SharedFolders {
    pub fn new() -> Self {
        Self::default()
    }

    /// `agents` run in `folder` at `now_ms`; whether it is shared.
    pub fn note(&mut self, now_ms: u64, folder: &str, agents: usize) -> bool {
        if agents >= 2 {
            self.last_two.insert(folder.to_string(), now_ms);
            return true;
        }
        self.last_two
            .get(folder)
            .is_some_and(|at| now_ms.saturating_sub(*at) <= SHARED_FOR_MS)
    }

    /// Forgets folders that stopped being shared before `now_ms - SHARED_FOR_MS`.
    pub fn forget_old(&mut self, now_ms: u64) {
        self.last_two
            .retain(|_, at| now_ms.saturating_sub(*at) <= SHARED_FOR_MS);
    }
}

/// ADR-0173 Amendment B: at least twice the held paths and [`NOTICE_SOONER_PATHS`] more, or more commits ahead.
fn much_more(told: &Held, now: &Held) -> bool {
    let (told_paths, paths) = (u64::from(told.held_paths), u64::from(now.held_paths));
    now.ahead_commits > told.ahead_commits
        || (paths >= told_paths * 2 && paths >= told_paths + u64::from(NOTICE_SOONER_PATHS))
}

/// ADR-0173 Amendments A and B. Events still refresh each threshold. Only reminders slow down, and a folder that is being worked in
/// brings at most one early notice a threshold.
#[derive(Debug, Clone, Default)]
pub struct NoticeTracker {
    told: BTreeMap<String, LastNotice>,
}

#[derive(Debug, Clone)]
struct LastNotice {
    at: u64,
    held: Held,
    changed: bool,
    /// When this folder last had an early notice (Amendment B): an ordinary one after it does not move this.
    early_at: Option<u64>,
    leaders: BTreeSet<String>,
}

impl NoticeTracker {
    pub fn new() -> Self {
        Self::default()
    }

    /// The folder's latest report. Remember even a change that is undone before the next notice.
    pub fn notice(&mut self, now_ms: u64, folder: &str, held: &Held, threshold_ms: u64) -> bool {
        if held.is_empty() {
            self.told.remove(folder);
            return false;
        }
        let mut early_at = None;
        if let Some(last) = self.told.get_mut(folder) {
            early_at = last.early_at;
            last.changed |= last.held != *held;
            let interval = if last.changed {
                threshold_ms
            } else {
                threshold_ms.saturating_mul(4)
            };
            let waited = now_ms.saturating_sub(last.at);
            if waited < interval {
                // Amendment B: sooner only half a threshold after the last notice, once a threshold, and for much more work.
                let paused = waited.saturating_mul(2) >= threshold_ms
                    && early_at.is_none_or(|at| now_ms.saturating_sub(at) >= threshold_ms);
                if !paused || !much_more(&last.held, held) {
                    return false;
                }
                early_at = Some(now_ms);
            }
        }
        self.told.insert(
            folder.to_owned(),
            LastNotice {
                at: now_ms,
                held: held.clone(),
                changed: false,
                early_at,
                leaders: BTreeSet::new(),
            },
        );
        true
    }

    /// Tell newly running leaders on this tick without moving the folder's reminder clock.
    /// Fall back to the folder's agents only on a regular notice with no running leader.
    pub fn recipients(
        &mut self,
        now_ms: u64,
        folder: &str,
        held: &Held,
        threshold_ms: u64,
        leaders: BTreeSet<String>,
        fallback: impl FnOnce() -> BTreeSet<String>,
    ) -> BTreeSet<String> {
        let due = self.notice(now_ms, folder, held, threshold_ms);
        let Some(last) = self.told.get_mut(folder) else {
            return BTreeSet::new();
        };
        let newly_running = leaders.difference(&last.leaders).cloned().collect();
        last.leaders = leaders;
        if due && last.leaders.is_empty() {
            fallback()
        } else {
            newly_running
        }
    }

    /// Forgets folders not in `kept` (gone, or no longer shared).
    pub fn keep_only(&mut self, kept: &std::collections::BTreeSet<String>) {
        self.told.retain(|f, _| kept.contains(f));
    }
}

#[cfg(test)]
#[allow(clippy::expect_used)]
mod tests {
    use super::*;

    const MIN: u64 = 60 * 1000;
    const H: u64 = 60 * MIN;
    const T: u64 = 2 * H;

    fn none(_: &str) -> bool {
        false
    }

    #[test]
    fn a_path_is_held_once_its_clock_passes_the_threshold_and_starts_over_when_committed() {
        let mut c = FolderClocks::new();
        c.look(0, ["src/a.rs"], none, 0);
        assert!(c.held(T - 1, DEFAULT_THRESHOLD_MS).is_empty());
        // Edited again meanwhile: still the same clock.
        c.look(H, ["src/a.rs", "src/b.rs"], none, 0);
        let h = c.held(T, DEFAULT_THRESHOLD_MS);
        assert_eq!((h.held_paths, h.oldest_held_ms), (1, 0));
        assert_eq!(h.first_paths, ["src/a.rs"]);
        // Committed (gone from the list), then changed again: a new clock.
        c.look(T + MIN, ["src/b.rs"], none, 0);
        c.look(T + 2 * MIN, ["src/a.rs", "src/b.rs"], none, 0);
        let h = c.held(H + T, T);
        assert_eq!(h.first_paths, ["src/b.rs"]);
    }

    #[test]
    fn a_lease_that_comes_to_cover_a_path_starts_its_clock_over() {
        let mut c = FolderClocks::new();
        c.look(0, ["src/a.rs", "docs/x.md"], none, 0);
        // A lease on `src` covers what is below it.
        let src = |p: &str| crate::lease::paths_overlap("src", p);
        c.look(MIN, ["src/a.rs", "docs/x.md"], src, 0);
        c.look(2 * MIN, ["src/a.rs", "docs/x.md"], none, 0);
        let h = c.held(T + MIN, T);
        assert_eq!(h.first_paths, ["docs/x.md"]);
    }

    #[test]
    fn commits_ahead_are_held_past_the_threshold_and_start_over_when_pushed() {
        let mut c = FolderClocks::new();
        c.look(0, [], none, 2);
        c.look(H, [], none, 3);
        let h = c.held(T, T);
        assert_eq!((h.ahead_commits, h.ahead_since_ms), (3, 0));
        c.look(T + MIN, [], none, 0);
        c.look(T + 2 * MIN, [], none, 1);
        assert!(c.held(T + 3 * MIN, T).is_empty());
    }

    #[test]
    fn the_first_paths_are_sorted_cut_and_at_most_ten_and_more_than_the_cap_are_counted() {
        let mut c = FolderClocks::new();
        let long = format!("{}ğ", "x".repeat(PATH_BYTES - 1));
        let mut paths: Vec<String> = (0..MAX_PATHS + 5).map(|i| format!("f{i:05}")).collect();
        paths.push(long.clone());
        c.look(0, paths.iter().map(String::as_str), none, 0);
        let h = c.held(T, T);
        assert_eq!(h.held_paths as usize, MAX_PATHS + 6);
        assert_eq!(h.first_paths.len(), FIRST_PATHS);
        assert_eq!(h.first_paths[0], "f00000");
        let mut sorted = h.first_paths.clone();
        sorted.sort();
        assert_eq!(sorted, h.first_paths);
        assert!(
            cut(&long, PATH_BYTES).len() <= PATH_BYTES && cut(&long, PATH_BYTES).ends_with('x')
        );
    }

    /// A slot freed above the cap is filled from the over-cap group, whose clock is when the cap was first reached.
    /// Starting a fresh clock there would report one fewer held path than the folder actually has.
    #[test]
    fn a_freed_slot_keeps_the_over_cap_clock() {
        let paths: Vec<String> = (0..MAX_PATHS + 5).map(|i| format!("f{i:05}")).collect();
        let mut c = FolderClocks::new();
        c.look(0, paths.iter().map(String::as_str), none, 0);
        assert_eq!(c.held(T, T).held_paths as usize, MAX_PATHS + 5);
        // One stored path commits; the other MAX_PATHS + 4 are still changed and unleased from time 0.
        c.look(T, paths[1..].iter().map(String::as_str), none, 0);
        assert_eq!(c.held(T, T).held_paths as usize, MAX_PATHS + 4);
    }

    /// The over-cap group's clock is carried into a freed slot only while that group still exists. Once it ends,
    /// paths seen for the first time start their own clocks instead of being reported as held for hours.
    #[test]
    fn fresh_paths_after_an_over_cap_group_ends_start_their_own_clock() {
        let old: Vec<String> = (0..MAX_PATHS + 5).map(|i| format!("o{i:05}")).collect();
        let fresh = ["n-a", "n-b", "n-c"];
        let mut c = FolderClocks::new();
        c.look(0, old.iter().map(String::as_str), none, 0);
        assert_eq!(c.held(T, T).held_paths as usize, MAX_PATHS + 5);
        c.look(T, fresh, none, 0);
        assert!(c.held(T, T).is_empty());
    }

    /// t-11664: a whole new over-cap set (every kept path gone, as many new ones as before and more) is not the old group going on:
    /// its paths start their own clocks, and are not reported as held for time they were not changed.
    #[test]
    fn a_wholly_new_over_cap_set_starts_its_own_clock() {
        let old: Vec<String> = (0..MAX_PATHS + 1).map(|i| format!("o{i:05}")).collect();
        let new: Vec<String> = (0..MAX_PATHS + 1).map(|i| format!("n{i:05}")).collect();
        let mut c = FolderClocks::new();
        c.look(0, old.iter().map(String::as_str), none, 0);
        c.look(1, new.iter().map(String::as_str), none, 0);
        assert!(
            c.held(T, T).is_empty(),
            "first seen 1 ms after the old group"
        );
        assert_eq!(c.held(T + 1, T).held_paths as usize, MAX_PATHS + 1);
        assert_eq!(c.held(T + 1, T).oldest_held_ms, 1);
    }

    #[test]
    fn an_event_is_due_on_a_change_at_most_every_five_minutes_and_once_it_stops_holding() {
        let mut c = FolderClocks::new();
        c.look(0, ["a"], none, 0);
        // Nothing held yet: nothing to say.
        assert_eq!(c.due(T - 1, T), None);
        let first = c.due(T, T).expect("starts holding");
        assert_eq!(first.held_paths, 1);
        // Unchanged: nothing.
        assert_eq!(c.due(T + 5 * MIN, T), None);
        // A second path held: a change, but within 5 minutes of the last event it waits.
        c.look(MIN, ["a", "b"], none, 0);
        assert_eq!(c.due(T + 2 * MIN, T), None);
        assert_eq!(c.due(T + 5 * MIN, T).expect("two held").held_paths, 2);
        // The oldest crosses another threshold: said again.
        assert_eq!(c.due(T + 6 * MIN, T), None);
        assert!(c.due(2 * T, T).is_some());
        // Everything committed: it stops holding, said once (all zero).
        c.look(2 * T + MIN, [], none, 0);
        assert_eq!(c.due(2 * T + 10 * MIN, T), Some(Held::default()));
        assert_eq!(c.due(2 * T + 20 * MIN, T), None);
    }

    #[test]
    fn a_folder_is_shared_while_two_agents_run_in_it_and_for_two_hours_after() {
        let mut s = SharedFolders::new();
        assert!(!s.note(0, "/w", 1));
        assert!(s.note(MIN, "/w", 2));
        assert!(s.note(MIN + SHARED_FOR_MS, "/w", 1));
        assert!(!s.note(MIN + SHARED_FOR_MS + 1, "/w", 1));
        s.forget_old(10 * H);
        assert!(!s.note(10 * H, "/w", 0));
    }

    fn held(paths: u32, ahead: u32) -> Held {
        Held {
            held_paths: paths,
            ahead_commits: ahead,
            ..Held::default()
        }
    }

    #[test]
    fn a_change_waits_a_threshold_and_clearing_starts_afresh() {
        let mut n = NoticeTracker::new();
        assert!(n.notice(0, "/w", &held(3, 1), T));
        assert!(!n.notice(MIN, "/w", &held(12, 1), T));
        assert!(!n.notice(T - 1, "/w", &held(12, 1), T));
        assert!(n.notice(T, "/w", &held(12, 1), T));
        // Stops holding: nothing said, and the next hold is told again at once.
        assert!(!n.notice(T + MIN, "/w", &held(0, 0), T));
        assert!(n.notice(T + 2 * MIN, "/w", &held(1, 0), T));
    }

    /// t-15496, ADR-0173 Amendment B: what agent-176 saw on WHITE, three notices in 15 minutes while a person was working.
    #[test]
    fn a_folder_being_worked_in_is_told_once_in_its_first_half_threshold() {
        let mut n = NoticeTracker::new();
        assert!(n.notice(0, "/w", &held(33, 0), T));
        assert!(!n.notice(7 * MIN, "/w", &held(45, 0), T));
        assert!(!n.notice(15 * MIN, "/w", &held(56, 0), T));
        assert!(!n.notice(16 * MIN, "/w", &held(56, 3), T));
    }

    #[test]
    fn an_early_notice_needs_twice_the_paths_and_ten_more_or_more_commits_ahead() {
        let early = |at, first: Held, then: Held| {
            let mut n = NoticeTracker::new();
            assert!(n.notice(0, "/w", &first, T));
            n.notice(at, "/w", &then, T)
        };
        for (first, then, told) in [
            (held(33, 0), held(65, 0), false),
            (held(33, 0), held(66, 0), true),
            (held(1, 0), held(2, 0), false),
            (held(1, 0), held(10, 0), false),
            (held(1, 0), held(11, 0), true),
            (held(0, 1), held(9, 1), false),
            (held(0, 1), held(10, 1), true),
            (held(3, 1), held(3, 2), true),
            (held(3, 2), held(3, 1), false),
            (held(u32::MAX - 1, 0), held(u32::MAX, 0), false),
        ] {
            assert_eq!(early(T / 2, first.clone(), then.clone()), told);
            assert!(!early(T / 2 - 1, first, then), "before half a threshold");
        }
    }

    #[test]
    fn a_second_early_notice_waits_a_threshold_whatever_came_between() {
        let mut n = NoticeTracker::new();
        assert!(n.notice(0, "/w", &held(10, 0), T));
        assert!(n.notice(T / 2, "/w", &held(20, 0), T));
        // Neither twice the paths again nor more commits comes sooner; at one threshold the ordinary reminder does, once.
        assert!(!n.notice(T, "/w", &held(40, 0), T));
        assert!(!n.notice(T / 2 + T - 1, "/w", &held(80, 5), T));
        assert!(n.notice(T / 2 + T, "/w", &held(80, 5), T));
        assert!(!n.notice(T / 2 + T + 1, "/w", &held(200, 9), T));
        // The ordinary one was not an early one: the next early one waits half a threshold after it, no more.
        assert!(!n.notice(2 * T - 1, "/w", &held(200, 9), T));
        assert!(n.notice(2 * T, "/w", &held(200, 9), T));
        // Another folder has its own clocks, and forgetting this one clears both of its.
        assert!(n.notice(2 * T, "/x", &held(1, 0), T));
        n.keep_only(&BTreeSet::from(["/x".to_string()]));
        assert!(n.notice(2 * T + MIN, "/w", &held(10, 0), T));
        assert!(n.notice(2 * T + MIN + T / 2, "/w", &held(20, 0), T));
    }

    #[test]
    fn a_spike_that_goes_back_before_the_floor_is_only_a_change() {
        let mut n = NoticeTracker::new();
        assert!(n.notice(0, "/w", &held(5, 0), T));
        assert!(!n.notice(MIN, "/w", &held(90, 0), T));
        assert!(!n.notice(T / 2, "/w", &held(5, 0), T));
        assert!(!n.notice(T - 1, "/w", &held(5, 0), T));
        assert!(n.notice(T, "/w", &held(5, 0), T));
    }

    #[test]
    fn a_clock_set_back_after_an_early_notice_brings_no_other() {
        let mut n = NoticeTracker::new();
        assert!(n.notice(10 * T, "/w", &held(10, 0), T));
        assert!(n.notice(10 * T + T / 2, "/w", &held(20, 0), T));
        assert!(!n.notice(0, "/w", &held(400, 9), T));
        assert!(!n.notice(10 * T, "/w", &held(400, 9), T));
    }

    #[test]
    fn each_folder_stays_shared_for_two_hours_after_its_last_group() {
        let mut s = SharedFolders::new();
        assert!(s.note(0, "a", 2));
        assert!(s.note(0, "b", 2));
        assert!(s.note(H, "a", 3));
        assert!(!s.note(2 * H + 1, "b", 1));
        s.forget_old(2 * H + 1);
        assert!(s.note(3 * H, "a", 0));
        assert!(!s.note(3 * H + 1, "a", 0));
    }

    #[test]
    fn clearing_and_forgetting_folders_only_reset_their_own_notices() {
        let mut n = NoticeTracker::new();
        let held = Held {
            held_paths: 1,
            ..Held::default()
        };
        assert!(n.notice(0, "a", &held, T));
        assert!(n.notice(0, "b", &held, T));
        assert!(!n.notice(MIN, "a", &Held::default(), T));
        assert!(!n.notice(MIN, "b", &held, T));
        assert!(n.notice(2 * MIN, "a", &held, T));

        n.keep_only(&std::collections::BTreeSet::from(["b".to_string()]));
        assert!(!n.notice(3 * MIN, "b", &held, T));
        assert!(n.notice(3 * MIN, "a", &held, T));
    }

    #[test]
    fn quiet_checks_do_not_move_the_next_notice_or_expire_it_on_clock_rollback() {
        let mut n = NoticeTracker::new();
        let held = Held {
            ahead_commits: 1,
            ..Held::default()
        };
        let threshold = 30 * MIN;
        assert!(n.notice(H, "a", &held, threshold));
        assert!(!n.notice(H - 1, "a", &held, threshold));
        assert!(!n.notice(H + threshold - 1, "a", &held, threshold));
        assert!(!n.notice(H + threshold, "a", &held, threshold));
        assert!(!n.notice(H + 4 * threshold - 1, "a", &held, threshold));
        assert!(n.notice(H + 4 * threshold, "a", &held, threshold));
    }

    #[test]
    fn a_new_leader_is_told_without_repeating_or_delaying_the_other_leaders_notice() {
        let mut tracker = NoticeTracker::new();
        let held = Held {
            held_paths: 1,
            ..Held::default()
        };
        let ids = |names: &[&str]| names.iter().map(|s| s.to_string()).collect::<BTreeSet<_>>();
        let mut tick = |now, names: &[&str]| {
            tracker.recipients(now, "/w", &held, T, ids(names), || ids(&["fallback"]))
        };
        assert_eq!(tick(0, &["a"]), ids(&["a"]));
        assert_eq!(tick(T, &["a", "b"]), ids(&["b"]));
        assert!(tick(2 * T, &["a"]).is_empty());
        assert_eq!(tick(3 * T, &["a", "b"]), ids(&["b"]));
        assert_eq!(tick(4 * T, &["a", "b"]), ids(&["a", "b"]));
        assert!(tick(5 * T, &[]).is_empty());
        assert_eq!(tick(6 * T, &["a"]), ids(&["a"]));
    }

    #[test]
    fn a_replaced_path_counts_even_if_it_returns_before_the_next_reminder() {
        let mut n = NoticeTracker::new();
        let path = |name: &str| Held {
            held_paths: 1,
            first_paths: vec![name.into()],
            ..Held::default()
        };
        assert!(n.notice(0, "a", &path("one"), T));
        assert!(!n.notice(MIN, "a", &path("two"), T));
        assert!(n.notice(T, "a", &path("one"), T));
        assert!(!n.notice(2 * T, "a", &path("one"), T));
        assert!(n.notice(2 * T + MIN, "a", &path("two"), T));
        assert!(!n.notice(u64::MAX - 1, "a", &path("two"), u64::MAX));
    }

    #[test]
    fn fewer_commits_do_not_lower_the_last_announced_count() {
        let mut n = NoticeTracker::new();
        assert!(n.notice(0, "a", &held(0, 4), T));
        assert!(!n.notice(MIN, "a", &held(0, 1), T));
        assert!(!n.notice(T / 2, "a", &held(0, 4), T));
        assert!(n.notice(T / 2 + MIN, "a", &held(0, 7), T));
        assert!(!n.notice(T / 2 + 2 * MIN, "a", &held(0, 7), T));
    }

    #[test]
    fn an_early_notice_starts_the_ordinary_clock_again() {
        let mut n = NoticeTracker::new();
        assert!(n.notice(0, "a", &held(2, 0), T));
        assert!(n.notice(T / 2, "a", &held(15, 0), T));
        assert!(!n.notice(T, "a", &held(16, 0), T));
        assert!(n.notice(T / 2 + T, "a", &held(16, 0), T));
        // Unchanged from here: four thresholds.
        assert!(!n.notice(T / 2 + 5 * T - 1, "a", &held(16, 0), T));
        assert!(n.notice(T / 2 + 5 * T, "a", &held(16, 0), T));
    }

    #[test]
    fn a_folder_that_only_holds_commits_is_said_again_each_threshold() {
        let mut c = FolderClocks::new();
        c.look(0, [], none, 1);
        assert_eq!(c.due(T, T).expect("starts holding").ahead_commits, 1);
        assert_eq!(c.due(2 * T - 1, T), None);
        assert!(c.due(2 * T, T).is_some());
    }

    #[test]
    fn a_folder_no_longer_looked_at_says_once_it_holds_nothing_and_a_new_hub_hears_the_state_again()
    {
        let mut c = FolderClocks::new();
        // Never said it held: nothing to take back.
        assert_eq!(c.end(), None);
        c.look(0, ["a"], none, 0);
        assert!(c.due(T, T).is_some());
        assert_eq!(c.end(), Some(Held::default()));
        assert_eq!(c.end(), None);
        // A new agreement: the current state is said at once, within five minutes of the last event.
        assert!(c.due(T + MIN, T).is_some());
        c.forget_reported();
        assert_eq!(c.due(T + 2 * MIN, T).expect("said again").held_paths, 1);
    }

    #[test]
    fn a_listed_path_has_its_control_characters_escaped() {
        let mut c = FolderClocks::new();
        c.look(0, ["a\x1b[2Jb"], none, 0);
        assert_eq!(c.held(T, T).first_paths, ["a\\u{1b}[2Jb"]);
    }

    /// Evidence audit, T137: a name with a hidden character (a right-to-left override reorders what follows it, a zero-width space is
    /// not drawn) is escaped as a control character is, so a notice shows the name that was held, as `text::visible` does for titles.
    #[test]
    fn a_listed_path_has_its_hidden_characters_escaped_too() {
        let mut c = FolderClocks::new();
        c.look(
            0,
            ["src/a\u{202e}gpj.rs", "b\u{200b}c", "ok/\u{e9}\u{1f600}.rs"],
            none,
            0,
        );
        assert_eq!(
            c.held(T, T).first_paths,
            [
                "b\\u{200b}c",
                "ok/\u{e9}\u{1f600}.rs",
                "src/a\\u{202e}gpj.rs"
            ]
        );
    }

    #[test]
    fn a_lease_covers_a_path_folded_as_leases_compare() {
        let cover = LeaseCover::new(["Src/", "docs/Ä.md"]);
        assert!(cover.covers("src/a.rs"));
        assert!(cover.covers("SRC"));
        assert!(cover.covers("docs/ä.md"));
        assert!(!cover.covers("srcx/a.rs"));
        assert!(!LeaseCover::new([]).covers("a"));
    }

    #[test]
    fn the_threshold_is_minutes_or_hours_from_thirty_minutes_to_a_day() {
        assert_eq!(parse_threshold("2h"), Some(T));
        assert_eq!(parse_threshold(" 30m "), Some(30 * MIN));
        assert_eq!(parse_threshold("30m"), Some(MIN_THRESHOLD_MS));
        assert_eq!(parse_threshold("24h"), Some(24 * H));
        assert_eq!(parse_threshold("1440m"), Some(MAX_THRESHOLD_MS));
        for bad in [
            "29m",
            "1441m",
            "+30m",
            "+1h",
            "25h",
            "2",
            "h",
            "-1h",
            "1.5h",
            "2H",
            "",
            // Fits in u64, but multiplying (2^57 + 1) by milliseconds per hour would wrap to one hour.
            "144115188075855873h",
            "99999999999999999999h",
        ] {
            assert_eq!(parse_threshold(bad), None, "{bad}");
        }
    }

    #[test]
    fn an_ahead_count_change_alone_makes_an_event_due() {
        let mut c = FolderClocks::new();
        c.look(42, ["a"], none, 1);
        let first = c.due(42 + T, T).expect("event due");
        assert_eq!(first.oldest_held_ms, 42);
        assert_eq!(first.ahead_since_ms, 42);
        c.look(42 + T + EVENT_EVERY_MS, ["a"], none, 2);
        assert_eq!(
            c.due(42 + T + EVENT_EVERY_MS, T)
                .expect("event due")
                .ahead_commits,
            2
        );
    }

    #[test]
    fn cleanup_keeps_a_folder_shared_at_the_last_millisecond() {
        let mut s = SharedFolders::new();
        assert!(s.note(10, "x", 2));
        s.forget_old(10 + SHARED_FOR_MS);
        assert!(s.note(10 + SHARED_FOR_MS, "x", 1));
        s.forget_old(11 + SHARED_FOR_MS);
        assert!(s.last_two.is_empty());
    }

    #[test]
    fn a_new_path_starts_fresh_when_the_set_shrinks_to_exactly_the_cap() {
        let mut c = FolderClocks::new();
        let mut paths: Vec<_> = (0..MAX_PATHS + 1).map(|i| format!("old{i:05}")).collect();
        c.look(42, paths.iter().map(String::as_str), none, 0);
        assert_eq!(c.held(T + 41, T).held_paths, 0);
        assert_eq!(c.held(T + 42, T).held_paths as usize, MAX_PATHS + 1);
        paths.truncate(MAX_PATHS - 1);
        paths.push("fresh".into());
        c.look(T + 42, paths.iter().map(String::as_str), none, 0);
        assert_eq!(c.held(T + 42, T).held_paths as usize, MAX_PATHS - 1);
    }

    #[test]
    fn a_missing_clock_does_not_make_the_next_event_due_early() {
        for ahead in [0, 1] {
            let mut c = FolderClocks::new();
            let paths = if ahead == 0 { vec!["a"] } else { vec![] };
            c.look(T / 2, paths, none, ahead);
            assert!(c.due(T + T / 2, T).is_some());
            assert!(c.due(2 * T, T).is_none());
            assert!(c.due(2 * T + T / 2, T).is_some());
        }
    }

    #[test]
    fn only_the_first_two_thousand_paths_get_individual_clocks() {
        let mut c = FolderClocks::new();
        let paths: Vec<_> = (0..MAX_PATHS + 1).map(|i| format!("p{i}")).collect();
        c.look(100, paths.iter().map(String::as_str), none, 0);
        assert_eq!(c.seen.len(), MAX_PATHS);
        assert_eq!((c.over, c.over_since), (1, 100));
        c.look(101, paths.iter().map(String::as_str), none, 0);
        assert_eq!(c.over_since, 100);
        c.look(102, [], none, 0);
        assert_eq!((c.over, c.over_since), (0, 0));
    }

    #[test]
    fn a_zero_threshold_reports_immediately_without_periodic_age_updates() {
        let mut clocks = FolderClocks::new();
        clocks.look(42, ["a"], none, 0);
        assert_eq!(clocks.due(42, 0).expect("immediate report").held_paths, 1);
        assert_eq!(clocks.due(42 + EVENT_EVERY_MS, 0), None);
    }

    #[test]
    fn clearing_the_last_path_or_commit_is_reported_once() {
        for (paths, ahead) in [(vec!["a"], 0), (vec![], 1), (vec!["a"], 1)] {
            let mut clocks = FolderClocks::new();
            clocks.look(0, paths, none, ahead);
            assert!(!clocks.due(T, T).expect("held").is_empty());
            clocks.look(T + 1, [], none, 0);
            assert_eq!(clocks.due(T + EVENT_EVERY_MS - 1, T), None);
            assert_eq!(clocks.due(T + EVENT_EVERY_MS, T), Some(Held::default()));
            assert_eq!(clocks.due(T + 2 * EVENT_EVERY_MS, T), None);
        }
    }

    #[test]
    fn duplicate_paths_beyond_the_two_thousandth_clock_count_once() {
        let mut c = FolderClocks::new();
        let paths: Vec<_> = (0..=2000).rev().map(|i| format!("p{i:04}")).collect();
        c.look(
            MIN,
            paths.iter().map(String::as_str).chain(["p2000", "p2000"]),
            none,
            0,
        );
        assert_eq!(c.seen.len(), 2000);
        let held = c.held(MIN + T, T);
        assert_eq!(held.held_paths, 2001);
        assert_eq!(
            held.first_paths,
            [
                "p0000", "p0001", "p0002", "p0003", "p0004", "p0005", "p0006", "p0007", "p0008",
                "p0009",
            ]
        );
    }

    #[test]
    fn distinct_held_paths_can_have_the_same_display_prefix() {
        let prefix = "x".repeat(PATH_BYTES);
        let a = format!("{prefix}a");
        let b = format!("{prefix}b");
        let mut clocks = FolderClocks::new();
        clocks.look(0, [a.as_str(), b.as_str(), a.as_str()], none, 0);
        let held = clocks.held(T, T);
        assert_eq!(held.held_paths, 2);
        assert_eq!(held.first_paths, [prefix.clone(), prefix]);
    }

    #[test]
    fn a_listed_path_keeps_a_complete_character_at_byte_two_hundred() {
        let prefix = "a".repeat(198);
        let exact = format!("{prefix}ü");
        assert_eq!(listed(&format!("{exact}x")), exact);
        assert_eq!(listed(&format!("{prefix}xü")), format!("{prefix}x"));
    }

    #[test]
    fn the_older_of_the_path_and_commit_clocks_drives_periodic_events() {
        for paths_first in [true, false] {
            let mut c = FolderClocks::new();
            if paths_first {
                c.look(MIN, ["a"], none, 0);
            } else {
                c.look(MIN, [], none, 1);
            }
            c.look(MIN + H, ["a"], none, 1);
            let first = c.due(MIN + H + T, T).expect("both held");
            assert_eq!((first.held_paths, first.ahead_commits), (1, 1));
            assert_eq!(c.due(MIN + 2 * T - 1, T), None);
            assert_eq!(c.due(MIN + 2 * T, T), Some(first));
        }
    }

    #[test]
    fn replacing_the_oldest_path_can_lower_the_age_step_without_changing_the_count() {
        let mut c = FolderClocks::new();
        c.look(MIN, ["z"], none, 0);
        c.look(MIN + H, ["a", "z"], none, 0);
        c.look(MIN + T + 5 * MIN, ["a", "b", "z"], none, 0);
        let now = MIN + 2 * T;
        let first = c.due(now, T).expect("two held");
        assert_eq!(first.first_paths, ["a", "z"]);
        assert_eq!(first.oldest_held_ms, MIN);
        c.look(now + 5 * MIN, ["a", "b"], none, 0);
        let next = c
            .due(now + 5 * MIN, T)
            .expect("oldest is one threshold younger");
        assert_eq!(next.first_paths, ["a", "b"]);
        assert_eq!(next.oldest_held_ms, MIN + H);
    }

    #[test]
    fn partial_decreases_are_reported_after_five_minutes_and_a_clear_ends_once() {
        let mut c = FolderClocks::new();
        c.look(0, ["a", "b"], none, 2);
        let first = c.due(T, T).expect("initial");
        assert_eq!((first.held_paths, first.ahead_commits), (2, 2));
        c.look(T + MIN, ["a"], none, 2);
        assert_eq!(c.due(T + 5 * MIN - 1, T), None);
        let fewer = c.due(T + 5 * MIN, T).expect("one path gone");
        assert_eq!((fewer.held_paths, fewer.ahead_commits), (1, 2));
        c.look(T + 10 * MIN, ["a"], none, 1);
        let pushed = c.due(T + 10 * MIN, T).expect("one commit pushed");
        assert_eq!((pushed.held_paths, pushed.ahead_commits), (1, 1));
        c.look(T + 15 * MIN, [], none, 0);
        assert_eq!(c.due(T + 15 * MIN, T), Some(Held::default()));
        assert_eq!(c.end(), None);
    }

    #[test]
    fn cutting_a_path_keeps_the_longest_complete_utf8_prefix() {
        let path = "aü🦀z";
        for (limit, expected) in ["", "a", "a", "aü", "aü", "aü", "aü", "aü🦀", path, path]
            .into_iter()
            .enumerate()
        {
            assert_eq!(cut(path, limit), expected, "limit {limit}");
        }
        assert_eq!(cut("", PATH_BYTES), "");
    }
}
