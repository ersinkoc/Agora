//! ADR-0169 (t-6003 S3b-3a): a flow's run of its task in hand ([`agora_core::flow_run::RunState`]) as a board's store keeps it, beside
//! the flow's budget use: a node's own board and the hub's shared one (t-6269 S3d-2b). The core keeps no serde; this is its stored form,
//! read back only within the bounds a run can reach.

use std::collections::BTreeMap;

use agora_core::flow_run::{EdgeKey, EndWhy, Holder, Note, Pause, Phase, RunState};
use serde::{Deserialize, Serialize};

/// The longest note or check tail a store keeps (a flow's notes are short; a check's tail is cut to 4 KiB, S4a).
const MAX_TEXT: usize = 8 * 1024;
/// The most back edges a run counts (one per edge of a flow of at most [`agora_core::flow::MAX_STEPS`] steps, each with a few edges).
const MAX_LOOPS: usize = 4 * agora_core::flow::MAX_STEPS;

#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(deny_unknown_fields, tag = "kind", rename_all = "snake_case")]
pub enum StoredPhase {
    At,
    Given {
        claim_revision: u64,
        /// t-16565: left out when it is not known, as an earlier release stored it.
        #[serde(default, skip_serializing_if = "unknown")]
        at_ms: u64,
    },
    CheckSent {
        run_id: String,
        at_ms: u64,
    },
    Waiting {
        since_ms: u64,
    },
    Blocking,
    Ended {
        why: String,
    },
}

#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct StoredRun {
    step: usize,
    phase: StoredPhase,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    paused: Option<String>,
    /// `(step, edge, times taken)` for each back edge taken.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    loops: Vec<(usize, String, u8)>,
    #[serde(default)]
    loop_count: u32,
    #[serde(default)]
    steps_used: u32,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    last_note: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    tail: Option<String>,
    /// The note the next give carries: its text and the check's tail.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    carried: Option<(Option<String>, Option<String>)>,
    #[serde(default)]
    sent_back: bool,
    /// `task` or `review`.
    given_to: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    task_claim_revision: Option<u64>,
}

fn unknown(at_ms: &u64) -> bool {
    *at_ms == 0
}

fn pause_word(p: Pause) -> &'static str {
    match p {
        Pause::TasksSpent => "tasks_spent",
        Pause::StepsSpent => "steps_spent",
        Pause::ChecksSpent => "checks_spent",
        Pause::Expired => "expired",
        Pause::CheckLost => "check_lost",
        Pause::Refused => "refused",
        Pause::Stopped => "stopped",
        Pause::Inconsistent => "inconsistent",
    }
}

fn pause_of(word: &str) -> Option<Pause> {
    Some(match word {
        "tasks_spent" => Pause::TasksSpent,
        "steps_spent" => Pause::StepsSpent,
        "checks_spent" => Pause::ChecksSpent,
        "expired" => Pause::Expired,
        "check_lost" => Pause::CheckLost,
        "refused" => Pause::Refused,
        "stopped" => Pause::Stopped,
        "inconsistent" => Pause::Inconsistent,
        _ => return None,
    })
}

/// The word of a stored end: the one the history says ([`crate::flow_word`]).
fn end_word(e: EndWhy) -> &'static str {
    crate::flow_word::StepWord::from(e).as_str()
}

fn end_of(word: &str) -> Option<EndWhy> {
    Some(match word {
        "next" => EndWhy::Next,
        "returned" => EndWhy::Returned,
        "blocked" => EndWhy::Blocked,
        "task_gone" => EndWhy::TaskGone,
        "stopped" => EndWhy::Stopped,
        _ => return None,
    })
}

fn edge_word(e: EdgeKey) -> &'static str {
    match e {
        EdgeKey::Next => "next",
        EdgeKey::GivenBack => "given_back",
        EdgeKey::Timeout => "timeout",
        EdgeKey::IfTrue => "if_true",
        EdgeKey::IfFalse => "if_false",
        EdgeKey::Returned => "returned",
        EdgeKey::Exhausted => "exhausted",
    }
}

fn edge_of(word: &str) -> Option<EdgeKey> {
    Some(match word {
        "next" => EdgeKey::Next,
        "given_back" => EdgeKey::GivenBack,
        "timeout" => EdgeKey::Timeout,
        "if_true" => EdgeKey::IfTrue,
        "if_false" => EdgeKey::IfFalse,
        "returned" => EdgeKey::Returned,
        "exhausted" => EdgeKey::Exhausted,
        _ => return None,
    })
}

