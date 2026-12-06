//! ADR-0156 slice 2 (t-2155): where one task could go (decision 7). Read only: it moves, starts, prompts and grants nothing, and it is
//! recomputed at each call from the hub's view, the project's rows ([`crate::quota_view::project_rows`]) and the owner's group words.
//!
//! Each candidate is a running agent of the project, or an allowed route marked `would start` on one of the project's sharing machines
//! (the owner could start the kind there; decision 6): a group on each machine whose words map a kind to it, a machine's own entry
//! (`node/kind`) on that machine. Each carries its place from the task's holder (same checkout, same machine,
//! another machine), whether its kind and role match what was asked, whether the asking side may give it the task, and its route's
//! plan state.
//! - **Ranked**, best first, only the ready ones (decision 4): the same checkout as the holder first (uncommitted work does not cross
//!   machines), then within each, grouped routes before coupling unknown (decision 3), then the level (`ok`, `low`, `critical`: note
//!   7), then the fresher reading (agora-ac's F1: decision 7's order). A `mixed` reading is never ready: listed as `unknown`.
//! - **Listed** apart, not ranked, with their reason: `reset`, `unknown` and `exhausted` routes, and `same_group_exhausted` for one in
//!   the exhausted group of the holder.
//! - **Excluded**, with their reason: `route_not_allowed` (named only, never with its state), `no_machine` (an allowed route no sharing
//!   machine of the project can start), `no_access` (the asking side may not give it the task).

use std::collections::{BTreeMap, BTreeSet};

use crate::projection::{AgentView, View};
use crate::quota_view::{ProjectRows, RouteState, Share, State};
use crate::quota_words::Machine;

/// What is asked.
pub(crate) struct Ask<'a> {
    /// The project, folded (ADR-0115).
    pub project: &'a str,
    /// The board's writer for a node-local board, empty for the shared board.
    pub board_node: &'a str,
    pub task_id: &'a str,
    /// The kind asked for; empty: any.
    pub kind: &'a str,
    /// The ADR-0155 role asked for (`TeamRole`); 0: any.
    pub role: i32,
}

/// One place the task could go.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Candidate {
    /// A running agent's hub-wide key; empty for a `would start` route.
    pub agent_id: String,
    pub node_id: String,
    pub kind: String,
    /// Its ADR-0155 role on the task's board (`TeamRole`), 0 when none.
    pub role: i32,
    pub route: String,
    /// `same_checkout`, `same_machine` or `other_machine` from the holder; empty for a task nobody holds.
    pub place: &'static str,
    pub kind_matches: bool,
    pub role_matches: bool,
    /// `ok`, or why the asking side may not give it the task; `owner_start` for a `would start` route.
    pub give: String,
    /// The route's plan state; `None` for an excluded one (a route not allowed is never shown with its state).
    pub plan: Option<RouteState>,
    /// Why it is listed or excluded; empty when ranked.
    pub reason: &'static str,
}

/// The advice for one task.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct Advice {
    pub ranked: Vec<Candidate>,
    pub listed: Vec<Candidate>,
    pub excluded: Vec<Candidate>,
    /// The paths the task's holder still leases, with their expiry.
    pub holder_leases: Vec<(String, u64)>,
    /// Who holds the task (`<node>/<agent>`), and its route's plan when its machine shares (agora-ac's S1).
    pub holder: Option<String>,
    pub holder_plan: Option<RouteState>,
}

/// The task's holder (`<node>/<agent>`), or `None` when the task is open; `Err` when the board has no such task.
fn holder(view: &View, ask: &Ask) -> Result<Option<String>, ()> {
    let owner = if ask.board_node.is_empty() {
        view.tasks
            .get(&format!("{}/{}", ask.project, ask.task_id))
            .map(|t| t.owner.clone())
    } else {
        view.local_boards
            .get(&(ask.board_node.to_string(), ask.project.to_string()))
            .and_then(|b| b.tasks.get(ask.task_id))
            .map(|row| row.claimed_by_agent_id.clone())
    };
    owner.map(|o| (!o.is_empty()).then_some(o)).ok_or(())
}

/// The checkout an agent works in, when the hub knows it.
fn checkout_of(view: &View, agent: &AgentView) -> Option<String> {
    view.worktrees
        .get(&agent.worktree_id)
        .map(|w| w.checkout_id.clone())
}

