//! M8.9: an agent's helper permissions in the terminal client, as the web window lists them (`apps/web/src/App.tsx` `helperGrants`):
//! what the agent may still start without asking on its own machine (ADR-0057, a grant its machine keeps for it), and the standing
//! grants other machines gave it or the chain it roots (ADR-0119 decision 12, each kept by the machine that gave it). Revoking one asks
//! the machine that keeps it; ending access needs no signature. Pure: the machines' lists in, rows and lines out. Names and folders come
//! from machines and agents: they are shown as plain text on one line.

use agora_i18n::{key, Arg};
use agora_protocol::v1::GrantListResult;

use crate::board::one_line;
use crate::render::Text;

/// One permission as the list shows it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct HelperGrant {
    pub grant_id: String,
    /// The machine that keeps it (where a revoke goes), and its name.
    pub machine: String,
    pub machine_name: String,
    /// The kind it covers; empty for any kind (a standing grant with `any_kind`).
    pub kind: String,
    pub folder: String,
    /// A standing grant from another machine: how many may run at once there; `None` for the agent's own machine's grant.
    pub max_running: Option<u32>,
    /// Starts left (a local grant), or places free now (a standing one).
    pub remaining: u32,
}

/// The agent `local_agent`'s own machine's helper grants for it (`mesh.agent_start` scoped to `agent:<local_agent>`).
pub fn local_grants(
    list: &GrantListResult,
    machine: &str,
    machine_name: &str,
    local_agent: &str,
) -> Vec<HelperGrant> {
    let scope = format!("agent:{local_agent}");
    list.grants
        .iter()
        .filter(|g| g.scope == scope && g.commands.iter().any(|c| c == "mesh.agent_start"))
        .map(|g| HelperGrant {
            grant_id: g.grant_id.clone(),
            machine: machine.to_string(),
            machine_name: machine_name.to_string(),
            kind: g.kind.clone(),
            folder: g.folder.clone(),
            max_running: None,
            remaining: g.remaining,
        })
        .collect()
}

/// The standing grants `keeper` keeps for `origin_node`'s agent `local_agent`: given to that run, or to a chain it roots.
pub fn standing_grants(
    list: &GrantListResult,
    keeper: &str,
    keeper_name: &str,
    origin_node: &str,
    local_agent: &str,
) -> Vec<HelperGrant> {
    list.remote_grants
        .iter()
        .filter(|g| {
            g.origin_node == origin_node
                && (g.origin_agent == local_agent
                    || (g.chain && g.root_node == origin_node && g.root_agent == local_agent))
        })
        .map(|g| HelperGrant {
            grant_id: g.grant_id.clone(),
            machine: keeper.to_string(),
            machine_name: keeper_name.to_string(),
            kind: if g.any_kind {
                String::new()
            } else {
                g.kind.clone()
            },
            folder: g.folder.clone(),
            max_running: Some(g.max_running),
            remaining: g.max_running.saturating_sub(g.running),
        })
        .collect()
}