fn hex16(bytes: &[u8; 16]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

fn unhex16(text: &str) -> Option<[u8; 16]> {
    if text.len() != 32 {
        return None;
    }
    let mut out = [0u8; 16];
    for (i, byte) in out.iter_mut().enumerate() {
        *byte = u8::from_str_radix(text.get(2 * i..2 * i + 2)?, 16).ok()?;
    }
    Some(out)
}

fn short(text: &Option<String>) -> bool {
    text.as_ref().is_none_or(|t| t.len() <= MAX_TEXT)
}

pub fn store(run: &RunState) -> StoredRun {
    StoredRun {
        step: run.step,
        phase: match &run.phase {
            Phase::At => StoredPhase::At,
            Phase::Given {
                claim_revision,
                at_ms,
            } => StoredPhase::Given {
                claim_revision: *claim_revision,
                at_ms: *at_ms,
            },
            Phase::CheckSent { run_id, at_ms } => StoredPhase::CheckSent {
                run_id: hex16(run_id),
                at_ms: *at_ms,
            },
            Phase::Waiting { since_ms } => StoredPhase::Waiting {
                since_ms: *since_ms,
            },
            Phase::Blocking => StoredPhase::Blocking,
            Phase::Ended(why) => StoredPhase::Ended {
                why: end_word(*why).into(),
            },
        },
        paused: run.paused.map(|p| pause_word(p).into()),
        loops: run
            .loops
            .iter()
            .map(|((step, key), n)| (*step, edge_word(*key).into(), *n))
            .collect(),
        loop_count: run.loop_count,
        steps_used: run.steps_used,
        last_note: run.last_note.clone(),
        tail: run.tail.clone(),
        carried: run.carried.clone().map(|n| (n.text, n.tail)),
        sent_back: run.sent_back,
        task_claim_revision: run.task_claim_revision,
        given_to: match run.given_to {
            Holder::Task => "task",
            Holder::Review => "review",
        }
        .into(),
    }
}

/// A stored run, read back; `None` for one no run of a flow could be in (the store is then not this node's).
pub fn restore(s: StoredRun) -> Option<RunState> {
    let steps = agora_core::flow::MAX_STEPS;
    if s.step >= steps
        || s.loops.len() > MAX_LOOPS
        || !short(&s.last_note)
        || !short(&s.tail)
        || !s
            .carried
            .as_ref()
            .is_none_or(|(text, tail)| short(text) && short(tail))
    {
        return None;
    }
    let mut loops = BTreeMap::new();
    for (step, key, n) in s.loops {
        if step >= steps || loops.insert((step, edge_of(&key)?), n).is_some() {
            return None;
        }
    }
    Some(RunState {
        step: s.step,
        phase: match s.phase {
            StoredPhase::At => Phase::At,
            StoredPhase::Given {
                claim_revision,
                at_ms,
            } => Phase::Given {
                claim_revision,
                at_ms,
            },
            StoredPhase::CheckSent { run_id, at_ms } => Phase::CheckSent {
                run_id: unhex16(&run_id)?,
                at_ms,
            },
            StoredPhase::Waiting { since_ms } => Phase::Waiting { since_ms },
            StoredPhase::Blocking => Phase::Blocking,
            StoredPhase::Ended { why } => Phase::Ended(end_of(&why)?),
        },
        paused: match s.paused {
            Some(word) => Some(pause_of(&word)?),
            None => None,
        },
        loops,
        loop_count: s.loop_count,
        steps_used: s.steps_used,
        last_note: s.last_note,
        tail: s.tail,
        carried: s.carried.map(|(text, tail)| Note { text, tail }),
        sent_back: s.sent_back,
        task_claim_revision: s.task_claim_revision.filter(|revision| *revision != 0),
        // Kept beside the stored run by its board ([`crate::flow_drive::FlowRuntime::said_of_report`]).
        report: 0,
        refused: false,
        seen: 0,
        given_to: match s.given_to.as_str() {
            "task" => Holder::Task,
            "review" => Holder::Review,
            _ => return None,
        },
    })
}

/// The most checks of the last hour a store keeps (the most a statement may allow).
const MAX_CHECKS: usize = agora_core::flow_run::MAX_CHECKS_PER_HOUR as usize;

/// t-6269 S3d-2b: what a shared project's flow has done since it was enabled, as the hub's stored board keeps it beside the flow's
/// statement and state (a node's own board keeps the same fields with each project's).
#[derive(Clone, Debug, Default, Deserialize, Serialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct StoredRuntime {
    #[serde(default)]
    tasks_taken: u32,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    checks: Vec<u64>,
    #[serde(default)]
    next_take: usize,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    task: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    run: Option<StoredRun>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    given_agent: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    review_task: Option<String>,
    /// t-6653: the tasks whose run the owner stopped (written only once there is one, so a store without any reads as before).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    stopped: Vec<String>,
}

