//! Event arms a node sends only on a link whose hub agreed on their capability (t-2547).
//!
//! A hub that does not speak such an arm yet either does not know it, or knows it only to refuse it (a schema step names the arm and
//! its capability before the build steps, and the hub's `named_node` answers it `protocol.invalid_message`). A refused event ends the
//! session, and since the node sends the same event again on the next link, the node's whole stream stalls behind it. So on such a link
//! the event goes without its body: its `producer_id`, `seq` and `at_ms` stay, the hub stores an event with no body (as it does with a
//! local board row it ignores) and the numbering stays contiguous. What the body said is lost for that hub; each gated arm is a fact
//! its writer states again on a link that agrees (unread counts at each welcome, a team at its next change, a quota reading at its
//! next look).
//!
//! A resend never meets the full event: a hub resumes a node from its own record, so an event it holds is not sent to it again on a
//! later link, and on one link the agreement does not change, so a resend is stripped the same way and has the same bytes.
//!
//! A new event arm that an older hub would refuse goes in [`GATED`] with its capability, in the step that adds it to the schema.
//!
//! One field is gated inside an ungated arm the same way (ADR-0122 Amendment B decision 7): an `AgentStarted` names the items an agent
//! was not given (`SharedItemRef.not_given_code`) only on a link that agreed on `share.items.not_given`; any other hub gets it without
//! them, since an older hub or window would show them as given. So are an `AgentUnreadChanged`'s keys (ADR-0147 Amendment B): only on
//! a link that agreed on `mesh.unread_keys.v1` too; any other hub gets the count and time without them.

use std::borrow::Cow;

use prost::Message;

use crate::handshake;
use crate::v1::event::Body;
use crate::v1::Event;

/// Each gated arm of `Event.body`: its field number and the capability both sides must have agreed on for its body to be sent.
pub const GATED: &[(u32, &str)] = &[
    // ADR-0147 Amendment A: `AgentUnreadChanged`.
    (124, handshake::MESH_UNREAD_V1),
    // ADR-0155 slice 1: `TeamChanged`.
    (125, handshake::TEAM_V1),
    // ADR-0156 slice 1: `QuotaRouteObserved`.
    (126, handshake::QUOTA_ROUTES_V1),
    // ADR-0041 Amendment C (t-3922): `NodeTyping`.
    (129, handshake::NODE_TYPING_V1),
    // ADR-0173 (t-5974): `WorkspaceHeldChanged`; it names files of a folder, so a hub that did not agree never gets them.
    (133, handshake::WORKSPACE_HELD_NOTICE_V1),
    // ADR-0175 decision 6 (t-6332): `AgentReachChanged`.
    (137, handshake::MESH_REACH_V1),
    // ADR-0176: `FlowUseChanged`.
    (138, handshake::FLOW_USE_V1),
    // ADR-0169 Amendment B (t-6526): `FlowPersonMessage`, sent only to a hub that agreed (decision 1).
    (140, handshake::FLOW_PERSON_MESSAGE_V1),
    // ADR-0196 (B): `OpenUrlOffered`, sent only to a hub that agreed (step 3a, t-11341).
    (143, handshake::OPEN_URL_V1),
    // ADR-0196 (D2): `BrowserSeen` and `BrowserGone`, the same way, before any node records them.
    (144, handshake::BROWSER_SEEN_V1),
    (145, handshake::BROWSER_SEEN_V1),
    // ADR-0197 (t-11275): `AgentResources` and `JobChanged`, sent only to a hub that agreed on their words.
    (146, handshake::AGENT_RESOURCES_V1),
    (147, handshake::JOB_V1),
    // ADR-0088 Amendment B (t-11655): `PreviewSuggestionGone`, sent only to a hub that agreed (named by the schema step).
    (148, handshake::PREVIEW_SUGGEST_GONE_V1),
    // ADR-0210: `AgentsPauseChanged`, sent only to a hub that agreed (named by the schema step).
    (149, handshake::AGENTS_PAUSE_V1),
    // t-13685 and t-12005: `StandbyReadyChanged` and `JobResources`, the same way (named by the schema step). 152 is the hub's own.
    (150, handshake::HUB_STANDBY_READY_V1),
    (151, handshake::JOB_RESOURCES_V1),
];