/// The list's lines: each permission (the chosen one marked) and the keys. `failed`: a machine could not be asked.
pub fn lines(
    agent: &str,
    grants: &[HelperGrant],
    selected: usize,
    failed: bool,
    t: Text<'_>,
) -> Vec<String> {
    let mut out = vec![
        t(
            key!("tui-helpers-title"),
            &[("agent", Arg::Str(one_line(agent, 64)))],
        ),
        String::new(),
    ];
    if grants.is_empty() {
        out.push(t(key!("tui-helpers-none"), &[]));
    }
    for (i, g) in grants.iter().enumerate() {
        let kind = if g.kind.is_empty() {
            t(key!("tui-helpers-any-kind"), &[])
        } else {
            one_line(&g.kind, 32)
        };
        let n = |v: u32| Arg::Num(i64::from(v));
        let what = match g.max_running {
            None => t(
                key!("tui-helpers-local"),
                &[
                    ("kind", Arg::Str(kind)),
                    ("folder", Arg::Str(one_line(&g.folder, 120))),
                    ("remaining", n(g.remaining)),
                ],
            ),
            Some(max) => t(
                key!("tui-helpers-standing"),
                &[
                    ("kind", Arg::Str(kind)),
                    ("folder", Arg::Str(one_line(&g.folder, 120))),
                    ("machine", Arg::Str(one_line(&g.machine_name, 64))),
                    ("max", n(max)),
                    ("free", n(g.remaining)),
                ],
            ),
        };
        out.push(format!("{} {what}", if i == selected { "▶" } else { " " }));
    }
    if failed {
        out.push(String::new());
        out.push(t(key!("tui-helpers-partial"), &[]));
    }
    out.push(String::new());
    out.push(t(
        if grants.is_empty() {
            key!("tui-helpers-keys-empty")
        } else {
            key!("tui-helpers-keys")
        },
        &[],
    ));
    out
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;
    use agora_protocol::v1::{GrantInfo, RemoteGrantInfo};

    fn text(id: &str, args: &[(&str, Arg)]) -> String {
        let mut s = id.to_string();
        for (k, v) in args {
            match v {
                Arg::Num(n) => s.push_str(&format!(" {k}={n}")),
                Arg::Str(v) => s.push_str(&format!(" {k}={v}")),
            }
        }
        s
    }

    #[test]
    fn an_agents_own_and_standing_grants_are_listed_and_others_left_out() {
        let own = GrantListResult {
            grants: vec![
                GrantInfo {
                    grant_id: "g1".into(),
                    scope: "agent:agent-1".into(),
                    commands: vec!["mesh.agent_start".into()],
                    kind: "codex".into(),
                    folder: "/w/api\u{1b}[2J".into(),
                    remaining: 2,
                    ..Default::default()
                },
                // Another agent's, and a typing grant: not helper permissions of this agent.
                GrantInfo {
                    grant_id: "g2".into(),
                    scope: "agent:agent-2".into(),
                    commands: vec!["mesh.agent_start".into()],
                    ..Default::default()
                },
                GrantInfo {
                    grant_id: "g3".into(),
                    scope: "agent:agent-1".into(),
                    commands: vec!["terminal.input".into()],
                    ..Default::default()
                },
            ],
            ..Default::default()
        };
        let other = GrantListResult {
            remote_grants: vec![
                RemoteGrantInfo {
                    grant_id: "r1".into(),
                    origin_node: "mac".into(),
                    origin_agent: "agent-1".into(),
                    any_kind: true,
                    kind: "shell".into(),
                    folder: "/srv".into(),
                    max_running: 3,
                    running: 1,
                    ..Default::default()
                },
                // A chain this agent roots, asked by its helper.
                RemoteGrantInfo {
                    grant_id: "r2".into(),
                    origin_node: "mac".into(),
                    origin_agent: "agent-5".into(),
                    chain: true,
                    root_node: "mac".into(),
                    root_agent: "agent-1".into(),
                    kind: "codex".into(),
                    max_running: 1,
                    running: 2,
                    ..Default::default()
                },
                // Another machine's agent of the same local id.
                RemoteGrantInfo {
                    grant_id: "r3".into(),
                    origin_node: "win".into(),
                    origin_agent: "agent-1".into(),
                    ..Default::default()
                },
            ],
            ..Default::default()
        };
        let mut all = local_grants(&own, "mac", "mac", "agent-1");
        all.extend(standing_grants(&other, "vps", "vps", "mac", "agent-1"));
        assert_eq!(
            all.iter().map(|g| g.grant_id.as_str()).collect::<Vec<_>>(),
            ["g1", "r1", "r2"]
        );
        assert_eq!(
            (
                all[1].kind.as_str(),
                all[1].remaining,
                all[1].machine.as_str()
            ),
            ("", 2, "vps")
        );
        assert_eq!(all[2].remaining, 0, "never below none free");
        let l = lines("codex · teal", &all, 1, true, &text);
        assert_eq!(l[0], "tui-helpers-title agent=codex · teal");
        assert_eq!(
            l[2],
            "  tui-helpers-local kind=codex folder=/w/api[2J remaining=2"
        );
        assert_eq!(
            l[3],
            "▶ tui-helpers-standing kind=tui-helpers-any-kind folder=/srv machine=vps max=3 free=2"
        );
        assert!(l.contains(&"tui-helpers-partial".to_string()));
        assert_eq!(l.last().map(String::as_str), Some("tui-helpers-keys"));
        let empty = lines("a", &[], 0, false, &text);
        assert!(empty.contains(&"tui-helpers-none".to_string()));
        assert_eq!(
            empty.last().map(String::as_str),
            Some("tui-helpers-keys-empty")
        );
    }
}