/// ADR-0169 Amendment G (t-15782): a card a flow has in hand beside its oldest one, as a store keeps it: what [`StoredRuntime`] keeps of the
/// oldest, without what belongs to the flow.
#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct StoredCard {
    pub task: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub run: Option<StoredRun>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub given_agent: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub review_task: Option<String>,
}

/// The cards of `runs` beside the oldest one, as a store keeps them; none while the flow has one card or none, so that such a store reads as
/// it always did. Why a paused one was refused is kept beside, by the board, as for the oldest.
pub fn store_others(runs: &crate::flow_runs::FlowRuns) -> Vec<StoredCard> {
    let others = runs.rows().into_iter().skip(1);
    others
        .filter_map(|rt| {
            Some(StoredCard {
                task: rt.task?,
                run: rt.run.as_ref().map(store),
                given_agent: rt.given_agent,
                review_task: rt.review_task,
            })
        })
        .collect()
}

/// The flow of `oldest` ([`restore_runtime`]) with its `others` read back; `None` for cards no flow could have had. A check out when the
/// store was written is lost for each. What a board keeps beside a run it puts back itself ([`crate::flow_runs::FlowRuns::each_run`]).
pub fn restore_others(
    oldest: crate::flow_drive::FlowRuntime,
    others: Vec<StoredCard>,
) -> Option<crate::flow_runs::FlowRuns> {
    restore_others_with(oldest, others, true)
}

/// [`restore_others`], keeping any [`Phase::CheckSent`] intact so the caller can immediately
/// settle it against the restored card and flow (t-18437).
pub fn restore_others_keeping_check(
    oldest: crate::flow_drive::FlowRuntime,
    others: Vec<StoredCard>,
) -> Option<crate::flow_runs::FlowRuns> {
    restore_others_with(oldest, others, false)
}

fn restore_others_with(
    oldest: crate::flow_drive::FlowRuntime,
    others: Vec<StoredCard>,
    lose_check: bool,
) -> Option<crate::flow_runs::FlowRuns> {
    let others = others
        .into_iter()
        .map(|card| {
            let of_this = StoredRuntime {
                task: Some(card.task),
                run: card.run,
                given_agent: card.given_agent,
                review_task: card.review_task,
                ..StoredRuntime::default()
            };
            restore_runtime_with(oldest.sha256, oldest.state, of_this, lose_check)
        })
        .collect::<Option<Vec<_>>>()?;
    crate::flow_runs::FlowRuns::of_cards(oldest, &others)
}

/// A board's task id (`t-<n>`, n > 0, as the board writes it).
fn task_id_ok(id: &str) -> bool {
    id.strip_prefix("t-")
        .and_then(|n| n.parse::<u64>().ok())
        .is_some_and(|n| n > 0 && id == format!("t-{n}"))
}

/// `rt`'s use, run and task in hand as a store keeps them (its hash and state are kept beside, with the statement).
pub fn store_runtime(rt: &crate::flow_drive::FlowRuntime) -> StoredRuntime {
    StoredRuntime {
        tasks_taken: rt.used.tasks_taken,
        checks: rt.used.checks.clone(),
        next_take: rt.used.next_take,
        task: rt.task.clone(),
        run: rt.run.as_ref().map(store),
        given_agent: rt.given_agent.clone(),
        review_task: rt.review_task.clone(),
        stopped: rt.stopped.clone(),
    }
}

/// A stored runtime of the flow `sha256` in `state`, read back; `None` for one no flow could have done. A check out when the store was
/// written is lost, never sent again by itself (t-6003 Q4).
pub fn restore_runtime(
    sha256: [u8; 32],
    state: agora_protocol::v1::FlowState,
    s: StoredRuntime,
) -> Option<crate::flow_drive::FlowRuntime> {
    restore_runtime_with(sha256, state, s, true)
}

