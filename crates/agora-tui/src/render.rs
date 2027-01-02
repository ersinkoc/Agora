//! The console as lines of text: a pure function of the hub's snapshot (render never mutates state, AGENTS.md).
//! Machines, agents grouped by project with what each waits for, and the attention list at the top. No terminal I/O here.

use std::collections::BTreeMap;

use agora_i18n::{key, Arg};
use agora_protocol::v1::{
    AgentSnapshot, AgentState, ChatEntry, ChatKind, ChatRole, Snapshot, TeamRole,
};

/// Looks a message up by id and fills its arguments (the binary passes its `Say`).
pub type Text<'a> = &'a dyn Fn(&str, &[(&str, Arg)]) -> String;

const RESET: &str = "\x1b[0m";
const BOLD: &str = "\x1b[1m";
const DIM: &str = "\x1b[2m";

/// The state colors follow the design tokens: working accent, needs-you warm, idle and finished quiet.
fn paint(state: AgentState, on: bool) -> (&'static str, &'static str) {
    if !on {
        return ("", "");
    }
    let c = match state {
        AgentState::Working => "\x1b[36m",
        AgentState::Blocked => "\x1b[33;1m",
        AgentState::Done => "\x1b[32m",
        _ => "\x1b[2m",
    };
    (c, RESET)
}

fn state_text(state: AgentState, t: Text<'_>) -> String {
    t(
        match state {
            AgentState::Working => key!("tui-state-working"),
            AgentState::Blocked => key!("tui-state-needs-you"),
            AgentState::Idle => key!("tui-state-idle"),
            AgentState::Done => key!("tui-state-finished"),
            AgentState::Unspecified => key!("tui-state-unknown"),
        },
        &[],
    )
}

/// ADR-0094: "Claude Code in Shell" while a person runs an agent by hand in this running Shell (`AgentSnapshot.runs_inside`, as its machine
/// found it from the program in front of the terminal). The kind is named by its id's words; anything but a plain kind id says nothing.
pub fn runs_inside(a: &AgentSnapshot, t: Text<'_>) -> Option<String> {
    inside_kind(a).map(|kind| {
        t(
            key!("tui-runs-inside"),
            &[("name", Arg::Str(kind_words(kind)))],
        )
    })
}

/// ADR-0094: the kind a person runs by hand in this running Shell, when it is a plain kind id.
fn inside_kind(a: &AgentSnapshot) -> Option<&str> {
    let kind = a.runs_inside.as_str();
    let plain = !kind.is_empty()
        && kind.len() <= 64
        && kind.bytes().all(|b| {
            b.is_ascii_lowercase() || b.is_ascii_digit() || matches!(b, b'-' | b'_' | b'.')
        });
    (a.running && plain).then_some(kind)
}

/// The kind an agent is shown as (its name, its column): the agent run inside a Shell while it runs (ADR-0094), else its own.
pub fn shown_kind(a: &AgentSnapshot) -> &str {
    inside_kind(a).unwrap_or(&a.kind)
}

/// A kind id's words, each with a capital ("claude-code" → "Claude Code"), as the window names a kind it has no name for.
fn kind_words(kind: &str) -> String {
    kind.split(['-', '_', '.'])
        .filter(|w| !w.is_empty())
        .map(|w| {
            let mut c = w.chars();
            c.next()
                .map(|f| f.to_ascii_uppercase().to_string() + c.as_str())
                .unwrap_or_default()
        })
        .collect::<Vec<_>>()
        .join(" ")
}

/// The agent's badges in a line: what runs inside a Shell (ADR-0094), then "does not ask" (ADR-0059), else "asks less" (ADR-0101); `sep`
/// goes before each (a space between two when `sep` is empty).
pub fn badge(a: &AgentSnapshot, t: Text<'_>, sep: &str) -> String {
    badge_with_session(
        a,
        t,
        sep,
        a.running && crate::client::acts_freely(a, &Default::default()),
    )
}

pub(crate) fn badge_with_session(
    a: &AgentSnapshot,
    t: Text<'_>,
    sep: &str,
    switched: bool,
) -> String {
    let inside = runs_inside(a, t).map_or_else(String::new, |l| format!("{sep}[{l}]"));
    let next = if inside.is_empty() || !sep.is_empty() {
        sep
    } else {
        " "
    };
    let asks = if a.skips_permissions {
        format!("{next}[{}]", t(key!("tui-badge-no-ask"), &[]))
    } else if switched {
        format!("{next}[{}]", t(key!("tui-badge-no-ask-session"), &[]))
    } else if a.running && !a.always_allowed.is_empty() {
        format!("{next}[{}]", t(key!("tui-badge-asks-less"), &[]))
    } else {
        String::new()
    };
    inside + &asks
}

/// ADR-0155 (t-11227): the agent's role in its project's team, as the hub matched it (`AgentSnapshot.team_role`), written after its
/// name: "★ Leader" for the leader, the role's word for the others; `None` without a role. The leader's mark is words, never a colour.
pub fn role_mark(a: &AgentSnapshot, t: Text<'_>) -> Option<String> {
    let role = TeamRole::try_from(a.team_role).ok()?;
    Some(format!("[{}]", role_word(role, t)?))
}

/// A role's word; `None` for no role.
pub(crate) fn role_word(role: TeamRole, t: Text<'_>) -> Option<String> {
    let id = match role {
        TeamRole::Unspecified => return None,
        TeamRole::Leader => key!("tui-role-leader"),
        TeamRole::Developer => key!("tui-role-developer"),
        TeamRole::Reviewer => key!("tui-role-reviewer"),
        TeamRole::Communications => key!("tui-role-communications"),
        TeamRole::BoardKeeper => key!("tui-role-board-keeper"),
    };
    Some(t(id, &[]))
}

/// Whether `a` leads its project's team now: the leader whose run is live comes first in its group (a leader that is not running
/// keeps its place, as in the window).
fn leads(a: &AgentSnapshot) -> bool {
    a.running && a.team_role == TeamRole::Leader as i32
}

/// ADR-0210: a pause of its machine or project stopped this agent, and a person may bring it back.
pub const fn paused(a: &AgentSnapshot) -> bool {
    !a.running && a.paused_at_ms > 0 && a.restartable
}

/// The agent waits for a person to bring it back: it stopped with its machine (ADR-0060) or a pause stopped it (ADR-0210).
pub const fn waits_for_resume(a: &AgentSnapshot) -> bool {
    !a.running && (a.interrupted || paused(a))
}

/// ADR-0060, ADR-0210: what the row of an agent that waits says: why it stopped, and `u` resumes it (or `U` starts it again).
pub fn interrupted_text(a: &AgentSnapshot, t: Text<'_>) -> String {
    t(
        if paused(a) && a.resumable {
            key!("tui-paused-resume")
        } else if paused(a) {
            key!("tui-paused-again")
        } else if a.still_running {
            key!("tui-interrupted-running")
        } else if a.resumable {
            key!("tui-interrupted-resume")
        } else {
            key!("tui-interrupted-again")
        },
        &[],
    )
}

/// ADR-0070: what a machine row says about its presence: "online", or "offline · last seen 3 min ago" from when the hub last heard
/// from it (`last_event_ms`), relative to `now_ms`. t-6183 (M7.3): "needs to join again" instead of "offline" when its certificate
/// ended (`cert_ends_at_ms`, the hub's word) after it was last heard from: it cannot connect until it joins again.
pub fn presence_text(n: &agora_protocol::v1::NodeSnapshot, now_ms: u64, t: Text<'_>) -> String {
    if n.online {
        return t(key!("tui-online"), &[]);
    }
    let end = n.cert_ends_at_ms;
    let offline = if end > 0 && end <= now_ms && n.last_event_ms < end {
        t(key!("tui-join-again"), &[])
    } else {
        t(key!("tui-offline"), &[])
    };
    if n.last_event_ms == 0 {
        return offline;
    }
    let s = now_ms.saturating_sub(n.last_event_ms) / 1000;
    let (unit, count) = match s {
        0..=59 => ("s", s),
        60..=3599 => ("min", s / 60),
        3600..=86_399 => ("h", s / 3600),
        _ => ("d", s / 86_400),
    };
    let seen = t(
        key!("tui-last-seen"),
        &[
            ("unit", Arg::Str(unit.into())),
            ("n", Arg::Num(i64::try_from(count).unwrap_or(i64::MAX))),
        ],
    );
    format!("{offline} · {seen}")
}

/// The part of a hub-wide id after `<node>/`.
fn local(id: &str) -> &str {
    id.split_once('/').map_or(id, |(_, rest)| rest)
}

/// The hub-wide id of the agent that started `a`: on its own machine (ADR-0057, `parent_agent_id`), else on another machine, as the
/// hub carried the start (ADR-0119, ADR-0170: `parent_node_id` and `parent_node_agent_id`). `None` for an agent a person started.
pub(crate) fn parent_key(a: &AgentSnapshot) -> Option<String> {
    if !a.parent_agent_id.is_empty() {
        return Some(a.parent_agent_id.clone());
    }
    (!a.parent_node_id.is_empty() && !a.parent_node_agent_id.is_empty())
        .then(|| format!("{}/{}", a.parent_node_id, a.parent_node_agent_id))
}

/// "started by <agent>" for an agent another agent started, with the machine when that agent runs on another one (its name as the
/// machine reports it, else its id). The asking run is not part of an agent's snapshot: it is the owner's, in the log alone.
pub(crate) fn started_by(a: &AgentSnapshot, s: &Snapshot, t: Text<'_>) -> Option<String> {
    if !a.parent_agent_id.is_empty() {
        return Some(t(
            key!("tui-started-by"),
            &[("agent", Arg::Str(visible(local(&a.parent_agent_id))))],
        ));
    }
    let parent = parent_key(a)?;
    let machine = s
        .nodes
        .iter()
        .find(|n| n.node_id == a.parent_node_id)
        .map_or(a.parent_node_id.as_str(), crate::split::machine_name);
    Some(t(
        key!("tui-started-by-on"),
        &[
            ("agent", Arg::Str(visible(local(&parent)))),
            ("machine", Arg::Str(visible(machine))),
        ],
    ))
}

/// One screen of lines for a snapshot. `color` off spells states out with a marker and no escape sequences (NO_COLOR).
/// `selected` is the agent the keyboard points at (Enter opens its terminal); `keys` says the console takes answers from the keyboard (a hint line appears while something waits); `notice` is the last
/// thing the user did, shown at the bottom; `cost_micro_usd` is the hub's estimate of what the agents cost (0 when unknown);
/// `now_ms` is the time "last seen" counts from.
#[allow(clippy::too_many_arguments)]
pub fn render(
    s: &Snapshot,
    color: bool,
    keys: bool,
    selected: &str,
    notice: &str,
    cost_micro_usd: u64,
    now_ms: u64,
    t: Text<'_>,
) -> Vec<String> {
    render_with_signs(
        s,
        color,
        keys,
        selected,
        notice,
        cost_micro_usd,
        now_ms,
        t,
        &crate::client::SessionSigns::from_reports(s, &Default::default()),
    )
}

