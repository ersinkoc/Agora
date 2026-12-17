//! ADR-0156 slice 2 (t-2155): what the hub answers for a project's plan limits, a task's route advice and the owner's group words, from
//! its view, the project's settings and the words it recorded ([`crate::quota_view`], [`crate::route_advice`], [`crate::quota_words`]).
//! Nothing is kept per project: each answer is recomputed when it is asked for.

use std::collections::{BTreeMap, BTreeSet};

use agora_protocol::v1::{
    HeldLease, ProjectQuotaView, QuotaGroupWord, QuotaGroups, QuotaLiveAgent, QuotaRouteAllowed,
    QuotaRouteState, RouteCandidate, TaskRouteAdvice, TaskRouteAdviceGet,
};
use agora_protocol::{Error, ErrorCode};

use super::*;
use crate::projection::AgentView;
use crate::quota_view::{ProjectRows, RouteState, Share, State};
use crate::quota_words::Machine;

fn invalid(field: &str) -> Error {
    Error::new(ErrorCode::ProtocolInvalidMessage).with("field", field)
}

fn internal(incident: &'static str) -> impl Fn(StoreError) -> Error {
    move |_| Error::new(ErrorCode::Internal).with("incident_id", incident)
}

/// The project id as the settings and the view key it (folded); `None` for one no project has.
fn project_of(id: &str) -> Option<String> {
    (!id.is_empty() && id.len() <= 256 && !id.chars().any(char::is_control))
        .then(|| agora_core::fold_project_id(id).into_owned())
}

/// A route state as the protocol carries it.
fn wire_state(r: &RouteState) -> QuotaRouteState {
    let from = &r.from;
    let (state, reason) = match from.state {
        State::Fresh => ("fresh", ""),
        State::Exhausted => ("exhausted", ""),
        State::Reset => ("reset", ""),
        State::Aged => ("unknown", "aged"),
        State::Invalid => ("unknown", "invalid"),
        State::NeverObserved => ("unknown", "never_observed"),
    };
    QuotaRouteState {
        route: r.route.clone(),
        kind: r.kind.clone(),
        grouped: r.grouped,
        state: state.to_string(),
        level: if from.state == State::Fresh {
            from.level.clone()
        } else {
            String::new()
        },
        reason: reason.to_string(),
        node_id: from.node.clone(),
        window: from.window.clone(),
        observed_at_ms: from.observed_at_ms,
        resets_at_ms: from.resets_at_ms,
        attribution: from.attribution.clone(),
        source: from.source.clone(),
        ready: r.ready(),
    }
}

impl Hub {
    /// Whether `node` lets its readings into project views now: its current link agreed `usage.quota_routes.v1` (the machine offers
    /// it only while its own `quota.share_to_projects` is on); `Unknown` while it is not connected.
    pub(crate) fn quota_share_of(&self, node: &str) -> Share {
        let router = self.router();
        if !router.is_connected(node) {
            Share::Unknown
        } else if router.has_capability(node, agora_protocol::handshake::QUOTA_ROUTES_V1) {
            Share::On
        } else {
            Share::Off
        }
    }

    /// The words the hub recorded for `node`; none when its row does not read.
    pub(super) fn quota_words_of(&self, node: &str) -> Machine {
        crate::quota_words::machine(self.store(), node).unwrap_or_default()
    }

    /// The project's settings, its rows and the hub's view, for one read.
    fn quota_read(
        &self,
        project: &str,
        now_ms: u64,
    ) -> Result<(View, agora_protocol::v1::ProjectQuotaSettings, ProjectRows), Error> {
        let settings = crate::project_quota::settings(self.store(), project)
            .map_err(internal("quota_view.settings"))?;
        let (view, _) = self.view();
        let words = |node: &str| self.quota_words_of(node);
        let share = |node: &str| self.quota_share_of(node);
        let rows =
            crate::quota_view::project_rows(&view, project, &settings, &words, &share, now_ms);
        Ok((view, settings, rows))
    }