/// The route an agent's account maps to on a sharing machine: its owner group, or the machine's own entry for an agent the words name
/// no group for. `None` when the machine does not share.
fn route_of(words: &BTreeMap<String, Machine>, agent: &AgentView) -> Option<String> {
    let machine = words.get(&agent.node_id)?;
    Some(
        machine
            .group_of(&agent.kind, &agent.account_id)
            .map_or_else(
                || format!("{}/{}", agent.node_id, agent.kind),
                str::to_string,
            ),
    )
}

fn level_rank(state: &RouteState) -> u8 {
    match state.from.level.as_str() {
        "ok" => 0,
        "low" => 1,
        _ => 2,
    }
}

/// The advice for `ask`; `None` when the board has no such task. `rows` is the project's ([`crate::quota_view::project_rows`], made
/// with the same `words` and `share`); `give` says whether the asking side may give a running agent the task.
pub(crate) fn advise(
    view: &View,
    ask: &Ask,
    rows: &ProjectRows,
    words: &dyn Fn(&str) -> Machine,
    share: &dyn Fn(&str) -> Share,
    give: &dyn Fn(&AgentView) -> String,
) -> Option<Advice> {
    let view = view.shown();
    let holder_key = holder(&view, ask).ok()?;
    // Only the project's sharing machines' words say anything (a machine whose key is off cannot take a recorded word back).
    let words: BTreeMap<String, Machine> = crate::quota_view::project_machines(&view, ask.project)
        .into_iter()
        .filter(|node| share(node) != Share::Off)
        .map(|node| {
            let kept = words(&node);
            (node, kept)
        })
        .collect();
    let words = &words;
    let allowed: BTreeSet<String> = rows.allowed.iter().cloned().collect();
    let allowed = &allowed;
    let holder = holder_key.as_ref().and_then(|k| view.agents.get(k));
    let holder_checkout = holder.and_then(|h| checkout_of(&view, h));
    let routes: BTreeMap<(String, String), RouteState> = crate::quota_view::combine(&rows.rows)
        .into_iter()
        .map(|r| ((r.route.clone(), r.kind.clone()), r))
        .collect();
    let holder_route = holder.and_then(|h| route_of(words, h).map(|r| (r, h.kind.clone())));
    let holder_exhausted = holder_route
        .as_ref()
        .and_then(|k| routes.get(k))
        .is_some_and(|r| r.from.state == State::Exhausted);
    let team = view
        .teams
        .get(&(ask.board_node.to_string(), ask.project.to_string()))
        .cloned();
    let place = |node: &str, checkout: Option<&str>| -> &'static str {
        match holder {
            None => "",
            Some(_) if checkout.is_some() && checkout == holder_checkout.as_deref() => {
                "same_checkout"
            }
            Some(h) if h.node_id == node => "same_machine",
            Some(_) => "other_machine",
        }
    };
    let mut advice = Advice::default();
    let sort = |c: Candidate, advice: &mut Advice| {
        let Some(plan) = &c.plan else {
            advice.excluded.push(c);
            return;
        };
        if c.give != "ok" && c.give != "owner_start" {
            advice.excluded.push(Candidate {
                reason: "no_access",
                ..c
            });
            return;
        }
        if plan.ready() {
            advice.ranked.push(c);
            return;
        }
        let same_group = holder_exhausted
            && holder_route
                .as_ref()
                .is_some_and(|(r, k)| *r == plan.route && *k == plan.kind);
        let reason = match plan.from.state {
            State::Exhausted if same_group => "same_group_exhausted",
            State::Exhausted => "exhausted",
            State::Reset => "reset",
            // Fresh but not ready: a `mixed` reading, coupling unknown.
            State::Fresh | State::Aged | State::Invalid | State::NeverObserved => "unknown",
        };
        advice.listed.push(Candidate { reason, ..c });
    };
    let plan_of = |route: &str, kind: &str| -> Option<RouteState> {
        routes.get(&(route.to_string(), kind.to_string())).cloned()
    };
    // Running agents of the project, the holder aside.
    for (key, a) in view.agents.iter().filter(|(k, a)| {
        a.running
            && !a.forgotten
            && agora_core::fold_project_id(&a.project_id) == ask.project
            && Some(k.as_str()) != holder_key.as_deref()
    }) {
        let role = team
            .as_ref()
            .and_then(|t| {
                let local = key.split_once('/').map_or(key.as_str(), |(_, l)| l);
                t.member_of(&a.node_id, local, a.first_run, a.run_id)
            })
            .unwrap_or(0);
        let base = Candidate {
            agent_id: key.clone(),
            node_id: a.node_id.clone(),
            kind: a.kind.clone(),
            role,
            route: String::new(),
            place: place(&a.node_id, checkout_of(&view, a).as_deref()),
            kind_matches: ask.kind.is_empty() || ask.kind == a.kind,
            role_matches: ask.role == 0 || ask.role == role,
            give: give(a),
            plan: None,
            reason: "",
        };
        let Some(route) = route_of(words, a) else {
            // Its machine does not share: nothing is known of its plan, and nothing is said of its route.
            advice.excluded.push(Candidate {
                reason: "not_shared",
                ..base
            });
            continue;
        };
        if !allowed.contains(&route) {
            advice.excluded.push(Candidate {
                route,
                reason: "route_not_allowed",
                ..base
            });
            continue;
        }
        let plan = plan_of(&route, &a.kind).or_else(|| Some(never_observed(&route, &a.kind)));
        sort(
            Candidate {
                route,
                plan,
                ..base
            },
            &mut advice,
        );
    }
    // Allowed routes the owner could start a kind on, on the project's sharing machines: a group where a machine's words map the kind
    // to it, and a machine's own entry (`node/kind`) on that machine, as the view's `would_start_on` says (t-3290).
    let mut startable = BTreeSet::new();
    for (node, machine) in words {
        for (kind, group) in machine.groups() {
            if allowed.contains(group) {
                startable.insert((group.to_string(), kind.to_string(), node.clone()));
            }
        }
    }
    for route in allowed {
        if let Some((node, kind)) = route.split_once('/') {
            if words.contains_key(node) {
                startable.insert((route.clone(), kind.to_string(), node.to_string()));
            }
        }
    }
    for (route, kind, node) in &startable {
        let plan = plan_of(route, kind).or_else(|| Some(never_observed(route, kind)));
        sort(
            Candidate {
                agent_id: String::new(),
                node_id: node.clone(),
                kind: kind.clone(),
                role: 0,
                route: route.clone(),
                place: place(node, None),
                kind_matches: ask.kind.is_empty() || ask.kind == kind,
                role_matches: ask.role == 0,
                give: "owner_start".to_string(),
                plan,
                reason: "",
            },
            &mut advice,
        );
    }
    // An allowed route no sharing machine of the project can start: a group no machine maps, or a machine's own entry whose machine
    // is not one of them.
    for route in allowed {
        if !startable.iter().any(|(r, _, _)| r == route) {
            advice.excluded.push(Candidate {
                agent_id: String::new(),
                node_id: String::new(),
                kind: String::new(),
                role: 0,
                route: route.clone(),
                place: "",
                kind_matches: false,
                role_matches: false,
                give: String::new(),
                plan: None,
                reason: "no_machine",
            });
        }
    }
    advice.ranked.sort_by(|a, b| {
        let key = |c: &Candidate| {
            let plan = c.plan.as_ref();
            (
                c.place != "same_checkout",
                !plan.is_some_and(|p| p.grouped),
                plan.map_or(3, level_rank),
                std::cmp::Reverse(plan.map_or(0, |p| p.from.observed_at_ms)),
                c.agent_id.is_empty(),
                c.node_id.clone(),
                c.agent_id.clone(),
            )
        };
        key(a).cmp(&key(b))
    });
    advice.holder_plan = holder_route.as_ref().map(|(route, kind)| {
        routes
            .get(&(route.clone(), kind.clone()))
            .cloned()
            .unwrap_or_else(|| never_observed(route, kind))
    });
    advice.holder.clone_from(&holder_key);
    if let Some(h) = &holder_key {
        advice.holder_leases = view
            .leases
            .values()
            .filter(|(agent, _, _)| agent == h)
            .map(|(_, path, expires)| (path.clone(), *expires))
            .collect();
    }
    Some(advice)
}