/// `Event.body`'s `AgentStarted` arm, whose items not given go only on a link that agreed on [`handshake::SHARE_ITEMS_NOT_GIVEN`].
const AGENT_STARTED: u32 = 30;

/// The capability `payload`'s body needs, read from its top-level keys without decoding it; `None` for an ungated arm, no body, or
/// bytes that do not parse (sent as they are: the node encoded them itself).
pub fn needed_capability(payload: &[u8]) -> Option<&'static str> {
    let tag = first_tag(payload, |tag| GATED.iter().any(|(t, _)| *t == tag))?;
    GATED.iter().find(|(t, _)| *t == tag).map(|(_, cap)| *cap)
}

/// The first top-level field number of `payload` that `wanted` picks, read from its keys without decoding it; `None` when there is
/// none or the bytes do not parse.
fn first_tag(payload: &[u8], wanted: impl Fn(u32) -> bool) -> Option<u32> {
    let mut at = 0;
    while at < payload.len() {
        let key = varint(payload, &mut at)?;
        let tag = u32::try_from(key >> 3).ok()?;
        if wanted(tag) {
            return Some(tag);
        }
        let skip = match key & 7 {
            0 => {
                varint(payload, &mut at)?;
                0
            }
            1 => 8,
            2 => usize::try_from(varint(payload, &mut at)?).ok()?,
            5 => 4,
            _ => return None,
        };
        at = at.checked_add(skip).filter(|end| *end <= payload.len())?;
    }
    None
}

/// `payload` as a link that agreed on `agreed` may carry it: unchanged, or, for a gated arm whose capability is not agreed, the same
/// event without its body; an `AgentStarted` on a link that did not agree on `share.items.not_given` goes without the items its agent
/// was not given (unchanged, not even copied, when it names none), and an `AgentUnreadChanged` on a link that did not agree on
/// `mesh.unread_keys.v1` without its keys.
pub fn for_link<'a, S: AsRef<str>>(payload: &'a [u8], agreed: &[S]) -> Cow<'a, [u8]> {
    let has = |cap: &str| agreed.iter().any(|a| a.as_ref() == cap);
    match needed_capability(payload) {
        Some(cap) if !has(cap) => match Event::decode(payload) {
            Ok(mut ev) => {
                ev.body = None;
                Cow::Owned(ev.encode_to_vec())
            }
            Err(_) => Cow::Borrowed(payload),
        },
        Some(handshake::MESH_UNREAD_V1) => {
            let keep = Unread {
                keys: has(handshake::MESH_UNREAD_KEYS_V1),
                wake: has(handshake::MESH_UNREAD_WAKE_V1),
                outcome: has(handshake::MESH_UNREAD_WAKE_OUTCOME_V1),
                turn: has(handshake::MESH_WAKE_TURN_V1),
                in_box: has(handshake::MESH_UNREAD_BOX_V1),
            };
            if keep == Unread::ALL {
                Cow::Borrowed(payload)
            } else {
                filter_unread(payload, keep)
            }
        }
        Some(_) => Cow::Borrowed(payload),
        None if !has(handshake::SHARE_ITEMS_NOT_GIVEN) => without_items_not_given(payload),
        None => Cow::Borrowed(payload),
    }
}

/// ADR-0122 Amendment B decision 7: an agent start without the shared items its node did not give it (`not_given_code` set), as a
/// link that did not agree on `share.items.not_given` gets it; any other event, or a start that names none, unchanged (borrowed). The
/// hub's resend check (`same_resend`) uses it too, so a start held without them and resent whole after an update is one event.
pub fn without_items_not_given(payload: &[u8]) -> Cow<'_, [u8]> {
    if first_tag(payload, |tag| tag == AGENT_STARTED).is_none() {
        return Cow::Borrowed(payload);
    }
    match Event::decode(payload) {
        Ok(mut ev) => match ev.body.as_mut() {
            Some(Body::AgentStarted(started))
                if started
                    .shared_items
                    .iter()
                    .any(|i| !i.not_given_code.is_empty()) =>
            {
                started.shared_items.retain(|i| i.not_given_code.is_empty());
                Cow::Owned(ev.encode_to_vec())
            }
            _ => Cow::Borrowed(payload),
        },
        Err(_) => Cow::Borrowed(payload),
    }
}

