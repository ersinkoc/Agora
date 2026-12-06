//! ADR-0156 slice 2 (t-2870 step 1): the route readings the hub keeps, from each node's `QuotaRouteObserved`.
//!
//! The session keeps a node's reading with its body only on a link that agreed `usage.quota_routes.v1` (t-2809), its observation time
//! bounded by the hub's clock; this projection then keeps the newest reading per (machine, route, attribution, kind, window), at most
//! [`MAX_ROWS_PER_NODE`] per machine (the oldest goes first). A reading that breaks the slice-1 shape is dropped whole, never kept in
//! part: a route that is not a group name, a `mixed` or `default_login` reading that names a route or a `run` reading that names none
//! (ADR-0156 notes 8 and 10), a level, attribution or source outside their words, or a kind or window that is not a label. The exact percent is never
//! kept (slice 1 never sets it; ADR-0156 open question 1). Nothing here is shown to a window: the project view reads these rows
//! (`ProjectQuotaView`, t-2155), judging freshness and the owner's group words when it is asked.

use std::collections::BTreeMap;

use agora_protocol::v1::QuotaRouteObserved;

/// The most route readings the hub keeps per machine: past it the oldest observation of that machine goes.
pub(crate) const MAX_ROWS_PER_NODE: usize = 64;
/// The longest kind or window label kept (as for `AgentQuotaObserved`).
const MAX_LABEL: usize = 64;

/// One route reading's key: the machine that sent it (the event's producer), then its route, attribution, kind and window.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) struct RowKey {
    pub node: String,
    pub route: String,
    pub attribution: String,
    pub kind: String,
    pub window: String,
}

/// A kind as a manifest names one: 1 to 64 of `[a-z0-9-]`, the first a letter or a digit.
fn kind_ok(kind: &str) -> bool {
    kind.len() <= MAX_LABEL
        && kind
            .bytes()
            .next()
            .is_some_and(|b| b.is_ascii_lowercase() || b.is_ascii_digit())
        && kind
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
}

/// Whether `q` has the shape a slice-1 node sends. Its window is only a label here: the reader calls one it cannot judge `invalid`.
fn shape_ok(q: &QuotaRouteObserved) -> bool {
    let route_ok = match q.attribution.as_str() {
        // No rule ties a mixed reading to one account: it names no route (ADR-0156 note 8).
        "mixed" => q.route.is_empty(),
        // A run's reading names the owner's group its launch account maps to; one with no group is mixed.
        "run" => agora_protocol::quota_share::is_group_name(&q.route),
        // The machine's own (machine, kind) entry only: slice 1 never maps the default login to a group (note 10, Q-B, fail closed).
        // A node-side identity of the default login widens this, with its own note.
        "default_login" => q.route.is_empty(),
        _ => false,
    };
    route_ok
        && kind_ok(&q.kind)
        && !q.window.is_empty()
        && q.window.len() <= MAX_LABEL
        && !q.window.chars().any(char::is_control)
        && matches!(q.level.as_str(), "ok" | "low" | "critical" | "exhausted")
        && matches!(q.source.as_str(), "statusline" | "file")
}

/// Folds one of `node`'s route readings into `rows`. `at_ms` is the event's own time: the reading is never newer than it plus a little
/// skew (the session cut it by the hub's clock when it arrived; this bound is the deterministic one for history).
pub(crate) fn apply(
    rows: &mut BTreeMap<RowKey, QuotaRouteObserved>,
    node: &str,
    at_ms: u64,
    q: &QuotaRouteObserved,
) {
    if node.is_empty() || node == crate::ca::RESERVED_HUB_ID || !shape_ok(q) {
        return;
    }
    let mut q = q.clone();
    q.percent = None;
    if at_ms > 0 {
        q.observed_at_ms = q
            .observed_at_ms
            .min(at_ms.saturating_add(crate::session::QUOTA_SKEW_MS));
    }
    let key = RowKey {
        node: node.to_string(),
        route: q.route.clone(),
        attribution: q.attribution.clone(),
        kind: q.kind.clone(),
        window: q.window.clone(),
    };
    if rows
        .get(&key)
        .is_some_and(|old| q.observed_at_ms < old.observed_at_ms)
    {
        return;
    }
    rows.insert(key, q);
    // Keys sort by machine first, so one machine's rows are a slice; the oldest goes (ties: the smallest key), the same on every rebuild.
    let mine = machine(rows, node)
        .map(|(k, v)| (v.observed_at_ms, k.clone()))
        .collect::<Vec<_>>();
    if mine.len() > MAX_ROWS_PER_NODE {
        if let Some((_, oldest)) = mine.into_iter().min() {
            rows.remove(&oldest);
        }
    }
}

