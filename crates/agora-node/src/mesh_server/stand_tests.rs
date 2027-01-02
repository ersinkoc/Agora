//! t-6331: a run standing by in its `Stop` hook ([`stand_wait`]), on a test clock and a scripted taker.
#![allow(clippy::unwrap_used, clippy::expect_used)]

use super::*;
use crate::hook_mail::{Say, StandEnd, Verdict};
use std::cell::Cell;

/// A clock that moves only when slept on.
struct TestClock {
    at: Cell<Instant>,
    base: Instant,
}

/// The test clock's Unix ms at its start.
const BASE_MS: u64 = 1_800_000_000_000;

impl TestClock {
    fn new() -> Self {
        let now = Instant::now();
        Self {
            at: Cell::new(now),
            base: now,
        }
    }
}

impl StandClock for TestClock {
    fn now(&self) -> Instant {
        self.at.get()
    }
    fn now_ms(&self) -> u64 {
        BASE_MS + u64::try_from((self.at.get() - self.base).as_millis()).unwrap()
    }
    /// In steps of [`POLL`], each told to the hook's side, so a test's `hung_up` may change something at a moment of its own.
    fn rest(&self, d: Duration, hung_up: &mut HungUp<'_>) -> bool {
        self.at.set(self.at.get() + d.min(POLL));
        hung_up(Duration::ZERO)
    }
}

/// A taker whose looks follow a script: `look(n, after, commit)` for the n-th look (counted from 0). It records the looks and the
/// stand's notes.
struct Scripted<F: Fn(usize, Option<u64>, bool) -> Result<StandLook, &'static str> + Send + Sync> {
    look: F,
    looks: Mutex<Vec<(Option<u64>, bool)>>,
    notes: Mutex<Vec<Option<(StandEnd, u64)>>>,
    refused: Mutex<Vec<&'static str>>,
    reach: Mutex<Vec<bool>>,
}

impl<F: Fn(usize, Option<u64>, bool) -> Result<StandLook, &'static str> + Send + Sync> StateReports
    for Scripted<F>
{
    fn report(
        &self,
        _: &AgentId,
        _: Option<u32>,
        _: &str,
        _: &str,
        _: u64,
        _: Option<&str>,
    ) -> Result<(), &'static str> {
        Ok(())
    }
    fn stand_look(
        &self,
        _: &AgentId,
        _: Option<u32>,
        _: &StandAsk<'_>,
        after: Option<u64>,
        commit: bool,
    ) -> Result<StandLook, &'static str> {
        let mut looks = self.looks.lock().unwrap();
        let n = looks.iter().filter(|(_, c)| !c).count();
        looks.push((after, commit));
        (self.look)(if commit { n - 1 } else { n }, after, commit)
    }
    fn stand_noted(&self, _: &AgentId, end: Option<(StandEnd, u64)>) {
        self.notes.lock().unwrap().push(end);
    }
    fn stand_refused(&self, _: &AgentId, word: &'static str) {
        self.refused.lock().unwrap().push(word);
    }
    fn stand_reach(&self, _: &AgentId, began: bool) {
        self.reach.lock().unwrap().push(began);
    }
}

fn scripted<F: Fn(usize, Option<u64>, bool) -> Result<StandLook, &'static str> + Send + Sync>(
    look: F,
) -> Scripted<F> {
    Scripted {
        look,
        looks: Mutex::new(Vec::new()),
        notes: Mutex::new(Vec::new()),
        refused: Mutex::new(Vec::new()),
        reach: Mutex::new(Vec::new()),
    }
}

const RUN: Option<[u8; 16]> = Some([7; 16]);
const BLOCK: Verdict = Verdict {
    say: Say::Block,
    count: 2,
    newest: 9,
};

fn ask(secs: u64, reported: bool) -> StandAsk<'static> {
    StandAsk {
        token: "t",
        session: None,
        event: "Stop",
        secs,
        reported,
        held: Duration::ZERO,
    }
}

