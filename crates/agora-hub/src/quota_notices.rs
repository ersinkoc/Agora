//! ADR-0156 slice 2 (t-2155, decision 8): when a route's plan state or level changes, the agents it concerns are told, at most once per
//! route and window every five minutes. Pure: the hub looks at each project's routes on a tick ([`Tracker::tick`]) and sends what this
//! returns; who receives it (the holders of the project's claimed tasks on that route, and its active leader) is the caller's.
//!
//! - A change is of the route's **state** (`fresh`, `exhausted`, `reset`, `unknown`) or, while fresh, of its **level** (`ok`, `low`,
//!   `critical`); a percent moving within a level is no change (the view carries none).
//! - The first look at a route (a hub that started, a project that turned sharing on) only learns its state: nothing is sent for
//!   what already was.
//! - After a notice for a route and window, the next one waits five minutes; a change that flips back inside that time sends
//!   nothing, since the state then equals the one last told.

use std::collections::BTreeMap;

/// At most one notice per route and window this often.
pub(crate) const NOTICE_EVERY_MS: u64 = 5 * 60 * 1000;

/// What a route looks like now, as a notice would tell it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Seen {
    /// `fresh`, `exhausted`, `reset` or `unknown`.
    pub state: &'static str,
    /// For `fresh`: `ok`, `low` or `critical`; empty otherwise.
    pub level: &'static str,
    /// For `unknown`: `aged`, `invalid` or `never_observed`; empty otherwise.
    pub reason: &'static str,
    pub resets_at_ms: u64,
}

impl Seen {
    fn same(&self, other: &Seen) -> bool {
        self.state == other.state && self.level == other.level
    }
}

/// One route of one project, for one kind and window: what a notice is about.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) struct Key {
    pub project: String,
    pub route: String,
    pub kind: String,
    pub window: String,
}

struct Told {
    seen: Seen,
    /// When the last notice went; 0 when none has (only learnt).
    at_ms: u64,
}

/// The routes last told, per project.
#[derive(Default)]
pub(crate) struct Tracker {
    told: BTreeMap<Key, Told>,
}

impl Tracker {
    /// The notices due at `now_ms` for `project`, whose routes look as `now` says. The caller lists every route the project allows,
    /// each of its windows, an unread one as `unknown` (`aged`, `never_observed`), never leaving one out: a route no longer in `now`
    /// (the route left the project's list, the project stopped sharing) is forgotten without a notice, nothing is recalled (decision
    /// 1), and its first look when it comes back only learns (agora-ac's P1).
    pub(crate) fn tick(
        &mut self,
        project: &str,
        now: &BTreeMap<Key, Seen>,
        now_ms: u64,
    ) -> Vec<(Key, Seen)> {
        self.told
            .retain(|k, _| k.project != project || now.contains_key(k));
        let mut due = Vec::new();
        for (key, seen) in now {
            match self.told.get_mut(key) {
                None => {
                    self.told.insert(
                        key.clone(),
                        Told {
                            seen: seen.clone(),
                            at_ms: 0,
                        },
                    );
                }
                Some(told) if told.seen.same(seen) => {
                    // Unchanged, or back to what was told: keep the newest reset time for the next notice's text.
                    told.seen.resets_at_ms = seen.resets_at_ms;
                }
                Some(told)
                    if now_ms >= told.at_ms.saturating_add(NOTICE_EVERY_MS) || told.at_ms == 0 =>
                {
                    told.seen = seen.clone();
                    told.at_ms = now_ms;
                    due.push((key.clone(), seen.clone()));
                }
                Some(_) => {}
            }
        }
        due
    }

    /// Forgets every route of `project` (it stopped sharing); the hub's tick uses [`Self::keep_only`].
    #[cfg(test)]
    pub(crate) fn forget(&mut self, project: &str) {
        self.told.retain(|k, _| k.project != project);
    }

