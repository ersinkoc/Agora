//! What a flow's run waits for, where the client can tell (t-15884, t-15886; the web board's `runPhrase` and `net/flowPlan.ts`). The
//! writer says only that a run waits. That every agent of a part is at its plan limit is this client's own reading of the numbers the
//! writer goes by, with its rule (`agora_mesh::plan_limit::spent`; the table is `crates/agora-mesh/tests/fixtures/plan-spent.json`).

use agora_core::flow::{Flow, Kind, WaitFor};
use agora_i18n::{key, Arg};
use agora_protocol::v1::{
    flow_role_binding::To, AgentQuotaObserved, AgentSnapshot, FlowChanged, FlowState,
    FlowStatement, ProjectTeam, Snapshot, TaskFlowRun, TaskFlowRunState, TeamRole,
};

use super::{flows_in_force, one_line, NAME_MAX};
use crate::layout::view::{until, window_name};
use crate::render::{role_word, Text};
use crate::usage::{window_minutes, CRITICAL_PERCENT};

/// The limit that decides when a part has an agent free again.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Limit<'a> {
    window: &'a str,
    resets_at_ms: u64,
}

/// Whether the newest reading of a window holds a give: almost used up and not reset, however long ago it was read.
fn holds(q: &AgentQuotaObserved, now_ms: u64) -> bool {
    window_minutes(&q.window).is_some()
        && q.used_percent >= CRITICAL_PERCENT
        && now_ms < q.resets_at_ms
}

/// When the first agent of `part` is free again: of each the last reset among the windows that hold it, of these the earliest. `None`
/// unless every one of them is held, and on a machine whose agents of that tool run on several accounts: a reading names none.
fn limit<'a>(
    part: &[&AgentSnapshot],
    all: &[AgentSnapshot],
    quotas: &'a [AgentQuotaObserved],
    now_ms: u64,
) -> Option<Limit<'a>> {
    let each = part.iter().map(|a| {
        let mut same = all
            .iter()
            .filter(|x| x.running && x.node_id == a.node_id && x.kind == a.kind);
        if same.any(|x| x.account_id != a.account_id) {
            return None;
        }
        quotas
            .iter()
            .filter(|q| q.node_id == a.node_id && q.tool == a.kind && holds(q, now_ms))
            .max_by_key(|q| q.resets_at_ms)
            .map(|q| Limit {
                window: &q.window,
                resets_at_ms: q.resets_at_ms,
            })
    });
    let each: Option<Vec<Limit<'a>>> = each.collect();
    each?.into_iter().min_by_key(|l| l.resets_at_ms)
}

/// Running members bound to the requested slot, or to any part for the board heading.
fn part<'a>(
    s: &'a Snapshot,
    team: Option<&ProjectTeam>,
    st: &FlowStatement,
    slot: Option<&str>,
) -> Vec<&'a AgentSnapshot> {
    let members = team.into_iter().flat_map(|t| &t.members);
    members
        .filter(|m| {
            st.bindings.iter().any(|b| {
                slot.is_none_or(|slot| b.slot == slot)
                    && match &b.to {
                        Some(To::Role(role)) => m.role == *role,
                        Some(To::Agent(agent)) => m.agent.as_ref() == Some(agent),
                        None => false,
                    }
            })
        })
        .filter_map(|m| {
            let id = m.agent.as_ref()?;
            s.agents.iter().find(|a| {
                a.running
                    && a.node_id == id.node_id
                    && a.agent_id.rsplit('/').next() == Some(id.agent_id.as_str())
                    && !m.bound_run_id.is_empty()
                    && a.run_id == m.bound_run_id
                    && (a.first_run_id.is_empty() || a.first_run_id == id.first_run_id)
            })
        })
        .collect()
}