/// What a stand answers: its `result` or its error's data, and how long it took on the test clock.
fn stand(
    reports: &dyn StateReports,
    ask: &StandAsk<'_>,
    signals: &StandSignals<'_>,
    hung_up: &mut HungUp<'_>,
    clock: &TestClock,
) -> (Value, Duration) {
    let start = clock.now();
    let m = stand_wait(
        json!(5),
        &AgentId::new("agent-1"),
        Some(77),
        reports,
        ask,
        signals,
        hung_up,
        clock,
    );
    let v: Value = serde_json::from_str(&agora_protocol::jsonrpc::to_line(&m)).unwrap();
    assert_eq!(v["id"], json!(5));
    let out = if v.get("error").is_some() {
        v["error"]["data"].clone()
    } else {
        v["result"].clone()
    };
    (out, clock.now() - start)
}

struct Sig {
    stop: AtomicBool,
    typed: AtomicU64,
    typed_at: AtomicU64,
    stands: AtomicU64,
    open: AtomicUsize,
}

impl Sig {
    fn new() -> Self {
        Self {
            stop: AtomicBool::new(false),
            typed: AtomicU64::new(0),
            typed_at: AtomicU64::new(0),
            stands: AtomicU64::new(0),
            open: AtomicUsize::new(0),
        }
    }
    fn signals(&self) -> StandSignals<'_> {
        StandSignals {
            stop: &self.stop,
            typed: &self.typed,
            typed_at: &self.typed_at,
            stands: &self.stands,
            replaced: &|| (),
            open: &self.open,
        }
    }
}

#[test]
fn a_stand_ends_with_the_block_once_an_item_comes_and_keeps_it_once() {
    // Parked for three looks, then an item.
    let r = scripted(|n, _, _| {
        Ok(if n < 3 {
            StandLook::Park(RUN, 4)
        } else {
            StandLook::Block(BLOCK)
        })
    });
    let (sig, clock) = (Sig::new(), TestClock::new());
    let (out, took) = stand(&r, &ask(1800, true), &sig.signals(), &mut |_| false, &clock);
    assert_eq!(
        out,
        json!({"accepted": true, "mail": {"say": "block", "count": 2}}),
        "never a body, a sender or the item's number"
    );
    assert!(took >= STAND_LOOK * 3 && took < STAND_LOOK * 4, "{took:?}");
    let looks = r.looks.lock().unwrap().clone();
    assert_eq!(looks[0], (None, false), "the first look checks and parks");
    assert!(
        looks[1..3].iter().all(|l| *l == (Some(4), false)),
        "later looks follow the run from its seq: {looks:?}"
    );
    assert_eq!(
        looks.last(),
        Some(&(Some(4), true)),
        "the block is committed once"
    );
    assert_eq!(looks.iter().filter(|(_, c)| *c).count(), 1);
    let notes = r.notes.lock().unwrap().clone();
    assert_eq!(notes, [None, Some((StandEnd::Item, took.as_secs()))]);
}

#[test]
fn a_stand_runs_out_short_of_the_hooks_own_deadline() {
    let r = scripted(|_, _, _| Ok(StandLook::Park(RUN, 4)));
    let (sig, clock) = (Sig::new(), TestClock::new());
    let (out, took) = stand(&r, &ask(1800, true), &sig.signals(), &mut |_| false, &clock);
    assert_eq!(out, json!({"accepted": true, "stood": "deadline"}));
    assert!(
        took >= Duration::from_secs(1790) && took < Duration::from_secs(1791),
        "{took:?}"
    );
    let (out, took) = stand(
        &r,
        &ask(86_400, true),
        &sig.signals(),
        &mut |_| false,
        &clock,
    );
    assert_eq!(out["stood"], "deadline");
    assert!(
        took < Duration::from_secs(1791),
        "never more than thirty minutes: {took:?}"
    );
    assert_eq!(
        r.notes.lock().unwrap().last(),
        Some(&Some((StandEnd::Deadline, 1790)))
    );
}