    /// Forgets every project not in `sharing` (each stopped sharing, or its settings went).
    pub(crate) fn keep_only(&mut self, sharing: &std::collections::BTreeSet<String>) {
        self.told.retain(|k, _| sharing.contains(&k.project));
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    const T: u64 = 1_800_000_000_000;

    fn key_in(project: &str, window: &str) -> Key {
        Key {
            project: project.into(),
            route: "team-max".into(),
            kind: "claude-code".into(),
            window: window.into(),
        }
    }

    fn seen(state: &'static str, level: &'static str) -> Seen {
        Seen {
            state,
            level,
            reason: "",
            resets_at_ms: T + 3_600_000,
        }
    }

    fn now_in(project: &str, pairs: &[(&str, Seen)]) -> BTreeMap<Key, Seen> {
        pairs
            .iter()
            .map(|(w, s)| (key_in(project, w), s.clone()))
            .collect()
    }

    fn now(pairs: &[(&str, Seen)]) -> BTreeMap<Key, Seen> {
        now_in("p", pairs)
    }

    fn told(due: &[(Key, Seen)]) -> Vec<(String, &'static str, &'static str)> {
        due.iter()
            .map(|(k, s)| (k.window.clone(), s.state, s.level))
            .collect()
    }

    #[test]
    fn a_change_of_state_or_level_is_told_once_and_the_first_look_only_learns() {
        let mut t = Tracker::default();
        // The first look: nothing told.
        assert!(t
            .tick("p", &now(&[("five_hour", seen("fresh", "ok"))]), T)
            .is_empty());
        // The same again, and a percent within the level (no change here): nothing.
        assert!(t
            .tick("p", &now(&[("five_hour", seen("fresh", "ok"))]), T + 1)
            .is_empty());
        // ok -> critical: told.
        let due = t.tick(
            "p",
            &now(&[("five_hour", seen("fresh", "critical"))]),
            T + 2,
        );
        assert_eq!(told(&due), [("five_hour".to_string(), "fresh", "critical")]);
        // critical -> exhausted within five minutes: waits; still exhausted after them: told.
        assert!(t
            .tick(
                "p",
                &now(&[("five_hour", seen("exhausted", ""))]),
                T + 60_000
            )
            .is_empty());
        let due = t.tick(
            "p",
            &now(&[("five_hour", seen("exhausted", ""))]),
            T + 2 + NOTICE_EVERY_MS,
        );
        assert_eq!(told(&due), [("five_hour".to_string(), "exhausted", "")]);
        // Another window of the route is its own: its first look only learns.
        let both = now(&[
            ("five_hour", seen("exhausted", "")),
            ("seven_day", seen("fresh", "low")),
        ]);
        assert!(t.tick("p", &both, T + 2 * NOTICE_EVERY_MS).is_empty());
    }

    #[test]
    fn a_change_that_flips_back_inside_five_minutes_sends_nothing() {
        let mut t = Tracker::default();
        t.tick("p", &now(&[("five_hour", seen("fresh", "ok"))]), T);
        assert_eq!(
            t.tick("p", &now(&[("five_hour", seen("fresh", "low"))]), T + 1)
                .len(),
            1
        );
        // low -> critical -> low again inside the five minutes: nothing.
        assert!(t
            .tick(
                "p",
                &now(&[("five_hour", seen("fresh", "critical"))]),
                T + 60_000
            )
            .is_empty());
        assert!(t
            .tick(
                "p",
                &now(&[("five_hour", seen("fresh", "low"))]),
                T + 120_000
            )
            .is_empty());
        assert!(t
            .tick(
                "p",
                &now(&[("five_hour", seen("fresh", "low"))]),
                T + 1 + NOTICE_EVERY_MS
            )
            .is_empty());
    }

    #[test]
    fn a_route_that_leaves_the_project_is_forgotten_and_learnt_again_without_a_notice() {
        let mut t = Tracker::default();
        t.tick("p", &now(&[("five_hour", seen("fresh", "ok"))]), T);
        t.tick("q", &now_in("q", &[("five_hour", seen("fresh", "ok"))]), T);
        // p stops listing it.
        assert!(t.tick("p", &BTreeMap::new(), T + 1).is_empty());
        // Back, now exhausted: learnt, not told (it was not being followed).
        assert!(t
            .tick("p", &now(&[("five_hour", seen("exhausted", ""))]), T + 2)
            .is_empty());
        // q's own route was kept.
        assert_eq!(
            t.tick(
                "q",
                &now_in("q", &[("five_hour", seen("reset", ""))]),
                T + 3
            )
            .len(),
            1
        );
        t.forget("q");
        assert!(t
            .tick(
                "q",
                &now_in("q", &[("five_hour", seen("fresh", "ok"))]),
                T + 4
            )
            .is_empty());
    }
}