/// Work in hand on this board. A second report on the same work mirrors its run.
fn hand(
    s: &Snapshot,
    change: &FlowChanged,
    writer: Option<&str>,
    parsed: &[Read<'_>],
    now: Option<u64>,
    t: Text<'_>,
) -> Option<(bool, Option<String>)> {
    let read = parsed
        .iter()
        .find(|r| r.change.flow_sha256 == change.flow_sha256);
    let max = read.map_or(1, |r| r.flow.at_once);
    let mut count = 0_i64;
    let mut paused = 0_i64;
    let mut person = 0_i64;
    let mut first_reason = None;
    for card in &s.tasks {
        let Some(run) = &card.flow_run else { continue };
        if run.flow_sha256 != change.flow_sha256
            || run.state() == TaskFlowRunState::Ended
            || card.local_board_node_id != writer.unwrap_or_default()
            || !agora_core::same_project(&card.project_id, &change.project_id)
            || card
                .fields
                .as_ref()
                .is_some_and(|f| f.archived || (f.created_by == "flow" && card.reviews.is_some()))
        {
            continue;
        }
        count += 1;
        if run.state() == TaskFlowRunState::Paused {
            paused += 1;
            if max == 1 && paused == 1 {
                first_reason = super::tasks::flow_pause_key(&run.paused_why);
            }
        } else if run.state() == TaskFlowRunState::Waiting {
            if let Some(step) =
                read.and_then(|r| r.flow.steps.iter().find(|step| step.id == run.step_id))
            {
                if matches!(step.kind, Kind::Ask { .. })
                    || (matches!(
                        step.kind,
                        Kind::Wait {
                            on: WaitFor::ReviewDecided,
                            ..
                        }
                    ) && card
                        .review
                        .as_ref()
                        .is_some_and(|r| r.state() == agora_protocol::v1::TaskReviewState::Pending))
                {
                    person += 1;
                }
            }
        }
    }
    if max == 1 {
        if count == 0 || count != paused {
            return None;
        }
        return Some((true, first_reason.map(|key| t(key, &[]))));
    }
    let st = change.statement.as_ref()?;
    let limit = st
        .budget
        .as_ref()
        .map(|b| b.tasks)
        .filter(|n| *n > 0)
        .unwrap_or(agora_core::flow_run::DEFAULT_TASKS);
    let taken = s
        .flows
        .iter()
        .find(|f| {
            f.local_board_node_id == writer.unwrap_or_default() && f.change.as_ref() == Some(change)
        })
        .and_then(|f| f.r#use.as_ref())
        .map_or(0, |u| u.tasks_taken);
    let full = count >= i64::from(max)
        || taken >= limit
        || (st.expires_at_ms > 0 && now.is_some_and(|at| at >= st.expires_at_ms));
    let mut parts = vec![t(
        key!("tui-flow-hand"),
        &[
            ("count", Arg::Num(count)),
            ("max", Arg::Num(i64::from(max))),
        ],
    )];
    if person > 0 {
        parts.push(t(key!("tui-flow-hand-you"), &[("count", Arg::Num(person))]));
    }
    // When the whole flow is paused the state already says so. Individual
    // reasons stay with each card in its details, not on the board line.
    let paused_all = count > 0 && paused == count && full;
    if paused > 0 && !paused_all {
        parts.push(if paused == count && count > 1 {
            t(key!("tui-flow-hand-all"), &[])
        } else {
            t(key!("tui-flow-hand-paused"), &[("count", Arg::Num(paused))])
        });
    }
    Some((paused_all, Some(parts.join(" · "))))
}

/// As in the window's pausedAt and liveFlowSource.standsStill. An absent
/// trust list in a snapshot is unknown, never evidence of a refusal.
pub(super) fn interruption(
    s: &Snapshot,
    change: &FlowChanged,
    writer: Option<&str>,
    parsed: &[Read<'_>],
    now: Option<u64>,
    t: Text<'_>,
) -> Option<(String, Option<String>)> {
    if change.state() != FlowState::Enabled {
        return None;
    }
    let Some((paused, hint)) = hand(s, change, writer, parsed, now, t) else {
        return untrusted(s, change, writer, t);
    };
    let (mut state, why) = if paused {
        (t(key!("tui-task-flow-state-paused"), &[]), None)
    } else {
        untrusted(s, change, writer, t)
            .unwrap_or_else(|| (t(key!("tui-board-flow-running"), &[]), None))
    };
    if parsed
        .iter()
        .any(|r| r.change.flow_sha256 == change.flow_sha256 && r.several())
    {
        // Put occupancy before even a long name so a narrow terminal keeps it.
        if let Some(counts) = hint {
            state.push_str(" · ");
            state.push_str(&counts);
        }
        Some((state, why))
    } else {
        Some((state, hint))
    }
}

fn untrusted(
    s: &Snapshot,
    change: &FlowChanged,
    writer: Option<&str>,
    t: Text<'_>,
) -> Option<(String, Option<String>)> {
    let st = change.statement.as_ref()?;
    if st.flow.is_empty() || st.signer_device_id.is_empty() {
        return None;
    }
    let team = team(s, &change.project_id, writer);
    let mut machines = Vec::new();
    for agent in part(s, team, st, None) {
        let Some(node) = s
            .nodes
            .iter()
            .find(|n| n.node_id == agent.node_id && n.online)
        else {
            continue;
        };
        if node.trusted_device_ids.is_empty()
            || node.trusted_device_ids.contains(&st.signer_device_id)
        {
            return None;
        }
        if !machines.contains(&node.node_id.as_str()) {
            machines.push(node.node_id.as_str());
        }
    }
    if machines.is_empty() {
        return None;
    }
    let names = machines
        .into_iter()
        .map(|id| super::machine_label(s, id, t))
        .collect::<Vec<_>>()
        .join(", ");
    Some((
        t(key!("tui-board-flow-still"), &[]),
        Some(t(
            key!("tui-board-flow-refusing"),
            &[("machines", Arg::Str(names))],
        )),
    ))
}

/// The part in words: its role, the agent it names, else the slot's own name.
fn part_word(s: &Snapshot, st: &FlowStatement, slot: &str, t: Text<'_>) -> String {
    match st.bindings.iter().find(|b| b.slot == slot).map(|b| &b.to) {
        Some(Some(To::Role(role))) => TeamRole::try_from(*role).ok().and_then(|r| role_word(r, t)),
        Some(Some(To::Agent(id))) => s
            .agents
            .iter()
            .find(|a| {
                a.node_id == id.node_id
                    && a.agent_id.rsplit('/').next() == Some(id.agent_id.as_str())
            })
            .map(|a| super::agent_name(s, a)),
        _ => None,
    }
    .unwrap_or_else(|| one_line(slot, NAME_MAX))
}

fn team<'a>(s: &'a Snapshot, project_id: &str, writer: Option<&str>) -> Option<&'a ProjectTeam> {
    s.team.iter().find(|x| {
        x.local_board_node_id == writer.unwrap_or_default()
            && agora_core::same_project(&x.project_id, project_id)
    })
}

fn limit_line(who: String, l: Limit<'_>, now_ms: u64, t: Text<'_>) -> String {
    t(
        key!("tui-flow-plan-limit"),
        &[
            ("who", Arg::Str(who)),
            ("window", Arg::Str(window_name(l.window, t))),
            (
                "time",
                Arg::Str(until(l.resets_at_ms.saturating_sub(now_ms), t)),
            ),
        ],
    )
}

/// A flow in force on a board, its text read: once for all cards and the flow line of one drawing.
pub struct Read<'a> {
    change: &'a FlowChanged,
    st: &'a FlowStatement,
    flow: Flow,
}

