//! ADR-0175 decision 1 (t-6330): mail reaches a terminal agent through its own hooks. A hook event the kind's manifest gives a `mail`
//! part ([`agora_adapters::manifest::HookMail`]) asks, with its state report, what the node has to say of the run's unread direct mesh
//! items, and the node answers with a [`Verdict`] or nothing:
//!
//! - **during a turn** (`context`): one fixed line ([`line`]) added to the model's context, once per newest item (a later tool call
//!   gets it again only when a newer item came);
//! - **at the end of a turn** (`stop`): the stop blocked with the same line, at most [`MAX_BLOCKS_IN_A_ROW`] times in a row, never
//!   again for the same items when the tool says its stop hook is already active, and within the run's hourly wake budget, which
//!   the typed wake (ADR-0167 Amendment A) shares. A run a person started (ADR-0147 Amendment C) is never blocked before a turn of it
//!   ended, nor while its terminal had input within the quiet time.
//!
//! Only a count leaves the node: never a body, a sender or a subject (mesh content stays untrusted data, read only through the inbox
//! tool with its provenance). Plain data and a caller's clock; the node keeps one [`HookRun`] per run beside the notice rule's state
//! ([`crate::mesh_notice::Notices::hook_mail`]).

use std::collections::VecDeque;
use std::time::{Duration, Instant};

pub use agora_adapters::manifest::HookMail as Role;

/// The most stops blocked in a row for one run; the next one is let through.
pub const MAX_BLOCKS_IN_A_ROW: u8 = 3;

/// t-6388: how long after a hook's report reached the node its answer may still carry a verdict. `agora agent report` waits 2 s in all
/// and may spend up to 1 s of it reading the hook's input before it sends, so an answer within 1 s of the report's arrival still finds it
/// waiting. A later one is given, and kept, without a verdict: the hook may have given up (it printed nothing and the tool went on), and
/// a verdict kept for it would count a block that never happened and keep the typed wake from those items.
pub const ANSWER_WITHIN: std::time::Duration = std::time::Duration::from_secs(1);

/// The node's fixed line, the only text a hook ever gives the model, with the count as its one variable. The same words for a line
/// added during a turn and for a blocked stop's reason.
pub fn line(count: usize) -> String {
    if count == 1 {
        "You have 1 unread Agora mesh message; read it with the inbox tool before you go on.".into()
    } else {
        format!(
            "You have {count} unread Agora mesh messages; read them with the inbox tool before you go on."
        )
    }
}

/// What the hook's answer says.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Say {
    /// Add [`line`] to the model's context.
    Context,
    /// Block the stop with [`line`] as its reason.
    Block,
}

impl Say {
    /// The word on the wire (`agora/report_state`'s `mail.say`).
    pub fn word(self) -> &'static str {
        match self {
            Self::Context => "context",
            Self::Block => "block",
        }
    }

    pub fn parse(word: &str) -> Option<Self> {
        match word {
            "context" => Some(Self::Context),
            "block" => Some(Self::Block),
            _ => None,
        }
    }
}

/// The node's answer to one hook: what to say, how many direct items wait (the count of [`line`]) and the newest one's number.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Verdict {
    pub say: Say,
    pub count: usize,
    pub newest: u64,
}

/// What the node knows when a hook of a run reports.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Seen {
    /// The event's part.
    pub role: Role,
    /// The owner's consent covers the run (ADR-0175 decision 4: the machine's `mesh.wake_terminal`, not declined for the run, or
    /// the run enrolled in standby).
    pub covered: bool,
    /// The direct items waiting that the consent covers (under `leader`, the leader's), and the newest one's number.
    pub direct: usize,
    pub newest: u64,
    /// The tool says its stop hook is already active (the turn goes on because a stop hook blocked it).
    pub stop_hook_active: bool,
    /// ADR-0147 Amendment C: a person started the run (no agent did, and it runs no dispatched task).
    pub person_started: bool,
    /// No input reached the run's terminal for the quiet time (ADR-0167 Amendment A), or none since the node took it up.
    pub quiet: bool,
}