/// The hook counts its timeout from the connection's start: the time the node held the connection before it read the line is taken
/// off the stand (t-6388's `arrived`).
#[test]
fn a_stand_the_node_held_before_reading_its_line_ends_that_much_sooner() {
    let r = scripted(|_, _, _| Ok(StandLook::Park(RUN, 4)));
    let (sig, clock) = (Sig::new(), TestClock::new());
    let held = StandAsk {
        held: Duration::from_secs(90),
        ..ask(1800, true)
    };
    let (out, took) = stand(&r, &held, &sig.signals(), &mut |_| false, &clock);
    assert_eq!(out, json!({"accepted": true, "stood": "deadline"}));
    assert!(
        took >= Duration::from_secs(1700) && took < Duration::from_secs(1701),
        "{took:?}"
    );
}

#[test]
fn a_short_stand_is_answered_at_once_without_a_look() {
    let r = scripted(|_, _, _| Ok(StandLook::Park(RUN, 4)));
    let (sig, clock) = (Sig::new(), TestClock::new());
    let (out, took) = stand(&r, &ask(29, true), &sig.signals(), &mut |_| false, &clock);
    assert_eq!(out, json!({"accepted": true, "stood": "short"}));
    assert_eq!(took, Duration::ZERO);
    assert!(r.looks.lock().unwrap().is_empty());
    assert!(
        r.notes.lock().unwrap().is_empty(),
        "nothing parked, nothing audited"
    );
}

#[test]
fn a_persons_key_a_newer_stand_the_hook_going_away_and_the_endpoint_closing_end_it() {
    let park = |_, _, _| Ok(StandLook::Park(RUN, 4));
    for (end, word) in [(0, "person"), (1, "replaced"), (2, "closed"), (3, "closed")] {
        let r = scripted(park);
        let (sig, clock) = (Sig::new(), TestClock::new());
        let at = clock.now() + Duration::from_secs(5);
        let mut hung_up = |_: Duration| {
            if clock.now() >= at {
                match end {
                    0 => {
                        sig.typed.fetch_add(1, Ordering::AcqRel);
                    }
                    1 => {
                        sig.stands.fetch_add(1, Ordering::AcqRel);
                    }
                    2 => return true,
                    _ => sig.stop.store(true, Ordering::Release),
                }
            }
            false
        };
        let (out, took) = stand(&r, &ask(1800, true), &sig.signals(), &mut hung_up, &clock);
        assert_eq!(out, json!({"accepted": true, "stood": word}), "{end}");
        assert!(
            took >= Duration::from_secs(5) && took < Duration::from_secs(6),
            "{word}: seen within a poll, {took:?}"
        );
        let notes = r.notes.lock().unwrap().clone();
        assert_eq!(notes.len(), 2, "{word}: parked, then ended");
        // t-6520: however it ended, even with its connection gone without an answer, the stand began once and ended once (the
        // agent's state and reach count it).
        assert_eq!(*r.reach.lock().unwrap(), [true, false], "{word}");
    }
}

#[test]
fn a_typed_count_moved_before_the_stand_began_does_not_end_it() {
    let r = scripted(|n, _, _| {
        Ok(if n < 2 {
            StandLook::Park(RUN, 4)
        } else {
            StandLook::Block(BLOCK)
        })
    });
    let (sig, clock) = (Sig::new(), TestClock::new());
    sig.typed.store(3, Ordering::Release);
    sig.stands.store(8, Ordering::Release);
    let (out, _) = stand(&r, &ask(1800, true), &sig.signals(), &mut |_| false, &clock);
    assert_eq!(out["mail"]["say"], "block");
    assert_eq!(
        sig.stands.load(Ordering::Acquire),
        9,
        "each stand counts itself"
    );
}

