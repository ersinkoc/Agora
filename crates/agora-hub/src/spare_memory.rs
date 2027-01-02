//! t-19270: when the hub gives memory back that it no longer uses. Storing a large board and opening a window take tens of megabytes in
//! small pieces for a moment. On Linux glibc keeps what was freed, in up to eight arenas for each processor, each as large as the largest
//! moment that fell to it. So once after a burst of such moments the hub asks for it back ([`agora_platform::release_idle_memory`], which
//! works on a thread of its own and does nothing where the allocator has no such call).
//!
//! Not after each: the call goes through every arena under its lock, and a board's next change needs the same memory again.

use std::sync::{Mutex, PoisonError};
use std::time::{Duration, Instant};

/// A stored board of at least this many bytes counts.
pub(crate) const LARGE: usize = 1 << 20;
/// A burst is over when nothing large came for this long,
const QUIET: Duration = Duration::from_secs(10);
/// or it has lasted this long: a board may be written all day.
const LONGEST: Duration = Duration::from_secs(60);
/// Never more often than this.
const APART: Duration = Duration::from_secs(60);

#[derive(Default)]
struct Burst {
    /// When its first and its last large moment were; `None` when nothing is to be given back.
    seen: Option<(Instant, Instant)>,
    asked: Option<Instant>,
}

#[derive(Default)]
pub(crate) struct SpareMemory(Mutex<Burst>);

impl SpareMemory {
    /// Something large was built and is let go of.
    pub(crate) fn used(&self, now: Instant) {
        let mut burst = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        let first = burst.seen.map_or(now, |(first, _)| first);
        burst.seen = Some((first, now));
    }

    /// Whether to ask for it back now; the burst is over then.
    pub(crate) fn due(&self, now: Instant) -> bool {
        let mut burst = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        let Some((first, last)) = burst.seen else {
            return false;
        };
        let since = |at| now.saturating_duration_since(at);
        if since(last) < QUIET && since(first) < LONGEST
            || burst.asked.is_some_and(|at| since(at) < APART)
        {
            return false;
        }
        *burst = Burst {
            seen: None,
            asked: Some(now),
        };
        true
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    /// A window's snapshot and a stored board of a megabyte leave their mark, a small board none. Of a board stored by what changed,
    /// what changed counts.
    #[test]
    fn a_window_and_a_large_stored_board_count_and_a_small_board_does_not() {
        use crate::hub::Hub;
        use crate::store::{EventStore as _, SqliteStore};
        use agora_protocol::v1::{self as v1, event::Body};
        use prost::Message as _;
        let asks_after = |hub: &Hub, n: u32| hub.spare_memory.due(Instant::now() + LONGEST * n);
        let asks = |hub: &Hub| asks_after(hub, 1);
        for (detail, large) in [(10, false), (LARGE, true)] {
            let store = SqliteStore::open_in_memory().unwrap();
            for node in ["alpha", "beta"] {
                let bodies = [
                    Body::CheckoutDiscovered(v1::CheckoutDiscovered {
                        checkout_id: "c".into(),
                        node_id: node.into(),
                        project_id: "p".into(),
                        path: "/project".into(),
                    }),
                    Body::AgentStarted(v1::AgentStarted {
                        agent_id: "a".into(),
                        node_id: node.into(),
                        project_id: "p".into(),
                        kind: "fixture".into(),
                        ..Default::default()
                    }),
                ];
                for (body, seq) in bodies.into_iter().zip(1..) {
                    let event = v1::Event {
                        producer_id: node.into(),
                        seq,
                        at_ms: 1000,
                        body: Some(body),
                    };
                    let bytes = event.encode_to_vec();
                    store.append(node, seq, 1000, &bytes).unwrap();
                }
            }
            let record = serde_json::json!({"next": 3, "leases": [], "through": 0, "tasks": [{
                "id": "t-1", "title": "one", "detail": "x".repeat(detail), "depends_on": [], "done": false
            }, {"id": "t-2", "title": "two", "detail": "", "depends_on": [], "done": false}]});
            let record = record.to_string();
            store.set_setting("board.p", record.as_bytes()).unwrap();
            let hub = Hub::open(store).unwrap();
            for node in ["alpha", "beta"] {
                let _ = hub.node_link_opened(node, Vec::new(), 2000).unwrap();
            }
            assert!(!asks(&hub), "nothing large yet");
            let call = |tool: &str, arguments: &str| {
                let call = v1::BoardCall {
                    from_agent: "a".into(),
                    project_id: "p".into(),
                    tool: tool.into(),
                    arguments_json: arguments.into(),
                    ..Default::default()
                };
                let verdict = hub.board_call("alpha", &call, 2000).verdict;
                assert!(
                    matches!(
                        verdict,
                        crate::board::Verdict::Done {
                            is_error: false,
                            ..
                        }
                    ),
                    "{verdict:?}"
                );
            };
            call("task_claim", r#"{"task_id":"t-1"}"#);
            assert_eq!(asks(&hub), large, "{detail}");
            call("task_claim", r#"{"task_id":"t-2"}"#);
            assert!(!asks_after(&hub, 3), "{detail}: a small card changed");
            call("task_release", r#"{"task_id":"t-1","reason":"no"}"#);
            assert_eq!(asks_after(&hub, 5), large, "{detail}: by what changed");
        }
        let hub = Hub::open(SqliteStore::open_in_memory().unwrap()).unwrap();
        assert!(!asks(&hub));
        let window = hub.subscribe(None).unwrap();
        assert!(window.snapshot.is_some() && asks(&hub));
    }

    /// The seconds at which a hub that looks every five asks, with a large moment at each of `used`.
    fn asked(used: &[u64]) -> Vec<u64> {
        let (spare, start) = (SpareMemory::default(), Instant::now());
        let at = |s| start + Duration::from_secs(s);
        (0..400)
            .filter(|s| {
                if used.contains(s) {
                    spare.used(at(*s));
                }
                s % 5 == 0 && spare.due(at(*s))
            })
            .collect()
    }

    #[test]
    fn memory_is_asked_back_once_after_a_burst_and_never_by_an_idle_hub() {
        assert!(asked(&[]).is_empty());
        assert_eq!(asked(&[1]), [15]);
        // One burst, one call, ten seconds after its end.
        assert_eq!(asked(&[1, 5, 9, 12]), [25]);
        // The next one waits for a minute since the last.
        assert_eq!(asked(&[1, 20]), [15, 75]);
        // A board written all the time: about once a minute.
        let always: Vec<u64> = (0..300).collect();
        assert_eq!(asked(&always), [60, 125, 190, 255, 315]);
    }
}
