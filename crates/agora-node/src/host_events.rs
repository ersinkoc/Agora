//! ADR-0190 decision 2 (t-10435, slice 3): what a host's report says. A host-mode run reports on its socket with the report line of
//! ADR-0118, its `event` one word of a closed list; each word names the state the run is in and whether the answer may carry mail
//! (ADR-0175 decision 1: a line during a turn, a blocked stop at its end). An unknown word is a plain state report with no event
//! meaning, so a newer tool's extra event never breaks an older node (it is counted). Plain data.

use crate::hook_mail::Role;

/// One known host event: the state it puts the run in (`None`: the state the report says), and the mail its answer may carry.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct HostEvent {
    pub state: Option<&'static str>,
    pub mail: Option<Role>,
}

/// The events of protocol version 1. `route_changed` is version 2's ([`V2_EVENTS`]): a version 1 run that sends it is reporting an
/// unknown event.
const EVENTS: &[(&str, Option<&str>, Option<Role>)] = &[
    ("session_start", Some("idle"), None),
    ("turn_start", Some("working"), Some(Role::Context)),
    ("tool_end", Some("working"), Some(Role::Context)),
    ("turn_end", Some("idle"), Some(Role::Stop)),
    ("approval_request", Some("blocked"), None),
    ("approval_resolved", Some("working"), None),
    ("input_request", Some("blocked"), None),
    ("input_resolved", Some("working"), None),
    ("exit", Some("done"), None),
    // The maintainer's answer 3: an error exit is a plain `done`, with no code or text taken from the report.
    ("exit_error", Some("done"), None),
];

/// ADR-0190 Amendment A: the events version 2 adds. `route_changed` says the run's provider, model or effort changed
/// ([`crate::host_values`]); the run's state is the one its report says, and its answer carries no mail.
const V2_EVENTS: &[(&str, Option<&str>, Option<Role>)] = &[("route_changed", None, None)];

/// The meaning of `event` for a host speaking `protocol`; `None` for a word this node does not know.
pub fn of(event: &str, protocol: u32) -> Option<HostEvent> {
    if protocol == 0 {
        return None;
    }
    let v2: &[_] = if protocol >= 2 { V2_EVENTS } else { &[] };
    EVENTS
        .iter()
        .chain(v2)
        .find(|(word, _, _)| *word == event)
        .map(|&(_, state, mail)| HostEvent { state, mail })
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    #[test]
    fn every_event_of_the_table_puts_the_run_in_its_state() {
        for (event, state) in [
            ("session_start", "idle"),
            ("turn_start", "working"),
            ("tool_end", "working"),
            ("turn_end", "idle"),
            ("approval_request", "blocked"),
            ("approval_resolved", "working"),
            ("input_request", "blocked"),
            ("input_resolved", "working"),
            ("exit", "done"),
            ("exit_error", "done"),
        ] {
            assert_eq!(of(event, 1).and_then(|e| e.state), Some(state), "{event}");
        }
    }

    #[test]
    fn mail_rides_only_on_a_turn_s_events_and_a_block_only_on_its_end() {
        assert_eq!(of("turn_start", 1).unwrap().mail, Some(Role::Context));
        assert_eq!(of("tool_end", 1).unwrap().mail, Some(Role::Context));
        assert_eq!(of("turn_end", 1).unwrap().mail, Some(Role::Stop));
        for event in [
            "session_start",
            "approval_request",
            "approval_resolved",
            "input_request",
            "input_resolved",
            "exit",
            "exit_error",
        ] {
            assert_eq!(of(event, 1).unwrap().mail, None, "{event}");
        }
    }

    #[test]
    fn an_unknown_word_and_version_2_s_route_changed_mean_nothing_to_a_v1_node() {
        assert_eq!(of("route_changed", 1), None);
        assert_eq!(of("Stop", 1), None);
        assert_eq!(of("something_new", 1), None);
        assert_eq!(of("turn_end", 0), None);
    }

    #[test]
    fn version_2_knows_route_changed_as_a_plain_report_and_keeps_version_1_s_table() {
        let changed = of("route_changed", 2).unwrap();
        assert_eq!((changed.state, changed.mail), (None, None));
        assert_eq!(of("turn_end", 2), of("turn_end", 1));
        assert_eq!(of("something_new", 2), None);
    }
}
