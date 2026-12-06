//! ADR-0156 slice 2 (t-2870 step 3): the route readings one project may see, judged when they are asked for. Pure: the view's rows
//! ([`crate::projection::quota_routes`]), the project's settings ([`crate::project_quota`]), each machine's group words
//! ([`crate::quota_words`]), whether each machine shares now, and the hub's clock go in; rows naming only routes come out.
//!
//! - Nothing when the project's `quota.share` is off (decision 1).
//! - The machines are the project's: one with a folder of it or one of its agents (decision 2), not forgotten. A machine whose own key
//!   is off is listed as not shared, with none of its rows (decision 1); one whose key is not known now (offline) keeps its rows,
//!   which age out by themselves.
//! - A route is the owner's group, or a machine's own entry `<node>/<kind>` for a reading with none. Only the routes the project's
//!   `quota.routes` lists are kept; an empty list means the groups its running agents' accounts map to (decision 6).
//! - A group reading counts only under the owner's group words (Q3, [`crate::quota_words::Machine::counts`]).
//! - Freshness (decision 4, note 6): a reading whose reset time passed (or that has none) is `reset`; a reading of 100 % whose reset
//!   time has not passed is `exhausted`; one older than one hour, or its window's length when that is shorter, is `aged`; a window the
//!   hub cannot judge is `invalid`; otherwise `fresh`, with its level. A `mixed` reading is never ready (decision 5).
//!
//! No account id, account label or percent is in anything returned.

use std::collections::{BTreeMap, BTreeSet};

use agora_protocol::v1::ProjectQuotaSettings;

use crate::projection::View;
use crate::quota_words::Machine;

/// The longest a reading stays ready (note 6): one hour, or its window's length when that is shorter.
pub(crate) const READY_CAP_MS: u64 = 3_600_000;

/// Whether a machine lets its readings into project views now (its `quota.share_to_projects`, as its link agreed it).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Share {
    On,
    Off,
    /// Not connected: what it last sent stays until it ages.
    Unknown,
}

/// A reading's state when it is asked for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum State {
    Fresh,
    Exhausted,
    Reset,
    Aged,
    Invalid,
}

impl State {
    pub(crate) fn word(self) -> &'static str {
        match self {
            State::Fresh => "fresh",
            State::Exhausted => "exhausted",
            State::Reset => "reset",
            State::Aged => "aged",
            State::Invalid => "invalid",
        }
    }
}

/// One route reading as a project sees it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Row {
    pub node: String,
    /// The owner's group, or the machine's own entry `<node>/<kind>`.
    pub route: String,
    /// Whether the route is an owner's group (decision 3); a machine's own entry is coupling unknown.
    pub grouped: bool,
    pub kind: String,
    pub window: String,
    /// `run`, `default_login` or `mixed`.
    pub attribution: String,
    /// `statusline` or `file`.
    pub source: String,
    /// `ok`, `low`, `critical` or `exhausted`, as observed.
    pub level: String,
    pub state: State,
    pub observed_at_ms: u64,
    pub resets_at_ms: u64,
}

impl Row {
    /// A ready candidate's reading (decision 4): fresh, not exhausted, and tied to one account.
    pub(crate) fn ready(&self) -> bool {
        self.state == State::Fresh && self.level != "exhausted" && self.attribution != "mixed"
    }
}

/// What one project may see.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct ProjectRows {
    pub rows: Vec<Row>,
    /// The project's machines whose own key is off now (`unknown`, `not_shared`).
    pub not_shared: Vec<String>,
    /// The project's routes that no machine of it has a reading of (`unknown`, `never_observed`).
    pub never_observed: Vec<String>,
}

/// A window's length (`five_hour`, `seven_day`, `minutes:<n>` with `n` of 1 to 7 digits and not 0), as the window reads it.
pub(crate) fn window_ms(window: &str) -> Option<u64> {
    let minutes = match window {
        "five_hour" => 300,
        "seven_day" => 10_080,
        _ => {
            let n = window.strip_prefix("minutes:")?;
            if n.is_empty() || n.len() > 7 || !n.bytes().all(|b| b.is_ascii_digit()) {
                return None;
            }
            n.parse::<u64>().ok().filter(|n| *n > 0)?
        }
    };
    Some(minutes * 60_000)
}