impl Read<'_> {
    pub(super) fn several(&self) -> bool {
        self.flow.at_once > 1
    }
}

/// The flows in force on a board that this client was told whole and can read.
pub fn read_flows<'a>(s: &'a Snapshot, project_id: &str, writer: Option<&str>) -> Vec<Read<'a>> {
    flows_in_force(s, project_id, writer)
        .into_iter()
        .filter_map(|f| {
            let change = f.change.as_ref()?;
            let st = change.statement.as_ref()?;
            let flow = agora_core::flow::parse(&st.flow).ok()?;
            Some(Read { change, st, flow })
        })
        .collect()
}

/// What the matching step waits for. A wait's timeout is its configured limit, never a countdown.
pub fn run_waits_for(
    s: &Snapshot,
    (project_id, writer, flows): (&str, Option<&str>, &[Read<'_>]),
    (run, in_review): (&TaskFlowRun, bool),
    quotas: &[AgentQuotaObserved],
    now_ms: u64,
    t: Text<'_>,
) -> Option<String> {
    if run.state() != TaskFlowRunState::Waiting {
        return None;
    }
    // A board has several flows in force at once; the run names its own.
    let Read { st, flow, .. } = flows
        .iter()
        .find(|f| f.change.flow_sha256 == run.flow_sha256)?;
    let step = flow.steps.iter().find(|x| x.id == run.step_id)?;
    match &step.kind {
        Kind::Give { slot, .. } => {
            let who = part_word(s, st, slot, t);
            let team = team(s, project_id, writer);
            Some(
                match limit(&part(s, team, st, Some(slot)), &s.agents, quotas, now_ms) {
                    Some(l) => limit_line(who, l, now_ms, t),
                    None => t(key!("tui-task-flow-waits-for"), &[("who", Arg::Str(who))]),
                },
            )
        }
        Kind::Check(_) => Some(t(key!("tui-task-flow-wait-check"), &[])),
        Kind::Ask { on, .. } => Some(t(
            match on {
                agora_core::flow::AskFor::Review => key!("tui-task-flow-your-review"),
                agora_core::flow::AskFor::GoOn => key!("tui-flow-run-waiting-you"),
            },
            &[],
        )),
        Kind::Wait { on, seconds, .. } => {
            let word = match on {
                WaitFor::Reported => key!("tui-flow-step-wait-reported"),
                WaitFor::GivenBack => key!("tui-flow-step-wait-given-back"),
                WaitFor::ReviewDecided if in_review => key!("tui-task-flow-your-review"),
                WaitFor::ReviewDecided => key!("tui-flow-step-wait-review-decided"),
            };
            let mut line = t(word, &[]);
            if let Some(s) = *seconds {
                let (unit, arg, n) = if s.is_multiple_of(3600) {
                    (key!("tui-task-flow-wait-hours"), "hours", s / 3600)
                } else if s.is_multiple_of(60) {
                    (key!("tui-quota-span-minutes"), "minutes", s / 60)
                } else {
                    (key!("tui-task-flow-wait-seconds"), "seconds", s)
                };
                let limit = t(unit, &[(arg, Arg::Num(i64::from(n)))]);
                line.push_str(" · ");
                line.push_str(&t(
                    key!("tui-flow-use-up-to"),
                    &[("limit", Arg::Str(limit))],
                ));
            }
            Some(line)
        }
        _ => None,
    }
}

/// The parts of a board's running flows with every agent at a plan limit, for the board's flow line. A part that two flows give the same
/// agents is said once.
pub fn parts_at_limit(
    s: &Snapshot,
    (project_id, writer, flows): (&str, Option<&str>, &[Read<'_>]),
    quotas: &[AgentQuotaObserved],
    now_ms: u64,
    t: Text<'_>,
) -> Vec<String> {
    let mut lines = Vec::new();
    if quotas.is_empty() {
        return lines;
    }
    let team = team(s, project_id, writer);
    let running = flows
        .iter()
        .filter(|f| f.change.state() == FlowState::Enabled);
    for Read { st, flow, .. } in running {
        for step in &flow.steps {
            let Kind::Give { slot, .. } = &step.kind else {
                continue;
            };
            let Some(l) = limit(&part(s, team, st, Some(slot)), &s.agents, quotas, now_ms) else {
                continue;
            };
            let line = limit_line(part_word(s, st, slot, t), l, now_ms, t);
            if !lines.contains(&line) {
                lines.push(line);
            }
        }
    }
    lines
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;
    use agora_protocol::v1::{FlowInForce, FlowRoleBinding, TeamAgentIdentity, TeamMember};

    const NOW: u64 = 1_800_000_000_000;
    const MIN: u64 = 60_000;
    const TOML: &str = include_str!("../../../../manifests/flows/lead-dev-review.toml");

    fn agent(id: &str, account: &str) -> AgentSnapshot {
        AgentSnapshot {
            agent_id: id.into(),
            node_id: "alpha".into(),
            kind: "codex".into(),
            running: true,
            run_id: id.as_bytes().to_vec(),
            account_id: account.into(),
            ..Default::default()
        }
    }

    fn quota(node: &str, window: &str, percent: u32, resets: u64) -> AgentQuotaObserved {
        AgentQuotaObserved {
            node_id: node.into(),
            tool: "codex".into(),
            window: window.into(),
            used_percent: percent,
            resets_at_ms: resets,
            ..Default::default()
        }
    }

    /// A shared board's running flow whose Developer is every one of `agents`.
    fn snapshot(agents: Vec<AgentSnapshot>, flow: &str) -> Snapshot {
        let role = TeamRole::Developer as i32;
        let members = agents.iter().map(|a| TeamMember {
            agent: Some(TeamAgentIdentity {
                node_id: a.node_id.clone(),
                // The team names an agent without its machine.
                agent_id: a.agent_id.rsplit('/').next().unwrap().into(),
                ..Default::default()
            }),
            role,
            bound_run_id: a.run_id.clone(),
        });
        let team = ProjectTeam {
            project_id: "p".into(),
            members: members.collect(),
            ..Default::default()
        };
        let binding = FlowRoleBinding {
            slot: "developer".into(),
            to: Some(To::Role(role)),
        };
        let change = FlowChanged {
            project_id: "p".into(),
            name: "lead-dev-review".into(),
            flow_sha256: vec![7; 32],
            state: FlowState::Enabled.into(),
            statement: Some(FlowStatement {
                flow: flow.as_bytes().to_vec(),
                bindings: vec![binding],
                ..Default::default()
            }),
            ..Default::default()
        };
        Snapshot {
            agents,
            team: vec![team],
            flows: vec![FlowInForce {
                change: Some(change),
                ..Default::default()
            }],
            ..Default::default()
        }
    }

    fn run(step: &str, state: TaskFlowRunState) -> TaskFlowRun {
        TaskFlowRun {
            flow_sha256: vec![7; 32],
            step_id: step.into(),
            state: state.into(),
            ..Default::default()
        }
    }

    fn says(s: &Snapshot, r: &TaskFlowRun, review: bool, q: &[AgentQuotaObserved]) -> String {
        let catalog = agora_i18n::Catalog::english();
        let t = |id: &str, args: &[(&str, Arg)]| catalog.render(id, args).unwrap_or_default();
        let flows = read_flows(s, "p", None);
        run_waits_for(s, ("p", None, &flows), (r, review), q, NOW, &t).unwrap_or_default()
    }

    #[test]
    fn board_flow_needs_a_known_signer_and_a_matching_live_part() {
        use agora_protocol::v1::NodeSnapshot;
        let mut s = snapshot(vec![agent("alpha/dev", "")], TOML);
        s.nodes.push(NodeSnapshot {
            node_id: "alpha".into(),
            hostname: "Laptop".into(),
            online: true,
            trusted_device_ids: vec!["other".into()],
            ..Default::default()
        });
        let catalog = agora_i18n::Catalog::english();
        let text = |id: &str, args: &[(&str, Arg)]| catalog.render(id, args).unwrap_or_default();
        let line = |s: &Snapshot| super::super::flow_line(s, "p", None, &text).unwrap();
        assert!(line(&s).contains("Running"));
        let st = s.flows[0]
            .change
            .as_mut()
            .unwrap()
            .statement
            .as_mut()
            .unwrap();
        st.signer_device_id = "web-me".into();
        st.bindings[0].to = Some(To::Agent(s.team[0].members[0].agent.clone().unwrap()));
        assert!(line(&s).contains("Standing still"));
        s.agents[0].first_run_id = vec![3; 16];
        assert!(line(&s).contains("Running"));
        s.agents[0].first_run_id.clear();
        let mut other = s.flows[0].clone();
        let c = other.change.as_mut().unwrap();
        c.name = "other".into();
        c.flow_sha256 = vec![8; 32];
        c.statement = None;
        s.flows.insert(0, other);
        let both = line(&s);
        assert!(
            both.contains("other (Running)")
                && both.contains("Standing still")
                && both.contains("Laptop"),
            "{both}"
        );
        assert!(both.find("Standing still").unwrap() < both.find("Running").unwrap());
    }

    #[test]
    fn hand_distinguishes_a_paused_card_from_a_full_pause() {
        use agora_protocol::v1::TaskSnapshot;
        let mut s = snapshot(vec![], &format!("at_once = 5\n{TOML}"));
        let card = TaskSnapshot {
            task_id: "t-1".into(),
            project_id: "p".into(),
            flow_run: Some(run("tests", TaskFlowRunState::Paused)),
            ..Default::default()
        };
        let catalog = agora_i18n::Catalog::english();
        let text = |id: &str, args: &[(&str, Arg)]| catalog.render(id, args).unwrap_or_default();
        let line = |s: &Snapshot| super::super::flow_line(s, "p", None, &text).unwrap();
        s.tasks = vec![card.clone()];
        assert!(line(&s).contains("Running"));
        s.tasks.push(TaskSnapshot {
            task_id: "t-2".into(),
            flow_run: Some(run("review", TaskFlowRunState::Waiting)),
            ..card.clone()
        });
        let two = line(&s);
        assert!(
            two.contains("2/5 at once · 1 waiting for you · 1 paused"),
            "{two}"
        );
        for (locale, expected) in [
            ("en", "2/5 at once · 1 waiting for you · 1 paused"),
            ("tr", "Aynı anda 2/5 · 1 sizi bekliyor · 1 duraklatıldı"),
        ] {
            let language = agora_i18n::Catalog::for_locale(locale);
            let say = |id: &str, args: &[(&str, Arg)]| language.render(id, args).unwrap();
            let b = super::super::board(&s, "p", &[], &say);
            let mut terminal =
                ratatui::Terminal::new(ratatui::backend::TestBackend::new(80, 14)).unwrap();
            terminal
                .draw(|f| super::super::draw_board(f, &b, 0, "", "", &say, false))
                .unwrap();
            let shown = terminal
                .backend()
                .buffer()
                .content()
                .iter()
                .map(|c| c.symbol())
                .collect::<String>();
            assert!(shown.contains(expected), "{shown}");
        }
        s.tasks = (1..=5)
            .map(|id| TaskSnapshot {
                task_id: format!("t-{id}"),
                ..card.clone()
            })
            .collect();
        assert!(line(&s).contains("Paused · 5/5 at once"));
        s.tasks.truncate(1);
        let change = s.flows[0].change.as_mut().unwrap();
        change.name = "long-name".repeat(7);
        change.statement.as_mut().unwrap().expires_at_ms = NOW;
        s.tasks[0].flow_run.as_mut().unwrap().paused_why = "timeout".into();
        let timed = |s: &Snapshot, now| {
            let parsed = read_flows(s, "p", None);
            super::super::flow_line_read(s, "p", None, &parsed, Some(now), &text).unwrap()
        };
        assert!(timed(&s, NOW - 1).contains("Running · 1/5 at once · 1 paused"));
        let expired = timed(&s, NOW);
        assert_eq!(expired.matches("Paused").count(), 1);
        assert!(expired.contains("Paused · 1/5 at once"));
        assert!(!expired.contains("may have made changes"));
        s.flows[0].r#use = Some(agora_protocol::v1::FlowUse {
            tasks_taken: agora_core::flow_run::DEFAULT_TASKS,
            ..Default::default()
        });
        let spent = timed(&s, NOW - 1);
        assert_eq!(spent.matches("Paused").count(), 1);
        assert!(spent.contains("Paused · 1/5 at once"));
    }

    #[test]
    fn board_flow_pause_is_scoped_to_writer_project_and_flow_version() {
        use agora_protocol::v1::TaskSnapshot;
        let mut s = snapshot(vec![], TOML);
        let mut paused = run("tests", TaskFlowRunState::Paused);
        paused.paused_why = "lost".into();
        let card = TaskSnapshot {
            task_id: "t-1".into(),
            project_id: "p".into(),
            flow_run: Some(paused),
            ..Default::default()
        };
        let catalog = agora_i18n::Catalog::english();
        let text = |id: &str, args: &[(&str, Arg)]| catalog.render(id, args).unwrap_or_default();
        let line = |s: &Snapshot| super::super::flow_line(s, "p", None, &text).unwrap();
        s.tasks = vec![
            TaskSnapshot {
                local_board_node_id: "alpha".into(),
                ..card.clone()
            },
            TaskSnapshot {
                project_id: "q".into(),
                ..card.clone()
            },
        ];
        let mut other = card.clone();
        other.flow_run.as_mut().unwrap().flow_sha256 = vec![9; 32];
        s.tasks.push(other);
        assert!(line(&s).contains("Running"));
        s.tasks.push(card);
        let paused = line(&s);
        assert!(
            paused.contains("Paused") && paused.contains("did not report"),
            "{paused}"
        );
        s.tasks
            .last_mut()
            .unwrap()
            .flow_run
            .as_mut()
            .unwrap()
            .paused_why = "not-a-known-reason".into();
        let unknown = line(&s);
        assert!(
            unknown.contains("Paused")
                && !unknown.contains("not-a-known-reason")
                && !unknown.contains("did not report"),
            "{unknown}"
        );
    }

    // The same cases exercise liveFlowSource and pausedAt in flowLive.test.ts.
    #[test]
    fn board_flow_state_matches_the_window() {
        use agora_protocol::v1::{NodeSnapshot, TaskSnapshot};
        let rows: Vec<serde_json::Value> =
            serde_json::from_str(include_str!("../../tests/fixtures/flow-state.json")).unwrap();
        for row in rows {
            let mut a = agent("alpha/dev", "");
            a.run_id = vec![7; 16];
            let mut b = agent("beta/dev", "");
            b.node_id = "beta".into();
            b.run_id = vec![7; 16];
            let mut s = snapshot(vec![a, b], TOML);
            let change = s.flows[0].change.as_mut().unwrap();
            change.name = "dev".into();
            change.statement.as_mut().unwrap().signer_device_id = "web-me".into();
            for (i, node) in ["alpha", "beta"].into_iter().enumerate() {
                let mode = row[node].as_str().unwrap();
                s.nodes.push(NodeSnapshot {
                    node_id: node.into(),
                    hostname: if i == 0 { "Laptop" } else { "Server" }.into(),
                    online: mode != "offline",
                    trusted_device_ids: match mode {
                        "unknown" => vec![],
                        "refuses" => vec!["other".into()],
                        _ => vec!["web-me".into()],
                    },
                    ..Default::default()
                });
                if mode == "closed" {
                    s.agents[i].running = false;
                }
                if mode == "restarted" {
                    s.agents[i].run_id = vec![8; 16];
                }
            }
            for (i, state) in row["runs"].as_array().unwrap().iter().enumerate() {
                let mut flow_run = run(
                    "tests",
                    match state.as_str().unwrap() {
                        "paused" => TaskFlowRunState::Paused,
                        "ended" => TaskFlowRunState::Ended,
                        "waiting" => TaskFlowRunState::Waiting,
                        "running" => TaskFlowRunState::Running,
                        _ => panic!("unexpected case: {row}"),
                    },
                );
                if state == "paused" {
                    flow_run.paused_why = "lost".into();
                }
                s.tasks.push(TaskSnapshot {
                    task_id: format!("t-{i}"),
                    project_id: "p".into(),
                    flow_run: Some(flow_run),
                    ..Default::default()
                });
            }
            for (catalog, words, reason) in [
                (
                    agora_i18n::Catalog::english(),
                    ["Running", "Standing still", "Paused"],
                    "did not report",
                ),
                (
                    agora_i18n::Catalog::turkish(),
                    ["Çalışıyor", "İlerlemiyor", "Duraklatıldı"],
                    "bildirmedi",
                ),
            ] {
                let text =
                    |id: &str, args: &[(&str, Arg)]| catalog.render(id, args).unwrap_or_default();
                let board = super::super::board(&s, "p", &[], &text);
                let heading = board.flow.as_ref().unwrap();
                let word = match row["state"].as_str().unwrap() {
                    "still" => {
                        assert!(heading.contains("Laptop"), "{row}: {heading}");
                        words[1]
                    }
                    "paused" => {
                        assert!(heading.contains(reason), "{row}: {heading}");
                        words[2]
                    }
                    "running" => words[0],
                    _ => panic!("unexpected case: {row}"),
                };
                assert!(heading.contains(word), "{row}: {heading}");
                for width in [32, 140] {
                    let mut term =
                        ratatui::Terminal::new(ratatui::backend::TestBackend::new(width, 12))
                            .unwrap();
                    term.draw(|f| super::super::draw_board(f, &board, 0, "", "", &text, false))
                        .unwrap();
                    let buf = term.backend().buffer();
                    let line = (0..width).map(|x| buf[(x, 2)].symbol()).collect::<String>();
                    assert!(line.contains(word), "{width} {row}: {line}");
                }
            }
        }
    }

    #[test]
    fn a_reading_holds_by_the_table_the_node_and_the_hub_go_by() {
        let table = include_str!("../../../agora-mesh/tests/fixtures/plan-spent.json");
        let table: serde_json::Value = serde_json::from_str(table).unwrap();
        let rows = table["rows"].as_array().unwrap();
        for row in rows {
            let resets = row["resets"]
                .as_i64()
                .map_or(0, |ms| NOW.checked_add_signed(ms).unwrap());
            let percent = u32::try_from(row["percent"].as_u64().unwrap()).unwrap();
            let q = quota("alpha", row["window"].as_str().unwrap(), percent, resets);
            assert_eq!(holds(&q, NOW), row["holds"].as_bool().unwrap(), "{row}");
        }
        assert!(rows.len() > 5);
    }

    #[test]
    fn a_waiting_give_names_a_plan_limit_only_when_every_agent_of_the_part_is_at_one() {
        let give = run("give-developer", TaskFlowRunState::Waiting);
        let one = snapshot(vec![agent("alpha/agent-1", "")], TOML);
        let both = [
            quota("alpha", "five_hour", 96, NOW + 80 * MIN),
            quota("alpha", "seven_day", 100, NOW + 180 * MIN),
        ];
        // Free only once every window has reset: the later one decides, and is named.
        assert_eq!(
            says(&one, &give, false, &both),
            "Developer: plan limit (Seven days), resets in 3 h 0 min"
        );
        assert_eq!(says(&one, &give, false, &[]), "Waiting for Developer");
        assert_eq!(
            says(
                &one,
                &run("give-developer", TaskFlowRunState::Running),
                false,
                &both
            ),
            ""
        );
        // Of two agents the one free first decides; one with room means no plan limit at all.
        let mut other = agent("beta/agent-1", "");
        other.node_id = "beta".into();
        let two = snapshot(vec![agent("alpha/agent-1", ""), other], TOML);
        assert_eq!(says(&two, &give, false, &both), "Waiting for Developer");
        let mut all = both.to_vec();
        all.push(quota("beta", "five_hour", 95, NOW + 20 * MIN));
        assert_eq!(
            says(&two, &give, false, &all),
            "Developer: plan limit (Five hours), resets in 20 min"
        );
        // Two accounts of the tool on one machine: a reading does not say whose it is.
        let accounts = snapshot(
            vec![agent("alpha/agent-1", "a"), agent("alpha/agent-2", "b")],
            TOML,
        );
        assert_eq!(
            says(&accounts, &give, false, &both),
            "Waiting for Developer"
        );
    }

    #[test]
    fn terminal_wait_words_match_the_window_in_both_languages() {
        for (locale, source) in [
            ("en", include_str!("../../../../locales/en/web.ftl")),
            ("tr", include_str!("../../../../locales/tr/web.ftl")),
        ] {
            let tui = agora_i18n::Catalog::for_locale(locale);
            let mut web = agora_i18n::Catalog::default();
            web.add_source(source);
            for id in [
                "flow-run-waiting-you",
                "flow-step-wait-reported",
                "flow-step-wait-given-back",
                "flow-step-wait-review-decided",
                "flow-use-up-to",
            ] {
                assert_eq!(
                    tui.source(&format!("tui-{id}")),
                    Some(web.source(id).unwrap()),
                    "{locale}: {id}"
                );
            }
            assert_eq!(
                tui.source("tui-task-flow-your-review"),
                Some(web.source("flow-run-your-review").unwrap())
            );
        }
    }

    #[test]
    fn timed_wait_names_the_limit_instead_of_counting_down() {
        let flow = include_str!("../../../../manifests/flows/timed-dev-review.toml");
        let run = run("wait-developer", TaskFlowRunState::Waiting);
        for (seconds, en, tr) in [
            (7200, "2 h", "2 sa"),
            (120, "2 min", "2 dk"),
            (61, "61 s", "61 sn"),
        ] {
            let s = snapshot(vec![], &flow.replace("7200", &seconds.to_string()));
            let flows = read_flows(&s, "p", None);
            for (locale, expected) in [
                ("en", format!("Wait until it is reported · up to {en}")),
                ("tr", format!("Raporlanmasını bekle · en çok {tr}")),
            ] {
                let lang = agora_i18n::Catalog::for_locale(locale);
                let say = |id: &str, args: &[(&str, Arg)]| lang.render(id, args).unwrap();
                let line = run_waits_for(&s, ("p", None, &flows), (&run, false), &[], NOW, &say);
                assert_eq!(line.as_deref(), Some(expected.as_str()));
            }
        }
    }

    #[test]
    fn waiting_card_detail_names_the_step_in_both_languages() {
        use agora_protocol::v1::TaskSnapshot;
        use ratatui::layout::Rect;
        let mut s = snapshot(vec![], TOML);
        s.tasks.push(TaskSnapshot {
            task_id: "t-1".into(),
            project_id: "p".into(),
            flow_run: Some(run("tests", TaskFlowRunState::Waiting)),
            ..Default::default()
        });
        let mut missing = Vec::new();
        for (locale, wait, step) in [
            ("en", "Waiting for a check", "Step · tests"),
            ("tr", "Denetim bekleniyor", "Adım · tests"),
        ] {
            let language = agora_i18n::Catalog::for_locale(locale);
            let say = |id: &str, args: &[(&str, Arg)]| language.render(id, args).unwrap();
            let mut board = super::super::board(&s, "p", &[], &say);
            board.say_flow_waits(&s, &[], NOW, &say);
            let card = board.cards()[0].1;
            let body = super::super::tasks::detail_lines(
                Some(card),
                &Default::default(),
                None,
                NOW,
                &str::to_owned,
                &say,
            );
            for width in [80, 120] {
                let area = Rect::new(0, 0, width, 24);
                let (page, ..) = crate::app::text_page(area, &[], &body, 0, &[]);
                let (_, rows) = crate::app::dialog_layout(area, &page);
                assert!(rows.iter().any(|r| r.trim() == step), "{rows:?}");
                if !rows
                    .windows(2)
                    .any(|r| r[0].trim() == wait && r[1].trim() == step)
                {
                    missing.push((locale, width, rows));
                }
            }
        }
        assert!(missing.is_empty(), "{missing:?}");
    }

    #[test]
    fn only_a_matching_wait_explains_the_step() {
        let s = snapshot(vec![], TOML);
        let mut r = run("tests", TaskFlowRunState::Waiting);
        r.flow_sha256.clear();
        assert_eq!(says(&s, &r, false, &[]), "");
        for (step, state) in [
            ("check", TaskFlowRunState::Waiting),
            ("tests", TaskFlowRunState::Running),
            ("tests", TaskFlowRunState::Paused),
        ] {
            assert_eq!(says(&s, &run(step, state), false, &[]), "");
        }
        let ask = TOML.replace("for = \"review\"", "for = \"go_on\"\ntext = \"Continue?\"");
        let r = run("review", TaskFlowRunState::Waiting);
        assert_eq!(
            says(&snapshot(vec![], &ask), &r, false, &[]),
            "Waiting for you"
        );
        let r = run("wait-developer", TaskFlowRunState::Waiting);
        let back = TOML.replacen("\"reported\"", "\"given_back\"", 1);
        assert_eq!(
            says(&snapshot(vec![], &back), &r, false, &[]),
            "Wait until it is given back"
        );
        assert_eq!(says(&s, &r, false, &[]), "Wait until it is reported");
    }

    #[test]
    fn a_report_handed_in_waits_for_the_person_where_the_flow_waits_for_the_decision() {
        // A `wait` has no `returned` way (t-17355): the ready flow's line goes with the question.
        let returned = TOML.lines().find(|l| l.starts_with("returned = ")).unwrap();
        let decided = TOML.replace(
            &format!("kind = \"ask\"\nfor = \"review\"\n{returned}"),
            "kind = \"wait\"\nfor = \"review_decided\"",
        );
        assert_ne!(decided, TOML);
        let r = run("review", TaskFlowRunState::Waiting);
        let agents = vec![agent("alpha/agent-1", "")];
        let s = snapshot(agents.clone(), &decided);
        assert_eq!(says(&s, &r, true, &[]), "Waiting for your review");
        assert_eq!(says(&s, &r, false, &[]), "Wait until its Review is decided");
        assert_eq!(
            says(&snapshot(agents, TOML), &r, true, &[]),
            "Waiting for your review"
        );
    }

    #[test]
    fn the_boards_flow_line_names_each_part_at_its_limit() {
        let s = snapshot(vec![agent("alpha/agent-1", "")], TOML);
        let t = |id: &str, _: &[(&str, Arg)]| id.to_owned();
        let at = |q: &[AgentQuotaObserved]| {
            parts_at_limit(&s, ("p", None, &read_flows(&s, "p", None)), q, NOW, &t)
        };
        assert_eq!(
            at(&[quota("alpha", "five_hour", 96, NOW + MIN)]),
            ["tui-flow-plan-limit"]
        );
        assert!(at(&[quota("alpha", "five_hour", 90, NOW + MIN)]).is_empty());
    }

    /// Several flows run on one board: a run is read by its own flow wherever that stands in the list, and a limit of a part they share
    /// is said once.
    #[test]
    fn with_several_flows_on_a_board_a_run_is_read_by_its_own() {
        let mut s = snapshot(vec![agent("alpha/agent-1", "")], TOML);
        let mut other = s.flows[0].clone();
        other.change.as_mut().unwrap().flow_sha256 = vec![8; 32];
        s.flows.insert(0, other);
        let q = [quota("alpha", "five_hour", 96, NOW + 20 * MIN)];
        let mut give = run("give-developer", TaskFlowRunState::Waiting);
        let limited = "Developer: plan limit (Five hours), resets in 20 min";
        assert_eq!(says(&s, &give, false, &q), limited);
        give.flow_sha256 = vec![8; 32];
        assert_eq!(says(&s, &give, false, &q), limited);
        give.flow_sha256 = vec![9; 32];
        assert_eq!(says(&s, &give, false, &q), "");
        let t = |id: &str, _: &[(&str, Arg)]| id.to_owned();
        let at =
            |s: &Snapshot| parts_at_limit(s, ("p", None, &read_flows(s, "p", None)), &q, NOW, &t);
        assert_eq!(at(&s).len(), 1);
        s.flows[1].change.as_mut().unwrap().state = FlowState::Stopped.into();
        s.flows[0].change.as_mut().unwrap().state = FlowState::Stopped.into();
        assert!(at(&s).is_empty());
    }
}