#[allow(clippy::too_many_arguments)]
pub fn render_with_signs(
    s: &Snapshot,
    color: bool,
    keys: bool,
    selected: &str,
    notice: &str,
    cost_micro_usd: u64,
    now_ms: u64,
    t: Text<'_>,
    signs: &crate::client::SessionSigns,
) -> Vec<String> {
    let (bold, dim, reset) = if color {
        (BOLD, DIM, RESET)
    } else {
        ("", "", "")
    };
    let mut out = Vec::new();
    let online = s.nodes.iter().filter(|n| n.online).count();
    let running = s.agents.iter().filter(|a| a.running).count();
    out.push(format!(
        "{bold}{}{reset}",
        t(
            key!("tui-header"),
            &[
                ("online", Arg::Num(online as i64)),
                ("total", Arg::Num(s.nodes.len() as i64)),
                ("agents", Arg::Num(running as i64)),
            ],
        )
    ));
    let (tokens_in, tokens_out) = s.agents.iter().fold((0u64, 0u64), |(i, o), a| {
        (
            i.saturating_add(a.input_tokens),
            o.saturating_add(a.output_tokens),
        )
    });
    if tokens_in.saturating_add(tokens_out) > 0 {
        let mut line = t(
            key!("tui-usage"),
            &[
                (
                    "input",
                    Arg::Num(i64::try_from(tokens_in).unwrap_or(i64::MAX)),
                ),
                (
                    "output",
                    Arg::Num(i64::try_from(tokens_out).unwrap_or(i64::MAX)),
                ),
            ],
        );
        // Only an estimate the hub could price; an agent without a price adds nothing (never a guess).
        if cost_micro_usd > 0 {
            let usd = format!(
                "{}.{:02}",
                cost_micro_usd / 1_000_000,
                cost_micro_usd % 1_000_000 / 10_000
            );
            line.push_str(" · ");
            line.push_str(&t(key!("tui-cost"), &[("usd", Arg::Str(usd))]));
        }
        out.push(format!("{dim}{line}{reset}"));
    }
    out.push(String::new());

    // What needs the user: approvals first, then agents that are waiting.
    out.push(format!("{bold}{}{reset}", t(key!("tui-attention"), &[])));
    let mut waiting = 0;
    for a in &s.approvals {
        waiting += 1;
        let (on, off) = paint(AgentState::Blocked, color);
        // ADR-0057: a request to start an agent shows what would start, where, and its whole first prompt.
        if let Some((line, settings, prompt)) = start_card(&a.action, &a.detail, t) {
            out.push(format!("  {on}!{off} {line}"));
            for l in settings {
                out.push(format!("      {l}"));
            }
            for l in prompt {
                out.push(format!("      {dim}{l}{reset}"));
            }
            continue;
        }
        let line = t(
            key!("tui-asks"),
            &[
                ("agent", Arg::Str(visible(local(&a.agent_id)))),
                (
                    "action",
                    Arg::Str(visible(format!("{} {}", a.action, a.detail).trim())),
                ),
            ],
        );
        out.push(format!("  {on}!{off} {line}"));
        for l in permission_groups(a, t, 5) {
            out.push(format!("      {l}"));
        }
    }
    // An agent whose machine is away is not known to wait now (t-10874).
    for a in s
        .agents
        .iter()
        .filter(|a| a.running && crate::split::shown_state(s, a) == AgentState::Blocked)
    {
        waiting += 1;
        let line = t(
            key!("tui-blocked"),
            &[("agent", Arg::Str(visible(local(&a.agent_id))))],
        );
        let (on, off) = paint(AgentState::Blocked, color);
        out.push(format!("  {on}!{off} {line}"));
    }
    if waiting == 0 {
        out.push(format!(
            "  {dim}{}{reset}",
            t(key!("tui-nothing-waiting"), &[])
        ));
    } else if keys && !s.approvals.is_empty() {
        out.push(format!("  {dim}{}{reset}", t(key!("tui-hint-answer"), &[])));
    }
    out.push(String::new());

    // Agents grouped by project.
    if s.agents.is_empty() {
        out.push(format!("{dim}{}{reset}", t(key!("tui-no-agents"), &[])));
    }
    let mut by_project: BTreeMap<&str, Vec<&AgentSnapshot>> = BTreeMap::new();
    for a in &s.agents {
        by_project.entry(a.project_id.as_str()).or_default().push(a);
    }
    // A project is known by its id; its folder name on a machine is what people recognise.
    let folder = |project: &str| {
        s.checkouts
            .iter()
            .find(|c| agora_core::same_project(&c.project_id, project))
            .and_then(|c| {
                c.path
                    .trim_end_matches(['/', '\\'])
                    .rsplit(['/', '\\'])
                    .next()
            })
            .filter(|n| !n.is_empty())
            .map(str::to_string)
    };
    for (project, agents) in by_project {
        let name = if project.is_empty() {
            t(key!("tui-no-project"), &[])
        } else {
            folder(project).unwrap_or_else(|| project.to_string())
        };
        out.push(format!("{bold}{}{reset}", visible(&name)));
        for (a, depth) in helper_order(&agents) {
            let st = crate::split::shown_state(s, a);
            let (on, off) = paint(st, color);
            let marker = if color { "●" } else { "*" };
            let pointer = if keys && a.agent_id == selected {
                ">"
            } else {
                " "
            };
            // The window's "Machine away" (t-10753), never the state it last reported as if it were now.
            let word = if a.running && crate::split::machine_offline(s, &a.node_id) {
                t(key!("tui-state-unreachable"), &[])
            } else {
                state_text(st, t)
            };
            // A helper sits under the agent that started it (ADR-0057) and says so.
            let indent = "  ".repeat(depth);
            let by = started_by(a, s, t).map_or_else(String::new, |by| format!("  {by}"));
            // ADR-0060, ADR-0210: stopped with its machine or paused; the keys that bring it back.
            let by = if waits_for_resume(a) {
                format!("{by}  · {}", interrupted_text(a, t))
            } else {
                by
            };
            // ADR-0059: an agent started so that it acts without asking says so on its row, for its whole life (ADR-0101: else "asks
            // less" while it holds an "always" answer).
            let no_ask = badge_with_session(a, t, "  ", signs.shows(a));
            // ADR-0155 (t-11227): its team role right after its name.
            let role = role_mark(a, t).map_or_else(String::new, |r| format!(" {r}"));
            out.push(format!(
                "{pointer} {indent}{on}{marker} {word:<10}{off} {}{role}  {dim}{}  {}{by}{reset}{no_ask}",
                visible(local(&a.agent_id)),
                visible(shown_kind(a)),
                visible(&a.node_id),
            ));
            // ADR-0161: what a working agent without a task is doing now, on a second line under its state.
            if let Some(line) = crate::activity::shown(s, a) {
                out.push(format!(
                    "  {indent}  {dim}{}{reset}",
                    crate::activity::words(line, 60, t)
                ));
            }
        }
    }
    out.push(String::new());

    out.push(format!("{bold}{}{reset}", t(key!("tui-machines"), &[])));
    for n in &s.nodes {
        let status = presence_text(n, now_ms, t);
        // The owner's name first; the host name and the id follow it, so the machine is still known by what it calls itself.
        let also = if n.display_name.trim().is_empty() {
            String::new()
        } else {
            let host = if n.hostname.is_empty() {
                ""
            } else {
                n.hostname.as_str()
            };
            format!("{dim}{} · {}{reset}  ", visible(host), visible(&n.node_id))
        };
        out.push(format!(
            "  {}  {also}{dim}{status}{reset}",
            visible(crate::split::machine_name(n))
        ));
    }
    out.push(String::new());
    if keys && s.agents.iter().any(|x| x.agent_id == selected) {
        out.push(format!("{dim}{}{reset}", t(key!("tui-hint-open"), &[])));
    }
    if !notice.is_empty() {
        out.push(visible(notice));
    }
    out.push(format!("{dim}{}{reset}", t(key!("tui-quit-hint"), &[])));
    out
}

/// What an `agent.start` request asks for (ADR-0057), from its detail; `None` for any other request or a detail that does not parse.
struct StartRequest {
    agent: String,
    agent_kind: String,
    node: String,
    kind: String,
    folder: String,
    prompt: String,
    inside: bool,
    worktree: bool,
    depth: i64,
    /// ADR-0119: an `agent.start.remote` card: the agent asking runs on `origin`, another machine, and the helper would start on `node`.
    origin: Option<String>,
}

/// ADR-0057: what an `agent.start` request shows before it is answered: one line saying who asks to start what and where, then its whole
/// first prompt, line by line. Everything comes from the signed request and every hidden or control character is made visible, since
/// the answer is signed over exactly that request. `None` for any other request.
pub(crate) fn start_card(
    action: &str,
    detail: &str,
    t: Text<'_>,
) -> Option<(String, Vec<String>, Vec<String>)> {
    let start = start_request(action, detail)?;
    let mut args = vec![
        ("agent", Arg::Str(visible(&start.agent))),
        ("agent_kind", Arg::Str(visible(&start.agent_kind))),
        ("node", Arg::Str(visible(&start.node))),
        ("kind", Arg::Str(visible(&start.kind))),
        ("folder", Arg::Str(visible(&start.folder))),
        ("worktree", Arg::Str(start.worktree.to_string())),
        ("depth", Arg::Num(start.depth)),
    ];
    let key = match &start.origin {
        Some(origin) => {
            args.push(("origin", Arg::Str(visible(origin))));
            key!("tui-asks-start-remote")
        }
        None if start.inside => key!("tui-asks-start"),
        None => key!("tui-asks-start-outside"),
    };
    let line = t(key, &args);
    // ADR-0066: every launch setting, in the order the request lists them and the signature covers them, named in this terminal's words.
    let settings = crate::client::start_setting_rows(detail)
        .iter()
        .map(|(label, id, value)| {
            t(
                key!("tui-start-setting"),
                &[
                    ("name", Arg::Str(setting_name(label, id, t))),
                    ("value", Arg::Str(visible(value))),
                ],
            )
        })
        .collect::<Vec<_>>();
    // ADR-0059 decision 5: the launch options, and what "acts without asking" means, in the same lines y / n answers.
    let mut settings = settings;
    let options = crate::client::start_option_rows(detail);
    if !options.is_empty() {
        let names: Vec<String> = options
            .iter()
            .map(|(label, id, _)| option_name(label, id, t))
            .collect();
        settings.push(t(
            key!("tui-start-setting"),
            &[
                ("name", Arg::Str(t(key!("tui-start-how-it-acts"), &[]))),
                ("value", Arg::Str(names.join(", "))),
            ],
        ));
        if options.iter().any(|(_, _, skips)| *skips) {
            settings.push(t(key!("tui-start-does-not-ask"), &[]));
        }
    }
    // ADR-0119: y here allows this one start; a standing grant is given from the window, which shows the grant's terms.
    if start.origin.is_some() {
        settings.push(t(key!("tui-start-remote-once"), &[]));
    }
    let prompt = visible(&start.prompt).lines().map(str::to_string).collect();
    Some((line, settings, prompt))
}

/// ADR-0059 decision 5: the names of the launch options of an `agent.start` request that make the helper act without asking, in this
/// terminal's words; `None` when it has none (or it is not a start). Allowing such a request asks for the confirmation first.
pub fn start_skipping_options(action: &str, detail: &str, t: Text<'_>) -> Option<String> {
    start_request(action, detail)?;
    let names: Vec<String> = crate::client::start_option_rows(detail)
        .iter()
        .filter(|(_, _, skips)| *skips)
        .map(|(label, id, _)| option_name(label, id, t))
        .collect();
    (!names.is_empty()).then(|| names.join(", "))
}

/// ADR-0059: an option's name in this terminal's words: the machine's label when it is one of this terminal's option texts
/// (`option-skip-permissions`), else the option's id. Never the requesting agent's words.
fn option_name(label: &str, id: &str, t: Text<'_>) -> String {
    let own = label.starts_with("option-")
        && label.len() <= 40
        && label
            .chars()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-');
    if own {
        let said = t(label, &[]);
        if said != label {
            return said;
        }
    }
    visible(id)
}

/// ADR-0066: a setting's name in this terminal's words: the machine's label when it is one of this terminal's setting texts
/// (`setting-model`, `setting-effort`), else the setting's id. Never the requesting agent's words.
fn setting_name(label: &str, id: &str, t: Text<'_>) -> String {
    let own = label.starts_with("setting-")
        && label.len() <= 40
        && label
            .chars()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-');
    if own {
        let said = t(label, &[]);
        if said != label {
            return said;
        }
    }
    visible(id)
}

/// The kind an `agent.start` request asks for, made visible; `None` for any other request.
pub(crate) fn start_kind(action: &str, detail: &str) -> Option<String> {
    start_request(action, detail).map(|s| visible(&s.kind))
}

fn start_request(action: &str, detail: &str) -> Option<StartRequest> {
    let remote = match action {
        "agent.start" => false,
        "agent.start.remote" => true,
        _ => return None,
    };
    let v: serde_json::Value = serde_json::from_str(detail).ok()?;
    let s = |k: &str| {
        v.get(k)
            .and_then(serde_json::Value::as_str)
            .unwrap_or("")
            .to_string()
    };
    let flag = |k: &str| {
        v.get(k)
            .and_then(serde_json::Value::as_bool)
            .unwrap_or(false)
    };
    // ADR-0119: a remote card names the asking agent and its machine with `origin_*` (the hub wrote the origin).
    let (agent, agent_kind) = if remote {
        (s("origin_agent"), s("origin_agent_kind"))
    } else {
        (s("agent"), s("agent_kind"))
    };
    Some(StartRequest {
        agent,
        agent_kind,
        node: s("node"),
        kind: s("kind"),
        folder: s("folder"),
        prompt: s("prompt"),
        inside: flag("inside"),
        worktree: flag("worktree"),
        depth: v
            .get("depth")
            .and_then(serde_json::Value::as_i64)
            .unwrap_or(1),
        origin: remote.then(|| s("origin_node")),
    })
}

/// `agents` with each helper right after the agent that started it, and how deep it is. A helper whose parent is not in the list (another
/// project, or gone) stays where it is, at depth 0. The team's leader, with its helpers, comes first (t-11227); the rest keep their order.
pub(crate) fn helper_order<'a>(agents: &[&'a AgentSnapshot]) -> Vec<(&'a AgentSnapshot, usize)> {
    let present = |id: &str| agents.iter().any(|a| a.agent_id == id);
    let mut out = Vec::new();
    fn add<'a>(
        a: &'a AgentSnapshot,
        depth: usize,
        agents: &[&'a AgentSnapshot],
        out: &mut Vec<(&'a AgentSnapshot, usize)>,
    ) {
        if depth > 8 || out.iter().any(|(x, _)| x.agent_id == a.agent_id) {
            return;
        }
        out.push((a, depth));
        for c in agents
            .iter()
            .filter(|c| parent_key(c).as_deref() == Some(a.agent_id.as_str()))
        {
            add(c, depth + 1, agents, out);
        }
    }
    let (first, rest): (Vec<&&AgentSnapshot>, Vec<&&AgentSnapshot>) =
        agents.iter().partition(|a| leads(a));
    for a in first.into_iter().chain(rest) {
        if parent_key(a).is_none_or(|p| !present(&p)) {
            add(a, 0, agents, &mut out);
        }
    }
    // A loop of parents (never made by a node) would leave agents out: they are listed anyway.
    for a in agents {
        if !out.iter().any(|(x, _)| x.agent_id == a.agent_id) {
            out.push((a, 0));
        }
    }
    out
}

/// `agora_core::text::visible`, with each line break kept (a prompt's lines are shown as lines).
fn visible(text: &str) -> String {
    agora_core::text::visible(text)
}

/// Text an agent or a person wrote is shown as plain text: control characters (escape sequences that could move the cursor, change the
/// title or paste into the prompt) and bidirectional overrides are dropped, a tab becomes spaces.
pub fn plain(text: &str) -> String {
    text.chars()
        .filter_map(plain_char)
        // Other invisible characters (zero-width, tags, fillers) are shown as escapes rather than passed through unseen.
        .map(|c| {
            if agora_core::text::is_hidden(c) {
                escaped(c)
            } else {
                c.to_string()
            }
        })
        .collect()
}

/// [`plain`] for longer untrusted text read as written (a task's detail, t-942): a joiner or variation selector of an emoji sequence
/// (`agora_core::text::in_emoji_sequence`, as ADR-0150's offers keep them) is kept, so a family or a flag with its selector reads as one
/// emoji. Everything else is as strict as [`plain`]: a lone joiner, a selector after a letter and every other hidden character still show
/// as their escape, and controls and direction overrides are still dropped. A sequence is judged on the text as given, so a control
/// between its parts breaks it.
pub fn plain_keeping_emoji(text: &str) -> String {
    let chars: Vec<char> = text.chars().collect();
    chars
        .iter()
        .enumerate()
        .filter_map(|(i, &c)| plain_char(c).map(|c| (i, c)))
        .map(|(i, c)| {
            if agora_core::text::is_hidden(c) && !agora_core::text::in_emoji_sequence(&chars, i) {
                escaped(c)
            } else {
                c.to_string()
            }
        })
        .collect()
}

/// [`plain`]'s rule for one character: a tab becomes a space, a line break stays, controls and direction overrides go.
fn plain_char(c: char) -> Option<char> {
    match c {
        '\t' => Some(' '),
        '\n' => Some('\n'),
        c if c.is_control() => None,
        '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}' => None,
        c => Some(c),
    }
}

fn escaped(c: char) -> String {
    format!("\\u{{{:x}}}", u32::from(c))
}

/// ADR-0101: the most characters of the agent's own name for its "always" option a line shows (as the web's `plainText(…, 64)`).
pub const ALWAYS_LABEL_MAX: usize = 64;

/// ADR-0101: "In its own words: “…”", the agent's own name for the always option `a` offers, as one short plain line of agent text
/// (control and direction characters dropped, line breaks and runs of spaces made one space, at most [`ALWAYS_LABEL_MAX`] characters).
/// `None` when the request offers no "always" or the agent gave it no name.
pub fn always_label_line(a: &agora_protocol::v1::ApprovalSnapshot, t: Text<'_>) -> Option<String> {
    let offer = crate::client::always_offer(a)?;
    let one = plain(&offer.label)
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ");
    if one.is_empty() {
        return None;
    }
    let label = if one.chars().count() > ALWAYS_LABEL_MAX {
        let mut cut: String = one.chars().take(ALWAYS_LABEL_MAX - 1).collect();
        cut.push('…');
        cut
    } else {
        one
    };
    Some(t(key!("tui-always-label"), &[("label", Arg::Str(label))]))
}

/// Supplement the original request in every view. Only the bridge's top-level fields count.
/// A cut detail is not JSON. Never search inside it (a string can itself contain a convincing request).
pub fn permission_lines(a: &agora_protocol::v1::ApprovalSnapshot, t: Text<'_>) -> Vec<String> {
    permission_groups(a, t, usize::MAX)
}

/// As in the window's ownKeys, two fields with the same name make the summary ambiguous.
/// Only the outer object contributes names. The original detail is displayed in all cases.
fn permission_fields(detail: &str) -> Option<serde_json::Map<String, serde_json::Value>> {
    use serde::de::{Deserializer, MapAccess, Visitor};
    struct Fields;

    impl<'de> Visitor<'de> for Fields {
        type Value = serde_json::Map<String, serde_json::Value>;

        fn expecting(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
            f.write_str("a permission object with unique field names")
        }

        fn visit_map<A: MapAccess<'de>>(self, mut map: A) -> Result<Self::Value, A::Error> {
            let mut fields = serde_json::Map::new();
            while let Some((key, value)) = map.next_entry()? {
                if fields.insert(key, value).is_some() {
                    return Err(serde::de::Error::custom("duplicate permission field"));
                }
            }
            Ok(fields)
        }
    }

    let mut input = serde_json::Deserializer::from_str(detail);
    let fields = (&mut input).deserialize_map(Fields).ok()?;
    input.end().ok()?;
    Some(fields)
}