/// ADR-0147 Amendment B: an unread count without its keys, as a link that did not agree on `mesh.unread_keys.v1` gets it; any other
/// event, or a count that carries none, unchanged (borrowed).
pub fn without_unread_keys(payload: &[u8]) -> Cow<'_, [u8]> {
    filter_unread(
        payload,
        Unread {
            keys: false,
            ..Unread::ALL
        },
    )
}

/// Which parts of an `AgentUnreadChanged` beside its count a link takes.
#[derive(Clone, Copy, PartialEq, Eq)]
#[allow(clippy::struct_excessive_bools)]
struct Unread {
    keys: bool,
    wake: bool,
    outcome: bool,
    turn: bool,
    in_box: bool,
}

impl Unread {
    const ALL: Self = Self {
        keys: true,
        wake: true,
        outcome: true,
        turn: true,
        in_box: true,
    };

    fn cut(self, u: &mut crate::v1::AgentUnreadChanged) {
        if !self.keys {
            u.keys.clear();
        }
        if !self.wake {
            u.wake_reason = 0;
        }
        if !self.outcome {
            u.wake_outcome = 0;
        }
        if !self.turn {
            u.wake_turn = 0;
        }
        if !self.in_box {
            u.r#box = 0;
        }
    }
}

fn filter_unread(payload: &[u8], keep: Unread) -> Cow<'_, [u8]> {
    match Event::decode(payload) {
        Ok(mut ev) => match ev.body.as_mut() {
            Some(Body::AgentUnreadChanged(u)) => {
                let whole = u.clone();
                keep.cut(u);
                if *u == whole {
                    Cow::Borrowed(payload)
                } else {
                    Cow::Owned(ev.encode_to_vec())
                }
            }
            _ => Cow::Borrowed(payload),
        },
        Err(_) => Cow::Borrowed(payload),
    }
}