#[test]
fn a_stand_ends_when_the_run_works_again_ends_or_is_replaced_by_another_run() {
    let cases: [(StandLook, &str); 3] = [
        (StandLook::Working, "resumed"),
        (StandLook::Gone, "gone"),
        (StandLook::Park(Some([8; 16]), 4), "gone"),
    ];
    for (later, word) in cases {
        let r = scripted(move |n, _, _| {
            Ok(if n < 2 {
                StandLook::Park(RUN, 4)
            } else {
                later
            })
        });
        let (sig, clock) = (Sig::new(), TestClock::new());
        let (out, _) = stand(&r, &ask(1800, true), &sig.signals(), &mut |_| false, &clock);
        assert_eq!(out, json!({"accepted": true, "stood": word}), "{later:?}");
    }
    // A later look that is refused (the token or the run went away) ends it as gone; the first one refuses the stand.
    let r = scripted(|n, _, _| {
        if n < 1 {
            Ok(StandLook::Park(RUN, 4))
        } else {
            Err("token")
        }
    });
    let (sig, clock) = (Sig::new(), TestClock::new());
    assert_eq!(
        stand(&r, &ask(1800, true), &sig.signals(), &mut |_| false, &clock).0["stood"],
        "gone"
    );
}

#[test]
fn a_run_id_first_unknown_is_taken_as_it_becomes_known() {
    let r = scripted(|n, _, _| {
        Ok(match n {
            0 => StandLook::Park(None, 4),
            1..=2 => StandLook::Park(RUN, 4),
            _ => StandLook::Block(BLOCK),
        })
    });
    let (sig, clock) = (Sig::new(), TestClock::new());
    let (out, _) = stand(&r, &ask(1800, true), &sig.signals(), &mut |_| false, &clock);
    assert_eq!(out["mail"]["say"], "block");
}

#[test]
fn a_first_look_refused_is_refused_as_a_report_and_only_a_refusal_of_the_runs_own_stand_leaves_a_trace(
) {
    let r = scripted(|_, _, _| Err("token"));
    let (sig, clock) = (Sig::new(), TestClock::new());
    let (out, took) = stand(&r, &ask(1800, true), &sig.signals(), &mut |_| false, &clock);
    assert_eq!(
        out,
        json!({"code": "agent.report_refused", "reason": "token"})
    );
    assert_eq!(took, Duration::ZERO, "at once");
    assert!(r.notes.lock().unwrap().is_empty());
    assert!(
        r.refused.lock().unwrap().is_empty(),
        "not the run's own: no trace"
    );
    let r = scripted(|_, _, _| Ok(StandLook::Refused("consent")));
    let (out, _) = stand(&r, &ask(1800, true), &sig.signals(), &mut |_| false, &clock);
    assert_eq!(out, json!({"accepted": true, "stood": "consent"}));
    assert!(r.notes.lock().unwrap().is_empty(), "never parked");
    assert_eq!(*r.refused.lock().unwrap(), ["consent"], "a trace of why");
}

#[test]
fn a_stand_only_line_judges_no_block_and_no_work_within_the_grace() {
    // The taker would block, and say the run works, from the first look on.
    for later in [StandLook::Block(BLOCK), StandLook::Working] {
        let r = scripted(move |n, _, _| {
            Ok(if n == 0 {
                StandLook::Park(RUN, 4)
            } else {
                later
            })
        });
        let (sig, clock) = (Sig::new(), TestClock::new());
        let (out, took) = stand(
            &r,
            &ask(1800, false),
            &sig.signals(),
            &mut |_| false,
            &clock,
        );
        assert!(
            took >= STAND_GRACE && took < STAND_GRACE + STAND_LOOK,
            "{later:?}: {took:?}"
        );
        match later {
            StandLook::Working => assert_eq!(out["stood"], "resumed"),
            _ => assert_eq!(out["mail"]["say"], "block"),
        }
        // A reported stand judges from its second look, one second in.
        let r = scripted(move |n, _, _| {
            Ok(if n == 0 {
                StandLook::Park(RUN, 4)
            } else {
                later
            })
        });
        let (_, took) = stand(&r, &ask(1800, true), &sig.signals(), &mut |_| false, &clock);
        assert!(
            took >= STAND_LOOK && took < STAND_LOOK * 2,
            "{later:?}: {took:?}"
        );
    }
}