/// A route no machine of the project has a reading of (`unknown`, `never_observed`).
fn never_observed(route: &str, kind: &str) -> RouteState {
    RouteState {
        route: route.to_string(),
        kind: kind.to_string(),
        grouped: agora_protocol::quota_share::is_group_name(route),
        from: crate::quota_view::Row {
            node: String::new(),
            route: route.to_string(),
            grouped: agora_protocol::quota_share::is_group_name(route),
            kind: kind.to_string(),
            window: String::new(),
            attribution: String::new(),
            source: String::new(),
            level: String::new(),
            state: State::NeverObserved,
            observed_at_ms: 0,
            resets_at_ms: 0,
        },
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;
    use agora_protocol::v1::event::Body;
    use agora_protocol::v1::{
        AgentStarted, CheckoutDiscovered, Event, LeaseGranted, ProjectQuotaSettings,
        QuotaRouteObserved, TaskChanged, WorktreeCreated,
    };

    const NOW: u64 = 1_800_000_000_000;
    const P: &str = "github.com/acme/p#a1b2";
    const ACCT: &str = "acct-0123456789abcdef";
    const ACCT2: &str = "acct-1111111111111111";

    fn ev(producer: &str, seq: u64, body: Body) -> Event {
        Event {
            producer_id: producer.into(),
            seq,
            at_ms: 0,
            body: Some(body),
        }
    }

    fn agent(node: &str, id: &str, account: &str) -> Event {
        ev(
            node,
            10,
            Body::AgentStarted(AgentStarted {
                node_id: node.into(),
                agent_id: id.into(),
                kind: "claude-code".into(),
                project_id: P.into(),
                worktree_id: "wt".into(),
                account_id: account.into(),
                ..Default::default()
            }),
        )
    }

    /// Machines a, b, c hold P; a's agent-1 holds t-1 and leases src/a.rs; agent-2 works in the same checkout; b's agent-3 and c's
    /// agent-4 elsewhere.
    fn view() -> View {
        let mut v = View::default();
        for node in ["a", "b", "c"] {
            v.apply(&ev(
                node,
                1,
                Body::CheckoutDiscovered(CheckoutDiscovered {
                    node_id: node.into(),
                    checkout_id: "co".into(),
                    project_id: P.into(),
                    path: "/w".into(),
                }),
            ));
            v.apply(&ev(
                node,
                2,
                Body::WorktreeCreated(WorktreeCreated {
                    worktree_id: "wt".into(),
                    checkout_id: "co".into(),
                    path: "/w".into(),
                    ..Default::default()
                }),
            ));
        }
        v.apply(&agent("a", "agent-1", ACCT));
        v.apply(&agent("a", "agent-2", ACCT2));
        v.apply(&agent("b", "agent-3", ACCT));
        v.apply(&agent("c", "agent-4", ACCT));
        v.apply(&ev(
            "hub",
            1,
            Body::TaskChanged(TaskChanged {
                project_id: P.into(),
                task_id: "t-1".into(),
                title: "t".into(),
                claimed_by_agent_id: "a/agent-1".into(),
                ..Default::default()
            }),
        ));
        v.apply(&ev(
            "hub",
            2,
            Body::LeaseGranted(LeaseGranted {
                agent_id: "a/agent-1".into(),
                path: "src/a.rs".into(),
                expires_at_ms: 99,
            }),
        ));
        v
    }

    fn reading(v: &mut View, node: &str, route: &str, level: &str) {
        let q = QuotaRouteObserved {
            route: route.into(),
            kind: "claude-code".into(),
            window: "five_hour".into(),
            level: level.into(),
            resets_at_ms: NOW + 3_600_000,
            observed_at_ms: NOW - 60_000,
            attribution: "run".into(),
            source: "statusline".into(),
            ..Default::default()
        };
        crate::projection::quota_routes::apply(&mut v.quota_routes, node, 0, &q);
    }

    fn words(node: &str) -> Machine {
        let store = crate::store::SqliteStore::open_in_memory().unwrap();
        let mapped: &[(&str, &str)] = match node {
            "a" => &[(ACCT, "team-max"), (ACCT2, "team-max")],
            "b" => &[(ACCT, "team-max")],
            _ => &[(ACCT, "solo")],
        };
        for (account, group) in mapped {
            crate::quota_words::record(
                &store,
                node,
                crate::quota_words::Word {
                    kind: "claude-code".into(),
                    account: (*account).into(),
                    group: Some((*group).into()),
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

    fn ok(_: &AgentView) -> String {
        "ok".into()
    }

    fn ask<'a>(task: &'a str, kind: &'a str) -> Ask<'a> {
        Ask {
            project: P,
            board_node: "",
            task_id: task,
            kind,
            role: 0,
        }
    }

    fn advice(
        v: &View,
        routes: &[&str],
        ask: &Ask,
        give: &dyn Fn(&AgentView) -> String,
    ) -> Option<Advice> {
        let settings = ProjectQuotaSettings {
            project_id: P.into(),
            share: true,
            routes: routes.iter().map(|r| (*r).to_string()).collect(),
            ..Default::default()
        };
        let rows = crate::quota_view::project_rows(v, P, &settings, &words, &on, NOW);
        advise(v, ask, &rows, &words, &on, give)
    }

    fn names(c: &[Candidate]) -> Vec<String> {
        c.iter()
            .map(|c| {
                let who = if c.agent_id.is_empty() {
                    format!("start@{}", c.node_id)
                } else {
                    c.agent_id.clone()
                };
                if c.reason.is_empty() {
                    who
                } else {
                    format!("{who}:{}", c.reason)
                }
            })
            .collect()
    }

    #[test]
    fn ready_candidates_are_ranked_by_checkout_then_level_and_the_holders_leases_are_shown() {
        let mut v = view();
        reading(&mut v, "a", "team-max", "critical");
        reading(&mut v, "c", "solo", "ok");
        let got = advice(&v, &["solo", "team-max"], &ask("t-1", ""), &ok).unwrap();
        assert_eq!(
            names(&got.ranked),
            [
                "a/agent-2",
                "c/agent-4",
                "start@c",
                "b/agent-3",
                "start@a",
                "start@b"
            ]
        );
        assert_eq!(got.ranked[0].place, "same_checkout");
        assert_eq!(got.ranked[1].place, "other_machine");
        assert_eq!(got.ranked[4].place, "same_machine");
        assert_eq!(got.ranked[2].give, "owner_start");
        assert!(got.listed.is_empty() && got.excluded.is_empty());
        assert_eq!(got.holder_leases, [("src/a.rs".to_string(), 99)]);
        assert_eq!(got.holder.as_deref(), Some("a/agent-1"));
        let plan = got.holder_plan.as_ref().unwrap();
        assert_eq!(
            (plan.route.as_str(), plan.from.level.as_str()),
            ("team-max", "critical")
        );
        // The kind asked for is matched, never a filter.
        let codex = advice(&v, &["solo", "team-max"], &ask("t-1", "codex"), &ok).unwrap();
        assert_eq!(codex.ranked.len(), 6);
        assert!(codex.ranked.iter().all(|c| !c.kind_matches));
        // No such task: no advice.
        assert!(advice(&v, &["solo"], &ask("t-9", ""), &ok).is_none());
    }

    #[test]
    fn an_exhausted_holder_group_is_listed_apart_and_exclusions_name_their_reason() {
        let mut v = view();
        reading(&mut v, "b", "team-max", "exhausted");
        reading(&mut v, "c", "solo", "ok");
        let got = advice(
            &v,
            &["other-group", "solo", "team-max"],
            &ask("t-1", ""),
            &ok,
        )
        .unwrap();
        assert_eq!(names(&got.ranked), ["c/agent-4", "start@c"]);
        assert_eq!(
            names(&got.listed),
            [
                "a/agent-2:same_group_exhausted",
                "b/agent-3:same_group_exhausted",
                "start@a:same_group_exhausted",
                "start@b:same_group_exhausted"
            ]
        );
        assert_eq!(names(&got.excluded), ["start@:no_machine"]);
        assert_eq!(got.excluded[0].route, "other-group");
        // A route the project does not list is named, never shown with its state; one the asking side may not give to is excluded.
        let no_c = |a: &AgentView| {
            if a.node_id == "c" {
                "no_grant".to_string()
            } else {
                "ok".to_string()
            }
        };
        let got = advice(&v, &["solo"], &ask("t-1", ""), &no_c).unwrap();
        assert_eq!(names(&got.ranked), ["start@c"]);
        assert_eq!(
            names(&got.excluded),
            [
                "a/agent-2:route_not_allowed",
                "b/agent-3:route_not_allowed",
                "c/agent-4:no_access"
            ]
        );
        assert!(got.excluded[0].plan.is_none() && got.excluded[0].route == "team-max");
        assert_eq!(got.excluded[2].give, "no_grant");
    }

    #[test]
    fn the_same_checkout_ranks_first_even_uncoupled_and_a_mixed_reading_is_never_ranked() {
        let mut v = view();
        reading(&mut v, "c", "solo", "ok");
        // a's agent-2 runs on an account with no group: its route is a's own entry, from a default-login reading (coupling unknown).
        let own = QuotaRouteObserved {
            route: String::new(),
            kind: "claude-code".into(),
            window: "five_hour".into(),
            level: "ok".into(),
            resets_at_ms: NOW + 3_600_000,
            observed_at_ms: NOW - 60_000,
            attribution: "default_login".into(),
            source: "file".into(),
            ..Default::default()
        };
        crate::projection::quota_routes::apply(&mut v.quota_routes, "a", 0, &own);
        // b's agent-3 too, but b's reading is mixed.
        let mixed = QuotaRouteObserved {
            attribution: "mixed".into(),
            ..own
        };
        crate::projection::quota_routes::apply(&mut v.quota_routes, "b", 0, &mixed);
        let unmapped = |node: &str| {
            let store = crate::store::SqliteStore::open_in_memory().unwrap();
            let group = if node == "c" { "solo" } else { "team-max" };
            // Only the holder's account (ACCT) has a group on a; nothing on b.
            if node != "b" {
                crate::quota_words::record(
                    &store,
                    node,
                    crate::quota_words::Word {
                        kind: "claude-code".into(),
                        account: ACCT.into(),
                        group: Some(group.into()),
                        signed_at_ms: NOW - 7_200_000,
                    },
                    0,
                )
                .unwrap();
            }
            crate::quota_words::machine(&store, node).unwrap()
        };
        let settings = ProjectQuotaSettings {
            project_id: P.into(),
            share: true,
            routes: vec![
                "a/claude-code".into(),
                "b/claude-code".into(),
                "solo".into(),
            ],
            ..Default::default()
        };
        let rows = crate::quota_view::project_rows(&v, P, &settings, &unmapped, &on, NOW);
        let got = advise(&v, &ask("t-1", ""), &rows, &unmapped, &on, &ok).unwrap();
        // An allowed machine's own entry is a `would start` on that machine too (t-3290): a's, from a reading tied to its default login,
        // is ranked after the known group; b's, mixed, is listed with b's agent.
        assert_eq!(
            names(&got.ranked),
            ["a/agent-2", "c/agent-4", "start@c", "start@a"]
        );
        assert!(!got.ranked[0].plan.as_ref().unwrap().grouped);
        assert_eq!(
            (got.ranked[3].route.as_str(), got.ranked[3].kind.as_str()),
            ("a/claude-code", "claude-code")
        );
        assert_eq!(got.ranked[3].give, "owner_start");
        assert_eq!(names(&got.listed), ["b/agent-3:unknown", "start@b:unknown"]);
        assert!(got.excluded.is_empty());
    }

    #[test]
    fn an_allowed_machines_own_entry_would_start_only_on_a_sharing_machine_of_the_project() {
        let v = view();
        // Unseen own entries: a's is a `would start` on a, listed as unknown (never observed); d is no machine of the project and
        // b's key is off, so theirs are excluded as no machine can start them. A kind asked for is matched, never a filter.
        let b_off = |node: &str| if node == "b" { Share::Off } else { Share::On };
        let settings = ProjectQuotaSettings {
            project_id: P.into(),
            share: true,
            routes: vec![
                "a/codex".into(),
                "b/claude-code".into(),
                "d/claude-code".into(),
                "solo".into(),
            ],
            ..Default::default()
        };
        let rows = crate::quota_view::project_rows(&v, P, &settings, &words, &b_off, NOW);
        let got = advise(&v, &ask("t-1", "claude-code"), &rows, &words, &b_off, &ok).unwrap();
        assert_eq!(
            names(&got.listed),
            ["c/agent-4:unknown", "start@a:unknown", "start@c:unknown"]
        );
        let a = &got.listed[1];
        assert_eq!(
            (a.route.as_str(), a.kind.as_str(), a.kind_matches),
            ("a/codex", "codex", false)
        );
        assert_eq!(a.plan.as_ref().unwrap().from.state, State::NeverObserved);
        assert!(!a.plan.as_ref().unwrap().grouped);
        let excluded: Vec<(String, &str)> = got
            .excluded
            .iter()
            .map(|c| (names(std::slice::from_ref(c))[0].clone(), c.route.as_str()))
            .collect();
        assert!(
            excluded.contains(&("start@:no_machine".into(), "b/claude-code")),
            "{excluded:?}"
        );
        assert!(
            excluded.contains(&("start@:no_machine".into(), "d/claude-code")),
            "{excluded:?}"
        );
        assert!(got.ranked.is_empty());
    }
}