fn permission_groups(
    a: &agora_protocol::v1::ApprovalSnapshot,
    t: Text<'_>,
    limit: usize,
) -> Vec<String> {
    use serde_json::Value;

    // Keep bare tool names in step with saysNothing in apps/web/src/net/tool.ts.
    const BARE: &[&str] = &[
        "read",
        "edit",
        "delete",
        "move",
        "search",
        "execute",
        "think",
        "fetch",
        "other",
        "tool",
        "permission",
        "switch_mode",
        "run_command",
        "run",
        "bash",
        "shell",
        "exec",
        "command",
        "terminal",
        "write",
        "write_file",
        "edit_file",
        "multiedit",
        "notebookedit",
        "patch",
        "apply_patch",
        "read_file",
        "delete_file",
    ];
    if matches!(a.detail.trim(), "" | "{}" | "null")
        && BARE
            .iter()
            .any(|name| a.action.trim().eq_ignore_ascii_case(name))
    {
        return vec![t(key!("tui-request-unknown"), &[])];
    }
    if a.detail.ends_with('…') {
        return vec![t(key!("tui-request-short"), &[])];
    }
    if a.detail.len() > 4096 || !a.detail.trim_start().starts_with('{') {
        return Vec::new();
    }
    let Some(fields) = permission_fields(&a.detail) else {
        return Vec::new();
    };
    let list = |name: &str| {
        fields.get(name)?.as_array().filter(|items| {
            !items.is_empty()
                && items
                    .iter()
                    .all(|v| v.as_str().is_some_and(|s| !s.trim().is_empty()))
        })
    };
    let label = |s: &str| visible(s).replace('\n', "\\n").replace('\t', "\\t");
    let mut lines = Vec::new();
    let mut group = |heading: &str, items: &[Value]| {
        lines.push(t(heading, &[]));
        for item in items.iter().take(limit).filter_map(Value::as_str) {
            lines.push(t(
                key!("tui-request-item"),
                &[("item", Arg::Str(label(item)))],
            ));
        }
        if items.len() > limit {
            lines.push(t(
                key!("tui-request-more"),
                &[(
                    "count",
                    Arg::Num(i64::try_from(items.len() - limit).unwrap_or(i64::MAX)),
                )],
            ));
        }
    };
    let choices = list("choices")
        .zip(fields.get("allow_takes").and_then(Value::as_str))
        .filter(|(items, taken)| {
            items.len() > 1 && items.iter().any(|v| v.as_str() == Some(*taken))
        });
    if let Some((items, _)) = choices {
        group(key!("tui-request-choices"), items);
    }
    if let Some(items) = list("files") {
        group(key!("tui-request-files"), items);
    }
    if let Some(items) = list("locations") {
        group(key!("tui-request-locations"), items);
    }
    if let Some((_, taken)) = choices {
        lines.insert(
            0,
            t(
                key!("tui-request-allow"),
                &[("item", Arg::Str(label(taken)))],
            ),
        );
    }
    lines
}

/// ADR-0101: what is read before answering a request that offers an answer the agent remembers: the agent's own name for it (when it
/// gave one, [`always_label_line`]) and the warning that the agent decides what it covers and how long it keeps it, possibly longer than
/// this session (the approved words; `always_text` picks them). Empty when the request offers no "always".
pub fn always_lines(a: &agora_protocol::v1::ApprovalSnapshot, t: Text<'_>) -> Vec<String> {
    if crate::client::always_offer(a).is_none() {
        return Vec::new();
    }
    let mut out: Vec<String> = always_label_line(a, t).into_iter().collect();
    out.push(t(
        crate::client::always_text(key!("tui-always-warning"), false),
        &[],
    ));
    out
}

/// ADR-0058: a notice in the conversation, in words. The code picks the message; parameters are the agent's text, shown plain.
pub fn notice_text(e: &ChatEntry, t: Text<'_>) -> String {
    notice_text_with_held_prompt(e, t, false)
}

fn notice_text_with_held_prompt(e: &ChatEntry, t: Text<'_>, held: bool) -> String {
    let p = |k: &str| Arg::Str(plain(e.params.get(k).map_or("", String::as_str)));
    let mut text = match e.code.as_str() {
        "adapter.turn_failed" => t(
            key!("tui-notice-turn_failed"),
            &[
                ("rpc_code", p("rpc_code")),
                ("stderr_tail", p("stderr_tail")),
            ],
        ),
        "adapter.turn_stopped" => t(
            key!("tui-notice-turn_stopped"),
            &[("stop_reason", p("stop_reason"))],
        ),
        "adapter.agent_silent" => t(
            key!("tui-notice-agent_silent"),
            &[("stderr_tail", p("stderr_tail"))],
        ),
        "adapter.turn_empty" => t(
            key!("tui-notice-turn_empty"),
            &[("stderr_tail", p("stderr_tail"))],
        ),
        "adapter.agent_exited" => t(
            key!("tui-notice-agent_exited"),
            &[
                ("stage", p("stage")),
                (
                    "exit_code",
                    Arg::Str(plain(e.params.get("exit_code").map_or("?", String::as_str))),
                ),
                ("stderr_tail", p("stderr_tail")),
            ],
        ),
        "adapter.agent_refused" => t(
            key!("tui-notice-agent_refused"),
            &[
                ("stage", p("stage")),
                ("rpc_code", p("rpc_code")),
                ("detail", p("detail")),
            ],
        ),
        // t-17598: a message of the agent's was longer than the bridge reads.
        "adapter.line_too_long" => t(key!("tui-notice-line_too_long"), &[]),
        "adapter.output_dropped" => t(key!("tui-notice-output_dropped"), &[("bytes", p("bytes"))]),
        // ADR-0110 decision 6: the prompt before it was not confirmed by the agent in time.
        "adapter.no_answer" => t(
            key!("tui-notice-no_answer"),
            &[("waited_ms", p("waited_ms"))],
        ),
        "adapter.queue_dropped" => t(
            if e.params.get("count").is_some_and(|count| count == "1") {
                key!("tui-notice-queue_dropped-one")
            } else {
                key!("tui-notice-queue_dropped")
            },
            &[("count", p("count"))],
        ),
        // t-17018: a waiting prompt was on its way when the node before this one ended.
        "adapter.prompt_unsure" => t(key!("tui-notice-prompt_unsure"), &[]),
        // #902: the node's own notices about an adapter that ended on its own.
        "adapter.restarting" => t(key!("tui-notice-restarting"), &[("attempt", p("attempt"))]),
        // ADR-0089 decision 5: where a resumed conversation goes on, or where a fresh start began.
        "agent.resumed" => t(key!("tui-notice-resumed"), &[]),
        "agent.started_again" => t(key!("tui-notice-started_again"), &[]),
        // ADR-0167: the node told the agent that messages from other agents wait for it (its prompt, not the person's).
        "mesh.inbox_notice" => t(key!("tui-notice-inbox_notice"), &[]),
        // ADR-0060 Amendment A: likewise that it should check where it stopped, then carry on.
        "agent.told_to_carry_on" => t(key!("tui-notice-told_to_carry_on"), &[]),
        // The exit code only when the node knows it (#902): an unknown one is left out, never said as `?` or as 1.
        "adapter.gave_up" => match e.params.get("exit_code") {
            Some(_) => t(
                key!("tui-notice-gave_up"),
                &[("restarts", p("restarts")), ("exit_code", p("exit_code"))],
            ),
            None => t(
                key!("tui-notice-gave_up-no_code"),
                &[("restarts", p("restarts"))],
            ),
        },
        // ADR-0089: the node could not write this conversation to its disk.
        "chat.history_not_saved" => t(key!("tui-notice-history_not_saved"), &[]),
        // P2-16: the node stopped the agent: what it had in use skips permissions, which the machine's policy refuses.
        "agent.skip_permissions_refused" => t(key!("tui-notice-skip_permissions_refused"), &[]),
        other => t(
            key!("tui-notice-other"),
            &[("code", Arg::Str(plain(other)))],
        ),
    };
    // The node kept these words as redacted. Do not recover secrets or call an unsure send "not sent".
    if matches!(
        e.code.as_str(),
        "adapter.queue_dropped" | "adapter.prompt_unsure"
    ) {
        if !held && !e.text.is_empty() {
            text.push('\n');
            text.push_str(&t(
                key!("tui-notice-prompt-words"),
                &[("text", Arg::Str(plain(&e.text)))],
            ));
        }
        if e.params.get("cut").is_some_and(|cut| cut == "true") {
            text.push('\n');
            text.push_str(&t(key!("tui-notice-prompt-cut"), &[]));
        }
        if let Some(count) = e
            .params
            .get("images")
            .and_then(|n| n.parse::<i64>().ok())
            .filter(|n| *n > 0)
        {
            text.push('\n');
            text.push_str(&t(
                key!("tui-notice-prompt-images"),
                &[("count", Arg::Num(count))],
            ));
        }
    }
    // Some sentences end in the agent's text (`stderr_tail`), which may be missing or end in a line break: the notice ends at its
    // words, without a space or an empty row after them.
    text.trim_end().to_string()
}

/// ADR-0058: the line above a chat agent's conversation: its mode, model and how full its context is, when it reported them.
/// Records in `a` a switch the agent accepted (ADR-0058), so the line [`session_line`] makes shows it at once instead of what it ran
/// with when the conversation was opened.
pub fn switched(a: &mut AgentSnapshot, model: bool, id: &str) {
    if model {
        a.current_model = id.to_string();
    } else {
        a.current_mode = id.to_string();
    }
}

pub fn session_line(a: &AgentSnapshot, t: Text<'_>) -> Option<String> {
    let name = |list: &[agora_protocol::v1::SessionOption], id: &str| {
        list.iter()
            .find(|o| o.id == id)
            .map_or(id, |o| {
                if o.name.is_empty() {
                    id
                } else {
                    o.name.as_str()
                }
            })
            .to_string()
    };
    let mut parts = Vec::new();
    if !a.current_mode.is_empty() {
        parts.push(t(
            key!("tui-chat-mode"),
            &[("mode", Arg::Str(plain(&name(&a.modes, &a.current_mode))))],
        ));
    }
    if !a.current_model.is_empty() {
        parts.push(t(
            key!("tui-chat-model"),
            &[("model", Arg::Str(plain(&name(&a.models, &a.current_model))))],
        ));
    }
    if let Some(pct) = a
        .context_tokens
        .saturating_mul(100)
        .checked_div(a.context_window)
    {
        parts.push(t(
            key!("tui-chat-context"),
            &[(
                "percent",
                Arg::Num(i64::try_from(pct.min(100)).unwrap_or(100)),
            )],
        ));
    }
    (!parts.is_empty()).then(|| parts.join(" · "))
}

/// ADR-0058: what a typed chat line asks for when it starts with `/mode ` or `/model `.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ChatCommand {
    /// Not a switch: send the line as a request.
    Prompt,
    /// Switch to this id (`model` false for a mode).
    Switch { model: bool, id: String },
    /// The agent did not offer this id; the ids it offers.
    Unknown { id: String, offered: Vec<String> },
    /// A mode in which the agent acts without asking: the same line again confirms it.
    Confirm { id: String },
}

/// Reads a typed line. `confirming` is the line that asked for confirmation last time, if any: typing it again switches.
pub fn chat_command(
    line: &str,
    agent: Option<&AgentSnapshot>,
    confirming: Option<&str>,
) -> ChatCommand {
    let (model, id) = match (line.strip_prefix("/mode "), line.strip_prefix("/model ")) {
        (Some(id), _) => (false, id.trim()),
        (_, Some(id)) => (true, id.trim()),
        _ => return ChatCommand::Prompt,
    };
    let list = agent.map_or(
        &[][..],
        |a| if model { &a.models[..] } else { &a.modes[..] },
    );
    let Some(option) = list
        .iter()
        .find(|o| o.id == id || (!o.name.is_empty() && o.name == id))
    else {
        return ChatCommand::Unknown {
            id: id.to_string(),
            offered: list.iter().map(|o| o.id.clone()).collect(),
        };
    };
    if !model && option.skips_permissions && confirming != Some(line) {
        return ChatCommand::Confirm {
            id: option.id.clone(),
        };
    }
    ChatCommand::Switch {
        model,
        id: option.id.clone(),
    }
}

/// `row` cut into pieces of at most `first` characters for the first and `rest` for the others, at the last space that fits when
/// there is one (the space itself is dropped), else in the middle of the word. Counted in characters: a wide character may overshoot
/// a little, which is harmless.
pub fn wrap_row(row: &str, first: usize, rest: usize) -> Vec<String> {
    let mut out = Vec::new();
    let mut left: Vec<char> = row.chars().collect();
    while !left.is_empty() {
        let width = (if out.is_empty() { first } else { rest }).max(1);
        if left.len() <= width {
            out.push(left.iter().collect());
            break;
        }
        let cut = left[..=width]
            .iter()
            .rposition(|c| *c == ' ')
            .filter(|&at| at > 0);
        let (take, skip) = cut.map_or((width, width), |at| (at, at + 1));
        out.push(left[..take].iter().collect());
        left.drain(..skip);
    }
    out
}