/// The turn's own `Stop` report runs beside a stand-only line and may be recorded after its first look.
#[test]
fn a_stand_only_line_waits_the_grace_for_the_first_turns_end() {
    let late = |n, _, _| {
        Ok(match n {
            0 => StandLook::Refused("first_turn"),
            1 => StandLook::Park(RUN, 4),
            _ => StandLook::Block(BLOCK),
        })
    };
    let r = scripted(late);
    let (sig, clock) = (Sig::new(), TestClock::new());
    let (out, _) = stand(
        &r,
        &ask(1800, false),
        &sig.signals(),
        &mut |_| false,
        &clock,
    );
    assert_eq!(out["mail"]["say"], "block", "{out}");
    assert!(r.refused.lock().unwrap().is_empty());
    // No turn's end within the grace: refused, with one trace.
    let r = scripted(|_, _, _| Ok(StandLook::Refused("first_turn")));
    let (sig, clock) = (Sig::new(), TestClock::new());
    let (out, took) = stand(
        &r,
        &ask(1800, false),
        &sig.signals(),
        &mut |_| false,
        &clock,
    );
    assert_eq!(out["stood"], "first_turn");
    assert!(
        took >= STAND_GRACE && took < STAND_GRACE + STAND_LOOK,
        "{took:?}"
    );
    assert_eq!(*r.refused.lock().unwrap(), ["first_turn"]);
    // A stand after its own report, and any other refusal, is answered at once.
    for (ask, word) in [(ask(1800, true), "first_turn"), (ask(1800, false), "row")] {
        let r = scripted(move |_, _, _| Ok(StandLook::Refused(word)));
        let (sig, clock) = (Sig::new(), TestClock::new());
        let (out, took) = stand(&r, &ask, &sig.signals(), &mut |_| false, &clock);
        assert_eq!((&out["stood"], took), (&json!(word), Duration::ZERO));
    }
}

#[test]
fn a_block_the_commit_no_longer_finds_leaves_the_stand_parked() {
    // Another hook of the run told the item between the look and the commit.
    let r = scripted(|n, _, commit| {
        Ok(match (n, commit) {
            (0, _) => StandLook::Park(RUN, 4),
            (1, false) => StandLook::Block(BLOCK),
            (1, true) => StandLook::Park(RUN, 4),
            _ => StandLook::Park(RUN, 4),
        })
    });
    let (sig, clock) = (Sig::new(), TestClock::new());
    let (out, _) = stand(&r, &ask(60, true), &sig.signals(), &mut |_| false, &clock);
    assert_eq!(out["stood"], "deadline");
}

#[test]
fn no_stand_begins_within_the_quiet_time_after_a_persons_key_and_one_begins_after_it() {
    let r = scripted(|n, _, _| {
        Ok(if n < 2 {
            StandLook::Park(RUN, 4)
        } else {
            StandLook::Block(BLOCK)
        })
    });
    let (sig, clock) = (Sig::new(), TestClock::new());
    // A key 119 s ago.
    sig.typed_at.store(BASE_MS - 119_000, Ordering::Release);
    let (out, took) = stand(&r, &ask(1800, true), &sig.signals(), &mut |_| false, &clock);
    assert_eq!(out, json!({"accepted": true, "stood": "person"}));
    assert_eq!(took, Duration::ZERO);
    assert!(r.notes.lock().unwrap().is_empty(), "never parked");
    assert_eq!(*r.refused.lock().unwrap(), ["person"]);
    // A refused token is still refused first: nothing says when a person typed.
    let refused = scripted(|_, _, _| Err("token"));
    let (out, _) = stand(
        &refused,
        &ask(1800, true),
        &sig.signals(),
        &mut |_| false,
        &clock,
    );
    assert_eq!(out["reason"], "token");
    // 120 s after the key, a stand parks.
    sig.typed_at.store(BASE_MS - 120_000, Ordering::Release);
    let r = scripted(|n, _, _| {
        Ok(if n < 2 {
            StandLook::Park(RUN, 4)
        } else {
            StandLook::Block(BLOCK)
        })
    });
    let clock = TestClock::new();
    let (out, _) = stand(&r, &ask(1800, true), &sig.signals(), &mut |_| false, &clock);
    assert_eq!(out["mail"]["say"], "block");
}

