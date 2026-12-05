//! ADR-0039 Amendment D: whether a writer's `NodeOnline` proves a new node process, from its `process_run_id`.
//!
//! A resync can repeat `NodeOnline` for the process that is already running (ADR-0055), so a `NodeOnline` alone no longer ends the
//! writer's legacy retirements. Only a valid run ID that differs from the last one known for that writer does. A missing or malformed
//! ID makes the writer's run unknown, and the first valid ID after that only sets a baseline: when the evidence is unknown the fences
//! stay. Live ingest and log replay take the same rule, in the writer's own ordered stream.

// Wired into `View::apply` with the `NodeOnline.process_run_id` field (t-2319 step D3).
#![allow(dead_code)]

use std::collections::BTreeMap;

/// The last valid run ID seen for each writer whose run is known. A writer missing here has an unknown run.
pub(crate) type ProcessRuns = BTreeMap<String, String>;

/// Bytes in a run ID: 128 random bits as lowercase hexadecimal.
pub(crate) const RUN_ID_LEN: usize = 32;

/// A `process_run_id` as Amendment D defines it: exactly 32 lowercase hexadecimal characters.
pub(crate) fn valid(id: &str) -> bool {
    id.len() == RUN_ID_LEN && id.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
}

/// Notes `id` (empty from a node that sends none) as `writer`'s run, from a `NodeOnline` in that writer's ordered stream, and says
/// whether it proves a new process: `true` only for a valid ID after a different known one. Then the writer's legacy retirements
/// end and its new run may use the same local task IDs again. Everything else keeps them.
pub(crate) fn note_start(runs: &mut ProcessRuns, writer: &str, id: &str) -> bool {
    if !valid(id) {
        runs.remove(writer);
        return false;
    }
    if runs.get(writer).is_some_and(|known| known == id) {
        return false;
    }
    runs.insert(writer.to_string(), id.to_string()).is_some()
}

#[cfg(test)]
mod tests {
    use super::*;

    const A: &str = "0123456789abcdef0123456789abcdef";
    const B: &str = "fedcba9876543210fedcba9876543210";

    #[test]
    fn only_a_known_run_followed_by_a_different_valid_one_ends_the_fences() {
        let mut runs = ProcessRuns::new();
        assert!(!note_start(&mut runs, "alpha", A), "first seen: a baseline");
        assert!(!note_start(&mut runs, "alpha", A), "the same process again");
        assert!(note_start(&mut runs, "alpha", B), "a proven new process");
        assert_eq!(runs["alpha"], B);
        assert!(
            !note_start(&mut runs, "beta", A),
            "another writer has its own baseline"
        );
        assert!(note_start(&mut runs, "alpha", A));
    }

    #[test]
    fn missing_or_malformed_ids_leave_the_run_unknown_and_keep_the_fences() {
        let mut runs = ProcessRuns::new();
        assert!(!note_start(&mut runs, "alpha", ""));
        assert!(!runs.contains_key("alpha"));
        assert!(!note_start(&mut runs, "alpha", A));
        for bad in [
            "",
            "0123456789ABCDEF0123456789ABCDEF",
            "0123456789abcdef0123456789abcde",
            "0123456789abcdef0123456789abcdef0",
            "0123456789abcdeg0123456789abcdef",
            " 123456789abcdef0123456789abcdef",
        ] {
            assert!(!valid(bad), "{bad:?}");
            assert!(!note_start(&mut runs, "alpha", bad));
            assert!(!runs.contains_key("alpha"), "{bad:?} makes the run unknown");
            // The first valid ID after an unknown run is a baseline, even if it differs from the run known before.
            assert!(!note_start(&mut runs, "alpha", B));
            assert!(note_start(&mut runs, "alpha", A));
        }
    }
}