/// [`restore_runtime`], keeping any [`Phase::CheckSent`] intact so the caller can immediately
/// settle it against the restored card and flow (t-18437).
pub fn restore_runtime_keeping_check(
    sha256: [u8; 32],
    state: agora_protocol::v1::FlowState,
    s: StoredRuntime,
) -> Option<crate::flow_drive::FlowRuntime> {
    restore_runtime_with(sha256, state, s, false)
}

fn restore_runtime_with(
    sha256: [u8; 32],
    state: agora_protocol::v1::FlowState,
    s: StoredRuntime,
    lose_check: bool,
) -> Option<crate::flow_drive::FlowRuntime> {
    if s.checks.len() > MAX_CHECKS
        || s.next_take >= agora_core::flow::MAX_STEPS
        || s.task.as_deref().is_some_and(|t| !task_id_ok(t))
        || s.review_task.as_deref().is_some_and(|t| !task_id_ok(t))
        || s.given_agent
            .as_ref()
            .is_some_and(|a| a.is_empty() || a.len() > 256)
        || (s.run.is_some() && s.task.is_none())
        || s.stopped.len() > crate::flow_drive::MAX_STOPPED
        || s.stopped.iter().any(|t| !task_id_ok(t))
    {
        return None;
    }
    let run = match s.run {
        Some(run) => {
            let mut run = restore(run)?;
            if lose_check {
                run.lose_check();
            }
            Some(run)
        }
        None => None,
    };
    Some(crate::flow_drive::FlowRuntime {
        sha256,
        state,
        used: agora_core::flow_run::FlowUse {
            tasks_taken: s.tasks_taken,
            checks: s.checks,
            next_take: s.next_take,
        },
        task: s.task,
        run,
        given_agent: s.given_agent,
        review_task: s.review_task,
        stopped: s.stopped,
        // Kept beside the store by its board, which sets it.
        refused_why: None,
    })
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    /// Every phase, pause, end and edge a run can hold reads back as itself; a run no flow could be in is refused.
    #[test]
    fn a_run_reads_back_as_it_was_stored() {
        let mut run = RunState {
            step: 3,
            phase: Phase::At,
            paused: None,
            loops: BTreeMap::from([((4, EdgeKey::IfFalse), 2), ((6, EdgeKey::Returned), 1)]),
            loop_count: 3,
            steps_used: 9,
            last_note: Some("The tests failed.".into()),
            tail: Some("error[E0308]".into()),
            carried: Some(Note {
                text: Some("The tests failed.".into()),
                tail: Some("error[E0308]".into()),
            }),
            sent_back: true,
            given_to: Holder::Review,
            task_claim_revision: Some(5),
            report: 0,
            refused: false,
            seen: 0,
        };
        let phases = [
            Phase::At,
            Phase::Given {
                claim_revision: 7,
                at_ms: 0,
            },
            Phase::Given {
                claim_revision: 7,
                at_ms: 4,
            },
            Phase::CheckSent {
                run_id: [0xab; 16],
                at_ms: 5,
            },
            Phase::Waiting { since_ms: 6 },
            Phase::Blocking,
            Phase::Ended(EndWhy::Next),
            Phase::Ended(EndWhy::Returned),
            Phase::Ended(EndWhy::Blocked),
            Phase::Ended(EndWhy::TaskGone),
            Phase::Ended(EndWhy::Stopped),
        ];
        let pauses = [
            None,
            Some(Pause::TasksSpent),
            Some(Pause::StepsSpent),
            Some(Pause::ChecksSpent),
            Some(Pause::Expired),
            Some(Pause::CheckLost),
            Some(Pause::Refused),
            Some(Pause::Stopped),
            Some(Pause::Inconsistent),
        ];
        for phase in phases {
            for paused in pauses {
                run.phase = phase.clone();
                run.paused = paused;
                let json = serde_json::to_vec(&store(&run)).unwrap();
                let back = serde_json::from_slice(&json).unwrap();
                assert_eq!(restore(back), Some(run.clone()));
            }
        }
        for key in [
            EdgeKey::Next,
            EdgeKey::GivenBack,
            EdgeKey::Timeout,
            EdgeKey::IfTrue,
            EdgeKey::Exhausted,
        ] {
            assert_eq!(edge_of(edge_word(key)), Some(key));
        }
        let mut far = store(&run);
        far.step = agora_core::flow::MAX_STEPS;
        assert_eq!(restore(far), None);
        let mut long = store(&run);
        long.tail = Some("x".repeat(MAX_TEXT + 1));
        assert_eq!(restore(long), None);
        let mut odd = store(&run);
        odd.paused = Some("asleep".into());
        assert_eq!(restore(odd), None);
        let mut twice = store(&run);
        twice.loops.push((4, "if_false".into(), 1));
        assert_eq!(restore(twice), None);
    }

    /// t-15675: how often a left review was given again is a loop count on the give, in the words 0.3.105 already reads: a new field or
    /// word would make that release refuse the whole board.
    #[test]
    fn a_reviews_retries_are_stored_in_words_an_earlier_release_reads() {
        let run = RunState {
            step: 5,
            phase: Phase::At,
            paused: None,
            loops: BTreeMap::from([((5, EdgeKey::GivenBack), 3)]),
            loop_count: 0,
            steps_used: 9,
            last_note: None,
            tail: None,
            carried: None,
            sent_back: false,
            given_to: Holder::Review,
            task_claim_revision: Some(7),
            report: 0,
            refused: false,
            seen: 0,
        };
        let text = serde_json::to_value(store(&run)).unwrap();
        assert_eq!(
            text,
            serde_json::json!({
                "step": 5, "phase": { "kind": "at" }, "loops": [[5, "given_back", 3]], "loop_count": 0, "steps_used": 9,
                "sent_back": false, "given_to": "review", "task_claim_revision": 7
            })
        );
        assert_eq!(restore(serde_json::from_value(text).unwrap()), Some(run));
    }

    /// t-6269 S3d-2b: a flow's runtime reads back as itself (a check out is lost); one no flow could have done is refused.
    #[test]
    fn a_runtime_reads_back_as_it_was_stored() {
        use crate::flow_drive::FlowRuntime;
        use agora_protocol::v1::FlowState;
        let mut rt = FlowRuntime::enabled([7; 32]);
        rt.used.tasks_taken = 2;
        rt.used.checks = vec![5, 6];
        rt.used.next_take = 1;
        rt.task = Some("t-4".into());
        rt.given_agent = Some("n2/dev".into());
        rt.review_task = Some("t-9".into());
        rt.stopped = vec!["t-2".into(), "t-3".into()];
        rt.run = Some(RunState {
            step: 2,
            phase: Phase::Given {
                claim_revision: 3,
                at_ms: 9,
            },
            paused: None,
            loops: BTreeMap::new(),
            loop_count: 1,
            steps_used: 4,
            last_note: None,
            tail: None,
            carried: None,
            sent_back: false,
            given_to: Holder::Task,
            task_claim_revision: Some(3),
            report: 0,
            refused: false,
            seen: 0,
        });
        let json = serde_json::to_vec(&store_runtime(&rt)).unwrap();
        let back = serde_json::from_slice(&json).unwrap();
        assert_eq!(
            restore_runtime([7; 32], FlowState::Enabled, back),
            Some(rt.clone())
        );
        let mut sent = rt.clone();
        if let Some(run) = sent.run.as_mut() {
            run.phase = Phase::CheckSent {
                run_id: [1; 16],
                at_ms: 9,
            };
        }
        let back = restore_runtime([7; 32], FlowState::Enabled, store_runtime(&sent)).unwrap();
        let run = back.run.unwrap();
        assert_eq!((run.phase, run.paused), (Phase::At, Some(Pause::CheckLost)));
        assert_eq!(
            restore_runtime([7; 32], FlowState::Stopped, StoredRuntime::default()),
            Some(FlowRuntime {
                state: FlowState::Stopped,
                ..FlowRuntime::enabled([7; 32])
            })
        );
        for broken in [
            r#"{"task":"t-0"}"#,
            r#"{"task":"4"}"#,
            r#"{"review_task":"t-04"}"#,
            r#"{"given_agent":""}"#,
            r#"{"next_take":64}"#,
            r#"{"stopped":["t-01"]}"#,
        ] {
            let s: StoredRuntime = serde_json::from_str(broken).unwrap();
            assert_eq!(
                restore_runtime([7; 32], FlowState::Enabled, s),
                None,
                "{broken}"
            );
        }
        let mut orphan = store_runtime(&rt);
        orphan.task = None;
        assert_eq!(restore_runtime([7; 32], FlowState::Enabled, orphan), None);
        assert!(serde_json::from_str::<StoredRuntime>(r#"{"asleep":1}"#).is_err());
    }
}