#[test]
fn a_node_holds_at_most_its_stands_and_one_more_is_answered_busy_at_once() {
    let (sig, clock) = (Sig::new(), TestClock::new());
    // Every place taken but one.
    sig.open.store(MAX_STANDS - 1, Ordering::Release);
    let r = scripted(|n, _, _| {
        Ok(if n < 2 {
            StandLook::Park(RUN, 4)
        } else {
            StandLook::Block(BLOCK)
        })
    });
    let mut seen_open = 0;
    let mut hung_up = |_: Duration| {
        seen_open = seen_open.max(sig.open.load(Ordering::Acquire));
        false
    };
    let (out, _) = stand(&r, &ask(1800, true), &sig.signals(), &mut hung_up, &clock);
    assert_eq!(out["mail"]["say"], "block");
    assert_eq!(seen_open, MAX_STANDS, "it held the last place");
    assert_eq!(
        sig.open.load(Ordering::Acquire),
        MAX_STANDS - 1,
        "and gave it back"
    );
    // Every place taken: answered at once, nothing looked at, no place taken.
    sig.open.store(MAX_STANDS, Ordering::Release);
    let r = scripted(|_, _, _| Ok(StandLook::Park(RUN, 4)));
    let (out, took) = stand(&r, &ask(1800, true), &sig.signals(), &mut |_| false, &clock);
    assert_eq!(out, json!({"accepted": true, "stood": "busy"}));
    assert_eq!(took, Duration::ZERO);
    assert!(r.looks.lock().unwrap().is_empty());
    assert!(
        r.refused.lock().unwrap().is_empty(),
        "nothing was checked: no trace"
    );
    assert_eq!(sig.open.load(Ordering::Acquire), MAX_STANDS);
    // A stand refused at its first look gives its place back too.
    sig.open.store(0, Ordering::Release);
    let r = scripted(|_, _, _| Err("token"));
    let _ = stand(&r, &ask(1800, true), &sig.signals(), &mut |_| false, &clock);
    assert_eq!(sig.open.load(Ordering::Acquire), 0);
}

/// t-6331 S4: a parked stand says `waiting` for its reach until it ends, however it ends (an item, its deadline, a person); one
/// refused before it parked never does.
#[test]
fn a_parked_stand_makes_the_reach_waiting_until_it_ends_and_a_refused_one_never_does() {
    // Ended by an item.
    let r = scripted(|n, _, _| {
        Ok(if n < 2 {
            StandLook::Park(RUN, 4)
        } else {
            StandLook::Block(BLOCK)
        })
    });
    let (sig, clock) = (Sig::new(), TestClock::new());
    let (out, _) = stand(&r, &ask(1800, true), &sig.signals(), &mut |_| false, &clock);
    assert_eq!(out["mail"]["say"], "block");
    assert_eq!(*r.reach.lock().unwrap(), [true, false]);
    // Ended by its deadline.
    let r = scripted(|_, _, _| Ok(StandLook::Park(RUN, 4)));
    let (out, _) = stand(&r, &ask(60, true), &sig.signals(), &mut |_| false, &clock);
    assert_eq!(out["stood"], "deadline");
    assert_eq!(*r.reach.lock().unwrap(), [true, false]);
    // Refused at its first look: never parked, never waiting.
    let r = scripted(|_, _, _| Ok(StandLook::Refused("consent")));
    let _ = stand(&r, &ask(1800, true), &sig.signals(), &mut |_| false, &clock);
    assert!(r.reach.lock().unwrap().is_empty());
    let r = scripted(|_, _, _| Err("token"));
    let _ = stand(&r, &ask(1800, true), &sig.signals(), &mut |_| false, &clock);
    assert!(r.reach.lock().unwrap().is_empty());
}