/// A tool call as one line: what kind of step it was, then its command, search, address or file (the agent's own title when it named
/// nothing else). Every part is the agent's text and is made plain.
pub fn tool_line(c: &crate::tool::Call, t: Text<'_>) -> String {
    use crate::tool::Action;
    let word = t(
        match c.action {
            Action::Read => key!("tui-tool-read"),
            Action::Edit => key!("tui-tool-edit"),
            Action::Run => key!("tui-tool-run"),
            Action::Search => key!("tui-tool-search"),
            Action::Fetch => key!("tui-tool-fetch"),
            Action::Delete => key!("tui-tool-delete"),
            Action::Move => key!("tui-tool-move"),
            Action::Think => key!("tui-tool-think"),
            Action::Other => key!("tui-tool-other"),
        },
        &[],
    );
    let what = if c.subject.is_empty() {
        &c.title
    } else {
        &c.subject
    };
    let what = plain(what).replace('\n', " ");
    if what.is_empty() {
        word
    } else {
        format!("{word} {what}")
    }
}

/// The conversation of an agent that has no terminal, as the last lines that fit `rows` x `cols`, then the line being typed.
/// `watching` (a viewer's window, ADR-0106): no line to type on; the hint says the window watches (the hub would refuse a request, a
/// mode or a model switch, and write the refusal down).
pub fn render_chat(
    entries: &[ChatEntry],
    agent: &str,
    typed: &str,
    size: (usize, usize),
    color: bool,
    t: Text<'_>,
    watching: bool,
) -> Vec<String> {
    render_chat_view(
        entries,
        agent,
        typed,
        size,
        color,
        t,
        watching,
        crate::chat::View::default(),
    )
}

/// [`render_chat`] as `view` says (ADR-0090 step 7, [`crate::chat::View`]): the thinking shown or not, and with entries kept by
/// [`crate::chat::merge`] (`view.rich`) a tool call's status, a plan's steps, a permission's outcome and the prompts that wait; the
/// hint then also names `/stop`, `/effort` and `/set`. A thought is one line saying it is hidden unless `view.thoughts`.
#[allow(clippy::too_many_arguments)]
pub fn render_chat_view(
    entries: &[ChatEntry],
    agent: &str,
    typed: &str,
    size: (usize, usize),
    color: bool,
    t: Text<'_>,
    watching: bool,
    view: crate::chat::View,
) -> Vec<String> {
    let foot = if watching {
        Foot::Watching
    } else {
        Foot::Input
    };
    render_chat_foot(entries, agent, typed, size, color, t, foot, view, (0, &[]))
}

/// M3.3: [`render_chat_view`] scrolled `back` rows from the live bottom (the wheel): only the conversation moves, the hint and the line
/// being typed stay. `back` is clamped to [`chat_max_back`] here, on a copy; the caller keeps its own.
#[allow(clippy::too_many_arguments)]
pub fn render_chat_view_back(
    entries: &[ChatEntry],
    agent: &str,
    typed: &str,
    size: (usize, usize),
    color: bool,
    t: Text<'_>,
    watching: bool,
    view: crate::chat::View,
    back: usize,
) -> Vec<String> {
    let foot = if watching {
        Foot::Watching
    } else {
        Foot::Input
    };
    render_chat_foot(
        entries,
        agent,
        typed,
        size,
        color,
        t,
        foot,
        view,
        (back, &[]),
    )
}

/// [`render_chat_view_back`] with the agent's own commands (ADR-0090): a line that is `/` and a first word shows the ones that match in
/// the hint's place ([`crate::chat::slash_matches`]).
#[allow(clippy::too_many_arguments)]
pub fn render_chat_view_back_with(
    entries: &[ChatEntry],
    agent: &str,
    typed: &str,
    size: (usize, usize),
    color: bool,
    t: Text<'_>,
    watching: bool,
    view: crate::chat::View,
    back: usize,
    commands: &[agora_protocol::v1::AgentCommand],
) -> Vec<String> {
    let foot = if watching {
        Foot::Watching
    } else {
        Foot::Input
    };
    render_chat_foot(
        entries,
        agent,
        typed,
        size,
        color,
        t,
        foot,
        view,
        (back, commands),
    )
}

/// The same conversation rows for a separate, read-only archive view.
pub fn chat_archive_rows(
    entries: &[ChatEntry],
    agent: &str,
    cols: usize,
    t: Text<'_>,
) -> Vec<String> {
    chat_parts(
        entries,
        agent,
        "",
        (cols, 1),
        false,
        t,
        Foot::Watching,
        crate::chat::View {
            rich: crate::chat::is_rich(entries, &[]),
            thoughts: false,
            output: false,
            turn_over: true,
            away: false,
        },
        &[],
    )
    .0
}

/// M3.3: how far back [`render_chat_view_back`] can scroll with these arguments: the rows of the conversation that do not fit. The
/// reader is at the top of what is held when scrolled this far.
#[allow(clippy::too_many_arguments)]
pub fn chat_max_back(
    entries: &[ChatEntry],
    agent: &str,
    typed: &str,
    size: (usize, usize),
    t: Text<'_>,
    watching: bool,
    view: crate::chat::View,
) -> usize {
    chat_max_back_with(entries, agent, typed, size, t, watching, view, &[])
}

/// [`chat_max_back`] with the agent's own commands: the rows that match a typed `/word` take the hint's place and count as it does.
#[allow(clippy::too_many_arguments)]
pub fn chat_max_back_with(
    entries: &[ChatEntry],
    agent: &str,
    typed: &str,
    size: (usize, usize),
    t: Text<'_>,
    watching: bool,
    view: crate::chat::View,
    commands: &[agora_protocol::v1::AgentCommand],
) -> usize {
    let foot = if watching {
        Foot::Watching
    } else {
        Foot::Input
    };
    let (conversation, hint, typed_line) =
        chat_parts(entries, agent, typed, size, false, t, foot, view, commands);
    let fixed = usize::from(typed_line.is_some());
    let (room, _) = chat_room(conversation.len(), hint.len(), fixed, size.1);
    conversation.len().saturating_sub(room)
}

/// How a conversation fits `rows` (t-584): the rows for the conversation and how many of the hint's `hint` lines stay, with `fixed`
/// lines for the line being typed. The hint's last lines go first, then the oldest of the conversation; the line being typed, where the
/// cursor is, always stays. One row is kept spare, as before.
fn chat_room(conversation: usize, hint: usize, fixed: usize, rows: usize) -> (usize, usize) {
    let room = rows.saturating_sub(1 + fixed + hint).max(1);
    let shown = conversation.min(room);
    let hint = hint.min(rows.saturating_sub(shown + fixed));
    (room.min(rows.saturating_sub(hint + fixed)), hint)
}

/// What a conversation's last lines are: the hint and the line being typed, the watcher's hint, or (M8.9) the hint of a pane that has
/// not the keyboard.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Foot {
    Input,
    Watching,
    Elsewhere,
}

/// M8.9: a chat agent's conversation in a pane that has not the keyboard (the `conversation` panel): no line to type, and a hint to move
/// there to write. Plain text, fitted to `size`.
pub fn render_chat_elsewhere(
    entries: &[ChatEntry],
    agent: &str,
    size: (usize, usize),
    t: Text<'_>,
    view: crate::chat::View,
) -> Vec<String> {
    render_chat_foot(
        entries,
        agent,
        "",
        size,
        false,
        t,
        Foot::Elsewhere,
        view,
        (0, &[]),
    )
}

#[allow(clippy::too_many_arguments)]
fn render_chat_foot(
    entries: &[ChatEntry],
    agent: &str,
    typed: &str,
    (cols, rows): (usize, usize),
    color: bool,
    t: Text<'_>,
    foot: Foot,
    view: crate::chat::View,
    (back, commands): (usize, &[agora_protocol::v1::AgentCommand]),
) -> Vec<String> {
    let (lines, hint, typed_line) = chat_parts(
        entries,
        agent,
        typed,
        (cols, rows),
        color,
        t,
        foot,
        view,
        commands,
    );
    let (dim, reset) = if color { (DIM, RESET) } else { ("", "") };
    let fixed = usize::from(typed_line.is_some());
    // t-584: never more lines than `rows` (a short, narrow pane).
    let (room, hint_rows) = chat_room(lines.len(), hint.len(), fixed, rows);
    // M3.3: `back` rows up from the live bottom, never past the first row held.
    let back = back.min(lines.len().saturating_sub(room));
    let end = lines.len() - back;
    let start = end.saturating_sub(room);
    let mut out: Vec<String> = lines[start..end].to_vec();
    out.extend(
        hint.into_iter()
            .take(hint_rows)
            .map(|h| format!("{dim}{h}{reset}")),
    );
    out.extend(typed_line);
    out
}

/// One of the agent's commands as a row of the hint: `/name  input hint · description`, plain and cut to `width` characters.
fn slash_row(c: &agora_protocol::v1::AgentCommand, width: usize) -> String {
    let name = plain(c.name.trim_start_matches('/')).replace('\n', " ");
    let mut row = format!("/{}", name.trim());
    let hint = plain(&c.input_hint).replace('\n', " ");
    if !hint.trim().is_empty() {
        row.push_str(&format!("  {}", hint.trim()));
    }
    let what = plain(&c.description).replace('\n', " ");
    if !what.trim().is_empty() {
        row.push_str(&format!(" · {}", what.trim()));
    }
    wrap_row(&row, width, width)
        .into_iter()
        .next()
        .unwrap_or_default()
}