    /// Decision 7's three lists for one project (`ProjectQuotaView`). `give` says whether the asking side may give a running agent a
    /// task (`ok`, or why not); `visible` whether it may see an agent at all (`<node>/<agent>`, project), as its snapshot would show it:
    /// decision 11 widens a scoped window only for the plan routes of decision 2, never for agents or leases on its other machines
    /// (agora-ac's F1).
    pub(crate) fn project_quota_view(
        &self,
        project_id: &str,
        give: &dyn Fn(&AgentView) -> String,
        visible: &dyn Fn(&str, &str) -> bool,
        now_ms: u64,
    ) -> Result<ProjectQuotaView, Error> {
        let project = project_of(project_id).ok_or_else(|| invalid("project_id"))?;
        let (view, settings, rows) = self.quota_read(&project, now_ms)?;
        let mut out = ProjectQuotaView {
            project_id: project.clone(),
            share: settings.share,
            now_ms,
            ..Default::default()
        };
        if !settings.share {
            return Ok(out);
        }
        // The sharing machines' words: what says which kind a group is of, where it could start, and an agent's route.
        let words: BTreeMap<String, Machine> = crate::quota_view::project_machines(&view, &project)
            .into_iter()
            .filter(|node| self.quota_share_of(node) != Share::Off)
            .map(|node| {
                let kept = self.quota_words_of(&node);
                (node, kept)
            })
            .collect();
        let mut kinds_of: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();
        let mut starts: BTreeMap<(String, String), BTreeSet<String>> = BTreeMap::new();
        for (node, machine) in &words {
            for (kind, group) in machine.groups() {
                kinds_of
                    .entry(group.to_string())
                    .or_default()
                    .insert(kind.to_string());
                starts
                    .entry((group.to_string(), kind.to_string()))
                    .or_default()
                    .insert(node.clone());
            }
        }
        out.routes = crate::quota_view::combine(&rows.rows)
            .iter()
            .map(wire_state)
            .collect();
        for route in &rows.never_observed {
            let kinds = kinds_of.get(route).cloned().unwrap_or_else(|| {
                // A machine's own entry names its kind; a group no sharing machine maps names none.
                route
                    .split_once('/')
                    .map(|(_, kind)| BTreeSet::from([kind.to_string()]))
                    .unwrap_or_else(|| BTreeSet::from([String::new()]))
            });
            for kind in kinds {
                out.routes.push(QuotaRouteState {
                    route: route.clone(),
                    kind,
                    grouped: agora_protocol::quota_share::is_group_name(route),
                    state: "unknown".into(),
                    reason: "never_observed".into(),
                    ..Default::default()
                });
            }
        }
        out.not_shared = rows.not_shared.clone();
        for route in &rows.allowed {
            match route.split_once('/') {
                Some((node, kind)) => out.allowed.push(QuotaRouteAllowed {
                    route: route.clone(),
                    kind: kind.to_string(),
                    would_start_on: if words.contains_key(node) {
                        vec![node.to_string()]
                    } else {
                        Vec::new()
                    },
                }),
                None => {
                    let kinds = kinds_of.get(route).cloned().unwrap_or_default();
                    if kinds.is_empty() {
                        out.allowed.push(QuotaRouteAllowed {
                            route: route.clone(),
                            ..Default::default()
                        });
                    }
                    for kind in kinds {
                        out.allowed.push(QuotaRouteAllowed {
                            route: route.clone(),
                            would_start_on: starts
                                .get(&(route.clone(), kind.clone()))
                                .map(|n| n.iter().cloned().collect())
                                .unwrap_or_default(),
                            kind,
                        });
                    }
                }
            }
        }
        let shown = view.shown();
        for (key, a) in shown.agents.iter().filter(|(key, a)| {
            a.running
                && !a.forgotten
                && agora_core::fold_project_id(&a.project_id) == project
                && visible(key, &project)
        }) {
            let route = words.get(&a.node_id).map(|m| {
                m.group_of(&a.kind, &a.account_id)
                    .map_or_else(|| format!("{}/{}", a.node_id, a.kind), str::to_string)
            });
            let local = key.split_once('/').map_or(key.as_str(), |(_, l)| l);
            let role = shown
                .teams
                .iter()
                .filter(|((_, p), _)| *p == project)
                .find_map(|(_, team)| team.member_of(&a.node_id, local, a.first_run, a.run_id))
                .unwrap_or(0);
            out.agents.push(QuotaLiveAgent {
                agent_id: key.clone(),
                node_id: a.node_id.clone(),
                kind: a.kind.clone(),
                role,
                worktree_id: a.worktree_id.clone(),
                state: a.state as i32,
                route: route.unwrap_or_default(),
                give: give(a),
            });
        }
        Ok(out)
    }

    /// Decision 7's advice for one task (`TaskRouteAdvice`); `task.not_found` when the board has no such task. `give` and `visible` as
    /// for [`Self::project_quota_view`]: an agent the asking side may not see is left out, and so are the holder, its plan and its
    /// leases when the holder is one.
    pub(crate) fn task_route_advice(
        &self,
        get: &TaskRouteAdviceGet,
        give: &dyn Fn(&AgentView) -> String,
        visible: &dyn Fn(&str, &str) -> bool,
        now_ms: u64,
    ) -> Result<TaskRouteAdvice, Error> {
        let project = project_of(&get.project_id).ok_or_else(|| invalid("project_id"))?;
        if get.task_id.is_empty()
            || get.task_id.len() > 256
            || get.task_id.chars().any(char::is_control)
        {
            return Err(invalid("task_id"));
        }
        let (view, settings, rows) = self.quota_read(&project, now_ms)?;
        let mut out = TaskRouteAdvice {
            project_id: project.clone(),
            board_node_id: get.board_node_id.clone(),
            task_id: get.task_id.clone(),
            share: settings.share,
            now_ms,
            ..Default::default()
        };
        if !settings.share {
            return Ok(out);
        }
        let ask = crate::route_advice::Ask {
            project: &project,
            board_node: &get.board_node_id,
            task_id: &get.task_id,
            kind: &get.kind,
            role: get.role,
        };
        let words = |node: &str| self.quota_words_of(node);
        let share = |node: &str| self.quota_share_of(node);
        let advice = crate::route_advice::advise(&view, &ask, &rows, &words, &share, give)
            .ok_or_else(|| {
                Error::new(ErrorCode::TaskNotFound).with("task_id", get.task_id.as_str())
            })?;
        let wire = |c: crate::route_advice::Candidate| RouteCandidate {
            agent_id: c.agent_id,
            node_id: c.node_id,
            kind: c.kind,
            role: c.role,
            route: c.route,
            place: c.place.to_string(),
            kind_matches: c.kind_matches,
            role_matches: c.role_matches,
            give: c.give,
            plan: c.plan.as_ref().map(wire_state),
            reason: c.reason.to_string(),
        };
        let seen = |c: &crate::route_advice::Candidate| {
            c.agent_id.is_empty() || visible(&c.agent_id, &project)
        };
        out.ranked = advice.ranked.into_iter().filter(seen).map(wire).collect();
        out.listed = advice.listed.into_iter().filter(seen).map(wire).collect();
        out.excluded = advice.excluded.into_iter().filter(seen).map(wire).collect();
        if advice
            .holder
            .as_deref()
            .is_some_and(|h| visible(h, &project))
        {
            out.holder_agent_id = advice.holder.unwrap_or_default();
            out.holder_plan = advice.holder_plan.as_ref().map(wire_state);
            out.holder_leases = advice
                .holder_leases
                .into_iter()
                .map(|(path, expires_at_ms)| HeldLease {
                    path,
                    expires_at_ms,
                })
                .collect();
        }
        Ok(out)
    }

