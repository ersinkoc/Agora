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
    /// No machine of the project has a reading of the route (never from [`state`]).
    NeverObserved,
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
    /// The routes the project may use (decision 6): its `quota.routes`, or the groups its running agents' accounts map to.
    pub allowed: Vec<String>,
    /// Routes with readings on the project's machines that its `quota.routes` does not list: named only, never with their state
    /// (decision 6: never advised; the advice excludes them as `route_not_allowed`).
    pub not_allowed: Vec<String>,
}

pub(crate) use agora_mesh::plan_limit::window_ms;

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
    let machines = project_machines(&view, project);
    let running = running_agents(&view, project);
    // A machine whose key is off is listed and nothing more: none of its rows, and none of the words the hub recorded for it decide a
    // route, an agent's route or the routes allowed (the machine cannot take a recorded word back).
    let mut kept_words = BTreeMap::new();
    for node in &machines {
        if share(node) == Share::Off {
            out.not_shared.push(node.clone());
        } else {
            kept_words.insert(node.as_str(), words(node));
        }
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
    let mut not_allowed = BTreeSet::new();
    for (node, machine_words) in &kept_words {
        for (key, q) in crate::projection::quota_routes::machine(&view.quota_routes, node) {
            let grouped = !key.route.is_empty();
            let route = if grouped {
                key.route.clone()
            } else {
                format!("{node}/{}", key.kind)
            };
            if grouped && !machine_words.counts(&key.kind, &key.route, q.observed_at_ms) {
                continue;
            }
            if !allowed.contains(&route) {
                not_allowed.insert(route);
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
    out.never_observed = allowed
        .iter()
        .filter(|r| !seen.contains(*r))
        .cloned()
        .collect();
    out.not_allowed = not_allowed.into_iter().collect();
    out.allowed = allowed.into_iter().collect();
    out
}

/// The project's machines (decision 2): those with a folder of it or one of its running agents, not forgotten.
pub(crate) fn project_machines(view: &View, project: &str) -> BTreeSet<String> {
    let view = view.shown();
    let mut machines: BTreeSet<String> = view
        .checkouts
        .values()
        .filter(|(_, p, _)| agora_core::fold_project_id(p) == project)
        .map(|(node, _, _)| node.clone())
        .collect();
    machines.extend(
        running_agents(&view, project)
            .into_iter()
            .map(|a| a.node_id.clone()),
    );
    machines
}

/// The project's running agents, not forgotten.
fn running_agents<'a>(view: &'a View, project: &str) -> Vec<&'a crate::projection::AgentView> {
    view.agents
        .values()
        .filter(|a| {
            a.running && !a.forgotten && agora_core::fold_project_id(&a.project_id) == project
        })
        .collect()
}

/// One route's state for one kind (decision 3): a group's members combined, or one machine's own entry, named by the reading it came
/// from.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct RouteState {
    pub route: String,
    pub kind: String,
    pub grouped: bool,
    /// The deciding reading: per window the newest across the route's machines (an older lower reading never clears a newer
    /// critical or exhausted one), then the worst window (a fresh `five_hour` never hides an exhausted `seven_day`).
    pub from: Row,
}

impl RouteState {
    /// A ready candidate's route: its deciding reading is ready, so every window is fresh and none is exhausted.
    pub(crate) fn ready(&self) -> bool {
        self.from.ready()
    }
}

/// How far a reading is from free capacity, the worst highest: exhausted, then a reading that cannot be judged or is too old, then a
/// reset not observed since (never free capacity, decision 3), then the fresh levels.
fn badness(r: &Row) -> u8 {
    match r.state {
        State::Exhausted => 7,
        State::Invalid | State::NeverObserved => 6,
        State::Aged => 5,
        State::Reset => 4,
        State::Fresh => match r.level.as_str() {
            "critical" => 3,
            "low" => 2,
            "ok" => 1,
            // A fresh reading's level is one of the three above (a 100 % one is exhausted); anything else counts as the worst.
            _ => 7,
        },
    }
}

/// The newest reading of each (route, kind, window) of `rows`, in that order.
fn newest(rows: &[Row]) -> BTreeMap<(&str, &str, &str), &Row> {
    let mut newest: BTreeMap<(&str, &str, &str), &Row> = BTreeMap::new();
    for r in rows {
        let key = (r.route.as_str(), r.kind.as_str(), r.window.as_str());
        // Two readings at one moment: the worse one decides.
        if newest.get(&key).is_none_or(|held| {
            (r.observed_at_ms, badness(r)) > (held.observed_at_ms, badness(held))
        }) {
            newest.insert(key, r);
        }
    }
    newest
}

/// Whether the plan of `kind` on `route` is spent for a flow's give (ADR-0169 decision 7, [`agora_mesh::plan_limit::spent`]): the newest
/// reading of any of its windows says so, however old. Each window by itself, not the deciding one of [`combine`] (t-15867): that one is
/// for the advice and ranks a reading too old to judge above a fresh `critical`, so a quiet weekly window would hide a five-hour one.
pub(crate) fn spent(rows: &[Row], route: &str, kind: &str, now_ms: u64) -> bool {
    newest(rows)
        .into_iter()
        .filter(|((r, k, _), _)| *r == route && *k == kind)
        .any(|((_, _, window), r)| {
            agora_mesh::plan_limit::spent(window, &r.level, r.resets_at_ms, now_ms)
        })
}