/// The parts of a conversation as [`render_chat_foot`] fits them: every row of it (oldest first), the hint's rows, and the line being
/// typed (none in a pane without input).
#[allow(clippy::too_many_arguments)]
fn chat_parts(
    entries: &[ChatEntry],
    agent: &str,
    typed: &str,
    (cols, _rows): (usize, usize),
    color: bool,
    t: Text<'_>,
    foot: Foot,
    view: crate::chat::View,
    commands: &[agora_protocol::v1::AgentCommand],
) -> (Vec<String>, Vec<String>, Option<String>) {
    let (bold, reset) = if color { (BOLD, RESET) } else { ("", "") };
    let mut lines: Vec<String> = Vec::new();
    for e in crate::chat::ordered(entries) {
        let who = if e.role == ChatRole::User as i32 {
            t(key!("tui-chat-you"), &[])
        } else {
            t(
                key!("tui-chat-agent"),
                &[("agent", Arg::Str(agent.to_string()))],
            )
        };
        let rich_body = crate::chat::body(e, view, t);
        let body = match ChatKind::try_from(e.kind).unwrap_or(ChatKind::Unspecified) {
            _ if rich_body.is_some() => rich_body.unwrap_or_default(),
            // A tool call in words, as the web window says it ("Command cargo test"); text that is not a call is shown as it came.
            ChatKind::ToolCall => match crate::tool::call(&e.text) {
                Some(c) => tool_line(&c, t),
                // The text may end in a line break, which would add an empty row.
                None => t(key!("tui-chat-tool"), &[("text", Arg::Str(plain(&e.text)))])
                    .trim_end()
                    .to_string(),
            },
            ChatKind::Plan => format!("{}\n{}", t(key!("tui-chat-plan"), &[]), plain(&e.text)),
            ChatKind::Diff => t(key!("tui-chat-diff"), &[("path", Arg::Str(plain(&e.path)))]),
            ChatKind::Notice => {
                // As ordered() requires, the entries are kept in id order. Look up the named prompt without another per-frame set.
                let held = e
                    .params
                    .get("entries")
                    .and_then(|id| id.parse::<u64>().ok())
                    .is_some_and(|id| {
                        entries
                            .binary_search_by_key(&id, |entry| entry.entry_id)
                            .is_ok_and(|at| entries[at].role == ChatRole::User as i32)
                    });
                notice_text_with_held_prompt(e, t, held)
            }
            _ => plain(&e.text),
        };
        for (i, row) in body.split('\n').enumerate() {
            // The first line starts with the speaker, the others are indented; each line is cut to what is left of the width
            // after its own start (one column spare, so a full line never makes the terminal wrap it on its own).
            let (prefix, prefix_width) = if i == 0 {
                (format!("{bold}{who}:{reset} "), who.chars().count() + 2)
            } else {
                ("  ".to_string(), 2)
            };
            let rest = cols.saturating_sub(3).max(10);
            // t-19128 N9: the first line holds only what fits after the speaker. When even its first word does not (a long name
            // in a narrow pane), the speaker stands alone and the text begins on the next line; before, at least 10 columns were
            // taken there, and the end of the line fell off the pane ("reddedild").
            let room = if i == 0 {
                cols.saturating_sub(prefix_width + 1)
            } else {
                rest
            };
            let first_word = row.split(' ').next().unwrap_or("").chars().count();
            // Alone only where it helps: a first word that fits on a whole line, or a first line too short to hold anything. A row
            // with no spaces (Chinese, Japanese, a long address) is broken anyway, so it starts after the speaker as before.
            let alone = i == 0
                && !row.is_empty()
                && (room == 0 || (first_word > room && (first_word <= rest || room < 10)));
            let pieces = wrap_row(row, if alone { rest } else { room.max(1) }, rest);
            if pieces.is_empty() || alone {
                lines.push(prefix.trim_end().to_string());
            }
            for (j, piece) in pieces.into_iter().enumerate() {
                let head = if j == 0 && !alone {
                    prefix.as_str()
                } else {
                    "  "
                };
                lines.push(format!("{head}{piece}"));
            }
        }
    }
    // The hint wraps to the width (a narrow pane showed only its start); the conversation gets what is left.
    let hint_width = cols.saturating_sub(1).max(10);
    let hint_id = match foot {
        Foot::Watching => key!("tui-chat-watching"),
        Foot::Elsewhere => key!("tui-layout-chat-focus"),
        Foot::Input if view.away => key!("tui-chat-away"),
        Foot::Input => crate::chat::hint_key(view.rich),
    };
    let mut hint = wrap_row(&t(hint_id, &[]), hint_width, hint_width);
    // ADR-0090: a line that is `/` and a first word asks for one of the agent's own commands: the ones that match, one row each, take
    // the hint's place while it is typed. The agent's words are plain text, cut to the width.
    if foot == Foot::Input && !view.away {
        let matches = crate::chat::slash_matches(commands, typed);
        if !matches.is_empty() {
            hint = matches
                .into_iter()
                .map(|c| slash_row(c, hint_width))
                .collect();
        }
    }
    let typed_line = (foot == Foot::Input)
        .then(|| format!("{} {}", t(key!("tui-chat-input"), &[]), plain(typed)));
    (lines, hint, typed_line)
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::expect_used)]
    use super::*;
    use agora_protocol::v1::{ApprovalSnapshot, NodeSnapshot};

    fn t(id: &str, args: &[(&str, Arg)]) -> String {
        let a: Vec<String> = args
            .iter()
            .map(|(k, v)| match v {
                Arg::Str(s) => format!("{k}={s}"),
                Arg::Num(n) => format!("{k}={n}"),
            })
            .collect();
        format!("{id}[{}]", a.join(","))
    }

    /// ADR-0094: a running Shell says what a person runs inside it, by the kind's words, before its other badges; a closed one, an empty
    /// mark or one that is not a plain kind id says nothing.
    #[test]
    fn a_shell_says_what_runs_inside_it() {
        let shell = |running: bool, inside: &str| AgentSnapshot {
            agent_id: "laptop/agent-1".into(),
            kind: "shell".into(),
            running,
            runs_inside: inside.into(),
            ..AgentSnapshot::default()
        };
        assert_eq!(
            badge(&shell(true, "claude-code"), &t, "  "),
            "  [tui-runs-inside[name=Claude Code]]"
        );
        for quiet in [
            shell(false, "claude-code"),
            shell(true, ""),
            shell(true, "Not A Kind"),
            shell(true, &"k".repeat(65)),
        ] {
            assert_eq!(badge(&quiet, &t, "  "), "", "{:?}", quiet.runs_inside);
        }
        let mut both = shell(true, "codex");
        both.skips_permissions = true;
        assert_eq!(
            badge(&both, &t, ""),
            "[tui-runs-inside[name=Codex]] [tui-badge-no-ask[]]"
        );
        assert_eq!(kind_words("registry-qwen-code"), "Registry Qwen Code");
        // Shown as the agent that runs inside while it runs; a closed Shell or a bad mark is shown as itself.
        assert_eq!(shown_kind(&shell(true, "claude-code")), "claude-code");
        assert_eq!(shown_kind(&shell(false, "claude-code")), "shell");
        assert_eq!(shown_kind(&shell(true, "Not A Kind")), "shell");
    }

    /// ADR-0101: the request box quotes the agent's own name for its always option as one short plain line, only when offered.
    #[test]
    fn the_always_label_is_one_short_plain_line_of_agent_text() {
        use agora_protocol::v1::ApprovalScope;
        let ask = |label: &str, scopes: &[ApprovalScope]| ApprovalSnapshot {
            approval_id: "laptop/ap-1".into(),
            agent_id: "laptop/agent-1".into(),
            action: "run_command".into(),
            scopes: scopes.iter().map(|s| *s as i32).collect(),
            always_label: label.into(),
            always_option_id: "opt".into(),
            ..Default::default()
        };
        let both = [ApprovalScope::Once, ApprovalScope::Always];
        assert_eq!(
            always_label_line(&ask("Always allow git status", &both), &t).as_deref(),
            Some("tui-always-label[label=Always allow git status]")
        );
        // Control characters, an escape sequence, a direction override and line breaks never reach the screen; spaces collapse.
        assert_eq!(
            always_label_line(
                &ask("\u{1b}[2Jallow\n\n  \u{202e}all\ttabs\u{7}", &both),
                &t
            )
            .as_deref(),
            Some("tui-always-label[label=[2Jallow all tabs]")
        );
        // Cut at 64 characters, an ellipsis included.
        let long = always_label_line(&ask(&"é".repeat(100), &both), &t).unwrap();
        let label = long
            .trim_start_matches("tui-always-label[label=")
            .trim_end_matches(']');
        assert_eq!(label.chars().count(), ALWAYS_LABEL_MAX);
        assert!(label.ends_with('…'));
        // No name, only spaces, or no "always" offered: no line.
        assert_eq!(always_label_line(&ask("", &both), &t), None);
        assert_eq!(always_label_line(&ask(" \n\t ", &both), &t), None);
        assert_eq!(
            always_label_line(&ask("Always", &[ApprovalScope::Once]), &t),
            None
        );
    }

    /// ADR-0070: an offline machine's row says when it was last heard from, in the largest whole unit.
    #[test]
    fn an_offline_machine_says_when_it_was_last_seen() {
        let node = |online: bool, last: u64| NodeSnapshot {
            node_id: "vps".into(),
            online,
            last_event_ms: last,
            ..Default::default()
        };
        let now = 10_000_000;
        assert_eq!(presence_text(&node(true, 1), now, &t), "tui-online[]");
        assert_eq!(presence_text(&node(false, 0), now, &t), "tui-offline[]");
        assert_eq!(
            presence_text(&node(false, now - 42_000), now, &t),
            "tui-offline[] · tui-last-seen[unit=s,n=42]"
        );
        assert_eq!(
            presence_text(&node(false, now - 3 * 60_000 - 5_000), now, &t),
            "tui-offline[] · tui-last-seen[unit=min,n=3]"
        );
        assert_eq!(
            presence_text(&node(false, now - 2 * 3_600_000), now, &t),
            "tui-offline[] · tui-last-seen[unit=h,n=2]"
        );
        // t-6183: its certificate ended after it was last heard from; not when the end is still to come or it was heard from since.
        let ended = |end: u64, last: u64| NodeSnapshot {
            cert_ends_at_ms: end,
            ..node(false, last)
        };
        assert_eq!(
            presence_text(&ended(now - 1_000, now - 2_000), now, &t),
            "tui-join-again[] · tui-last-seen[unit=s,n=2]"
        );
        assert_eq!(
            presence_text(&ended(now + 1_000, now - 2_000), now, &t),
            "tui-offline[] · tui-last-seen[unit=s,n=2]"
        );
        assert_eq!(
            presence_text(&ended(now - 3_000, now - 2_000), now, &t),
            "tui-offline[] · tui-last-seen[unit=s,n=2]"
        );
        let mut s = snapshot();
        s.nodes[1].last_event_ms = 1_000;
        let text = render(&s, false, false, "", "", 0, 61_000, &t).join("\n");
        assert!(
            text.contains("vps  tui-offline[] · tui-last-seen[unit=min,n=1]"),
            "{text}"
        );
    }

    fn snapshot() -> Snapshot {
        Snapshot {
            nodes: vec![
                NodeSnapshot {
                    node_id: "laptop".into(),
                    hostname: "laptop".into(),
                    online: true,
                    ..Default::default()
                },
                NodeSnapshot {
                    node_id: "vps".into(),
                    online: false,
                    ..Default::default()
                },
            ],
            agents: vec![
                AgentSnapshot {
                    agent_id: "laptop/agent-1".into(),
                    node_id: "laptop".into(),
                    project_id: "web".into(),
                    kind: "codex".into(),
                    state: AgentState::Blocked as i32,
                    running: true,
                    ..Default::default()
                },
                AgentSnapshot {
                    agent_id: "vps/agent-2".into(),
                    node_id: "vps".into(),
                    project_id: "web".into(),
                    kind: "claude-code".into(),
                    state: AgentState::Working as i32,
                    running: true,
                    ..Default::default()
                },
            ],
            checkouts: vec![agora_protocol::v1::CheckoutSnapshot {
                checkout_id: "laptop/c".into(),
                node_id: "laptop".into(),
                project_id: "web".into(),
                path: "/home/me/code/website/".into(),
            }],
            approvals: vec![ApprovalSnapshot {
                approval_id: "a1".into(),
                agent_id: "laptop/agent-1".into(),
                action: "shell".into(),
                detail: "rm -r build".into(),
                expires_at_ms: 0,
                ..Default::default()
            }],
            ..Default::default()
        }
    }

    /// ADR-0161: a working agent without a task says what it is doing on a second line under its row; an agent that needs you does
    /// not (its request says what it asks).
    #[test]
    fn the_list_says_what_a_working_agent_does_on_a_second_line() {
        use agora_protocol::v1::{AgentActivity, ToolKind};
        let mut s = snapshot();
        let edit = |agent: &str| AgentActivity {
            agent_id: agent.into(),
            tool_kind: ToolKind::Edit as i32,
            path: "src/main.rs".into(),
            ..Default::default()
        };
        assert!(crate::activity::apply(&mut s, edit("vps/agent-2")));
        assert!(crate::activity::apply(&mut s, edit("laptop/agent-1")));
        // vps is offline: what its agent last did is not known now.
        let lines = render(&s, false, true, "", "", 0, 0, &t);
        assert!(
            !lines.iter().any(|l| l.contains("tui-activity-")),
            "{lines:#?}"
        );
        for n in &mut s.nodes {
            n.online = true;
        }
        let lines = render(&s, false, true, "", "", 0, 0, &t);
        let row = lines
            .iter()
            .position(|l| l.contains("agent-2") && l.contains("tui-state-working"))
            .expect("agent-2's row");
        assert_eq!(
            lines[row + 1].trim(),
            "tui-activity-edit[path=src/main.rs]",
            "{lines:#?}"
        );
        assert_eq!(
            lines.iter().filter(|l| l.contains("tui-activity-")).count(),
            1,
            "{lines:#?}"
        );
    }

    #[test]
    fn the_screen_says_what_waits_for_the_user_and_groups_agents_by_project() {
        let lines = render(&snapshot(), false, true, "", "", 0, 0, &t);
        let text = lines.join("\n");
        assert!(
            text.contains("tui-header[online=1,total=2,agents=2]"),
            "{text}"
        );
        assert!(
            text.contains("tui-asks[agent=agent-1,action=shell rm -r build]"),
            "{text}"
        );
        assert!(text.contains("tui-blocked[agent=agent-1]"), "{text}");
        let project = lines
            .iter()
            .position(|l| l == "website")
            .expect("project row");
        assert!(
            lines[project + 1].contains("agent-1")
                && lines[project + 1].contains("tui-state-needs-you")
        );
        // Its machine (vps) is offline: what it last reported (working) is not known now (t-10874).
        assert!(
            lines[project + 2].contains("agent-2")
                && lines[project + 2].contains("tui-state-unreachable[]")
                && !lines[project + 2].contains("tui-state-working"),
            "{text}"
        );
        assert!(text.contains("vps") && text.contains("tui-offline[]"));
        assert!(text.contains("tui-hint-answer[]"), "{text}");
        let quiet = render(&snapshot(), false, false, "", "done!", 0, 0, &t).join("\n");
        assert!(
            !quiet.contains("tui-hint-answer") && quiet.contains("done!"),
            "{quiet}"
        );
    }

    /// ADR-0210: only a paused agent a person may bring back; one that runs again keeps nothing of it.
    #[test]
    fn an_agent_a_pause_stopped_says_so_and_how_to_bring_it_back() {
        let t = |key: &str, _: &[(&str, Arg)]| key.to_string();
        let mut a = AgentSnapshot {
            paused_at_ms: 7,
            restartable: true,
            resumable: true,
            exit_code: Some(1),
            ..Default::default()
        };
        assert!(paused(&a) && waits_for_resume(&a));
        assert_eq!(interrupted_text(&a, &t), "tui-paused-resume");
        assert_eq!(
            crate::split::state_text(&Snapshot::default(), &a, &t),
            "tui-paused"
        );
        a.resumable = false;
        assert_eq!(interrupted_text(&a, &t), "tui-paused-again");
        a.running = true;
        assert!(!paused(&a) && !waits_for_resume(&a));
        a.running = false;
        a.restartable = false;
        assert!(!waits_for_resume(&a));
    }

    #[test]
    fn an_agent_that_stopped_with_its_machine_says_how_to_bring_it_back() {
        let mut snap = snapshot();
        for (id, resumable) in [("laptop/agent-3", true), ("laptop/agent-4", false)] {
            snap.agents.push(AgentSnapshot {
                agent_id: id.into(),
                node_id: "laptop".into(),
                project_id: "web".into(),
                kind: "claude-code".into(),
                state: AgentState::Done as i32,
                interrupted: true,
                resumable,
                ..Default::default()
            });
        }
        let text = render(&snap, false, true, "", "", 0, 0, &t).join("\n");
        let row = |id: &str| text.lines().find(|l| l.contains(id)).unwrap().to_string();
        assert!(
            row("agent-3").contains("tui-interrupted-resume[]"),
            "{text}"
        );
        assert!(row("agent-4").contains("tui-interrupted-again[]"), "{text}");
        assert!(!row("agent-1").contains("tui-interrupted"), "{text}");
    }

    #[test]
    fn the_pointer_marks_the_selected_agent_and_offers_its_terminal() {
        let mut snap = snapshot();
        snap.terminals.push(agora_protocol::v1::TerminalSnapshot {
            terminal_id: "laptop/t-agent-1".into(),
            node_id: "laptop".into(),
            agent_id: "laptop/agent-1".into(),
            title: String::new(),
        });
        let lines = render(&snap, false, true, "laptop/agent-1", "", 0, 0, &t);
        let row = lines
            .iter()
            .find(|l| l.contains("agent-1") && l.contains("codex"))
            .expect("row");
        assert!(row.starts_with('>'), "{row}");
        assert!(lines.join("\n").contains("tui-hint-open[]"));
        let other = render(&snap, false, true, "nobody/agent-9", "", 0, 0, &t).join("\n");
        assert!(!other.contains("tui-hint-open"), "{other}");
    }

    #[test]
    fn a_switch_shows_on_the_session_line_at_once() {
        let opt = |id: &str, name: &str| agora_protocol::v1::SessionOption {
            id: id.into(),
            name: name.into(),
            ..Default::default()
        };
        let mut a = AgentSnapshot {
            modes: vec![opt("build", "Build"), opt("plan", "Plan")],
            models: vec![opt("m1", "One"), opt("m2", "Two")],
            current_mode: "build".into(),
            current_model: "m1".into(),
            ..Default::default()
        };
        switched(&mut a, false, "plan");
        switched(&mut a, true, "m2");
        let line = session_line(&a, &t).unwrap();
        assert!(
            line.contains("mode=Plan") && line.contains("model=Two"),
            "{line}"
        );
    }

    /// t-10876: while the agent's machine is away the hint says the line waits for it (whatever is typed, `/` commands included), and
    /// the line being typed stays; the scroll bound counts the same rows.
    #[test]
    fn an_away_machines_chat_hint_says_the_line_waits_for_it() {
        let commands = vec![agora_protocol::v1::AgentCommand {
            name: "compact".into(),
            ..Default::default()
        }];
        let away = crate::chat::View {
            away: true,
            rich: true,
            ..Default::default()
        };
        for typed in ["", "hello", "/c"] {
            let drawn = render_chat_view_back_with(
                &[],
                "a",
                typed,
                (60, 10),
                false,
                &t,
                false,
                away,
                0,
                &commands,
            );
            assert!(
                drawn.iter().any(|l| l.contains("tui-chat-away")),
                "{typed}: {drawn:?}"
            );
            assert!(
                drawn
                    .iter()
                    .all(|l| !l.contains("tui-chat-hint") && !l.starts_with("/compact")),
                "{typed}: {drawn:?}"
            );
            assert!(
                drawn.last().is_some_and(|l| l.ends_with(typed)),
                "{typed}: {drawn:?}"
            );
        }
        let here = crate::chat::View {
            away: false,
            ..away
        };
        let usual = render_chat_view_back_with(
            &[],
            "a",
            "",
            (60, 10),
            false,
            &t,
            false,
            here,
            0,
            &commands,
        );
        assert!(
            usual.iter().any(|l| l.contains("tui-chat-hint-rich")),
            "{usual:?}"
        );
        // A watcher's chat has no line to type on, away or not.
        let watching =
            render_chat_view_back_with(&[], "a", "", (60, 10), false, &t, true, away, 0, &[]);
        assert!(
            watching.iter().any(|l| l.contains("tui-chat-watching")),
            "{watching:?}"
        );
    }

    /// ADR-0090: a line that is `/` and a first word shows the agent's matching commands in the hint's place (one row each, plain text,
    /// cut to the width); a line with a space, a watcher's chat and an agent with no commands keep the usual hint; the scroll bound counts
    /// the rows that are there.
    #[test]
    fn a_slash_line_shows_the_agents_matching_commands_in_the_hints_place() {
        let command = |name: &str, hint: &str, what: &str| agora_protocol::v1::AgentCommand {
            name: name.into(),
            description: what.into(),
            input_hint: hint.into(),
        };
        let commands = vec![
            command("compact", "", "shrink the conversation"),
            command("/review", "<pr>", "review a change"),
            command("init", "", "write a \u{1b}[31mCLAUDE.md"),
        ];
        let view = crate::chat::View::default();
        let size = (60, 10);
        let draw = |typed: &str, watching: bool, with: &[agora_protocol::v1::AgentCommand]| {
            render_chat_view_back_with(&[], "a", typed, size, false, &t, watching, view, 0, with)
        };
        let usual = draw("/c", false, &[]);
        assert!(
            usual.iter().any(|l| l.contains("tui-chat-hint")),
            "{usual:?}"
        );
        let shown = draw("/c", false, &commands);
        assert!(
            shown.iter().all(|l| !l.contains("tui-chat-hint")),
            "{shown:?}"
        );
        // The name that starts with `c` comes first; then, in the agent's order, the ones whose description has a `c`.
        let rows: Vec<&String> = shown.iter().filter(|l| l.starts_with('/')).collect();
        assert_eq!(rows.len(), 3, "{shown:?}");
        assert_eq!(rows[0], "/compact · shrink the conversation");
        assert!(
            rows[1].starts_with("/review") && rows[2].starts_with("/init"),
            "{rows:?}"
        );
        assert!(
            rows.iter().all(|r| !r.contains('\u{1b}')),
            "plain text only"
        );
        let review = draw("/rev", false, &commands);
        assert!(
            review
                .iter()
                .any(|l| l == "/review  <pr> · review a change"),
            "{review:?}"
        );
        // Narrow: each row is cut to the width.
        let narrow = render_chat_view_back_with(
            &[],
            "a",
            "/c",
            (20, 10),
            false,
            &t,
            false,
            view,
            0,
            &commands,
        );
        assert!(narrow.iter().all(|l| l.chars().count() <= 20), "{narrow:?}");
        // A space: no longer a menu. A watcher's chat has no line to type on. No commands: the usual hint.
        for kept in [
            draw("/c ", false, &commands),
            draw("/c", true, &commands),
            draw("/zzz", false, &commands),
        ] {
            assert!(kept.iter().all(|l| !l.starts_with("/compact")), "{kept:?}");
        }
        assert!(draw("/c ", false, &commands)
            .iter()
            .any(|l| l.contains("tui-chat-hint")));
        // The scroll bound counts the rows that are there.
        let held: Vec<ChatEntry> = (1..=30)
            .map(|i| ChatEntry {
                entry_id: i,
                role: ChatRole::Agent as i32,
                kind: ChatKind::Text as i32,
                text: format!("line {i}"),
                ..Default::default()
            })
            .collect();
        let with = chat_max_back_with(&held, "a", "/c", size, &t, false, view, &commands);
        let without = chat_max_back(&held, "a", "/c", size, &t, false, view);
        assert!(with >= without, "{with} {without}");
    }

    /// M3.3: scrolled back, only the conversation moves (the hint and the line being typed stay), never past its first row; and with a
    /// page put above, the same offset shows the same rows, so the reader's place holds.
    #[test]
    fn a_conversation_scrolls_back_and_a_page_above_keeps_the_place() {
        let entry = |i: u64| ChatEntry {
            entry_id: i,
            role: ChatRole::Agent as i32,
            kind: ChatKind::Text as i32,
            text: format!("line {i}"),
            ..Default::default()
        };
        let view = crate::chat::View::default();
        let size = (60, 8);
        let held: Vec<ChatEntry> = (11..=30).map(entry).collect();
        let draw = |e: &[ChatEntry], back: usize| {
            render_chat_view_back(e, "a", "hi", size, false, &t, false, view, back)
        };
        let live = draw(&held, 0);
        assert_eq!(
            live,
            render_chat_view(&held, "a", "hi", size, false, &t, false, view)
        );
        assert!(live.iter().any(|l| l.contains("line 30")));
        let max = chat_max_back(&held, "a", "hi", size, &t, false, view);
        let room = live.len() - 2; // the hint and the typed line
        assert_eq!(max, 20 - room);
        let back = draw(&held, 3);
        assert_eq!(back.len(), live.len());
        assert_eq!(
            back[room..],
            live[room..],
            "the hint and the line being typed stay"
        );
        assert!(back[room - 1].contains(&format!("line {}", 30 - 3)));
        // Past the top: the first rows held.
        let top = draw(&held, max + 50);
        assert!(top[0].contains("line 11"), "{top:?}");
        assert_eq!(top, draw(&held, max));
        // A page put above: the same offset shows the same rows; the reader can now go further.
        let mut more: Vec<ChatEntry> = (1..=10).map(entry).collect();
        more.extend(held.clone());
        assert_eq!(draw(&more, max), top);
        assert_eq!(
            chat_max_back(&more, "a", "hi", size, &t, false, view),
            max + 10
        );
        assert!(
            draw(&more, max + 10)[0].ends_with("line 1"),
            "{:?}",
            draw(&more, max + 10)
        );
    }

    #[test]
    fn long_chat_lines_fit_the_width_and_break_between_words() {
        // Seen on macOS: a long notice overflowed its first line (the speaker was not counted), the terminal wrapped it on its own
        // and "invalid" came out as "inva" / "lid".
        let body = "ERROR service=llm provider rejected: invalid x-api-key (auth) at ~/.local/share/fake/auth.json";
        let entries = vec![ChatEntry {
            role: ChatRole::Agent as i32,
            kind: ChatKind::Text as i32,
            text: body.into(),
            ..Default::default()
        }];
        let cols = 40;
        let lines = render_chat(&entries, "agent-1", "", (cols, 24), false, &t, false);
        let said: Vec<&String> = lines
            .iter()
            .take_while(|l| !l.starts_with("tui-chat-hint"))
            .collect();
        assert!(said.iter().all(|l| l.chars().count() < cols), "{said:#?}");
        assert!(
            said[0].starts_with("tui-chat-agent[agent=agent-1]: "),
            "{said:#?}"
        );
        assert!(said[1..].iter().all(|l| l.starts_with("  ")), "{said:#?}");
        let words: Vec<&str> = said
            .iter()
            .enumerate()
            .flat_map(|(i, l)| {
                let l = if i == 0 {
                    l.split_once(": ").map_or("", |(_, r)| r)
                } else {
                    l.trim_start()
                };
                l.split(' ')
            })
            .collect();
        assert_eq!(
            words.join(" "),
            body,
            "nothing lost, no word cut: {said:#?}"
        );
        // A word longer than the line is still cut, and nothing is lost.
        assert_eq!(wrap_row(&"x".repeat(25), 10, 10).concat(), "x".repeat(25));
        assert_eq!(wrap_row("aa bb", 10, 10), ["aa bb"]);
        assert_eq!(wrap_row("aaaa bbbb", 5, 5), ["aaaa", "bbbb"]);
        assert!(wrap_row("", 5, 5).is_empty());
    }

    #[test]
    fn a_conversation_in_a_pane_without_the_keyboard_has_no_line_to_type_on_and_says_where_to_write(
    ) {
        let entries = vec![ChatEntry {
            role: ChatRole::Agent as i32,
            kind: ChatKind::Text as i32,
            text: "all green\x1b[2J".into(),
            ..Default::default()
        }];
        let lines = render_chat_elsewhere(
            &entries,
            "agent-1",
            (40, 6),
            &t,
            crate::chat::View::default(),
        );
        assert!(lines.len() <= 6, "{lines:#?}");
        let said = lines.join(" ");
        assert!(
            said.contains("all") && said.contains("green[2J") && !said.contains('\x1b'),
            "{lines:#?}"
        );
        assert!(
            lines
                .last()
                .is_some_and(|l| l.starts_with("tui-layout-chat-focus")),
            "{lines:#?}"
        );
        assert!(
            !lines.iter().any(|l| l.starts_with("tui-chat-input")),
            "{lines:#?}"
        );
    }

    #[test]
    fn a_viewers_chat_has_no_line_to_type_on_and_says_it_watches() {
        // ADR-0106 (#1140): the hub would refuse a viewer's request and mode or model switch, and write the refusal down.
        let entries = vec![ChatEntry {
            role: ChatRole::Agent as i32,
            kind: ChatKind::Text as i32,
            text: "done".into(),
            ..Default::default()
        }];
        let member = render_chat(&entries, "a", "", (80, 10), false, &t, false);
        assert_eq!(member.last().map(String::as_str), Some("tui-chat-input[] "));
        assert!(member.iter().any(|l| l.contains("tui-chat-hint[]")));
        let viewer = render_chat(&entries, "a", "", (80, 10), false, &t, true);
        assert!(
            viewer.iter().all(|l| !l.contains("tui-chat-input")),
            "{viewer:?}"
        );
        assert!(
            viewer.iter().all(|l| !l.contains("tui-chat-hint")),
            "{viewer:?}"
        );
        assert_eq!(
            viewer.last().map(String::as_str),
            Some("tui-chat-watching[]")
        );
        assert!(viewer.iter().any(|l| l.contains("done")));
    }

    /// t-19128 N9: after a long speaker name in a narrow pane, no line runs past the pane and no word loses its end: a first word
    /// that does not fit after the name goes to the next line.
    #[test]
    fn a_long_speaker_in_a_narrow_pane_never_cuts_a_word() {
        let entries = vec![ChatEntry {
            role: ChatRole::Agent as i32,
            kind: ChatKind::Text as i32,
            text: "reddedildi ve bitti".into(),
            ..Default::default()
        }];
        // The test's speaker reads "tui-chat-agent[agent=a]" (23 columns).
        for cols in [25usize, 31, 33, 40, 80] {
            let lines = render_chat(&entries, "a", "", (cols, 24), false, &t, false);
            let said: Vec<&String> = lines
                .iter()
                .take_while(|l| !l.starts_with("tui-chat-hint"))
                .collect();
            assert!(
                said.iter().all(|l| l.chars().count() < cols),
                "{cols}: {said:#?}"
            );
            let words: Vec<&str> = said
                .iter()
                .flat_map(|l| {
                    l.trim_start_matches("tui-chat-agent[agent=a]:")
                        .split_whitespace()
                })
                .collect();
            assert_eq!(words, ["reddedildi", "ve", "bitti"], "{cols}: {said:#?}");
        }
        // A row with no space that fits on no line starts after the speaker: it is broken wherever it begins.
        let long = "x".repeat(200);
        let entries = vec![ChatEntry {
            role: ChatRole::Agent as i32,
            kind: ChatKind::Text as i32,
            text: long.clone(),
            ..Default::default()
        }];
        let lines = render_chat(&entries, "a", "", (80, 24), false, &t, false);
        assert!(
            lines[0].starts_with("tui-chat-agent[agent=a]: x"),
            "{lines:#?}"
        );
        let said: String = lines
            .iter()
            .take_while(|l| !l.starts_with("tui-chat-hint"))
            .map(|l| {
                l.trim_start_matches("tui-chat-agent[agent=a]: ")
                    .trim_start()
            })
            .collect();
        assert_eq!(said, long);
    }

    /// t-584 (C5): in a short, narrow pane the conversation is never more lines than `rows`: the hint goes first, then the oldest of
    /// the conversation, and the line being typed (and so the cursor) always stays. Before, a hint that wrapped took room the
    /// conversation's one guaranteed line did not give back, and the typed line fell off the bottom.
    #[test]
    fn a_short_pane_keeps_the_typed_line_and_drops_the_hint_first() {
        let entries: Vec<ChatEntry> = (0..5)
            .map(|i| ChatEntry {
                role: ChatRole::Agent as i32,
                kind: ChatKind::Text as i32,
                text: format!("line {i}"),
                ..Default::default()
            })
            .collect();
        for rows in 1..=6 {
            let out = render_chat(&entries, "a", "typed", (10, rows), false, &t, false);
            assert!(out.len() <= rows, "{rows} rows: {out:#?}");
            assert_eq!(
                out.last().map(String::as_str),
                Some("tui-chat-input[] typed"),
                "{rows} rows: {out:#?}"
            );
        }
        // With room, the hint is there as before.
        let roomy = render_chat(&entries, "a", "typed", (10, 12), false, &t, false);
        assert!(
            roomy.iter().any(|l| l.contains("tui-chat")) && roomy.len() <= 12,
            "{roomy:#?}"
        );
    }

    #[test]
    fn a_tool_line_ending_in_a_line_break_adds_no_empty_row() {
        let en = agora_i18n::Catalog::english();
        let t = |id: &str, args: &[(&str, Arg)]| en.render(id, args).unwrap_or_default();
        let tool = |text: &str| ChatEntry {
            role: ChatRole::Agent as i32,
            kind: ChatKind::ToolCall as i32,
            text: text.into(),
            ..Default::default()
        };
        let plain_text = render_chat(&[tool("make")], "a", "", (80, 24), false, &t, false);
        let with_break = render_chat(&[tool("make\n")], "a", "", (80, 24), false, &t, false);
        assert!(
            plain_text.iter().any(|l| l.ends_with("ran make")),
            "{plain_text:?}"
        );
        assert_eq!(with_break, plain_text);
    }

    #[test]
    fn a_notice_without_the_agents_text_ends_at_its_words() {
        // The sentence ends in the agent's text, which can be missing or end in a line break.
        let en = agora_i18n::Catalog::english();
        let t = |id: &str, args: &[(&str, Arg)]| en.render(id, args).unwrap_or_default();
        let mut e = ChatEntry {
            kind: ChatKind::Notice as i32,
            code: "adapter.turn_empty".into(),
            ..Default::default()
        };
        let said = notice_text(&e, &t);
        assert!(said.ends_with("request)"), "{said:?}");
        e.params.insert("stderr_tail".into(), "boom\n".into());
        let said = notice_text(&e, &t);
        assert!(said.ends_with("request) boom"), "{said:?}");
    }

    /// The node's saved words belong to the person, including when a prompt was being sent as the node ended.
    #[test]
    fn a_dropped_prompt_shows_its_words_and_leaves_nothing_waiting() {
        for language in ["en", "tr"] {
            let catalog = agora_i18n::Catalog::for_locale(language);
            let t = |id: &str, args: &[(&str, Arg)]| catalog.render(id, args).unwrap_or_default();
            let mut n = ChatEntry {
                entry_id: 9,
                role: ChatRole::Agent as i32,
                kind: ChatKind::Notice as i32,
                text: "do this too\nkeep [REDACTED]\x1b[2J".into(),
                code: "adapter.queue_dropped".into(),
                ..Default::default()
            };
            n.params.insert("count".into(), "1".into());
            n.params.insert("entries".into(), "7".into());
            let said = render_chat(&[n.clone()], "a", "", (160, 24), false, &t, false).join("\n");
            let sentence = if language == "en" {
                "A waiting prompt was not sent"
            } else {
                "Bekleyen bir istem gönderilmedi"
            };
            assert!(said.contains(sentence), "{language}: {said}");
            assert!(
                said.contains("do this too") && said.contains("keep [REDACTED]"),
                "{language}: {said}"
            );
            assert!(
                !said.contains('\x1b') && !said.contains("adapter.queue_dropped"),
                "{said}"
            );
            assert_eq!(crate::chat::waiting(&[n.clone()]), 0);
            n.text.clear();
            let without = notice_text(&n, &t);
            assert!(
                without.contains(sentence) && !without.contains("REDACTED"),
                "{without}"
            );
            n.params.insert("count".into(), "2".into());
            n.params.insert("entries".into(), "7,8".into());
            let group = notice_text(&n, &t);
            assert!(
                group.contains('2') && !group.contains("adapter.queue_dropped"),
                "{group}"
            );
        }
    }

    #[test]
    fn an_unsure_prompt_shows_its_words_without_calling_them_not_sent() {
        for language in ["en", "tr"] {
            let catalog = agora_i18n::Catalog::for_locale(language);
            let t = |id: &str, args: &[(&str, Arg)]| catalog.render(id, args).unwrap_or_default();
            let mut n = ChatEntry {
                entry_id: 9,
                role: ChatRole::Agent as i32,
                kind: ChatKind::Notice as i32,
                text: "check the labels".into(),
                code: "adapter.prompt_unsure".into(),
                ..Default::default()
            };
            n.params.insert("count".into(), "1".into());
            n.params.insert("entries".into(), "7".into());
            n.params.insert("cut".into(), "true".into());
            n.params.insert("images".into(), "2".into());
            let said = notice_text(&n, &t);
            assert!(
                said.starts_with(&t("tui-notice-prompt_unsure", &[])),
                "{said}"
            );
            assert!(said.contains("check the labels"), "{language}: {said}");
            let cut = if language == "en" {
                "end of this message was not kept"
            } else {
                "mesajın sonu saklanmadı"
            };
            assert!(said.contains(cut) && said.contains('2'), "{said}");
            let not_sent = if language == "en" {
                "A waiting prompt was not sent"
            } else {
                "Bekleyen bir istem gönderilmedi"
            };
            assert!(!said.contains(not_sent), "{said}");
        }
    }

    fn held_prompt_words_are_shown_once(code: &str) {
        for language in ["en", "tr"] {
            let catalog = agora_i18n::Catalog::for_locale(language);
            let t = |id: &str, args: &[(&str, Arg)]| catalog.render(id, args).unwrap_or_default();
            let prompt = ChatEntry {
                entry_id: 7,
                role: ChatRole::User as i32,
                kind: ChatKind::Text as i32,
                text: "keep these exact saved words [REDACTED]".into(),
                ..Default::default()
            };
            let mut notice = ChatEntry {
                entry_id: 9,
                role: ChatRole::Agent as i32,
                kind: ChatKind::Notice as i32,
                text: prompt.text.clone(),
                code: code.into(),
                ..Default::default()
            };
            notice.params.insert("count".into(), "1".into());
            notice.params.insert("entries".into(), "7".into());
            notice.params.insert("cut".into(), "true".into());
            notice.params.insert("images".into(), "2".into());
            let said = render_chat(
                &[prompt.clone(), notice.clone()],
                "a",
                "",
                (240, 32),
                false,
                &t,
                false,
            )
            .join("\n");
            assert_eq!(
                said.matches(&prompt.text).count(),
                1,
                "{language} {code}: {said}"
            );
            let sentence = if code == "adapter.prompt_unsure" {
                t("tui-notice-prompt_unsure", &[])
            } else {
                t("tui-notice-queue_dropped-one", &[])
            };
            assert!(said.contains(&sentence), "{language} {code}: {said}");
            assert!(said.contains(&t("tui-notice-prompt-cut", &[])), "{said}");
            assert!(
                said.contains(&t("tui-notice-prompt-images", &[("count", Arg::Num(2))])),
                "{said}"
            );
            // An entry outside the loaded page, or an agent's entry with that number, must not hide the saved words.
            for other in [
                None,
                Some(ChatEntry {
                    entry_id: 7,
                    role: ChatRole::Agent as i32,
                    ..Default::default()
                }),
            ] {
                let mut entries: Vec<_> = other.into_iter().collect();
                entries.push(notice.clone());
                let said = render_chat(&entries, "a", "", (240, 32), false, &t, false).join("\n");
                assert_eq!(
                    said.matches(&prompt.text).count(),
                    1,
                    "{language} {code}: {said}"
                );
            }
        }
    }

    #[test]
    fn a_dropped_prompt_shows_held_words_once() {
        held_prompt_words_are_shown_once("adapter.queue_dropped");
    }

    #[test]
    fn an_unsure_prompt_shows_held_words_once() {
        held_prompt_words_are_shown_once("adapter.prompt_unsure");
    }

    #[test]
    fn the_chat_shows_the_last_lines_and_drops_what_an_agent_could_use_to_drive_the_terminal() {
        let entry = |role: ChatRole, kind: ChatKind, text: &str| ChatEntry {
            role: role as i32,
            kind: kind as i32,
            text: text.into(),
            ..Default::default()
        };
        let entries = vec![
            entry(ChatRole::User, ChatKind::Text, "hello"),
            entry(
                ChatRole::Agent,
                ChatKind::Text,
                "hi\x1b]0;owned\x07 there\u{202e}x",
            ),
            entry(ChatRole::Agent, ChatKind::ToolCall, "{\"tool\":\"ls\"}"),
        ];
        let lines = render_chat(&entries, "agent-1", "ty\x1bped", (80, 24), false, &t, false);
        let text = lines.join("\n");
        assert!(
            !text.contains('\x1b') && !text.contains('\x07') && !text.contains('\u{202e}'),
            "{text:?}"
        );
        assert!(text.contains("tui-chat-you[]: hello"), "{text}");
        assert!(text.contains("hi]0;owned there"), "{text}");
        assert!(text.contains("tui-tool-other[] ls"), "{text}");
        assert!(lines.last().is_some_and(|l| l.contains("typed")));
        // ADR-0058: a notice is said from its code; its parameters are plain text; an unknown code is named.
        let mut notice = entry(ChatRole::Agent, ChatKind::Notice, "");
        notice.code = "adapter.agent_exited".into();
        notice
            .params
            .insert("stderr_tail".into(), "boom\x1b[2J".into());
        let mut other = entry(ChatRole::Agent, ChatKind::Notice, "");
        other.code = "future.thing".into();
        // Wide enough that the notice is on one line (wrapping is checked on its own).
        let said = render_chat(&[notice, other], "a", "", (160, 24), false, &t, false).join("\n");
        assert!(
            said.contains("tui-notice-agent_exited[stage=,exit_code=?,stderr_tail=boom[2J]"),
            "{said}"
        );
        assert!(
            said.contains("tui-notice-other[code=future.thing]"),
            "{said}"
        );
        // ADR-0110 decision 6: the node's mark on a prompt its adapter did not confirm in time.
        let mut unconfirmed = entry(ChatRole::Agent, ChatKind::Notice, "");
        unconfirmed.code = "adapter.no_answer".into();
        unconfirmed
            .params
            .insert("waited_ms".into(), "10000".into());
        let said = render_chat(&[unconfirmed], "a", "", (160, 24), false, &t, false).join("\n");
        assert!(
            said.contains("tui-notice-no_answer[waited_ms=10000]"),
            "{said}"
        );
        // #902: the node's own notices about an adapter that ended on its own, with their numbers.
        // ADR-0089 decision 5: the resume and fresh-start markers.
        let codes = [
            "agent.resumed",
            "agent.started_again",
            "mesh.inbox_notice",
            "agent.told_to_carry_on",
            "adapter.prompt_unsure",
        ];
        let marks: Vec<_> = codes
            .iter()
            .map(|c| {
                let mut e = entry(ChatRole::Agent, ChatKind::Notice, "");
                e.code = (*c).into();
                e
            })
            .collect();
        let said = render_chat(&marks, "a", "", (160, 24), false, &t, false).join("\n");
        assert!(
            said.contains("tui-notice-resumed")
                && said.contains("tui-notice-started_again")
                && said.contains("tui-notice-inbox_notice")
                && said.contains("tui-notice-told_to_carry_on")
                && said.contains("tui-notice-prompt_unsure"),
            "{said}"
        );
        let mut restarting = entry(ChatRole::Agent, ChatKind::Notice, "");
        restarting.code = "adapter.restarting".into();
        restarting.params.insert("attempt".into(), "2".into());
        let mut gave_up = entry(ChatRole::Agent, ChatKind::Notice, "");
        gave_up.code = "adapter.gave_up".into();
        gave_up.params.insert("restarts".into(), "5".into());
        let unknown = gave_up.clone();
        gave_up.params.insert("exit_code".into(), "3".into());
        let said = render_chat(
            &[restarting, gave_up, unknown],
            "a",
            "",
            (160, 24),
            false,
            &t,
            false,
        )
        .join("\n");
        assert!(said.contains("tui-notice-restarting[attempt=2]"), "{said}");
        assert!(
            said.contains("tui-notice-gave_up[restarts=5,exit_code=3]"),
            "{said}"
        );
        assert!(
            said.contains("tui-notice-gave_up-no_code[restarts=5]"),
            "{said}"
        );
        // ADR-0089: the node could not save the conversation.
        let mut not_saved = entry(ChatRole::Agent, ChatKind::Notice, "");
        not_saved.code = "chat.history_not_saved".into();
        let said = render_chat(&[not_saved], "a", "", (160, 24), false, &t, false).join("\n");
        assert!(said.contains("tui-notice-history_not_saved"), "{said}");
        let a = AgentSnapshot {
            modes: vec![agora_protocol::v1::SessionOption {
                id: "plan".into(),
                name: "Plan".into(),
                ..Default::default()
            }],
            current_mode: "plan".into(),
            context_tokens: 50,
            context_window: 200,
            ..Default::default()
        };
        assert_eq!(
            session_line(&a, &t).as_deref(),
            Some("tui-chat-mode[mode=Plan] · tui-chat-context[percent=25]")
        );
        assert!(session_line(&AgentSnapshot::default(), &t).is_none());
        // Only what fits is kept.
        let many: Vec<ChatEntry> = (0..50)
            .map(|i| entry(ChatRole::Agent, ChatKind::Text, &format!("line {i}")))
            .collect();
        let short = render_chat(&many, "a", "", (80, 10), false, &t, false);
        assert_eq!(short.len(), 7 + 2);
        assert!(
            short.iter().any(|l| l.contains("line 49"))
                && !short.iter().any(|l| l.contains("line 0"))
        );
    }

    #[test]
    fn a_typed_switch_needs_an_offered_id_and_a_mode_that_does_not_ask_needs_it_twice() {
        let opt = |id: &str, skips: bool| agora_protocol::v1::SessionOption {
            id: id.into(),
            name: id.to_uppercase(),
            skips_permissions: skips,
            ..Default::default()
        };
        let a = AgentSnapshot {
            modes: vec![opt("plan", false), opt("yolo", true)],
            models: vec![opt("m1", false)],
            ..Default::default()
        };
        assert_eq!(chat_command("fix it", Some(&a), None), ChatCommand::Prompt);
        assert_eq!(
            chat_command("/mode PLAN", Some(&a), None),
            ChatCommand::Switch {
                model: false,
                id: "plan".into()
            }
        );
        assert_eq!(
            chat_command("/model m1", Some(&a), None),
            ChatCommand::Switch {
                model: true,
                id: "m1".into()
            }
        );
        assert_eq!(
            chat_command("/model m9", Some(&a), None),
            ChatCommand::Unknown {
                id: "m9".into(),
                offered: vec!["m1".into()]
            }
        );
        assert_eq!(
            chat_command("/mode yolo", Some(&a), None),
            ChatCommand::Confirm { id: "yolo".into() }
        );
        assert_eq!(
            chat_command("/mode yolo", Some(&a), Some("/mode yolo")),
            ChatCommand::Switch {
                model: false,
                id: "yolo".into()
            }
        );
        assert!(matches!(
            chat_command("/mode plan", None, None),
            ChatCommand::Unknown { .. }
        ));
    }

    #[test]
    fn session_warning_tracks_the_mode_and_preserves_a_launch_warning() {
        let mut a = AgentSnapshot {
            running: true,
            modes: vec![agora_protocol::v1::SessionOption {
                id: "free".into(),
                skips_permissions: true,
                ..Default::default()
            }],
            current_mode: "free".into(),
            ..Default::default()
        };
        assert_eq!(badge(&a, &t, ""), "[tui-badge-no-ask-session[]]");
        a.current_mode = "ask".into();
        assert_eq!(badge(&a, &t, ""), "");
        a.current_mode = "free".into();
        a.running = false;
        assert_eq!(badge(&a, &t, ""), "");
        a.skips_permissions = true;
        assert_eq!(badge(&a, &t, ""), "[tui-badge-no-ask[]]");
        a.running = true;
        assert_eq!(badge(&a, &t, ""), "[tui-badge-no-ask[]]");
    }

    #[test]
    fn an_agent_that_does_not_ask_says_so_on_its_row() {
        let mut snap = snapshot();
        snap.agents.insert(
            0,
            AgentSnapshot {
                agent_id: "laptop/agent-9".into(),
                node_id: "laptop".into(),
                kind: "codex".into(),
                running: true,
                launch_options: vec!["skip-permissions".into()],
                skips_permissions: true,
                ..Default::default()
            },
        );
        let lines = render(&snap, false, false, "", "", 0, 0, &t);
        let row = lines.iter().find(|l| l.contains("agent-9")).expect("row");
        assert!(row.contains("[tui-badge-no-ask[]]"), "{row}");
        assert_eq!(
            lines
                .iter()
                .filter(|l| l.contains("tui-badge-no-ask"))
                .count(),
            1,
            "{lines:?}"
        );
    }

    /// ADR-0155 (t-11227): the console writes each agent's team role after its name, the leader's as its own words ("★ Leader" in the
    /// catalogue, never a colour alone, so the same with NO_COLOR), and lists the team's live leader first in its project.
    #[test]
    fn the_console_writes_the_team_role_and_lists_the_leader_first() {
        let mut snap = snapshot();
        let agent = |id: &str, role: TeamRole| AgentSnapshot {
            agent_id: id.into(),
            node_id: "laptop".into(),
            project_id: "web".into(),
            kind: "codex".into(),
            running: true,
            team_role: role as i32,
            ..Default::default()
        };
        snap.agents
            .push(agent("laptop/agent-4", TeamRole::Developer));
        snap.agents
            .push(agent("laptop/agent-5", TeamRole::BoardKeeper));
        snap.agents.push(agent("laptop/agent-6", TeamRole::Leader));
        for color in [false, true] {
            let lines = render(&snap, color, false, "", "", 0, 0, &t);
            let rows: Vec<&String> = lines
                .iter()
                .filter(|l| {
                    ["agent-4", "agent-5", "agent-6"]
                        .iter()
                        .any(|a| l.contains(a))
                })
                .collect();
            assert_eq!(rows.len(), 3, "{lines:?}");
            assert!(rows[0].contains("agent-6 [tui-role-leader[]]"), "{rows:?}");
            assert!(
                rows[1].contains("agent-4 [tui-role-developer[]]"),
                "{rows:?}"
            );
            assert!(
                rows[2].contains("agent-5 [tui-role-board-keeper[]]"),
                "{rows:?}"
            );
        }
        // An agent with no role says nothing of a team.
        let lines = render(&snapshot(), false, false, "", "", 0, 0, &t);
        assert!(lines.iter().all(|l| !l.contains("tui-role")), "{lines:?}");
    }

    #[test]
    fn helpers_sit_under_their_parent_and_a_start_request_shows_its_prompt() {
        let mut snap = snapshot();
        snap.agents.insert(
            0,
            AgentSnapshot {
                agent_id: "laptop/agent-3".into(),
                node_id: "laptop".into(),
                project_id: "web".into(),
                kind: "codex".into(),
                running: true,
                parent_agent_id: "laptop/agent-1".into(),
                ..Default::default()
            },
        );
        snap.approvals[0].action = "agent.start".into();
        snap.approvals[0].detail =
            r#"{"agent":"agent-1","agent_kind":"codex","node":"laptop","kind":"claude-code","folder":"/w","inside":true,"worktree":true,"depth":1,"prompt":"line one\nline \u001b[2Jtwo\u200b"}"#
                .into();
        let lines = render(&snap, false, false, "", "", 0, 0, &t);
        let text = lines.join("\n");
        assert!(
            text.contains("tui-asks-start[agent=agent-1,agent_kind=codex,node=laptop,kind=claude-code,folder=/w,worktree=true,depth=1]"),
            "{text}"
        );
        assert!(
            text.contains("line one")
                && text.contains("line \\u{1b}[2Jtwo\\u{200b}")
                && !text.contains('\u{1b}'),
            "{text}"
        );
        let parent = lines
            .iter()
            .position(|l| l.contains("agent-1  codex"))
            .expect("parent row");
        assert!(
            lines[parent + 1].contains("agent-3")
                && lines[parent + 1].contains("tui-started-by[agent=agent-1]"),
            "{lines:?}"
        );
    }

    /// ADR-0119, ADR-0170 (t-5861): an agent started from another machine says who started it and on which machine (its name as the
    /// machine reports it, else its id), and sits under that agent when it is listed.
    #[test]
    fn an_agent_started_from_another_machine_says_by_whom_and_where() {
        let mut snap = snapshot();
        snap.agents.insert(
            0,
            AgentSnapshot {
                agent_id: "mac/agent-9".into(),
                node_id: "mac".into(),
                project_id: "web".into(),
                kind: "codex".into(),
                running: true,
                parent_node_id: "laptop".into(),
                parent_node_agent_id: "agent-1".into(),
                ..Default::default()
            },
        );
        let lines = render(&snap, false, false, "", "", 0, 0, &t);
        let parent = lines
            .iter()
            .position(|l| l.contains("agent-1  codex"))
            .expect("parent row");
        assert!(
            lines[parent + 1].contains("agent-9")
                && lines[parent + 1].contains("tui-started-by-on[agent=agent-1,machine="),
            "{lines:?}"
        );
        // Its asker gone from the list: still said, at the top level.
        snap.agents.retain(|a| a.agent_id != "laptop/agent-1");
        let lines = render(&snap, false, false, "", "", 0, 0, &t);
        assert!(
            lines
                .iter()
                .any(|l| l.contains("agent-9")
                    && l.contains("tui-started-by-on[agent=agent-1,machine=")),
            "{lines:?}"
        );
    }

    /// ADR-0119: a start another machine asks for names the asking agent and its machine, says that y here allows this one start, and
    /// still shows its whole first prompt.
    #[test]
    fn a_start_another_machine_asks_for_names_that_machine() {
        let mut snap = snapshot();
        snap.approvals[0].action = "agent.start.remote".into();
        snap.approvals[0].detail = r#"{"node":"laptop","origin_node":"mac","origin_agent":"agent-7","origin_agent_kind":"codex","kind":"claude-code","folder":"/w","worktree":false,"depth":2,"root_node":"mac","root_agent":"agent-1","grant_allowed":true,"prompt":"fix the tests"}"#.into();
        let text = render(&snap, false, false, "", "", 0, 0, &t).join("\n");
        assert!(
            text.contains("tui-asks-start-remote[agent=agent-7,agent_kind=codex,node=laptop,kind=claude-code,folder=/w,worktree=false,depth=2,origin=mac]"),
            "{text}"
        );
        assert!(
            text.contains("tui-start-remote-once") && text.contains("fix the tests"),
            "{text}"
        );
        assert_eq!(
            start_kind("agent.start.remote", &snap.approvals[0].detail).as_deref(),
            Some("claude-code")
        );
    }

    #[test]
    fn the_tui_hides_nothing_on_the_shared_list() {
        // The one list (crates/agora-core/src/hidden-characters.txt, pinned there and in the web client): every range's ends show as
        // escapes, in a start request and in plain text.
        for (lo, hi) in agora_core::text::HIDDEN {
            for c in [*lo, *hi].into_iter().filter_map(char::from_u32) {
                let s = c.to_string();
                let want = format!("\\u{{{:x}}}", u32::from(c));
                assert_eq!(visible(&s), want);
                // plain() drops the bidirectional controls outright and escapes the rest.
                assert!(plain(&s) == want || plain(&s).is_empty(), "{want}");
            }
        }
    }

    #[test]
    fn the_header_adds_up_the_tokens_the_agents_used() {
        let mut snap = snapshot();
        snap.agents[0].input_tokens = 1000;
        snap.agents[1].output_tokens = 250;
        let text = render(&snap, false, false, "", "", 0, 0, &t).join("\n");
        assert!(text.contains("tui-usage[input=1000,output=250]"), "{text}");
        assert!(!text.contains("tui-cost"), "{text}");
        let priced = render(&snap, false, false, "", "", 1_234_567, 0, &t).join("\n");
        assert!(priced.contains("tui-cost[usd=1.23]"), "{priced}");
    }

    #[test]
    fn without_color_there_are_no_escape_sequences() {
        let text = render(&snapshot(), false, true, "", "", 0, 0, &t).join("\n");
        assert!(!text.contains('\x1b'));
        let colored = render(&snapshot(), true, true, "", "", 0, 0, &t).join("\n");
        assert!(colored.contains('\x1b'));
    }

    #[test]
    fn an_empty_hub_says_nothing_waits_and_there_are_no_agents() {
        let text = render(&Snapshot::default(), false, true, "", "", 0, 0, &t).join("\n");
        assert!(
            text.contains("tui-nothing-waiting[]") && text.contains("tui-no-agents[]"),
            "{text}"
        );
    }

    #[test]
    fn a_tool_call_reads_as_words_and_its_text_cannot_drive_the_terminal() {
        let t = |id: &str, _: &[(&str, Arg)]| id.to_string();
        let line = |text: &str| {
            let e = ChatEntry {
                role: ChatRole::Agent as i32,
                kind: ChatKind::ToolCall as i32,
                text: text.into(),
                ..Default::default()
            };
            render_chat(&[e], "agent-1", "", (100, 10), false, &t, false).join("\n")
        };
        assert!(
            line(r#"{"tool":"execute","arguments":{"command":"cargo test"}}"#)
                .contains("tui-tool-run cargo test")
        );
        assert!(
            line(r#"{"tool":"Read src/a.rs","arguments":{"file_path":"/w/src/a.rs"}}"#)
                .contains("tui-tool-read /w/src/a.rs")
        );
        // An agent's command with escapes in it is drawn as plain text.
        let hostile = line(
            "{\"tool\":\"execute\",\"arguments\":{\"command\":\"echo \\u001b]0;owned\\u0007 x\"}}",
        );
        assert!(
            !hostile.contains('\x1b') && !hostile.contains('\x07'),
            "{hostile:?}"
        );
        assert!(hostile.contains("tui-tool-run echo"), "{hostile}");
        // Text that is not a call is said as it came.
        assert!(line("not json").contains("tui-chat-tool"));
    }

    #[test]
    fn wrap_row_with_zero_width_terminates_without_looping() {
        assert_eq!(wrap_row("ab", 0, 0), vec!["a", "b"]);
        assert_eq!(wrap_row("ab", 1, 0), vec!["a", "b"]);
        assert!(wrap_row("", 0, 0).is_empty());
    }

    #[test]
    fn approval_rows_make_untrusted_text_visible() {
        let mut snap = snapshot();
        snap.approvals[0].agent_id = "laptop/a\u{3164}gent".into();
        snap.approvals[0].action = "sh\u{2800}ell".into();
        snap.approvals[0].detail = "safe\u{034f} detail".into();
        let text = render(&snap, false, false, "", "", 0, 0, &t).join("\n");
        assert!(text.contains("website"), "control missing: {text:?}");
        assert!(!text.chars().any(agora_core::text::is_hidden), "{text:?}");
        assert!(
            text.contains("a\\u{3164}gent") && text.contains("sh\\u{2800}ell"),
            "{text:?}"
        );
    }

    #[test]
    fn inventory_rows_make_snapshot_labels_visible() {
        let mut snap = snapshot();
        snap.checkouts[0].path = "/work/pro\u{2800}ject".into();
        snap.agents[0].agent_id = "laptop/a\u{3164}gent".into();
        snap.agents[0].kind = "co\u{034f}dex".into();
        snap.agents[0].node_id = "lap\u{ffa0}top".into();
        snap.nodes[0].hostname = "ma\u{202e}chine".into();
        let text = render(&snap, false, false, "", "", 0, 0, &t).join("\n");
        assert!(text.contains("claude-code"), "control missing: {text:?}");
        assert!(!text.chars().any(agora_core::text::is_hidden), "{text:?}");
        for shown in [
            "pro\\u{2800}ject",
            "a\\u{3164}gent",
            "co\\u{34f}dex",
            "lap\\u{ffa0}top",
            "ma\\u{202e}chine",
        ] {
            assert!(text.contains(shown), "missing {shown:?}: {text:?}");
        }
    }

    #[test]
    fn verifies_approval_visibility_across_fields_and_unicode() {
        let mut snap = snapshot();
        snap.approvals[0].agent_id = "laptop/Grü\u{034f}ße".into();
        snap.approvals[0].action = "ça\u{3164}lış".into();
        snap.approvals[0].detail = "漢\u{2800}字 😀".into();
        let text = render(&snap, false, false, "", "", 0, 0, &t).join("\n");
        assert!(!text.chars().any(agora_core::text::is_hidden), "{text:?}");
        for shown in ["Grü\\u{34f}ße", "ça\\u{3164}lış", "漢\\u{2800}字 😀"] {
            assert!(text.contains(shown), "missing {shown:?}: {text:?}");
        }
    }

    #[test]
    fn verifies_inventory_visibility_across_sources_and_unicode() {
        let mut snap = snapshot();
        snap.checkouts[0].path = "/w/Grü\u{034f}ße".into();
        snap.agents[0].kind = "ça\u{3164}lış".into();
        snap.nodes[0].hostname = "漢\u{2800}字-😀".into();
        let text = render(&snap, false, false, "", "", 0, 0, &t).join("\n");
        assert!(!text.chars().any(agora_core::text::is_hidden), "{text:?}");
        for shown in ["Grü\\u{34f}ße", "ça\\u{3164}lış", "漢\\u{2800}字-😀"] {
            assert!(text.contains(shown), "missing {shown:?}: {text:?}");
        }
    }

    #[test]
    fn only_the_plain_list_abbreviates_a_long_group_of_permission_files() {
        let mut s = snapshot();
        let paths: Vec<_> = (0..300).map(|i| format!("f{i}.ts")).collect();
        s.approvals[0].action = "edit".into();
        s.approvals[0].detail = serde_json::json!({"files": paths}).to_string();
        let lines = render(&s, false, false, "", "", 0, 0, &t);
        assert!(lines.iter().any(|l| l.contains(&s.approvals[0].detail)));
        assert_eq!(
            lines
                .iter()
                .filter(|l| l.contains("tui-request-item"))
                .count(),
            5
        );
        assert!(lines
            .iter()
            .any(|l| l.contains("tui-request-more[count=295]")));
        assert_eq!(permission_lines(&s.approvals[0], &t).len(), 301);
    }

    #[test]
    fn render_resolves_checkout_folder_across_case_and_git_suffix() {
        let mut snap = snapshot();
        snap.checkouts[0].project_id = "github.com/org/repo#1".into();
        snap.checkouts[0].path = "/w/MyRepo".into();

        // Control: literal match resolves folder name
        snap.agents[0].project_id = "github.com/org/repo#1".into();
        let control = render(&snap, false, false, "", "", 0, 0, &t).join("\n");
        assert!(control.contains("MyRepo"), "control missing: {control:?}");

        // Bug: unfolded agent project_id misses checkout folder name
        snap.agents[0].project_id = "github.com/Org/Repo.git#1".into();
        let folded = render(&snap, false, false, "", "", 0, 0, &t).join("\n");
        assert!(folded.contains("MyRepo"), "folded missing: {folded:?}");
    }
}