    /// The owner's group words as the machines took them (`QuotaGroups`), every machine's, by machine, kind and account.
    pub(crate) fn quota_groups(&self) -> Result<QuotaGroups, Error> {
        let rows = self
            .store()
            .settings_with_prefix_keyed(crate::quota_words::PREFIX)
            .map_err(internal("quota_groups"))?;
        let mut words = Vec::new();
        for (key, _) in rows {
            let Some(node) = key.strip_prefix(crate::quota_words::PREFIX) else {
                continue;
            };
            for w in self.quota_words_of(node).words() {
                words.push(QuotaGroupWord {
                    node_id: node.to_string(),
                    kind: w.kind.clone(),
                    account: w.account.clone(),
                    group: w.group.clone().unwrap_or_default(),
                    signed_at_ms: w.signed_at_ms,
                });
            }
        }
        words.sort_by(|a, b| {
            (&a.node_id, &a.kind, &a.account).cmp(&(&b.node_id, &b.kind, &b.account))
        });
        Ok(QuotaGroups { words })
    }
}

/// The board tools an agent asks the hub through its node (`BoardCall`, capability `usage.quota_view.v1`).
pub(crate) const QUOTA_STATUS_TOOL: &str = "quota_status";
pub(crate) const TASK_ROUTE_ADVICE_TOOL: &str = "task_route_advice";

fn state_json(r: &QuotaRouteState) -> serde_json::Value {
    serde_json::json!({
        "route": r.route, "kind": r.kind, "grouped": r.grouped, "state": r.state, "level": r.level, "reason": r.reason,
        "node_id": r.node_id, "window": r.window, "observed_at_ms": r.observed_at_ms, "resets_at_ms": r.resets_at_ms,
        "attribution": r.attribution, "source": r.source, "ready": r.ready,
    })
}

fn role_word(role: i32) -> &'static str {
    agora_protocol::v1::TeamRole::try_from(role)
        .ok()
        .and_then(|r| match r {
            agora_protocol::v1::TeamRole::Leader => Some(agora_core::team::Role::Leader),
            agora_protocol::v1::TeamRole::Developer => Some(agora_core::team::Role::Developer),
            agora_protocol::v1::TeamRole::Reviewer => Some(agora_core::team::Role::Reviewer),
            agora_protocol::v1::TeamRole::Communications => {
                Some(agora_core::team::Role::Communications)
            }
            agora_protocol::v1::TeamRole::BoardKeeper => Some(agora_core::team::Role::BoardKeeper),
            agora_protocol::v1::TeamRole::Unspecified => None,
        })
        .map_or("", agora_core::team::Role::as_str)
}

fn role_of_word(word: &str) -> Option<i32> {
    use agora_protocol::v1::TeamRole;
    Some(match agora_core::team::Role::parse(word)? {
        agora_core::team::Role::Leader => TeamRole::Leader,
        agora_core::team::Role::Developer => TeamRole::Developer,
        agora_core::team::Role::Reviewer => TeamRole::Reviewer,
        agora_core::team::Role::Communications => TeamRole::Communications,
        agora_core::team::Role::BoardKeeper => TeamRole::BoardKeeper,
    } as i32)
}

fn view_json(v: &ProjectQuotaView) -> serde_json::Value {
    serde_json::json!({
        "project_id": v.project_id, "share": v.share, "now_ms": v.now_ms,
        "routes": v.routes.iter().map(state_json).collect::<Vec<_>>(),
        "not_shared": v.not_shared,
        "allowed": v.allowed.iter().map(|a| serde_json::json!({
            "route": a.route, "kind": a.kind, "would_start_on": a.would_start_on,
        })).collect::<Vec<_>>(),
        "agents": v.agents.iter().map(|a| serde_json::json!({
            "agent_id": a.agent_id, "node_id": a.node_id, "kind": a.kind, "role": role_word(a.role),
            "worktree_id": a.worktree_id, "route": a.route, "give": a.give,
        })).collect::<Vec<_>>(),
    })
}

fn advice_json(a: &TaskRouteAdvice) -> serde_json::Value {
    let candidate = |c: &RouteCandidate| {
        serde_json::json!({
            "agent_id": c.agent_id, "node_id": c.node_id, "kind": c.kind, "role": role_word(c.role), "route": c.route,
            "place": c.place, "kind_matches": c.kind_matches, "role_matches": c.role_matches, "give": c.give,
            "plan": c.plan.as_ref().map(state_json), "reason": c.reason,
        })
    };
    serde_json::json!({
        "project_id": a.project_id, "board_node_id": a.board_node_id, "task_id": a.task_id, "share": a.share,
        "now_ms": a.now_ms,
        "ranked": a.ranked.iter().map(candidate).collect::<Vec<_>>(),
        "listed": a.listed.iter().map(candidate).collect::<Vec<_>>(),
        "excluded": a.excluded.iter().map(candidate).collect::<Vec<_>>(),
        "holder_agent_id": a.holder_agent_id,
        "holder_plan": a.holder_plan.as_ref().map(state_json),
        "holder_leases": a.holder_leases.iter().map(|l| serde_json::json!({
            "path": l.path, "expires_at_ms": l.expires_at_ms,
        })).collect::<Vec<_>>(),
    })
}