/// What the rule keeps of one run.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct HookRun {
    /// The newest item a line covered (a context line or a block).
    told: u64,
    /// The newest item the last block covered.
    blocked: u64,
    /// Stops blocked in a row.
    row: u8,
    /// A stop of this run was let through: a turn of it ended.
    turn_ended: bool,
}

/// The rule for one hook of a run: its answer, with `h` and the run's wake times (`wakes`, shared with the typed wake, at most
/// `budget.0` in any `budget.1`) brought up to date. The caller keeps both, per run.
pub fn judge(
    h: &mut HookRun,
    wakes: &mut VecDeque<Instant>,
    budget: (usize, Duration),
    seen: &Seen,
    now: Instant,
) -> Option<Verdict> {
    let waiting = seen.covered && seen.direct > 0;
    let verdict = |say| Verdict {
        say,
        count: seen.direct,
        newest: seen.newest,
    };
    match seen.role {
        Role::Context => {
            if !waiting || seen.newest <= h.told {
                return None;
            }
            h.told = seen.newest;
            Some(verdict(Say::Context))
        }
        Role::Stop => {
            fn allow(h: &mut HookRun) -> Option<Verdict> {
                h.row = 0;
                h.turn_ended = true;
                None
            }
            if !waiting
                || (seen.person_started && (!h.turn_ended || !seen.quiet))
                || (seen.stop_hook_active && seen.newest <= h.blocked)
                || h.row >= MAX_BLOCKS_IN_A_ROW
            {
                return allow(h);
            }
            while wakes
                .front()
                .is_some_and(|t| now.saturating_duration_since(*t) >= budget.1)
            {
                wakes.pop_front();
            }
            if wakes.len() >= budget.0 {
                return allow(h);
            }
            wakes.push_back(now);
            h.row += 1;
            h.blocked = seen.newest;
            h.told = h.told.max(seen.newest);
            Some(verdict(Say::Block))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const BUDGET: (usize, Duration) = (20, Duration::from_secs(3600));

    fn seen(role: Role, direct: usize, newest: u64) -> Seen {
        Seen {
            role,
            covered: true,
            direct,
            newest,
            stop_hook_active: false,
            person_started: false,
            quiet: true,
        }
    }

    struct Run {
        h: HookRun,
        wakes: VecDeque<Instant>,
        budget: (usize, Duration),
        now: Instant,
    }

    impl Run {
        fn new() -> Self {
            Self {
                h: HookRun::default(),
                wakes: VecDeque::new(),
                budget: BUDGET,
                now: Instant::now(),
            }
        }

        fn say(&mut self, s: Seen) -> Option<Say> {
            judge(&mut self.h, &mut self.wakes, self.budget, &s, self.now).map(|v| v.say)
        }
    }

    #[test]
    fn the_line_carries_a_count_and_nothing_else() {
        assert_eq!(
            line(1),
            "You have 1 unread Agora mesh message; read it with the inbox tool before you go on."
        );
        assert_eq!(
            line(3),
            "You have 3 unread Agora mesh messages; read them with the inbox tool before you go on."
        );
    }

    #[test]
    fn a_context_line_is_given_once_per_newest_item() {
        let mut r = Run::new();
        assert_eq!(r.say(seen(Role::Context, 0, 0)), None, "nothing waits");
        assert_eq!(r.say(seen(Role::Context, 1, 7)), Some(Say::Context));
        assert_eq!(r.say(seen(Role::Context, 1, 7)), None, "the same item");
        assert_eq!(
            r.say(seen(Role::Context, 2, 9)),
            Some(Say::Context),
            "a newer one"
        );
        let v = judge(
            &mut HookRun::default(),
            &mut VecDeque::new(),
            BUDGET,
            &seen(Role::Context, 2, 9),
            Instant::now(),
        );
        assert_eq!(
            v,
            Some(Verdict {
                say: Say::Context,
                count: 2,
                newest: 9
            })
        );
    }

    #[test]
    fn nothing_is_said_without_the_owners_consent() {
        let mut r = Run::new();
        for role in [Role::Context, Role::Stop] {
            let s = Seen {
                covered: false,
                ..seen(role, 3, 5)
            };
            assert_eq!(r.say(s), None);
        }
        assert!(r.wakes.is_empty());
    }

    #[test]
    fn a_stop_is_blocked_at_most_three_times_in_a_row_then_let_through() {
        let mut r = Run::new();
        for n in 1..=3u64 {
            assert_eq!(r.say(seen(Role::Stop, 1, n)), Some(Say::Block), "block {n}");
        }
        assert_eq!(r.say(seen(Role::Stop, 1, 4)), None, "the fourth in a row");
        // The row starts again after a stop let through.
        assert_eq!(r.say(seen(Role::Stop, 1, 5)), Some(Say::Block));
        // A stop with nothing waiting is let through and ends the row too.
        assert_eq!(r.say(seen(Role::Stop, 0, 0)), None);
        for n in 6..=8u64 {
            assert_eq!(r.say(seen(Role::Stop, 1, n)), Some(Say::Block), "block {n}");
        }
        assert_eq!(r.wakes.len(), 7, "every block counts against the budget");
    }

    #[test]
    fn an_active_stop_hook_is_not_blocked_again_for_the_same_items() {
        let mut r = Run::new();
        assert_eq!(r.say(seen(Role::Stop, 2, 4)), Some(Say::Block));
        let active = |direct, newest| Seen {
            stop_hook_active: true,
            ..seen(Role::Stop, direct, newest)
        };
        assert_eq!(r.say(active(2, 4)), None, "the same items");
        assert_eq!(r.say(active(3, 6)), Some(Say::Block), "a newer item");
        // A block also covers its items for the context line.
        assert_eq!(r.say(seen(Role::Context, 3, 6)), None);
    }

    #[test]
    fn blocks_stop_when_the_runs_hourly_budget_is_spent_and_come_back_as_it_frees() {
        let mut r = Run::new();
        r.budget = (2, Duration::from_secs(60));
        // One wake typed earlier this window (the typed wake shares the budget).
        r.wakes.push_back(r.now);
        assert_eq!(r.say(seen(Role::Stop, 1, 1)), Some(Say::Block));
        assert_eq!(r.say(seen(Role::Stop, 1, 2)), None, "budget spent");
        r.now += Duration::from_secs(61);
        assert_eq!(r.say(seen(Role::Stop, 1, 3)), Some(Say::Block));
    }

    #[test]
    fn a_run_a_person_started_is_blocked_only_after_a_turn_ended_and_while_its_terminal_is_quiet() {
        let mut r = Run::new();
        let person = |quiet, newest| Seen {
            person_started: true,
            quiet,
            ..seen(Role::Stop, 1, newest)
        };
        assert_eq!(r.say(person(true, 1)), None, "its first turn ends");
        assert_eq!(r.say(person(false, 2)), None, "a key within the quiet time");
        assert_eq!(r.say(person(true, 3)), Some(Say::Block));
        // The context line is not held under Amendment C (agent-224, 2026-12-12): it types nothing.
        let mut fresh = Run::new();
        let line_only = Seen {
            person_started: true,
            quiet: false,
            ..seen(Role::Context, 1, 1)
        };
        assert_eq!(fresh.say(line_only), Some(Say::Context));
    }

    #[test]
    fn the_wire_words_read_back() {
        for say in [Say::Context, Say::Block] {
            assert_eq!(Say::parse(say.word()), Some(say));
        }
        assert_eq!(Say::parse("body"), None);
    }
}