/// `node`'s rows, in key order.
pub(crate) fn machine<'a>(
    rows: &'a BTreeMap<RowKey, QuotaRouteObserved>,
    node: &'a str,
) -> impl Iterator<Item = (&'a RowKey, &'a QuotaRouteObserved)> + 'a {
    let lo = RowKey {
        node: node.to_string(),
        route: String::new(),
        attribution: String::new(),
        kind: String::new(),
        window: String::new(),
    };
    rows.range(lo..).take_while(move |(k, _)| k.node == node)
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    fn reading(route: &str, attribution: &str, window: &str, at: u64) -> QuotaRouteObserved {
        QuotaRouteObserved {
            route: route.into(),
            kind: "claude-code".into(),
            window: window.into(),
            level: "low".into(),
            percent: None,
            resets_at_ms: at + 3_600_000,
            observed_at_ms: at,
            attribution: attribution.into(),
            source: "statusline".into(),
        }
    }

    #[test]
    fn the_newest_reading_per_route_and_window_is_kept_without_a_percent() {
        let mut rows = BTreeMap::new();
        apply(
            &mut rows,
            "n1",
            0,
            &reading("team-max", "run", "five_hour", 100),
        );
        let mut newer = reading("team-max", "run", "five_hour", 200);
        newer.level = "critical".into();
        newer.percent = Some(97);
        apply(&mut rows, "n1", 0, &newer);
        // An older reading arriving later changes nothing.
        apply(
            &mut rows,
            "n1",
            0,
            &reading("team-max", "run", "five_hour", 150),
        );
        // Another window, another attribution and another machine are rows of their own.
        apply(
            &mut rows,
            "n1",
            0,
            &reading("team-max", "run", "seven_day", 100),
        );
        apply(&mut rows, "n1", 0, &reading("", "mixed", "five_hour", 100));
        apply(
            &mut rows,
            "n2",
            0,
            &reading("team-max", "run", "five_hour", 100),
        );
        assert_eq!(rows.len(), 4);
        let kept = machine(&rows, "n1")
            .find(|(k, _)| k.route == "team-max" && k.window == "five_hour")
            .unwrap()
            .1;
        assert_eq!(
            (kept.observed_at_ms, kept.level.as_str(), kept.percent),
            (200, "critical", None)
        );
        assert_eq!(machine(&rows, "n1").count(), 3);
    }

    #[test]
    fn a_reading_outside_the_slice_one_shape_is_dropped_whole() {
        let mut rows = BTreeMap::new();
        let mut bad = vec![
            reading("team-max", "mixed", "five_hour", 1),
            reading("team-max", "default_login", "five_hour", 1),
            reading("", "run", "five_hour", 1),
            reading("Team Max", "run", "five_hour", 1),
            reading("a@b.c", "run", "five_hour", 1),
            reading("team-max", "someone", "five_hour", 1),
            reading("team-max", "run", "", 1),
            reading("team-max", "run", "five\nhour", 1),
            reading("team-max", "run", &"w".repeat(65), 1),
        ];
        for (field, value) in [
            ("level", "full"),
            ("source", "screen"),
            ("kind", "Claude"),
            ("kind", ""),
        ] {
            let mut r = reading("team-max", "run", "five_hour", 1);
            match field {
                "level" => r.level = value.into(),
                "source" => r.source = value.into(),
                _ => r.kind = value.into(),
            }
            bad.push(r);
        }
        for r in &bad {
            apply(&mut rows, "n1", 0, r);
        }
        // The hub's own name is never a machine that reads a plan.
        apply(
            &mut rows,
            crate::ca::RESERVED_HUB_ID,
            0,
            &reading("team-max", "run", "five_hour", 1),
        );
        assert!(rows.is_empty(), "{rows:?}");
        // The default login's own entry (note 10: not sent in slice 1) keeps its shape.
        apply(
            &mut rows,
            "n1",
            0,
            &reading("", "default_login", "minutes:30", 1),
        );
        assert_eq!(rows.len(), 1);
    }

    #[test]
    fn a_reading_is_never_newer_than_its_event_and_a_machine_keeps_a_bounded_number() {
        let mut rows = BTreeMap::new();
        apply(
            &mut rows,
            "n1",
            1_000_000,
            &reading("team-max", "run", "five_hour", u64::MAX / 2),
        );
        let kept = machine(&rows, "n1").next().unwrap().1.observed_at_ms;
        assert_eq!(kept, 1_000_000 + crate::session::QUOTA_SKEW_MS);
        for i in 0..(MAX_ROWS_PER_NODE as u64 + 10) {
            apply(
                &mut rows,
                "n1",
                0,
                &reading("team-max", "run", &format!("minutes:{}", i + 1), 10 + i),
            );
        }
        apply(&mut rows, "n2", 0, &reading("solo", "run", "five_hour", 1));
        assert_eq!(machine(&rows, "n1").count(), MAX_ROWS_PER_NODE);
        // The oldest went: the first windows, never another machine's row.
        assert!(machine(&rows, "n1").all(|(_, q)| q.observed_at_ms >= 10 + 11));
        assert!(machine(&rows, "n1").any(|(_, q)| q.observed_at_ms > 1_000_000));
        assert_eq!(machine(&rows, "n2").count(), 1);
    }
}