impl Hub {
    /// ADR-0156 slice 2 (t-2155): `quota_status` and `task_route_advice` for an agent, asked through its node. Only for an agent of
    /// that node that runs in the project the call names (the node's own word for its agent; the hub checks it against its view),
    /// and only from a node whose link agreed `usage.quota_view.v1`. An agent sees the project's agents on every machine (as the
    /// mesh shows them) and may give none a task by itself (`no_grant`: a leader's grant is the node's, ADR-0155). Errors are tool
    /// errors, as the board's are.
    pub(crate) fn quota_call(
        &self,
        node: &str,
        call: &agora_protocol::v1::BoardCall,
        now_ms: u64,
    ) -> crate::board::Answer {
        use crate::board::{answer, tool_error, Verdict};
        let fail = |e: Error| {
            let (key, value) = e
                .params
                .iter()
                .next()
                .map(|(k, v)| {
                    let v = match v {
                        agora_protocol::error::ParamValue::Str(s) => s.clone(),
                        agora_protocol::error::ParamValue::Int(n) => n.to_string(),
                    };
                    (k.clone(), v)
                })
                .unwrap_or_default();
            answer(Verdict::Done {
                result: tool_error(e.code, &key, &value),
                is_error: true,
            })
        };
        if !self
            .router()
            .has_capability(node, agora_protocol::handshake::QUOTA_VIEW_V1)
        {
            return fail(
                Error::new(ErrorCode::ProtocolCapabilityMissing)
                    .with("capability", agora_protocol::handshake::QUOTA_VIEW_V1),
            );
        }
        let Some(project) = project_of(&call.project_id) else {
            return fail(invalid("project_id"));
        };
        let Ok(args) = serde_json::from_str::<serde_json::Value>(&call.arguments_json) else {
            return fail(invalid("arguments_json"));
        };
        let Some(args) = args.as_object() else {
            return fail(invalid("arguments_json"));
        };
        let (view, _) = self.view();
        let caller = format!("{node}/{}", call.from_agent);
        let in_project = view.shown().agents.get(&caller).is_some_and(|a| {
            a.running && !a.forgotten && agora_core::fold_project_id(&a.project_id) == project
        });
        if !in_project {
            return fail(Error::new(ErrorCode::AuthForbidden).with("action", call.tool.as_str()));
        }
        drop(view);
        let give = |_: &AgentView| "no_grant".to_string();
        let all = |_: &str, _: &str| true;
        let text = |key: &str| -> Result<String, Error> {
            match args.get(key) {
                None | Some(serde_json::Value::Null) => Ok(String::new()),
                Some(serde_json::Value::String(s))
                    if s.len() <= 256 && !s.chars().any(char::is_control) =>
                {
                    Ok(s.clone())
                }
                Some(_) => Err(invalid(key)),
            }
        };
        let result = if call.tool == QUOTA_STATUS_TOOL {
            if !args.is_empty() {
                return fail(invalid("arguments_json"));
            }
            self.project_quota_view(&project, &give, &all, now_ms)
                .map(|v| view_json(&v))
        } else {
            let fields = (|| {
                let task_id = text("task_id")?;
                let kind = text("kind")?;
                let role = match text("role")?.as_str() {
                    "" => 0,
                    word => role_of_word(word).ok_or_else(|| invalid("role"))?,
                };
                if args
                    .keys()
                    .any(|k| !matches!(k.as_str(), "task_id" | "kind" | "role"))
                {
                    return Err(invalid("arguments_json"));
                }
                Ok((task_id, kind, role))
            })();
            let (task_id, kind, role) = match fields {
                Ok(f) => f,
                Err(e) => return fail(e),
            };
            let board_node_id = board_of_task(&self.view().0, &project, node, &task_id);
            self.task_route_advice(
                &TaskRouteAdviceGet {
                    project_id: project.clone(),
                    board_node_id,
                    task_id,
                    kind,
                    role,
                },
                &give,
                &all,
                now_ms,
            )
            .map(|a| advice_json(&a))
        };
        match result {
            Ok(value) => answer(Verdict::Done {
                result: serde_json::json!({"content": [{"type": "text", "text": value.to_string()}], "isError": false}),
                is_error: false,
            }),
            Err(e) => fail(e),
        }
    }
}

/// The notice's words for a route's state (decision 8): state, level while fresh, reason while unknown.
fn seen_of(r: &RouteState) -> crate::quota_notices::Seen {
    let from = &r.from;
    let (state, reason) = match from.state {
        State::Fresh => ("fresh", ""),
        State::Exhausted => ("exhausted", ""),
        State::Reset => ("reset", ""),
        State::Aged => ("unknown", "aged"),
        State::Invalid => ("unknown", "invalid"),
        State::NeverObserved => ("unknown", "never_observed"),
    };
    let level = match (from.state, from.level.as_str()) {
        (State::Fresh, "ok") => "ok",
        (State::Fresh, "low") => "low",
        (State::Fresh, "critical") => "critical",
        _ => "",
    };
    crate::quota_notices::Seen {
        state,
        level,
        reason,
        resets_at_ms: from.resets_at_ms,
    }
}

