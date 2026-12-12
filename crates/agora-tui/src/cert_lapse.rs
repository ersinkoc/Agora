//! t-6183 (M7.3), t-6444: when the console may say a machine "needs to join again". The hub says when each machine's newest
//! certificate ends (`NodeSnapshot.cert_ends_at_ms`), in a snapshot only, so a machine that renewed after the console's snapshot still
//! holds its old end there. The console follows the window's rule (`apps/web/src/net/certLapse.ts`): an end counts only when the hub
//! said it after that end passed, that is when the end is at or before the moment its snapshot arrived. An end still to come when the
//! snapshot arrived is held back from the snapshot the console draws ([`hold_unsaid_ends`]). Once such an end passes while its machine
//! is offline, the console asks for one fresh snapshot ([`LapseAsked::due`]), and the end shows only if that snapshot says it again.

use std::collections::HashSet;

use agora_protocol::v1::Snapshot;

/// Takes out of `s` every certificate end later than `at_ms`, the moment the snapshot arrived: the hub has not said that end has passed,
/// so nothing may say so from it. Returns the ends to watch: those of a machine offline and last heard from before its end, by machine
/// id. An online machine's end needs no watch, since its going offline is an event, and every event brings a fresh snapshot.
pub fn hold_unsaid_ends(s: &mut Snapshot, at_ms: u64) -> Vec<(String, u64)> {
    let mut held = Vec::new();
    for n in &mut s.nodes {
        let end = n.cert_ends_at_ms;
        if end <= at_ms {
            continue;
        }
        if !n.online && n.last_event_ms < end {
            held.push((n.node_id.clone(), end));
        }
        n.cert_ends_at_ms = 0;
    }
    held
}

/// The held ends the console already asked a fresh snapshot about, by machine and end, for as long as it runs (kept across
/// reconnects, so an end is asked about once).
#[derive(Debug, Default)]
pub struct LapseAsked(HashSet<(String, u64)>);

impl LapseAsked {
    /// Whether a held end has passed by `now_ms` that was not asked about yet: then the console asks for a fresh snapshot. Each one
    /// reported is noted as asked.
    pub fn due(&mut self, held: &[(String, u64)], now_ms: u64) -> bool {
        let mut due = false;
        for (id, end) in held {
            if *end <= now_ms && self.0.insert((id.clone(), *end)) {
                due = true;
            }
        }
        due
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests {
    use super::*;
    use agora_protocol::v1::NodeSnapshot;

    fn node(id: &str, online: bool, last: u64, end: u64) -> NodeSnapshot {
        NodeSnapshot {
            node_id: id.into(),
            online,
            last_event_ms: last,
            cert_ends_at_ms: end,
            ..Default::default()
        }
    }

    #[test]
    fn an_end_still_to_come_when_the_snapshot_arrived_is_held_back_and_watched_only_offline() {
        let mut s = Snapshot {
            nodes: vec![
                // Ended before the snapshot, offline since before it: the hub's word, kept.
                node("lapsed", false, 1_000, 5_000),
                // Ends after the snapshot: held back; watched, since it is offline and was last heard from before the end.
                node("away", false, 1_000, 20_000),
                // Online: held back, not watched (going offline is an event).
                node("here", true, 9_000, 20_000),
                // Heard from after its end: renewed since; held back, not watched.
                node("renewed", false, 25_000, 20_000),
                // No end known.
                node("old", false, 1_000, 0),
            ],
            ..Default::default()
        };
        let held = hold_unsaid_ends(&mut s, 10_000);
        assert_eq!(held, vec![("away".to_string(), 20_000)]);
        let ends: Vec<u64> = s.nodes.iter().map(|n| n.cert_ends_at_ms).collect();
        assert_eq!(ends, vec![5_000, 0, 0, 0, 0]);
    }

    #[test]
    fn a_held_end_asks_for_one_fresh_snapshot_once_it_passes() {
        let mut asked = LapseAsked::default();
        let held = vec![("away".to_string(), 20_000)];
        assert!(!asked.due(&held, 19_999));
        assert!(asked.due(&held, 20_000));
        // Asked once for that end, also after a reconnect that holds the same end again.
        assert!(!asked.due(&held, 30_000));
        // A renewal: a new end is asked about when it passes in turn.
        let renewed = vec![("away".to_string(), 90_000)];
        assert!(!asked.due(&renewed, 30_000));
        assert!(asked.due(&renewed, 90_000));
    }

    /// The console's whole rule, from a snapshot taken before the end: nothing says the machine needs to join again until a fresh
    /// snapshot taken after the end still holds that end; a machine that renewed meanwhile never does.
    #[test]
    fn needs_to_join_again_only_when_a_snapshot_after_the_end_says_it() {
        let t = |id: &str, _: &[(&str, agora_i18n::Arg)]| format!("{id}[]");
        let says = |s: &Snapshot, now: u64| crate::render::presence_text(&s.nodes[0], now, &t);
        let mut asked = LapseAsked::default();
        // The snapshot arrives at 10 s; the machine, offline since 1 s, ends at 20 s.
        let mut first = Snapshot {
            nodes: vec![node("away", false, 1_000, 20_000)],
            ..Default::default()
        };
        let held = hold_unsaid_ends(&mut first, 10_000);
        // Past the end, still on that snapshot: offline, never "join again".
        assert!(says(&first, 25_000).starts_with("tui-offline[]"));
        assert!(asked.due(&held, 25_000));
        // The fresh snapshot (at 25 s) still holds the old end: now it says so.
        let mut again = Snapshot {
            nodes: vec![node("away", false, 1_000, 20_000)],
            ..Default::default()
        };
        assert!(hold_unsaid_ends(&mut again, 25_000).is_empty());
        assert!(says(&again, 26_000).starts_with("tui-join-again[]"));
        // Had it renewed (a new end at 90 s), the fresh snapshot holds that end back and says offline.
        let mut renewed = Snapshot {
            nodes: vec![node("away", false, 1_000, 90_000)],
            ..Default::default()
        };
        let held = hold_unsaid_ends(&mut renewed, 25_000);
        assert!(says(&renewed, 26_000).starts_with("tui-offline[]"));
        assert!(!asked.due(&held, 26_000));
    }
}