/// A base-128 varint at `at`, at most 10 bytes; `at` moves past it.
fn varint(buf: &[u8], at: &mut usize) -> Option<u64> {
    let mut value = 0u64;
    for shift in 0..10 {
        let byte = *buf.get(*at)?;
        *at += 1;
        if shift == 9 && byte > 0x01 {
            return None;
        }
        value |= u64::from(byte & 0x7f) << (7 * shift);
        if byte & 0x80 == 0 {
            return Some(value);
        }
    }
    None
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;
    use crate::v1::event::Body;
    use crate::v1::{self, NodeResources};

    fn event(body: Option<Body>) -> Event {
        Event {
            producer_id: "laptop".into(),
            seq: 41,
            at_ms: 1_700_000_000_123,
            body,
        }
    }

    /// Each entry of the table is the arm prost encodes under that number: a renumbered arm or a wrong entry fails here.
    #[test]
    fn the_table_names_the_arms_by_their_field_numbers() {
        let arms = [
            (
                Body::AgentUnreadChanged(v1::AgentUnreadChanged {
                    agent_id: "agent-3".into(),
                    count: 2,
                    oldest_at_ms: 5,
                    ..Default::default()
                }),
                handshake::MESH_UNREAD_V1,
            ),
            (Body::TeamChanged(Default::default()), handshake::TEAM_V1),
            (
                Body::QuotaRouteObserved(Default::default()),
                handshake::QUOTA_ROUTES_V1,
            ),
            (
                Body::NodeTyping(v1::NodeTyping {
                    mode: v1::NodeTypingMode::Free.into(),
                    reason: String::new(),
                }),
                handshake::NODE_TYPING_V1,
            ),
            (
                Body::WorkspaceHeldChanged(v1::WorkspaceHeldChanged {
                    workspace_id: "directory:/w".into(),
                    held_paths: 1,
                    first_paths: vec!["a.rs".into()],
                    ..Default::default()
                }),
                handshake::WORKSPACE_HELD_NOTICE_V1,
            ),
            (
                Body::AgentReachChanged(v1::AgentReachChanged {
                    agent_id: "agent-44".into(),
                    reach: "none".into(),
                    reason: "no_mesh_tool".into(),
                }),
                handshake::MESH_REACH_V1,
            ),
            (
                Body::FlowUseChanged(v1::FlowUseChanged {
                    project_id: "p".into(),
                    flow_sha256: vec![7; 32],
                    r#use: Some(v1::FlowUse {
                        tasks_taken: 2,
                        checks_this_hour: 6,
                    }),
                }),
                handshake::FLOW_USE_V1,
            ),
            (
                Body::FlowPersonMessage(v1::FlowPersonMessage {
                    project_id: "p".into(),
                    step_id: "tell".into(),
                    ..Default::default()
                }),
                handshake::FLOW_PERSON_MESSAGE_V1,
            ),
            (
                Body::OpenUrlOffered(v1::OpenUrlOffered {
                    agent_id: "agent-1".into(),
                    offer_id: "o-1".into(),
                    ..Default::default()
                }),
                handshake::OPEN_URL_V1,
            ),
            (
                Body::BrowserSeen(v1::BrowserSeen {
                    agent_id: "agent-1".into(),
                    browser_id: "b-1".into(),
                    ..Default::default()
                }),
                handshake::BROWSER_SEEN_V1,
            ),
            (
                Body::BrowserGone(v1::BrowserGone {
                    agent_id: "agent-1".into(),
                    browser_id: "b-1".into(),
                }),
                handshake::BROWSER_SEEN_V1,
            ),
            (
                Body::AgentResources(v1::AgentResources {
                    agent_id: "agent-1".into(),
                    ..Default::default()
                }),
                handshake::AGENT_RESOURCES_V1,
            ),
            (
                Body::JobChanged(v1::JobChanged {
                    job_id: vec![1],
                    ..Default::default()
                }),
                handshake::JOB_V1,
            ),
            (
                Body::PreviewSuggestionGone(v1::PreviewSuggestionGone {
                    agent_id: "agent-1".into(),
                    port: 3000,
                }),
                handshake::PREVIEW_SUGGEST_GONE_V1,
            ),
            (
                Body::AgentsPauseChanged(v1::AgentsPauseChanged {
                    pause_id: "p-1".into(),
                    ..Default::default()
                }),
                handshake::AGENTS_PAUSE_V1,
            ),
            (
                Body::StandbyReadyChanged(v1::StandbyReadyChanged {
                    state: v1::StandbyReady::Yes as i32,
                    ..Default::default()
                }),
                handshake::HUB_STANDBY_READY_V1,
            ),
            (
                Body::JobResources(v1::JobResources {
                    agent_id: "agent-7".into(),
                    ..Default::default()
                }),
                handshake::JOB_RESOURCES_V1,
            ),
        ];
        assert_eq!(arms.len(), GATED.len());
        for (body, cap) in arms {
            let bytes = event(Some(body.clone())).encode_to_vec();
            assert_eq!(needed_capability(&bytes), Some(cap), "{body:?}");
        }
    }

    #[test]
    fn a_gated_arm_loses_only_its_body_on_a_link_that_did_not_agree() {
        for (body, cap) in [
            (Body::TeamChanged(Default::default()), handshake::TEAM_V1),
            (
                Body::QuotaRouteObserved(Default::default()),
                handshake::QUOTA_ROUTES_V1,
            ),
            (
                Body::AgentUnreadChanged(v1::AgentUnreadChanged {
                    agent_id: "agent-3".into(),
                    count: 2,
                    oldest_at_ms: 5,
                    ..Default::default()
                }),
                handshake::MESH_UNREAD_V1,
            ),
            (
                Body::NodeTyping(v1::NodeTyping {
                    mode: v1::NodeTypingMode::Unread.into(),
                    reason: "policy.unreadable".into(),
                }),
                handshake::NODE_TYPING_V1,
            ),
            (
                Body::WorkspaceHeldChanged(v1::WorkspaceHeldChanged {
                    workspace_id: "directory:/w".into(),
                    held_paths: 1,
                    first_paths: vec!["a.rs".into()],
                    ..Default::default()
                }),
                handshake::WORKSPACE_HELD_NOTICE_V1,
            ),
            // ADR-0088 Amendment B (t-11655): a hub that did not agree gets the numbered event without its body.
            (
                Body::PreviewSuggestionGone(v1::PreviewSuggestionGone {
                    agent_id: "agent-3".into(),
                    port: 5173,
                }),
                handshake::PREVIEW_SUGGEST_GONE_V1,
            ),
        ] {
            let full = event(Some(body)).encode_to_vec();
            let other = [
                handshake::TEAM_V1,
                handshake::MESH_UNREAD_V1,
                handshake::QUOTA_ROUTES_V1,
                handshake::NODE_TYPING_V1,
                handshake::WORKSPACE_HELD_NOTICE_V1,
                handshake::PREVIEW_SUGGEST_GONE_V1,
            ]
            .into_iter()
            .filter(|c| *c != cap)
            .collect::<Vec<_>>();
            let sent = for_link(&full, &other);
            assert_eq!(Event::decode(sent.as_ref()).unwrap(), event(None), "{cap}");
            // Agreed: the same bytes, not even copied.
            assert!(matches!(for_link(&full, &[cap]), Cow::Borrowed(b) if b == full.as_slice()));
        }
    }

    /// ADR-0122 Amendment B decision 7: an agent's start goes whole to a hub that agreed on `share.items.not_given`; any other hub gets
    /// it without the items the agent was not given, numbered as it was, and a start that names none is passed on untouched.
    #[test]
    fn an_agent_start_names_its_items_not_given_only_on_a_link_that_agreed() {
        let item = |name: &str, code: &str| v1::SharedItemRef {
            name: name.into(),
            item_hash: "ab".repeat(32),
            not_given_code: code.into(),
        };
        let start = |items: Vec<v1::SharedItemRef>| {
            event(Some(Body::AgentStarted(v1::AgentStarted {
                agent_id: "agent-3".into(),
                kind: "codex".into(),
                shared_items: items,
                ..Default::default()
            })))
        };
        let full =
            start(vec![item("lint", ""), item("review", "skills_not_loaded")]).encode_to_vec();
        let agreed = [handshake::SHARE_ITEMS_NOT_GIVEN];
        assert!(matches!(for_link(&full, &agreed), Cow::Borrowed(b) if b == full.as_slice()));
        let older = [handshake::TEAM_V1];
        let sent = for_link(&full, &older);
        assert_eq!(
            Event::decode(sent.as_ref()).unwrap(),
            start(vec![item("lint", "")])
        );
        // A start whose items were all given, or that names none, is the same bytes on any link.
        for given in [start(vec![item("lint", "")]), start(Vec::new())] {
            let bytes = given.encode_to_vec();
            assert!(matches!(for_link(&bytes, &older), Cow::Borrowed(b) if b == bytes.as_slice()));
        }
        // The hub's resend check reads the gated arms only: an agent's start is not one of them.
        assert_eq!(needed_capability(&full), None);
    }

    /// ADR-0147 Amendment B: an unread count goes with its keys only to a hub that agreed on `mesh.unread_keys.v1` too; a hub that
    /// agreed on the count alone gets it without them, and a count with none is passed on untouched.
    #[test]
    fn an_unread_count_carries_its_keys_only_on_a_link_that_agreed_on_them() {
        let count = |keys: Vec<u64>| {
            event(Some(Body::AgentUnreadChanged(v1::AgentUnreadChanged {
                agent_id: "agent-3".into(),
                count: 3,
                oldest_at_ms: 5,
                keys,
                wake_reason: 0,
                wake_outcome: 0,
                wake_turn: 0,
                r#box: 0,
            })))
        };
        let full = count(vec![7, 8]).encode_to_vec();
        let both = [handshake::MESH_UNREAD_V1, handshake::MESH_UNREAD_KEYS_V1];
        assert!(matches!(for_link(&full, &both), Cow::Borrowed(b) if b == full.as_slice()));
        let older = [handshake::MESH_UNREAD_V1];
        assert_eq!(
            Event::decode(for_link(&full, &older).as_ref()).unwrap(),
            count(Vec::new())
        );
        // Keys alone agreed: the count is not, so the body goes.
        assert_eq!(
            Event::decode(for_link(&full, &[handshake::MESH_UNREAD_KEYS_V1]).as_ref()).unwrap(),
            event(None)
        );
        let none = count(Vec::new()).encode_to_vec();
        assert!(matches!(for_link(&none, &older), Cow::Borrowed(b) if b == none.as_slice()));
    }

    #[test]
    fn an_ungated_or_bodyless_event_is_passed_on_untouched() {
        let none: [&str; 0] = [];
        for ev in [
            event(Some(Body::NodeResources(NodeResources {
                node_id: "laptop".into(),
                agents_running: 3,
                ..Default::default()
            }))),
            event(None),
            Event::default(),
        ] {
            let bytes = ev.encode_to_vec();
            assert_eq!(needed_capability(&bytes), None);
            assert!(matches!(for_link(&bytes, &none), Cow::Borrowed(b) if b == bytes.as_slice()));
        }
        // An ungated body that holds the key bytes of `TeamChanged` (1002 is the varint EA 07) is skipped by its length, never read
        // inside.
        let tricky = event(Some(Body::NodeResources(NodeResources {
            node_id: "laptop".into(),
            agents_running: 1002,
            ..Default::default()
        })))
        .encode_to_vec();
        assert!(tricky.windows(2).any(|w| w == [0xEA, 0x07]));
        assert_eq!(needed_capability(&tricky), None);
    }

    /// ADR-0190 Amendment B: an unread count carries the host wake's outcome only to a hub that agreed on
    /// `mesh.unread_wake_outcome.v1` too; one that agreed on the count alone gets it without the outcome.
    #[test]
    fn an_unread_count_carries_its_wake_outcome_only_on_a_link_that_agreed_on_it() {
        let count = |outcome: i32| {
            event(Some(Body::AgentUnreadChanged(v1::AgentUnreadChanged {
                agent_id: "agent-3".into(),
                count: 3,
                oldest_at_ms: 5,
                wake_outcome: outcome,
                ..Default::default()
            })))
        };
        let full = count(v1::UnreadWakeOutcome::Started as i32).encode_to_vec();
        let both = [
            handshake::MESH_UNREAD_V1,
            handshake::MESH_UNREAD_WAKE_OUTCOME_V1,
        ];
        assert!(matches!(for_link(&full, &both), Cow::Borrowed(b) if b == full.as_slice()));
        let older = [handshake::MESH_UNREAD_V1];
        assert_eq!(
            Event::decode(for_link(&full, &older).as_ref()).unwrap(),
            count(0)
        );
        // Outcome alone agreed: the count itself is not, so the body goes.
        assert_eq!(
            Event::decode(for_link(&full, &[handshake::MESH_UNREAD_WAKE_OUTCOME_V1]).as_ref())
                .unwrap(),
            event(None)
        );
    }

    #[test]
    fn bytes_that_do_not_parse_are_left_as_they_are() {
        let none: [&str; 0] = [];
        for bad in [
            vec![0x0a],             // a string key with no length
            vec![0x0a, 0x05, b'a'], // a length past the end
            vec![0x10, 0xff],       // a varint cut off
            vec![0x0b],             // a group (wire type 3)
            vec![0xff; 11],         // a varint longer than ten bytes
        ] {
            assert_eq!(needed_capability(&bad), None, "{bad:?}");
            assert!(matches!(for_link(&bad, &none), Cow::Borrowed(_)));
        }
    }

    #[test]
    fn varint_rejects_tenth_byte_overflow_f517125() {
        let mut at_ok = 0;
        assert_eq!(
            varint(
                &[0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0x01],
                &mut at_ok
            ),
            Some(u64::MAX)
        );
        let mut at_bad = 0;
        let got = varint(
            &[0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0x03],
            &mut at_bad,
        );
        assert_eq!(got, None, "varint accepted overflowing 10th byte");
    }
}