impl Hub {
    /// ADR-0156 decision 8 (t-2155): one look at every project that shares its plan limits; each route whose state or level changed
    /// ([`crate::quota_notices::Tracker`]) is told, as a hub `MeshPost` (origin `hub`, from `quota`), to the agents that hold a
    /// claimed task of the project and run on that route, and to the project's leaders, each on a node that agreed
    /// `usage.quota_view.v1`. Keyed per route and kind, the deciding window named in the notice. Returns how many were sent.
    pub(crate) fn quota_notice_tick(
        &self,
        tracker: &mut crate::quota_notices::Tracker,
        now_ms: u64,
    ) -> usize {
        let Ok(projects) = self.store().settings_with_prefix_keyed("quota.project.") else {
            return 0;
        };
        // ADR-0189: a row kept under a moved project's former id is its project's, named by the folded id; when the project has rows
        // under both, the one the project's own reader takes is in force (its own id first), so a project is looked at once. A row
        // kept only under a spelling that is neither (an older hub's case spelling, ADR-0115) is read as it is, as before.
        let mut folded: BTreeMap<String, Vec<u8>> = BTreeMap::new();
        for (key, bytes) in projects {
            if let Some(kept) = key.strip_prefix("quota.project.") {
                folded
                    .entry(agora_core::fold_project_id(kept).into_owned())
                    .or_insert(bytes);
            }
        }
        // The projects that share, decoded first: with none, the view is never copied (agora-ac's nit).
        let projects: Vec<(String, agora_protocol::v1::ProjectQuotaSettings)> = folded
            .into_iter()
            .filter_map(|(project, spelled)| {
                let settings =
                    match crate::store::project_setting(self.store(), "quota.project.", &project)
                        .ok()?
                    {
                        Some(_) => crate::project_quota::settings(self.store(), &project).ok()?,
                        None => agora_protocol::v1::ProjectQuotaSettings {
                            project_id: project.clone(),
                            ..<agora_protocol::v1::ProjectQuotaSettings as prost::Message>::decode(
                                spelled.as_slice(),
                            )
                            .ok()?
                        },
                    };
                settings.share.then_some((project, settings))
            })
            .collect();
        if projects.is_empty() {
            tracker.keep_only(&BTreeSet::new());
            return 0;
        }
        let (view, _) = self.view();
        let view = view.shown().into_owned();
        let words_of = |node: &str| self.quota_words_of(node);
        let share = |node: &str| self.quota_share_of(node);
        let mut sharing = BTreeSet::new();
        let mut sent = 0;
        for (project, settings) in &projects {
            let project = project.as_str();
            sharing.insert(project.to_string());
            let settings = agora_protocol::v1::ProjectQuotaSettings {
                project_id: project.to_string(),
                ..settings.clone()
            };
            let rows = crate::quota_view::project_rows(
                &view, project, &settings, &words_of, &share, now_ms,
            );
            let words: BTreeMap<String, Machine> =
                crate::quota_view::project_machines(&view, project)
                    .into_iter()
                    .filter(|node| share(node) != Share::Off)
                    .map(|node| {
                        let kept = words_of(&node);
                        (node, kept)
                    })
                    .collect();
            // Every route the project allows, an unread one as unknown (agora-ac's P1 on the tracker).
            let key_of = |route: &str, kind: &str| crate::quota_notices::Key {
                project: project.to_string(),
                route: route.to_string(),
                kind: kind.to_string(),
                window: String::new(),
            };
            let mut now: BTreeMap<crate::quota_notices::Key, crate::quota_notices::Seen> =
                BTreeMap::new();
            let mut windows: BTreeMap<crate::quota_notices::Key, String> = BTreeMap::new();
            for r in crate::quota_view::combine(&rows.rows) {
                let k = key_of(&r.route, &r.kind);
                windows.insert(k.clone(), r.from.window.clone());
                now.insert(k, seen_of(&r));
            }
            for route in &rows.never_observed {
                let mut kinds: BTreeSet<String> = words
                    .values()
                    .flat_map(|m| {
                        m.groups()
                            .filter(|(_, g)| g == route)
                            .map(|(k, _)| k.to_string())
                    })
                    .collect();
                if let Some((_, kind)) = route.split_once('/') {
                    kinds.insert(kind.to_string());
                }
                if kinds.is_empty() {
                    kinds.insert(String::new());
                }
                for kind in kinds {
                    now.entry(key_of(route, &kind))
                        .or_insert(crate::quota_notices::Seen {
                            state: "unknown",
                            level: "",
                            reason: "never_observed",
                            resets_at_ms: 0,
                        });
                }
            }
            let due = tracker.tick(project, &now, now_ms);
            if due.is_empty() {
                continue;
            }
            // The holders of the project's claimed tasks (shared board, and each machine's own local board), and its leaders.
            let prefix = format!("{project}/");
            let mut holders: BTreeSet<String> = view
                .tasks
                .iter()
                .filter(|(k, t)| k.starts_with(&prefix) && !t.done && !t.owner.is_empty())
                .map(|(_, t)| t.owner.clone())
                .collect();
            for ((_, p), board) in view.local_boards.iter() {
                if p == project {
                    holders.extend(
                        board
                            .tasks
                            .values()
                            .filter(|row| !row.done && !row.claimed_by_agent_id.is_empty())
                            .map(|row| row.claimed_by_agent_id.clone()),
                    );
                }
            }
            let leaders: BTreeSet<String> = view
                .teams
                .iter()
                .filter(|((_, p), _)| p == project)
                .flat_map(|(_, team)| {
                    team.members
                        .iter()
                        .filter(|(_, (role, _))| {
                            *role == agora_protocol::v1::TeamRole::Leader as i32
                        })
                        .map(|((node, agent, _), _)| format!("{node}/{agent}"))
                        .collect::<Vec<_>>()
                })
                .collect();
            for (key, seen) in due {
                let on_route = |agent: &AgentView| {
                    agent.kind == key.kind
                        && words.get(&agent.node_id).is_some_and(|m| {
                            m.group_of(&agent.kind, &agent.account_id).map_or_else(
                                || format!("{}/{}", agent.node_id, agent.kind),
                                str::to_string,
                            ) == key.route
                        })
                };
                let to: BTreeSet<&String> = holders
                    .iter()
                    .filter(|h| {
                        view.agents
                            .get(*h)
                            .is_some_and(|a| a.running && on_route(a))
                    })
                    .chain(
                        leaders
                            .iter()
                            .filter(|l| view.agents.get(*l).is_some_and(|a| a.running)),
                    )
                    .collect();
                let body = serde_json::json!({
                    "route": key.route, "kind": key.kind, "window": windows.get(&key).cloned().unwrap_or_default(),
                    "state": seen.state, "level": seen.level, "reason": seen.reason, "resets_at_ms": seen.resets_at_ms,
                })
                .to_string();
                for agent in to {
                    let Some((node, local)) = agent.split_once('/') else {
                        continue;
                    };
                    if !self
                        .router()
                        .has_capability(node, agora_protocol::handshake::QUOTA_VIEW_V1)
                    {
                        continue;
                    }
                    let post = agora_protocol::v1::CommandRequest {
                        command: Some(agora_protocol::v1::command_request::Command::MeshPost(
                            agora_protocol::v1::MeshPost {
                                to: local.to_string(),
                                body: body.clone(),
                                origin: crate::ca::RESERVED_HUB_ID.to_string(),
                                from_agent: "quota".to_string(),
                                ..Default::default()
                            },
                        )),
                        ..Default::default()
                    };
                    // Best effort, like the board's notices: a node that is gone does not get its copy.
                    if self.router().send(node, post).is_ok() {
                        sent += 1;
                    }
                }
            }
        }
        tracker.keep_only(&sharing);
        sent
    }
}

