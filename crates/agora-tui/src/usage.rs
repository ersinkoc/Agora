//! M8.9: the Usage panel in the terminal client, as the web window's (`apps/web/src/net/usageView.ts`, `net/quota.ts`): tokens and
//! context per machine, project and agent, heaviest first, and the plan limits the tools reported (ADR-0091). No money anywhere, and a
//! limit is only ever what a tool reported: with no reading the answer is "no information", never a number worked out. Pure: the
//! clock is a parameter.

use agora_protocol::v1::{AgentQuotaObserved, AgentSnapshot, NodeSnapshot, Snapshot};

use crate::app::Row;

/// From this percentage a window is getting full, and from the second it is almost used up (the web's `WARN_PERCENT`, `CRITICAL_PERCENT`).
pub const WARN_PERCENT: u32 = 80;
pub const CRITICAL_PERCENT: u32 = 95;
const FALLBACK_WINDOW_MIN: u64 = 300;
/// The kinds known to have plan limits a tool can report (the web's `PLAN_TOOLS`).
pub const PLAN_TOOLS: [&str; 3] = ["codex", "claude-code", "claude"];

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct UsageAgent {
    pub name: String,
    pub tokens: u64,
    pub context_pct: Option<u32>,
    pub running: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Group {
    pub project: String,
    pub machine: String,
    pub tokens: u64,
    pub agents: Vec<UsageAgent>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MachineUse {
    pub machine: String,
    pub tokens: u64,
    pub agents: usize,
}

/// A window's reading at the clock: fresh, older than the window is long (stale), or its reset time has passed (reset: the old
/// percentage is not shown).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LimitState {
    Fresh,
    Stale,
    Reset,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Bar {
    pub window: String,
    pub state: LimitState,
    /// `None` once reset.
    pub percent: Option<u32>,
    pub resets_at_ms: u64,
    pub age_ms: u64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ToolLimits {
    pub tool: String,
    /// Each machine's own reading (two machines on one account may disagree for a moment), by machine name; bars shortest first.
    pub machines: Vec<(String, Vec<Bar>)>,
    /// Sets of two or more machines (indexes into `machines`) whose readings agree now, shown as one account ([`twin_sets`]).
    pub folds: Vec<Vec<usize>>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Usage {
    pub total_tokens: u64,
    pub agents: usize,
    pub by_machine: Vec<MachineUse>,
    pub by_project: Vec<Group>,
    pub limits: Vec<ToolLimits>,
    /// Kinds with plan limits that have agents here and no reading from any machine.
    pub unknown: Vec<String>,
    pub now_ms: u64,
}

impl Usage {
    /// Nothing to show: no tokens, no context level, and no plan limit read or missing.
    pub fn is_empty(&self) -> bool {
        self.total_tokens == 0
            && self
                .by_project
                .iter()
                .all(|g| g.agents.iter().all(|a| a.context_pct.is_none()))
            && self.limits.is_empty()
            && self.unknown.is_empty()
    }
}

/// The window's length in minutes from its label (`five_hour`, `seven_day`, `minutes:<n>`); `None` for another label.
pub fn window_minutes(window: &str) -> Option<u64> {
    match window {
        "five_hour" => Some(300),
        "seven_day" => Some(10_080),
        w => w
            .strip_prefix("minutes:")
            .filter(|n| (1..=7).contains(&n.len()) && n.bytes().all(|b| b.is_ascii_digit()))
            .and_then(|n| n.parse().ok())
            .filter(|n| *n > 0),
    }
}

/// The state of one reading at `now_ms` (the web's `classify`): an age is never negative, and a reset time that has passed is a reset.
pub fn classify(q: &AgentQuotaObserved, now_ms: u64) -> (LimitState, u64) {
    let age = now_ms.saturating_sub(q.observed_at_ms);
    if q.resets_at_ms == 0 || now_ms >= q.resets_at_ms {
        return (LimitState::Reset, age);
    }
    let length = window_minutes(&q.window).unwrap_or(FALLBACK_WINDOW_MIN) * 60_000;
    (
        if age > length {
            LimitState::Stale
        } else {
            LimitState::Fresh
        },
        age,
    )
}

fn host(n: &NodeSnapshot) -> String {
    crate::render::plain(crate::split::machine_name(n)).replace('\n', " ")
}

impl Usage {
    /// The panel for `s`: `rows` give the names agents go by in the tree, `quotas` are the readings the hub replayed and sent.
    pub fn of(s: &Snapshot, rows: &[Row], quotas: &[AgentQuotaObserved], now_ms: u64) -> Self {
        let machine_name = |node: &str| {
            s.nodes
                .iter()
                .find(|n| n.node_id == node)
                .map_or_else(|| crate::render::plain(node).replace('\n', " "), host)
        };
        let name = |a: &AgentSnapshot| {
            rows.iter()
                .find(|r| !r.header && r.id == a.agent_id)
                .map(|r| r.label.trim().trim_start_matches('↳').trim().to_string())
                .filter(|l| !l.is_empty())
                .unwrap_or_else(|| crate::split::agent_label(s, &a.agent_id))
        };
        let mut u = Usage {
            agents: s.agents.len(),
            now_ms,
            ..Usage::default()
        };
        let mut machines: Vec<(String, MachineUse)> = Vec::new();
        let mut groups: Vec<(String, Group)> = Vec::new();
        for a in &s.agents {
            let tokens = a.input_tokens.saturating_add(a.output_tokens);
            u.total_tokens = u.total_tokens.saturating_add(tokens);
            match machines.iter_mut().find(|(id, _)| *id == a.node_id) {
                Some((_, m)) => {
                    m.tokens = m.tokens.saturating_add(tokens);
                    m.agents += 1;
                }
                None => machines.push((
                    a.node_id.clone(),
                    MachineUse {
                        machine: machine_name(&a.node_id),
                        tokens,
                        agents: 1,
                    },
                )),
            }
            let project = crate::split::project_name(s, a);
            let key = format!("{}\u{0}{project}", a.node_id);
            let agent = UsageAgent {
                name: name(a),
                tokens,
                context_pct: (a.context_window > 0).then(|| {
                    u32::try_from(
                        a.context_tokens
                            .saturating_mul(100)
                            .saturating_add(a.context_window / 2)
                            / a.context_window,
                    )
                    .unwrap_or(100)
                    .min(100)
                }),
                running: a.running,
            };
            match groups.iter_mut().find(|(k, _)| *k == key) {
                Some((_, g)) => {
                    g.tokens = g.tokens.saturating_add(tokens);
                    g.agents.push(agent);
                }
                None => groups.push((
                    key,
                    Group {
                        project,
                        machine: machine_name(&a.node_id),
                        tokens,
                        agents: vec![agent],
                    },
                )),
            }
        }
        u.by_machine = machines.into_iter().map(|(_, m)| m).collect();
        u.by_machine.sort_by_key(|m| std::cmp::Reverse(m.tokens));
        u.by_project = groups.into_iter().map(|(_, g)| g).collect();
        u.by_project.sort_by_key(|g| std::cmp::Reverse(g.tokens));
        for g in &mut u.by_project {
            g.agents.sort_by_key(|a| std::cmp::Reverse(a.tokens));
        }
        let tools = tool_limits(quotas, &machine_name, now_ms);
        let mut unknown: Vec<String> = s
            .agents
            .iter()
            .map(|a| a.kind.as_str())
            .filter(|k| PLAN_TOOLS.contains(k) && !tools.iter().any(|t| t.tool == *k))
            .map(str::to_string)
            .collect();
        unknown.sort();
        unknown.dedup();
        u.limits = tools;
        u.unknown = unknown;
        u
    }
}

/// Plan limits: per tool, per machine, one bar per window, shortest first, and the machines whose readings agree folded (ADR-0156
/// Amendment A). `machine_name` names the node an observation came from.
pub fn tool_limits(
    quotas: &[AgentQuotaObserved],
    machine_name: &dyn Fn(&str) -> String,
    now_ms: u64,
) -> Vec<ToolLimits> {
    let mut rows: Vec<(String, &AgentQuotaObserved)> = quotas
        .iter()
        .map(|q| (machine_name(&q.node_id), q))
        .collect();
    rows.sort_by(|(x, a), (y, b)| (&a.tool, x, &a.node_id).cmp(&(&b.tool, y, &b.node_id)));
    let mut tools: Vec<ToolLimits> = Vec::new();
    let mut last_node = "";
    for (machine, q) in rows {
        let new_tool = tools.last().is_none_or(|t| t.tool != q.tool);
        if new_tool {
            tools.push(ToolLimits {
                tool: q.tool.clone(),
                machines: Vec::new(),
                folds: Vec::new(),
            });
        }
        if let Some(t) = tools.last_mut() {
            if new_tool || q.node_id != last_node {
                t.machines.push((machine, Vec::new()));
                last_node = &q.node_id;
            }
            if let Some((_, bars)) = t.machines.last_mut() {
                let (state, age_ms) = classify(q, now_ms);
                bars.push(Bar {
                    window: q.window.clone(),
                    state,
                    percent: (state != LimitState::Reset).then_some(q.used_percent.min(100)),
                    resets_at_ms: q.resets_at_ms,
                    age_ms,
                });
            }
        }
    }
    for t in &mut tools {
        for (_, bars) in &mut t.machines {
            bars.sort_by(|x, y| {
                window_minutes(&x.window)
                    .unwrap_or(u64::MAX)
                    .cmp(&window_minutes(&y.window).unwrap_or(u64::MAX))
                    .then_with(|| x.window.cmp(&y.window))
            });
        }
        t.folds = twin_sets(&t.machines, now_ms);
    }
    tools
}

/// Reset instants of one window may differ by at most this much between two machines (the web's `TWIN_RESET_MS`).
const TWIN_RESET_MS: u64 = 5_000;
/// Two samples compare only when taken within this long of each other, and then their percentages may differ by `TWIN_PERCENT` (the web's).
const TWIN_OVERLAP_MS: u64 = 120_000;
const TWIN_PERCENT: u32 = 5;
/// A sample is evidence only while this recent (the web's `TWIN_MAX_AGE_MS`).
const TWIN_MAX_AGE_MS: u64 = 6 * 60 * 60_000;
/// A window is idle when its reset instant is this close to "observed plus its full length": it rolls with every reading.
const IDLE_SLACK_MS: u64 = 6 * 60_000;

/// Whether a reading can say which account's window it is: fresh, at most six hours old, something used, and a reset instant fixed by the
/// account rather than rolling (an idle window reports "now plus its length"). The web's `isEvidence`; the golden cases pin both.
fn is_evidence(b: &Bar, now_ms: u64) -> bool {
    let (LimitState::Fresh, Some(p), Some(minutes)) =
        (b.state, b.percent, window_minutes(&b.window))
    else {
        return false;
    };
    if b.age_ms > TWIN_MAX_AGE_MS || p == 0 {
        return false;
    }
    let observed = i128::from(now_ms) - i128::from(b.age_ms);
    (i128::from(b.resets_at_ms) - observed - i128::from(minutes) * 60_000).unsigned_abs()
        > u128::from(IDLE_SLACK_MS)
}

/// `Some(true)`: the two machines share at least one evidence window and none disagrees. `Some(false)`: a shared evidence window
/// contradicts. `None`: no shared evidence window agrees (the web's `pairVerdict`).
fn twins(a: &[Bar], b: &[Bar], now_ms: u64) -> Option<bool> {
    let mut agreed = 0;
    for x in a.iter().filter(|x| is_evidence(x, now_ms)) {
        let Some(y) = b
            .iter()
            .find(|o| o.window == x.window && is_evidence(o, now_ms))
        else {
            continue;
        };
        if x.resets_at_ms.abs_diff(y.resets_at_ms) > TWIN_RESET_MS {
            return Some(false);
        }
        if x.age_ms.abs_diff(y.age_ms) > TWIN_OVERLAP_MS {
            continue;
        }
        if x.percent.unwrap_or(0).abs_diff(y.percent.unwrap_or(0)) > TWIN_PERCENT {
            return Some(false);
        }
        agreed += 1;
    }
    (agreed > 0).then_some(true)
}

/// The machines (by index, two or more per set) whose readings are twins of every other machine of the set, per ADR-0156 Amendment A:
/// machines in name order, each joining the first set it is a twin of every member of, else starting one. Never a chain of pairs;
/// nothing is remembered. `machines` must be sorted by name, as [`tool_limits`] leaves them.
pub fn twin_sets(machines: &[(String, Vec<Bar>)], now_ms: u64) -> Vec<Vec<usize>> {
    let mut sets: Vec<Vec<usize>> = Vec::new();
    for (i, (_, bars)) in machines.iter().enumerate() {
        match sets.iter_mut().find(|set| {
            set.iter()
                .all(|&o| twins(&machines[o].1, bars, now_ms) == Some(true))
        }) {
            Some(set) => set.push(i),
            None => sets.push(vec![i]),
        }
    }
    sets.retain(|s| s.len() >= 2);
    sets
}

/// One window per bar for a set of machines folded as one account: the freshest reading of each window (fresh before out of date
/// before reset, then the newest), shortest window first (the web's `plansOf`).
pub fn merged_bars(machines: &[(String, Vec<Bar>)], set: &[usize]) -> Vec<Bar> {
    let rank = |b: &Bar| match b.state {
        LimitState::Fresh => 0,
        LimitState::Stale => 1,
        LimitState::Reset => 2,
    };
    let mut out: Vec<Bar> = Vec::new();
    for &i in set {
        for b in &machines[i].1 {
            match out.iter_mut().find(|o| o.window == b.window) {
                Some(o) if (rank(b), b.age_ms) < (rank(o), o.age_ms) => *o = b.clone(),
                Some(_) => {}
                None => out.push(b.clone()),
            }
        }
    }
    out.sort_by(|x, y| {
        window_minutes(&x.window)
            .unwrap_or(u64::MAX)
            .cmp(&window_minutes(&y.window).unwrap_or(u64::MAX))
            .then_with(|| x.window.cmp(&y.window))
    });
    out
}

/// "1.2k", "3.4M": a count in a few characters.
pub fn short(n: u64) -> String {
    if n >= 1_000_000 {
        format!("{:.1}M", n as f64 / 1e6)
    } else if n >= 1_000 {
        format!("{:.1}k", n as f64 / 1e3)
    } else {
        n.to_string()
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    fn agent(node: &str, id: &str, kind: &str, tokens: u64, folder: &str) -> AgentSnapshot {
        AgentSnapshot {
            agent_id: format!("{node}/{id}"),
            node_id: node.into(),
            kind: kind.into(),
            input_tokens: tokens,
            running: true,
            folder: folder.into(),
            ..Default::default()
        }
    }

    fn quota(
        node: &str,
        tool: &str,
        window: &str,
        used: u32,
        observed: u64,
        resets: u64,
    ) -> AgentQuotaObserved {
        AgentQuotaObserved {
            node_id: node.into(),
            tool: tool.into(),
            window: window.into(),
            used_percent: used,
            resets_at_ms: resets,
            source: "file".into(),
            observed_at_ms: observed,
        }
    }

    #[test]
    fn tokens_and_context_add_up_by_machine_and_project_heaviest_first() {
        let mut big = agent("b", "agent-1", "codex", 5_000, "/w/api");
        big.context_tokens = 62_000;
        big.context_window = 100_000;
        let s = Snapshot {
            nodes: vec![
                NodeSnapshot {
                    node_id: "a".into(),
                    hostname: "alpha".into(),
                    ..Default::default()
                },
                NodeSnapshot {
                    node_id: "b".into(),
                    hostname: "beta".into(),
                    ..Default::default()
                },
            ],
            agents: vec![
                agent("a", "agent-1", "shell", 100, "/w/web"),
                agent("a", "agent-2", "shell", 300, "/w/web"),
                big,
            ],
            ..Default::default()
        };
        let u = Usage::of(&s, &[], &[], 0);
        assert_eq!(u.total_tokens, 5_400);
        assert_eq!(u.agents, 3);
        assert_eq!(
            u.by_machine
                .iter()
                .map(|m| (m.machine.as_str(), m.tokens, m.agents))
                .collect::<Vec<_>>(),
            [("beta", 5_000, 1), ("alpha", 400, 2)]
        );
        assert_eq!(u.by_project[0].project, "api");
        assert_eq!(u.by_project[0].agents[0].context_pct, Some(62));
        assert_eq!(u.by_project[1].project, "web");
        assert_eq!(
            u.by_project[1]
                .agents
                .iter()
                .map(|a| a.tokens)
                .collect::<Vec<_>>(),
            [300, 100]
        );
        // codex has plan limits and reported none.
        assert_eq!(u.unknown, ["codex"]);
        assert!(!u.is_empty());
    }

    #[test]
    fn a_plan_limit_is_fresh_stale_or_reset_and_never_shown_once_reset() {
        let h = 3_600_000;
        let s = Snapshot {
            nodes: vec![NodeSnapshot {
                node_id: "b".into(),
                hostname: "beta".into(),
                ..Default::default()
            }],
            agents: vec![agent("b", "agent-1", "codex", 0, "")],
            ..Default::default()
        };
        let now = 100 * h;
        let quotas = [
            quota("b", "codex", "seven_day", 40, now - 6 * h, now + 24 * h),
            quota("b", "codex", "five_hour", 82, now - h, now + 2 * h),
            quota("b", "codex", "minutes:45", 99, now - 2 * h, now + 10 * h),
            quota("b", "codex", "minutes:30", 70, now - 10 * h, now - 1),
        ];
        let u = Usage::of(&s, &[], &quotas, now);
        assert!(u.unknown.is_empty());
        let bars = &u.limits[0].machines[0].1;
        assert_eq!(
            bars.iter()
                .map(|b| (b.window.as_str(), b.state, b.percent))
                .collect::<Vec<_>>(),
            [
                ("minutes:30", LimitState::Reset, None),
                ("minutes:45", LimitState::Stale, Some(99)),
                ("five_hour", LimitState::Fresh, Some(82)),
                ("seven_day", LimitState::Fresh, Some(40)),
            ]
        );
        // A reading "from the future" is just now; no reset time is a reset.
        assert_eq!(
            classify(
                &quota("b", "codex", "five_hour", 1, now + h, now + 2 * h),
                now
            ),
            (LimitState::Fresh, 0)
        );
        assert_eq!(
            classify(&quota("b", "codex", "five_hour", 1, now, 0), now).0,
            LimitState::Reset
        );
        assert_eq!(window_minutes("minutes:12345678"), None);
        assert_eq!(window_minutes("minutes:0"), None);
        assert_eq!(window_minutes("hours:5"), None);
    }

    /// ADR-0156 Amendment A: the same golden cases as the web's `quotaTwinsGolden.test.ts`: the same readings fold the same machines.
    #[test]
    fn twin_readings_fold_as_the_shared_golden_cases_say() {
        let golden: serde_json::Value =
            serde_json::from_str(include_str!("../tests/golden/quota-twins.json")).unwrap();
        let cases = golden["cases"].as_array().unwrap();
        assert!(cases.len() > 10);
        for case in cases {
            let name = case["name"].as_str().unwrap();
            let now = case["now"].as_u64().unwrap();
            let quotas: Vec<AgentQuotaObserved> = case["readings"]
                .as_array()
                .unwrap()
                .iter()
                .map(|r| {
                    quota(
                        r["machine"].as_str().unwrap(),
                        r["tool"].as_str().unwrap(),
                        r["window"].as_str().unwrap(),
                        u32::try_from(r["used_percent"].as_u64().unwrap()).unwrap(),
                        r["observed_at_ms"].as_u64().unwrap(),
                        r["resets_at_ms"].as_u64().unwrap(),
                    )
                })
                .collect();
            let mut got: Vec<(String, Vec<String>)> = Vec::new();
            for t in tool_limits(&quotas, &|n| n.to_string(), now) {
                for set in &t.folds {
                    got.push((
                        t.tool.clone(),
                        set.iter().map(|&i| t.machines[i].0.clone()).collect(),
                    ));
                }
            }
            got.sort();
            let mut want: Vec<(String, Vec<String>)> = case["folds"]
                .as_array()
                .unwrap()
                .iter()
                .map(|f| {
                    (
                        f["tool"].as_str().unwrap().to_string(),
                        f["machines"]
                            .as_array()
                            .unwrap()
                            .iter()
                            .map(|m| m.as_str().unwrap().to_string())
                            .collect(),
                    )
                })
                .collect();
            want.sort();
            assert_eq!(got, want, "{name}");
        }
    }

    #[test]
    fn counts_are_short() {
        assert_eq!(short(999), "999");
        assert_eq!(short(1_250), "1.2k");
        assert_eq!(short(3_400_000), "3.4M");
    }

    #[test]
    fn f474_usage_of_saturates_context_pct() {
        let mut s = agora_protocol::v1::Snapshot::default();
        s.agents.push(agora_protocol::v1::AgentSnapshot {
            agent_id: "a1".into(),
            context_tokens: u64::MAX,
            context_window: 100,
            ..Default::default()
        });
        let u = Usage::of(&s, &[], &[], 0);
        assert_eq!(u.by_project[0].agents[0].context_pct, Some(100));
    }

    #[test]
    fn two_nodes_with_the_same_display_name_keep_separate_limit_rows() {
        let now = 1_700_000_000_000;
        let q = |node_id: &str, pct: u32| AgentQuotaObserved {
            node_id: node_id.into(),
            tool: "codex".into(),
            window: "five_hour".into(),
            used_percent: pct,
            resets_at_ms: now + 3_600_000,
            observed_at_ms: now - 1_000,
            ..Default::default()
        };
        let limits = tool_limits(&[q("n2", 70), q("n1", 20)], &|_| "laptop".into(), now);
        assert_eq!(limits.len(), 1);
        assert_eq!(limits[0].machines.len(), 2);
        assert_eq!(limits[0].machines[0].1.len(), 1);
        assert_eq!(limits[0].machines[1].1.len(), 1);
        let pcts: Vec<Option<u32>> = limits[0]
            .machines
            .iter()
            .map(|(_, b)| b[0].percent)
            .collect();
        assert_eq!(pcts, vec![Some(20), Some(70)]);
    }

    #[test]
    fn usage_shows_renamed_machine_display_name() {
        let s = Snapshot {
            nodes: vec![NodeSnapshot {
                node_id: "n1".into(),
                hostname: "ubuntu-01".into(),
                display_name: "Build box".into(),
                online: true,
                ..Default::default()
            }],
            agents: vec![AgentSnapshot {
                agent_id: "n1/agent-1".into(),
                node_id: "n1".into(),
                input_tokens: 100,
                ..Default::default()
            }],
            ..Default::default()
        };
        let u = Usage::of(&s, &[], &[], 0);
        assert_eq!(u.by_machine[0].machine, "Build box");
        assert_eq!(u.by_project[0].machine, "Build box");
    }
}