/// t-16690: a hook whose client hung up while the stand waited (before `commit = true`) is never told mail was delivered;
/// nothing is committed (nothing lost, nothing marked read).
#[test]
fn a_hook_that_hung_up_before_commit_never_commits_the_mail() {
    let commits = std::sync::Arc::new(std::sync::atomic::AtomicUsize::new(0));
    let c = std::sync::Arc::clone(&commits);
    let r = scripted(move |n, _, commit| {
        if commit {
            c.fetch_add(1, Ordering::Relaxed);
        }
        Ok(if n < 2 {
            StandLook::Park(RUN, 4)
        } else {
            StandLook::Block(BLOCK)
        })
    });
    let (sig, clock) = (Sig::new(), TestClock::new());
    let checks = std::cell::Cell::new(0usize);
    let mut hung_up = |_: Duration| {
        let n = checks.get() + 1;
        checks.set(n);
        // Alive during look 1 & 2's top checks, gone right before look 2's commit.
        n >= 3
    };
    let (out, _) = stand(&r, &ask(1800, true), &sig.signals(), &mut hung_up, &clock);
    assert_eq!(out["stood"], "closed");
    assert_eq!(commits.load(Ordering::Relaxed), 0);
}

/// t-16690: an idle `agora-mesh-inboxes` thread wakes at most ~1/s (<= 3 passes in 2 s, vs ~40 before) and wakes promptly
/// (within 300 ms) when a message arrives.
#[test]
fn idle_inbox_writer_sleeps_until_woken() {
    let dir = std::env::temp_dir().join(format!("agora-16690-writer-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let server = MeshServer::new(&dir, Limits::default()).unwrap();
    server.open_inboxes(&dir).unwrap();
    let from = AgentId::new("sender-16690");
    let to = AgentId::new("recv-16690");
    for id in [&from, &to] {
        server
            .register(AgentInfo {
                id: id.clone(),
                kind: "fake".into(),
                node: "n".into(),
                project: "p".into(),
                label: String::new(),
                worktree: String::new(),
                state: "idle".into(),
            })
            .unwrap();
    }
    let start = server.inbox_flush_passes();
    std::thread::sleep(Duration::from_secs(2));
    let idle_passes = server.inbox_flush_passes() - start;
    assert!(
        idle_passes <= 3,
        "expected <= 3 idle flush passes in 2 s, got {idle_passes}"
    );
    // The writer also passes about once a second by itself: start right after such a pass, so the next one can only be the wake.
    let seen = server.inbox_flush_passes();
    let end = Instant::now() + Duration::from_secs(5);
    while server.inbox_flush_passes() == seen && Instant::now() < end {
        std::thread::sleep(Duration::from_millis(5));
    }
    let before = server.inbox_flush_passes();
    assert!(
        before > seen,
        "the writer's own pass did not come within 5 s"
    );
    {
        let mesh = server.mesh();
        let mut m = mesh.lock().unwrap();
        m.send_message(
            &from,
            to.as_str(),
            "wake",
            &[],
            None,
            crate::daemon::now_ms(),
        )
        .unwrap();
    }
    let end = Instant::now() + Duration::from_millis(300);
    while server.inbox_flush_passes() == before && Instant::now() < end {
        std::thread::sleep(Duration::from_millis(10));
    }
    assert!(
        server.inbox_flush_passes() > before,
        "inbox writer did not wake within 300 ms after arrival"
    );
    drop(server);
    let _ = std::fs::remove_dir_all(&dir);
}