/// The board a task of `project` is on, as an agent of `node` names it by its id alone: the shared board's when it holds it, else
/// `node`'s own local board; empty (the shared board) otherwise, which the advice answers `task.not_found`. Never another machine's
/// local board: that board is its machine's own until it is handed over, and its holders and leased paths are not the agent's to read
/// (agora-ac's F1).
fn board_of_task(view: &View, project: &str, node: &str, task: &str) -> String {
    if view.tasks.contains_key(&format!("{project}/{task}")) {
        return String::new();
    }
    let own = view
        .local_boards
        .get(&(node.to_string(), project.to_string()))
        .is_some_and(|b| b.tasks.contains_key(task));
    if own {
        node.to_string()
    } else {
        String::new()
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;
    use crate::server::now_ms;
    use agora_protocol::handshake::Support;
    use agora_protocol::v1::{
        AgentStarted, CheckoutDiscovered, Hello, ProjectQuotaSettings, QuotaRouteObserved, Resume,
        Role,
    };

    const P: &str = "github.com/acme/app#a1b2";
    const ACCT: &str = "acct-0123456789abcdef";

    /// A hub where machine n1 (link agreed on `usage.quota_routes.v1`, not connected now) holds P, runs an agent of P on `ACCT`, which
    /// the owner put in team-max, and read team-max as critical just now.
    fn hub(share: bool) -> Hub {
        hub_of(P, P, share)
    }

    /// [`hub`] with the project's settings kept under `settings_of` and its machine's events naming `project`.
    fn hub_of(settings_of: &str, project: &str, share: bool) -> Hub {
        let hub = Hub::open(SqliteStore::open_in_memory().unwrap()).unwrap();
        let now = now_ms();
        crate::project_quota::save(
            hub.store(),
            &ProjectQuotaSettings {
                project_id: settings_of.into(),
                share,
                routes: vec!["solo".into(), "team-max".into()],
                ..Default::default()
            },
        )
        .unwrap();
        crate::quota_words::record(
            hub.store(),
            "n1",
            crate::quota_words::Word {
                kind: "claude-code".into(),
                account: ACCT.into(),
                group: Some("team-max".into()),
                signed_at_ms: now - 3_600_000,
            },
            now - 3_600_000,
        )
        .unwrap();
        let routes = agora_protocol::handshake::QUOTA_ROUTES_V1;
        let sup = Support {
            generations: vec![1],
            capabilities: vec![routes.into()],
            required: vec![],
        };
        let mut session = NodeSession::new(hub.store(), "n1", &sup);
        session
            .hello(
                &Hello {
                    role: Role::Node as i32,
                    protocol_generations: vec![1],
                    capabilities: vec![routes.into()],
                    build: "t".into(),
                    ..Default::default()
                },
                0,
            )
            .unwrap();
        session.resume(&Resume::default()).unwrap();
        let bodies = [
            Body::CheckoutDiscovered(CheckoutDiscovered {
                node_id: "n1".into(),
                checkout_id: "co".into(),
                project_id: project.into(),
                path: "/w".into(),
            }),
            Body::AgentStarted(AgentStarted {
                node_id: "n1".into(),
                agent_id: "agent-1".into(),
                kind: "claude-code".into(),
                project_id: project.into(),
                account_id: ACCT.into(),
                ..Default::default()
            }),
            Body::QuotaRouteObserved(QuotaRouteObserved {
                route: "team-max".into(),
                kind: "claude-code".into(),
                window: "five_hour".into(),
                level: "critical".into(),
                resets_at_ms: now + 3_600_000,
                observed_at_ms: now - 1_000,
                attribution: "run".into(),
                source: "statusline".into(),
                ..Default::default()
            }),
            // agent-1 holds t-1 on n1's own board.
            Body::LocalTaskBoardChanged(agora_protocol::v1::LocalTaskBoardChanged {
                project_id: project.into(),
                revision: 1,
                task: Some(agora_protocol::v1::local_task_board_changed::Task::Upsert(
                    agora_protocol::v1::LocalTaskBoardRow {
                        task_id: "t-1".into(),
                        title: "t".into(),
                        claimed_by_agent_id: "n1/agent-1".into(),
                        ..Default::default()
                    },
                )),
                ..Default::default()
            }),
        ];
        for (seq, body) in bodies.into_iter().enumerate() {
            let ev = Event {
                producer_id: "n1".into(),
                seq: seq as u64 + 1,
                at_ms: now,
                body: Some(body),
            };
            hub.ingest(&mut session, &ev.encode_to_vec()).unwrap();
        }
        hub
    }

    fn ok(_: &AgentView) -> String {
        "ok".into()
    }

    fn all(_: &str, _: &str) -> bool {
        true
    }

    #[test]
    fn a_sharing_project_sees_its_routes_allowed_routes_and_agents_and_nothing_of_the_account() {
        let hub = hub(true);
        let view = hub
            .project_quota_view("github.com/Acme/App#a1b2", &ok, &all, now_ms())
            .unwrap();
        assert!(view.share);
        assert_eq!(view.project_id, P);
        assert_eq!(
            view.routes
                .iter()
                .map(|r| (
                    r.route.as_str(),
                    r.state.as_str(),
                    r.level.as_str(),
                    r.reason.as_str(),
                    r.ready
                ))
                .collect::<Vec<_>>(),
            [
                ("team-max", "fresh", "critical", "", true),
                ("solo", "unknown", "", "never_observed", false)
            ]
        );
        assert_eq!(view.routes[0].node_id, "n1");
        // Not connected now: its share is not known, so its rows stay (they age by themselves).
        assert!(view.not_shared.is_empty());
        let team = view.allowed.iter().find(|a| a.route == "team-max").unwrap();
        assert_eq!(
            (team.kind.as_str(), team.would_start_on.as_slice()),
            ("claude-code", &["n1".to_string()][..])
        );
        assert_eq!(
            view.agents
                .iter()
                .map(|a| (a.agent_id.as_str(), a.route.as_str(), a.give.as_str()))
                .collect::<Vec<_>>(),
            [("n1/agent-1", "team-max", "ok")]
        );
        assert!(
            !format!("{view:?}").contains("acct-"),
            "no account leaves the hub in a view"
        );
        // The owner's group words do name it.
        let groups = hub.quota_groups().unwrap();
        assert_eq!(groups.words.len(), 1);
        assert_eq!(
            (
                groups.words[0].node_id.as_str(),
                groups.words[0].account.as_str()
            ),
            ("n1", ACCT)
        );
    }

    /// agora-ac's F1: a person who holds the project on another machine only sees n1's plan route (decision 2), never n1's agent.
    #[test]
    fn a_window_limited_to_projects_sees_routes_but_only_the_agents_its_snapshot_shows() {
        let hub = hub(true);
        let elsewhere = crate::scope::Scope::from_view(
            ["n2/github.com/acme/app#a1b2".to_string()].into(),
            &Default::default(),
        );
        let holds = crate::scope::Scope::from_view(
            ["n1/github.com/acme/app#a1b2".to_string()].into(),
            &Default::default(),
        );
        for (scope, sees_agent) in [(&elsewhere, false), (&holds, true)] {
            let visible = |agent: &str, project: &str| scope.shared_agent_visible(agent, project);
            let view = hub.project_quota_view(P, &ok, &visible, now_ms()).unwrap();
            assert_eq!(
                view.routes[0].route, "team-max",
                "the route state is the project's"
            );
            assert_eq!(view.routes[0].node_id, "n1");
            assert_eq!(!view.agents.is_empty(), sees_agent);
        }
    }

    #[test]
    fn a_project_that_does_not_share_says_so_and_a_task_the_board_lacks_is_not_found() {
        let off = hub(false)
            .project_quota_view(P, &ok, &all, now_ms())
            .unwrap();
        assert_eq!(
            off,
            ProjectQuotaView {
                project_id: P.into(),
                share: false,
                now_ms: off.now_ms,
                ..Default::default()
            }
        );
        let hub = hub(true);
        let get = |task: &str| TaskRouteAdviceGet {
            project_id: P.into(),
            task_id: task.into(),
            ..Default::default()
        };
        assert_eq!(
            hub.task_route_advice(&get("t-9"), &ok, &all, now_ms())
                .unwrap_err()
                .code,
            ErrorCode::TaskNotFound
        );
        for bad in ["", "a\nb"] {
            assert_eq!(
                hub.task_route_advice(&get(bad), &ok, &all, now_ms())
                    .unwrap_err()
                    .code,
                ErrorCode::ProtocolInvalidMessage
            );
        }
        assert_eq!(
            hub.project_quota_view("", &ok, &all, now_ms())
                .unwrap_err()
                .code,
            ErrorCode::ProtocolInvalidMessage
        );
    }

    /// The board tools for an agent: only from a node that agreed `usage.quota_view.v1`, only for its agent in the project named, the
    /// same view as JSON (no account), and the advice's arguments checked.
    #[test]
    fn an_agent_asks_through_its_node_for_its_own_project_only() {
        let hub = hub(true);
        let call = |agent: &str, tool: &str, args: &str| agora_protocol::v1::BoardCall {
            project_id: P.into(),
            tool: tool.into(),
            arguments_json: args.into(),
            from_agent: agent.into(),
            ..Default::default()
        };
        let reply = |answer: crate::board::Answer| match answer.verdict {
            crate::board::Verdict::Done { result, is_error } => {
                let text = result["content"][0]["text"].as_str().unwrap().to_string();
                (
                    serde_json::from_str::<serde_json::Value>(&text).unwrap(),
                    is_error,
                )
            }
            other => panic!("{other:?}"),
        };
        let code = |v: &serde_json::Value| v["error"]["code"].as_str().unwrap_or("").to_string();
        // Its link did not agree: refused, nothing read.
        let (v, err) =
            reply(hub.quota_call("n1", &call("agent-1", QUOTA_STATUS_TOOL, "{}"), now_ms()));
        assert!(err && code(&v) == "protocol.capability_missing", "{v}");
        let caps = vec![
            agora_protocol::handshake::QUOTA_VIEW_V1.to_string(),
            agora_protocol::handshake::QUOTA_ROUTES_V1.to_string(),
        ];
        let (_link, _rx) = hub.router().register_with_capabilities("n1", caps);
        let (v, err) =
            reply(hub.quota_call("n1", &call("agent-1", QUOTA_STATUS_TOOL, "{}"), now_ms()));
        assert!(!err, "{v}");
        assert_eq!(
            (v["share"].as_bool(), v["routes"][0]["route"].as_str()),
            (Some(true), Some("team-max"))
        );
        assert_eq!(v["routes"][0]["level"], "critical");
        assert_eq!(
            v["agents"][0]["give"], "no_grant",
            "an agent gives nothing by itself"
        );
        assert!(!v.to_string().contains("acct-"));
        // An agent of another node's name, or not in the project: refused.
        for agent in ["agent-2", "nobody"] {
            let (v, err) =
                reply(hub.quota_call("n1", &call(agent, QUOTA_STATUS_TOOL, "{}"), now_ms()));
            assert!(err && code(&v) == "auth.forbidden", "{agent}: {v}");
        }
        let (v, err) =
            reply(hub.quota_call("n2", &call("agent-1", QUOTA_STATUS_TOOL, "{}"), now_ms()));
        assert!(
            err && code(&v) == "protocol.capability_missing",
            "n2 did not agree: {v}"
        );
        // Arguments.
        for (tool, args, want) in [
            (QUOTA_STATUS_TOOL, r#"{"x":1}"#, "protocol.invalid_message"),
            (QUOTA_STATUS_TOOL, "[]", "protocol.invalid_message"),
            (
                TASK_ROUTE_ADVICE_TOOL,
                r#"{"task_id":"t-9"}"#,
                "task.not_found",
            ),
            (
                TASK_ROUTE_ADVICE_TOOL,
                r#"{"task_id":"t-9","role":"boss"}"#,
                "protocol.invalid_message",
            ),
            (
                TASK_ROUTE_ADVICE_TOOL,
                r#"{"task_id":"t-9","other":1}"#,
                "protocol.invalid_message",
            ),
            (
                TASK_ROUTE_ADVICE_TOOL,
                r#"{"task_id":7}"#,
                "protocol.invalid_message",
            ),
        ] {
            let (v, err) = reply(hub.quota_call("n1", &call("agent-1", tool, args), now_ms()));
            assert!(err && code(&v) == want, "{tool} {args}: {v}");
        }
    }

    /// agora-ac's F1: an agent names a task by its id; another machine's local board is never searched for it.
    #[test]
    fn a_task_on_another_machines_local_board_is_not_the_agents_to_read() {
        use agora_protocol::v1::local_task_board_changed::Task;
        use agora_protocol::v1::{LocalTaskBoardChanged, LocalTaskBoardRow};
        let mut v = View::default();
        for writer in ["n1", "n2"] {
            v.checkouts.insert(
                format!("{writer}/co"),
                (writer.into(), P.into(), "/w".into()),
            );
        }
        v.apply(&Event {
            producer_id: "n2".into(),
            seq: 1,
            body: Some(Body::LocalTaskBoardChanged(LocalTaskBoardChanged {
                project_id: P.into(),
                revision: 1,
                task: Some(Task::Upsert(LocalTaskBoardRow {
                    task_id: "t-1".into(),
                    title: "x".into(),
                    claimed_by_agent_id: "n2/agent-9".into(),
                    ..Default::default()
                })),
                ..Default::default()
            })),
            ..Default::default()
        });
        assert!(v
            .local_boards
            .contains_key(&("n2".to_string(), P.to_string())));
        assert_eq!(
            board_of_task(&v, P, "n2", "t-1"),
            "n2",
            "its own machine's board"
        );
        assert_eq!(
            board_of_task(&v, P, "n1", "t-1"),
            "",
            "never another machine's"
        );
    }

    /// Decision 8: a route's change is told to the agent that holds a claimed task on it, once; the first look only learns.
    #[test]
    fn a_routes_change_is_told_to_its_holder_once() {
        let hub = hub(true);
        let caps = vec![
            agora_protocol::handshake::QUOTA_VIEW_V1.to_string(),
            agora_protocol::handshake::QUOTA_ROUTES_V1.to_string(),
        ];
        let (_link, mut rx) = hub.router().register_with_capabilities("n1", caps);
        let mut tracker = crate::quota_notices::Tracker::default();
        let now = now_ms();
        assert_eq!(
            hub.quota_notice_tick(&mut tracker, now),
            0,
            "the first look only learns"
        );
        assert!(rx.try_recv().is_err());
        // Two hours on, the reading's reset time has passed: critical -> reset.
        let later = now + 2 * 3_600_000;
        assert_eq!(hub.quota_notice_tick(&mut tracker, later), 1);
        let Ok(crate::router::ToNode::Command { request, .. }) = rx.try_recv() else {
            panic!("no notice");
        };
        let Some(agora_protocol::v1::command_request::Command::MeshPost(post)) = request.command
        else {
            panic!("not a post");
        };
        assert_eq!(
            (
                post.to.as_str(),
                post.origin.as_str(),
                post.from_agent.as_str()
            ),
            ("agent-1", "hub", "quota")
        );
        let body: serde_json::Value = serde_json::from_str(&post.body).unwrap();
        assert_eq!(
            (body["route"].as_str(), body["state"].as_str()),
            (Some("team-max"), Some("reset"))
        );
        assert!(!post.body.contains("acct-") && !post.body.contains("percent"));
        // The same state a minute later: nothing.
        assert_eq!(hub.quota_notice_tick(&mut tracker, later + 60_000), 0);
        assert!(rx.try_recv().is_err());
    }
    const ROOT: &str = "0123456789abcdef0123456789abcdef01234567";

    /// The notices [`a_routes_change_is_told_to_its_holder_once`] counts, for a hub made by `make`: the first look, then two hours on.
    fn notices_of(make: impl FnOnce() -> Hub) -> (usize, usize) {
        let hub = make();
        let caps = vec![
            agora_protocol::handshake::QUOTA_VIEW_V1.to_string(),
            agora_protocol::handshake::QUOTA_ROUTES_V1.to_string(),
        ];
        let (_link, _rx) = hub.router().register_with_capabilities("n1", caps);
        let mut tracker = crate::quota_notices::Tracker::default();
        let now = now_ms();
        let first = hub.quota_notice_tick(&mut tracker, now);
        (
            first,
            hub.quota_notice_tick(&mut tracker, now + 2 * 3_600_000),
        )
    }

    /// ADR-0189: settings kept before the project's repository moved still tell the project's agents of their route's change; when the
    /// project also has settings under its new id, those are the ones in force.
    #[test]
    fn a_moved_projects_settings_kept_under_its_old_id_still_tell_its_agents() {
        let (old, new) = (
            format!("github.com/ersinkoc/agora#{ROOT}"),
            format!("github.com/agorawing/agora#{ROOT}"),
        );
        assert_eq!(notices_of(|| hub_of(&old, &new, true)), (0, 1));
        // A row kept only under an older hub's case spelling (ADR-0115) still tells them, as before.
        assert_eq!(
            notices_of(|| hub_of("github.com/Acme/App#a1b2", P, true)),
            (0, 1)
        );
        assert_eq!(
            notices_of(|| {
                let hub = hub_of(&old, &new, true);
                crate::project_quota::save(
                    hub.store(),
                    &ProjectQuotaSettings {
                        project_id: new.clone(),
                        share: false,
                        ..Default::default()
                    },
                )
                .unwrap();
                hub
            }),
            (0, 0),
            "the new id's own settings, not shared, are in force"
        );
    }
}