/// The state of a reading at `now_ms` (the hub's clock).
pub(crate) fn state(q: &agora_protocol::v1::QuotaRouteObserved, now_ms: u64) -> State {
    let Some(length) = window_ms(&q.window) else {
        return State::Invalid;
    };
    // No reset time, or one that has passed: a reset (as the window's own `classify`).
    if q.resets_at_ms == 0 || now_ms >= q.resets_at_ms {
        return State::Reset;
    }
    if q.level == "exhausted" {
        return State::Exhausted;
    }
    if now_ms.saturating_sub(q.observed_at_ms) > length.min(READY_CAP_MS) {
        return State::Aged;
    }
    State::Fresh
}

/// The rows `project` (folded, ADR-0115) may see. `words` and `share` answer for one machine.
pub(crate) fn project_rows(
    view: &View,
    project: &str,
    settings: &ProjectQuotaSettings,
    words: &dyn Fn(&str) -> Machine,
    share: &dyn Fn(&str) -> Share,
    now_ms: u64,
) -> ProjectRows {
    let mut out = ProjectRows::default();
    if !settings.share {
        return out;
    }
    let view = view.shown();
    let ours = |p: &str| agora_core::fold_project_id(p) == project;
    let mut machines = BTreeSet::new();
    for (node, p, _) in view.checkouts.values() {
        if ours(p) {
            machines.insert(node.as_str());
        }
    }
    let running = view
        .agents
        .values()
        .filter(|a| a.running && !a.forgotten && ours(&a.project_id))
        .collect::<Vec<_>>();
    machines.extend(running.iter().map(|a| a.node_id.as_str()));
    let mut kept_words = BTreeMap::new();
    for node in &machines {
        kept_words.insert(*node, words(node));
    }
    let allowed: BTreeSet<String> = if settings.routes.is_empty() {
        running
            .iter()
            .filter_map(|a| {
                kept_words
                    .get(a.node_id.as_str())?
                    .group_of(&a.kind, &a.account_id)
                    .map(str::to_string)
            })
            .collect()
    } else {
        settings.routes.iter().cloned().collect()
    };
    let mut seen = BTreeSet::new();
    for node in &machines {
        if share(node) == Share::Off {
            out.not_shared.push((*node).to_string());
            continue;
        }
        let Some(machine_words) = kept_words.get(node) else {
            continue;
        };
        for (key, q) in crate::projection::quota_routes::machine(&view.quota_routes, node) {
            let grouped = !key.route.is_empty();
            let route = if grouped {
                key.route.clone()
            } else {
                format!("{node}/{}", key.kind)
            };
            if !allowed.contains(&route)
                || (grouped && !machine_words.counts(&key.kind, &key.route, q.observed_at_ms))
            {
                continue;
            }
            seen.insert(route.clone());
            out.rows.push(Row {
                node: (*node).to_string(),
                route,
                grouped,
                kind: key.kind.clone(),
                window: key.window.clone(),
                attribution: key.attribution.clone(),
                source: q.source.clone(),
                level: q.level.clone(),
                state: state(q, now_ms),
                observed_at_ms: q.observed_at_ms,
                resets_at_ms: q.resets_at_ms,
            });
        }
    }
    out.never_observed = allowed.into_iter().filter(|r| !seen.contains(r)).collect();
    out
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;
    use agora_protocol::v1::event::Body;
    use agora_protocol::v1::{AgentStarted, CheckoutDiscovered, Event, QuotaRouteObserved};

    const NOW: u64 = 1_800_000_000_000;
    const ACCT: &str = "acct-0123456789abcdef";

    fn reading(
        route: &str,
        attribution: &str,
        window: &str,
        level: &str,
        at: u64,
    ) -> QuotaRouteObserved {
        QuotaRouteObserved {
            route: route.into(),
            kind: "claude-code".into(),
            window: window.into(),
            level: level.into(),
            percent: None,
            resets_at_ms: NOW + 3_600_000,
            observed_at_ms: at,
            attribution: attribution.into(),
            source: "statusline".into(),
        }
    }

    fn ev(producer: &str, seq: u64, body: Body) -> Event {
        Event {
            producer_id: producer.into(),
            seq,
            at_ms: 0,
            body: Some(body),
        }
    }

    /// Machines a and b hold project P's folder; an agent of P runs on a with `ACCT`; c holds another project.
    fn view() -> View {
        let mut v = View::default();
        for (node, project) in [
            ("a", "github.com/acme/p#a1b2"),
            ("b", "github.com/Acme/P#a1b2"),
            ("c", "github.com/acme/other#c3d4"),
        ] {
            v.apply(&ev(
                node,
                1,
                Body::CheckoutDiscovered(CheckoutDiscovered {
                    node_id: node.into(),
                    checkout_id: format!("{node}-co"),
                    project_id: project.into(),
                    path: format!("/w/{node}"),
                }),
            ));
        }
        v.apply(&ev(
            "a",
            2,
            Body::AgentStarted(AgentStarted {
                node_id: "a".into(),
                agent_id: "agent-1".into(),
                kind: "claude-code".into(),
                project_id: "github.com/acme/p#a1b2".into(),
                account_id: ACCT.into(),
                ..Default::default()
            }),
        ));
        v
    }

    fn put(v: &mut View, node: &str, q: &QuotaRouteObserved) {
        crate::projection::quota_routes::apply(&mut v.quota_routes, node, 0, q);
    }

    fn settings(routes: &[&str]) -> ProjectQuotaSettings {
        ProjectQuotaSettings {
            project_id: "github.com/acme/p#a1b2".into(),
            share: true,
            routes: routes.iter().map(|r| (*r).to_string()).collect(),
            ..Default::default()
        }
    }

    /// On a and b, `ACCT` and another account are in team-max since `NOW - 2 h`; c's in solo.
    fn words(node: &str) -> Machine {
        let store = crate::store::SqliteStore::open_in_memory().unwrap();
        let group = if node == "c" { "solo" } else { "team-max" };
        for account in [ACCT, "acct-1111111111111111"] {
            crate::quota_words::record(
                &store,
                node,
                crate::quota_words::Word {
                    kind: "claude-code".into(),
                    account: account.into(),
                    group: Some(group.into()),
                    signed_at_ms: NOW - 7_200_000,
                },
                0,
            )
            .unwrap();
        }
        crate::quota_words::machine(&store, node).unwrap()
    }

    fn on(_: &str) -> Share {
        Share::On
    }

    #[test]
    fn freshness_is_judged_at_the_edges() {
        let r = |window: &str, level: &str, at: u64| reading("team-max", "run", window, level, at);
        assert_eq!(
            state(&r("five_hour", "low", NOW - READY_CAP_MS), NOW),
            State::Fresh
        );
        assert_eq!(
            state(&r("five_hour", "low", NOW - READY_CAP_MS - 1), NOW),
            State::Aged
        );
        // A window shorter than the cap: its own length.
        assert_eq!(
            state(&r("minutes:30", "ok", NOW - 1_800_000), NOW),
            State::Fresh
        );
        assert_eq!(
            state(&r("minutes:30", "ok", NOW - 1_800_001), NOW),
            State::Aged
        );
        // A reading from ahead of the hub's clock is just now.
        assert_eq!(
            state(&r("seven_day", "ok", NOW + 60_000), NOW),
            State::Fresh
        );
        // Exhausted while its reset has not passed, however old; reset after, whatever its level.
        assert_eq!(
            state(&r("seven_day", "exhausted", NOW - 86_400_000), NOW),
            State::Exhausted
        );
        let mut done = r("five_hour", "exhausted", NOW - 1);
        done.resets_at_ms = NOW;
        assert_eq!(state(&done, NOW), State::Reset);
        done.resets_at_ms = 0;
        assert_eq!(state(&done, NOW), State::Reset);
        for bad in [
            "",
            "minutes:0",
            "minutes:",
            "minutes:12345678",
            "minutes:-1",
            "hourly",
            "minutes:1e3",
        ] {
            assert_eq!(state(&r(bad, "ok", NOW), NOW), State::Invalid, "{bad}");
        }
        assert_eq!(window_ms("minutes:9999999"), Some(9_999_999 * 60_000));
    }

    #[test]
    fn a_project_sees_only_its_machines_allowed_routes_and_counted_readings() {
        let mut v = view();
        put(
            &mut v,
            "a",
            &reading("team-max", "run", "five_hour", "critical", NOW - 60_000),
        );
        put(
            &mut v,
            "b",
            &reading("team-max", "run", "seven_day", "ok", NOW - 60_000),
        );
        // Before the group words: not counted (Q3).
        put(
            &mut v,
            "b",
            &reading("team-max", "run", "five_hour", "ok", NOW - 3 * 3_600_000),
        );
        // Another project's machine.
        put(
            &mut v,
            "c",
            &reading("solo", "run", "five_hour", "ok", NOW - 60_000),
        );
        // A machine's own entry, mixed.
        put(
            &mut v,
            "a",
            &reading("", "mixed", "five_hour", "ok", NOW - 60_000),
        );
        let seen = project_rows(
            &v,
            "github.com/acme/p#a1b2",
            &settings(&["solo", "team-max"]),
            &words,
            &on,
            NOW,
        );
        let got: Vec<_> = seen
            .rows
            .iter()
            .map(|r| {
                (
                    r.node.as_str(),
                    r.route.as_str(),
                    r.window.as_str(),
                    r.state,
                    r.ready(),
                )
            })
            .collect();
        assert_eq!(
            got,
            [
                ("a", "team-max", "five_hour", State::Fresh, true),
                ("b", "team-max", "seven_day", State::Fresh, true),
            ]
        );
        assert_eq!(seen.never_observed, ["solo"]);
        assert!(seen.not_shared.is_empty());
        // The machine's own entry, once listed: shown, never ready.
        let seen = project_rows(
            &v,
            "github.com/acme/p#a1b2",
            &settings(&["a/claude-code"]),
            &words,
            &on,
            NOW,
        );
        assert_eq!(seen.rows.len(), 1);
        assert!(!seen.rows[0].grouped && !seen.rows[0].ready());
        // No routes listed: the groups the running agents' accounts map to (a's agent: team-max).
        let seen = project_rows(
            &v,
            "github.com/acme/p#a1b2",
            &settings(&[]),
            &words,
            &on,
            NOW,
        );
        assert!(seen.rows.iter().all(|r| r.route == "team-max") && seen.rows.len() == 2);
        assert!(seen.never_observed.is_empty());
        // Nothing reaches a project that did not turn it on.
        let off = ProjectQuotaSettings {
            share: false,
            ..settings(&["team-max"])
        };
        assert_eq!(
            project_rows(&v, "github.com/acme/p#a1b2", &off, &words, &on, NOW),
            ProjectRows::default()
        );
        // Nothing of the account or a percent comes out.
        let all = format!(
            "{:?}",
            project_rows(
                &v,
                "github.com/acme/p#a1b2",
                &settings(&["team-max"]),
                &words,
                &on,
                NOW
            )
        );
        assert!(!all.contains("acct-"), "{all}");
    }

    #[test]
    fn a_machine_whose_key_is_off_is_not_shared_and_a_cleared_group_counts_no_more() {
        let mut v = view();
        put(
            &mut v,
            "a",
            &reading("team-max", "run", "five_hour", "ok", NOW - 60_000),
        );
        put(
            &mut v,
            "b",
            &reading("team-max", "run", "five_hour", "exhausted", NOW - 60_000),
        );
        let b_off = |node: &str| {
            if node == "b" {
                Share::Off
            } else {
                Share::Unknown
            }
        };
        let seen = project_rows(
            &v,
            "github.com/acme/p#a1b2",
            &settings(&["team-max"]),
            &words,
            &b_off,
            NOW,
        );
        assert_eq!(seen.not_shared, ["b"]);
        assert_eq!(seen.rows.len(), 1);
        assert_eq!(seen.rows[0].node, "a", "an offline machine keeps its rows");
        // The owner clears b's accounts after the reading: b's exhausted reading no longer counts.
        let cleared = |node: &str| {
            let store = crate::store::SqliteStore::open_in_memory().unwrap();
            // The same words as `words` gives, recorded in this store first.
            for account in [ACCT, "acct-1111111111111111"] {
                crate::quota_words::record(
                    &store,
                    node,
                    crate::quota_words::Word {
                        kind: "claude-code".into(),
                        account: account.into(),
                        group: Some(if node == "c" { "solo" } else { "team-max" }.into()),
                        signed_at_ms: NOW - 7_200_000,
                    },
                    0,
                )
                .unwrap();
            }
            if node == "b" {
                for account in [ACCT, "acct-1111111111111111"] {
                    crate::quota_words::record(
                        &store,
                        node,
                        crate::quota_words::Word {
                            kind: "claude-code".into(),
                            account: account.into(),
                            group: None,
                            signed_at_ms: NOW - 30_000,
                        },
                        0,
                    )
                    .unwrap();
                }
            }
            crate::quota_words::machine(&store, node).unwrap()
        };
        let seen = project_rows(
            &v,
            "github.com/acme/p#a1b2",
            &settings(&["team-max"]),
            &cleared,
            &on,
            NOW,
        );
        assert_eq!(
            seen.rows
                .iter()
                .map(|r| r.node.as_str())
                .collect::<Vec<_>>(),
            ["a"]
        );
    }
}