/// The routes of `rows`, each with its deciding reading, in (route, kind) order.
pub(crate) fn combine(rows: &[Row]) -> Vec<RouteState> {
    let mut worst: BTreeMap<(&str, &str), &Row> = BTreeMap::new();
    for ((route, kind, _), r) in newest(rows) {
        if worst
            .get(&(route, kind))
            .is_none_or(|held| badness(r) > badness(held))
        {
            worst.insert((route, kind), r);
        }
    }
    worst
        .into_iter()
        .map(|((route, kind), r)| RouteState {
            route: route.to_string(),
            kind: kind.to_string(),
            grouped: r.grouped,
            from: r.clone(),
        })
        .collect()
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

    fn row(node: &str, window: &str, level: &str, state: State, at: u64) -> Row {
        Row {
            node: node.into(),
            route: "team-max".into(),
            grouped: true,
            kind: "claude-code".into(),
            window: window.into(),
            attribution: "run".into(),
            source: "statusline".into(),
            level: level.into(),
            state,
            observed_at_ms: at,
            resets_at_ms: NOW + 3_600_000,
        }
    }

    #[test]
    fn a_group_takes_the_newest_reading_per_window_and_then_its_worst_window() {
        let one = |rows: &[Row]| {
            let routes = combine(rows);
            assert_eq!(routes.len(), 1, "{routes:?}");
            routes.into_iter().next().unwrap()
        };
        // a critical on a; an older ok on b never clears it.
        let critical = row("a", "five_hour", "critical", State::Fresh, 20);
        let older_ok = row("b", "five_hour", "ok", State::Fresh, 10);
        let r = one(&[older_ok.clone(), critical.clone()]);
        assert_eq!(
            (r.from.node.as_str(), r.from.level.as_str()),
            ("a", "critical")
        );
        assert!(r.ready(), "critical is ready, ranked last");
        // A newer, lower reading from any member does.
        let newer_ok = row("b", "five_hour", "ok", State::Fresh, 30);
        let r = one(&[critical.clone(), newer_ok.clone()]);
        assert_eq!((r.from.node.as_str(), r.from.level.as_str()), ("b", "ok"));
        // A fresh five_hour never hides an exhausted seven_day, nor an aged one.
        let exhausted = row("a", "seven_day", "exhausted", State::Exhausted, 5);
        let r = one(&[newer_ok.clone(), exhausted.clone()]);
        assert_eq!(
            (r.from.window.as_str(), r.from.state),
            ("seven_day", State::Exhausted)
        );
        assert!(!r.ready());
        let aged = row("b", "seven_day", "ok", State::Aged, 5);
        assert_eq!(one(&[newer_ok.clone(), aged]).from.state, State::Aged);
        // A reset seven_day not observed since is not free capacity either.
        let reset = row("b", "seven_day", "ok", State::Reset, 5);
        let r = one(&[newer_ok.clone(), reset]);
        assert_eq!(r.from.state, State::Reset);
        assert!(!r.ready());
        // Two readings at one moment: the worse decides, in either order.
        let tie_ok = row("b", "five_hour", "ok", State::Fresh, 20);
        assert_eq!(
            one(&[critical.clone(), tie_ok.clone()]).from.level,
            "critical"
        );
        assert_eq!(one(&[tie_ok, critical]).from.level, "critical");
        // Routes and kinds stay apart.
        let mut solo = newer_ok;
        solo.route = "solo".into();
        let mut codex = exhausted;
        codex.kind = "codex".into();
        let routes = combine(&[solo, codex]);
        assert_eq!(
            routes
                .iter()
                .map(|r| (r.route.as_str(), r.kind.as_str()))
                .collect::<Vec<_>>(),
            [("solo", "claude-code"), ("team-max", "codex")]
        );
    }

    #[test]
    fn a_route_not_listed_is_named_only_and_a_machine_that_does_not_share_decides_nothing() {
        let mut v = view();
        put(
            &mut v,
            "a",
            &reading("team-max", "run", "five_hour", "ok", NOW - 60_000),
        );
        // A route the project does not list: named, never shown with its state.
        let seen = project_rows(
            &v,
            "github.com/acme/p#a1b2",
            &settings(&["solo"]),
            &words,
            &on,
            NOW,
        );
        assert!(seen.rows.is_empty());
        assert_eq!(seen.not_allowed, ["team-max"]);
        assert_eq!(seen.never_observed, ["solo"]);
        // No routes listed and a's key off: a's recorded words no longer give its agent a route, so nothing is allowed.
        let a_off = |node: &str| if node == "a" { Share::Off } else { Share::On };
        let seen = project_rows(
            &v,
            "github.com/acme/p#a1b2",
            &settings(&[]),
            &words,
            &a_off,
            NOW,
        );
        assert_eq!(seen.not_shared, ["a"]);
        assert!(
            seen.rows.is_empty() && seen.never_observed.is_empty() && seen.not_allowed.is_empty()
        );
    }
}
