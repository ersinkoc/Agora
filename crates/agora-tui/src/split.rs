//! The console as an editor-like screen: machines and their agents on the left, the selected agent's live terminal on the right,
//! a status line at the bottom. A pure function of the hub's snapshot and the selected agent's screen (render never mutates state,
//! AGENTS.md): it returns the bytes that paint one whole frame, and no terminal I/O happens here.

use std::fmt::Write as _;

use agora_i18n::{key, Arg};
use agora_protocol::v1::{AgentSnapshot, AgentState, Snapshot};
use agora_vt::{Style, Terminal};

use crate::client::SessionSigns;
use crate::render::{plain, Text};

/// What one frame shows.
pub struct View<'a> {
    pub snapshot: &'a Snapshot,
    /// The agent the keyboard points at (hub-wide id).
    pub selected: &'a str,
    /// The selected agent's screen, at the agent's own size; `None` while it is opening or when it has no terminal.
    pub screen: Option<&'a dyn Terminal>,
    /// The last thing the user did.
    pub notice: &'a str,
    pub color: bool,
    /// The size of the window this is drawn in.
    pub cols: u16,
    pub rows: u16,
    /// Now, in milliseconds since the Unix epoch: what "last seen" of an offline machine counts from (ADR-0070).
    pub now_ms: u64,
    /// ADR-0106: the hub said the person is a viewer; the keys that change something are not shown.
    pub viewer: bool,
}

/// The agents in the order the tree shows them: machines online first, then by name; agents by id within a machine.
pub fn tree_order(s: &Snapshot) -> Vec<String> {
    let mut nodes: Vec<_> = s.nodes.iter().collect();
    nodes.sort_by(|a, b| b.online.cmp(&a.online).then_with(|| name(a).cmp(name(b))));
    let mut out = Vec::new();
    for n in nodes {
        let mut agents: Vec<&AgentSnapshot> =
            s.agents.iter().filter(|a| a.node_id == n.node_id).collect();
        agents.sort_by(|a, b| by_number(&a.agent_id).cmp(&by_number(&b.agent_id)));
        // Helpers right after the agent that started them (ADR-0057), the order the rows are drawn in.
        out.extend(
            crate::render::helper_order(&agents)
                .into_iter()
                .map(|(a, _)| a.agent_id.clone()),
        );
    }
    // Agents of a machine the hub does not list come last, so none is unreachable.
    let mut rest: Vec<&AgentSnapshot> = s
        .agents
        .iter()
        .filter(|a| !s.nodes.iter().any(|n| n.node_id == a.node_id))
        .collect();
    rest.sort_by(|a, b| by_number(&a.agent_id).cmp(&by_number(&b.agent_id)));
    out.extend(rest.into_iter().map(|a| a.agent_id.clone()));
    out
}

/// The owner's name for a machine when it has one (ADR-0073 Amendment A), else its host name, else its id.
fn name(n: &agora_protocol::v1::NodeSnapshot) -> &str {
    if !n.display_name.trim().is_empty() {
        &n.display_name
    } else if n.hostname.is_empty() {
        &n.node_id
    } else {
        &n.hostname
    }
}

pub(crate) fn state_of(a: &AgentSnapshot) -> AgentState {
    match AgentState::try_from(a.state).unwrap_or(AgentState::Unspecified) {
        // F518971: a plain shell has no state for its machine to know. A new one is shown as idle (the hub starts every run there), so
        // one its machine spoke of again after a restart is too, in the window as well (`net/view.ts`).
        AgentState::Unspecified if a.running && a.kind == "shell" && a.runs_inside.is_empty() => {
            AgentState::Idle
        }
        state => state,
    }
}

/// The part of a hub-wide id after `<node>/`.
fn local(id: &str) -> &str {
    id.split_once('/').map_or(id, |(_, l)| l)
}

/// A state as a mark and a colour (design tokens: working accent, needs-you warm, finished green, the rest quiet).
fn mark(state: AgentState, running: bool) -> (&'static str, &'static str) {
    if !running {
        return ("○", "\x1b[2m");
    }
    match state {
        AgentState::Working => ("●", "\x1b[36m"),
        AgentState::Blocked => ("◐", "\x1b[33;1m"),
        AgentState::Done => ("✓", "\x1b[32m"),
        AgentState::Idle => ("○", ""),
        AgentState::Unspecified => ("◌", "\x1b[2m"),
    }
}

fn state_word(state: AgentState, t: Text<'_>) -> String {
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

/// Text cut or padded to exactly `width` display columns.
fn fit(text: &str, width: usize) -> String {
    let without_controls: String = text.chars().filter(|c| !c.is_control()).collect();
    let clean = plain(&without_controls);
    let mut out = crate::app::clip_to(&clean, width);
    let w = crate::app::text_width(&out);
    if w < width {
        out.extend(std::iter::repeat_n(' ', width - w));
    }
    out
}

/// The lines of the `agent.start` request `a` as shown at `width` columns (ADR-0057): who asks to start what and where, its whole first
/// prompt indented, and how to answer. `None` for any other request.
pub fn start_card_lines(
    a: &agora_protocol::v1::ApprovalSnapshot,
    width: usize,
    t: Text<'_>,
) -> Option<Vec<String>> {
    start_card_lines_for(a, width, t, false)
}

/// [`start_card_lines`] for a window that may only watch (`viewer`, ADR-0106): the same request without how to answer it (the hub
/// would refuse a viewer's answer and write the refusal down).
pub fn start_card_lines_for(
    a: &agora_protocol::v1::ApprovalSnapshot,
    width: usize,
    t: Text<'_>,
    viewer: bool,
) -> Option<Vec<String>> {
    let (line, settings, prompt) = crate::render::start_card(&a.action, &a.detail, t)?;
    let width = width.max(12);
    let mut lines = crate::render::wrap_row(&line, width, width);
    // ADR-0066: the model, effort and the like sit under the request line, before the prompt, in the lines y / n answers.
    for s in settings {
        lines.extend(
            crate::render::wrap_row(&s, width - 2, width - 2)
                .into_iter()
                .map(|w| format!("  {w}")),
        );
    }
    lines.push(String::new());
    for p in prompt {
        let wrapped = crate::render::wrap_row(&p, width - 2, width - 2);
        if wrapped.is_empty() {
            lines.push(String::new());
        }
        lines.extend(wrapped.into_iter().map(|w| format!("  {w}")));
    }
    if !viewer {
        lines.push(String::new());
        lines.push(t(key!("tui-split-answer"), &[]));
    }
    Some(lines)
}

/// The `agent.start` request y / n would answer in this view, and whether all of it fits the right panel. `None` when the request to
/// answer is not a start (or there is none). A start that does not fit must be read whole (the reader) before y may allow it.
pub fn start_card_fit<'a>(
    v: &View<'a>,
    t: Text<'_>,
) -> Option<(&'a agora_protocol::v1::ApprovalSnapshot, bool)> {
    let (cols, rows) = (v.cols.max(20), v.rows.max(5));
    let left = (cols / 3).clamp(18, 36);
    let right = cols.saturating_sub(left + 1);
    let room = usize::from((rows - 1).saturating_sub(1)).max(2);
    let a = crate::client::answered_approval(v.snapshot, Some(v.selected))?;
    let lines = start_card_lines_for(a, usize::from(right).saturating_sub(3), t, v.viewer)?;
    Some((a, lines.len() <= room))
}

/// Wrap review lines to the terminal's display columns, keeping the detail's text and spaces. The reader draws a left margin.
///
/// Every row is at most `cols - 1` columns wide whenever each character is (F2419): `fit` would draw anything wider with a "…", and
/// that text would then be in no frame while the review counts as read. A character wider than that gets a row of its own, too wide;
/// the reader takes no review narrower than 3 columns, where every character fits. The rows of each line, joined, are that line.
pub fn reader_rows(lines: &[String], cols: u16) -> Vec<String> {
    let width = usize::from(cols.saturating_sub(1)).max(1);
    let mut rows = Vec::new();
    for line in lines {
        let mut row = String::new();
        for ch in line.chars() {
            // Measured as `fit` measures it, the whole row with `ch`: a sequence (a selector, a keycap, a joined emoji) is wider than
            // the sum of its characters. Break before `ch` while it does not fit: at the row's last space, and again with the whole row
            // when what follows that space still leaves no room (the part before it was zero-width, F2419). At most twice: the part kept
            // holds no space.
            while !row.is_empty() && crate::app::text_width(&format!("{row}{ch}")) > width {
                let rest = row
                    .rfind(' ')
                    .filter(|&at| at > 0)
                    .map_or_else(String::new, |at| row.split_off(at + 1));
                rows.push(std::mem::replace(&mut row, rest));
            }
            row.push(ch);
        }
        rows.push(row);
    }
    rows
}

/// The full-screen reader of a request that did not fit (ADR-0057): `lines` from `top`, a key line at the bottom. Returns the frame
/// and whether the last line is in view, which is what counts as read.
pub fn reader_frame(
    lines: &[String],
    top: usize,
    cols: u16,
    rows: u16,
    t: Text<'_>,
) -> (String, bool) {
    let rows = usize::from(rows.max(3));
    let room = rows - 1;
    let top = top.min(lines.len().saturating_sub(room));
    let mut out = String::from("\x1b[?25l\x1b[H\x1b[2J");
    for (i, l) in lines.iter().skip(top).take(room).enumerate() {
        let _ = write!(
            out,
            "\x1b[{};1H{}",
            i + 1,
            fit(&format!(" {l}"), usize::from(cols))
        );
    }
    let keys = t(key!("tui-reader-keys"), &[]);
    let keys = if crate::app::text_width(&keys) <= usize::from(cols) {
        keys
    } else {
        t(key!("tui-reader-keys-short"), &[])
    };
    let _ = write!(
        out,
        "\x1b[{rows};1H\x1b[2m{}\x1b[0m",
        fit(&keys, usize::from(cols))
    );
    (out, top + room >= lines.len())
}

/// Time left on the request, and the next wall-clock time at which to repaint it.
/// The machine decides whether an answer is still in time.
pub fn request_left(expires: u64, now: u64, t: Text<'_>) -> Option<(String, u64)> {
    let ms = expires.saturating_sub(now);
    if ms == 0 {
        return None;
    }
    let seconds = ms.div_ceil(1000);
    let (n, key) = match seconds {
        0..=60 => (seconds, key!("tui-request-left-seconds")),
        61..=3599 => (seconds.div_ceil(60), key!("tui-request-left-minutes")),
        _ => (seconds / 3600, key!("tui-request-left-hours")),
    };
    let next = now
        .saturating_add(if ms <= 90_000 { 1000 } else { 15_000 })
        .min(expires);
    Some((
        t(
            key,
            &[("n", Arg::Num(i64::try_from(n).unwrap_or(i64::MAX)))],
        ),
        next,
    ))
}

/// One line of the left panel: its text and how it is painted.
struct Row {
    text: String,
    paint: &'static str,
    selected: bool,
}

fn tree(v: &View<'_>, t: Text<'_>, signs: &SessionSigns) -> Vec<Row> {
    let s = v.snapshot;
    let mut rows = Vec::new();
    // What needs the user first: answers are given here (y / n), so they must not scroll away.
    if !s.approvals.is_empty() {
        rows.push(Row {
            text: t(key!("tui-attention"), &[]),
            paint: "\x1b[33;1m",
            selected: false,
        });
        let answered =
            crate::client::answered_approval(s, Some(v.selected)).map(|a| a.approval_id.as_str());
        for a in &s.approvals {
            // ADR-0057: a request to start an agent is named in words here; its whole request is on the right while it is the one
            // y / n answers (`start_card`), never raw JSON cut to the panel's width.
            let what = match crate::render::start_kind(&a.action, &a.detail) {
                Some(kind) => t(key!("tui-split-asks-start"), &[("kind", Arg::Str(kind))]),
                None => format!("{} {}", a.action, a.detail),
            };
            // The one y / n answer is marked.
            let mark = if Some(a.approval_id.as_str()) == answered {
                "▶"
            } else {
                "!"
            };
            rows.push(Row {
                text: format!(" {mark} {}: {}", local(&a.agent_id), what.trim()),
                paint: "\x1b[33m",
                selected: false,
            });
        }
        // ADR-0106: a viewer's list watches; it does not say how to answer (the hub would refuse it).
        if !v.viewer {
            rows.push(Row {
                text: format!(" {}", t(key!("tui-split-answer"), &[])),
                paint: "\x1b[2m",
                selected: false,
            });
        }
        rows.push(Row {
            text: String::new(),
            paint: "",
            selected: false,
        });
    }
    let mut nodes: Vec<_> = s.nodes.iter().collect();
    nodes.sort_by(|a, b| b.online.cmp(&a.online).then_with(|| name(a).cmp(name(b))));
    for n in nodes {
        let (dot, paint) = if n.online {
            ("●", "\x1b[32m")
        } else {
            ("○", "\x1b[2m")
        };
        let mem = if n.memory_used_bytes > 0 {
            format!("  {}", bytes(n.memory_used_bytes))
        } else {
            String::new()
        };
        // ADR-0070: an offline machine says when it was last heard from.
        let seen = if n.online {
            String::new()
        } else {
            format!("  {}", crate::render::presence_text(n, v.now_ms, t))
        };
        rows.push(Row {
            text: format!("{dot} {}{mem}{seen}", name(n)),
            paint,
            selected: false,
        });
        let mut agents: Vec<&AgentSnapshot> =
            s.agents.iter().filter(|a| a.node_id == n.node_id).collect();
        agents.sort_by(|a, b| by_number(&a.agent_id).cmp(&by_number(&b.agent_id)));
        // A helper is drawn under the agent that started it, one step in per level (ADR-0057).
        for (a, depth) in crate::render::helper_order(&agents) {
            let st = shown_state(s, a);
            let (m, paint) = mark(st, a.running);
            let lead = if depth == 0 {
                String::new()
            } else {
                format!("{}↳ ", "  ".repeat(depth - 1))
            };
            let note = if crate::render::paused(a) {
                format!("  · {}", t(key!("tui-paused"), &[]))
            } else if a.interrupted && !a.running {
                format!("  · {}", t(key!("tui-interrupted"), &[]))
            } else {
                String::new()
            };
            // ADR-0059: an agent that acts without asking says so in the tree too (ADR-0101: else "asks less").
            let no_ask = crate::render::badge_with_session(a, t, "  ", signs.shows(a));
            let role = crate::render::role_mark(a, t).map_or_else(String::new, |r| format!(" {r}"));
            rows.push(Row {
                text: format!(
                    "  {lead}{m} {}{role}  {}{note}{no_ask}{}",
                    local(&a.agent_id),
                    a.kind,
                    model_chip(a, t).map_or_else(String::new, |c| format!("  {c}"))
                ),
                paint,
                selected: a.agent_id == v.selected,
            });
        }
    }
    if s.agents.is_empty() {
        rows.push(Row {
            text: String::new(),
            paint: "",
            selected: false,
        });
        rows.push(Row {
            text: t(key!("tui-no-agents"), &[]),
            paint: "\x1b[2m",
            selected: false,
        });
    }
    rows
}

/// The colour names the web window gives agents, in its order (`apps/web/src/net/view.ts`, `ACCENT_NAMES`).
const ACCENT_NAMES: [&str; 7] = ["amber", "teal", "violet", "rose", "slate", "sky", "mint"];

/// An agent's name as the web window shows it, "kind · colour", the colour picked from its hub-wide id with the web's hash (31 times the
/// previous value plus each UTF-16 unit, modulo 2^32), so both clients call the same agent the same thing.
pub fn agent_name(agent_id: &str, kind: &str) -> String {
    format!("{kind} · {}", accent_name(agent_id))
}

fn accent_name(agent_id: &str) -> &'static str {
    let h = agent_id
        .encode_utf16()
        .fold(0u32, |h, u| h.wrapping_mul(31).wrapping_add(u32::from(u)));
    ACCENT_NAMES[usize::try_from(h).unwrap_or(0) % ACCENT_NAMES.len()]
}

/// ADR-0063: the tree as the app shell's rows: a heading per machine (online first, then by name), then its agents, helpers indented
/// under the agent that started them (ADR-0057). Agents of a machine the hub does not list come last.
/// The name an agent is shown by everywhere (its kind and accent name, as in the tree); its local id when it is not in the snapshot.
pub fn agent_label(s: &Snapshot, agent_id: &str) -> String {
    s.agents
        .iter()
        .find(|a| a.agent_id == agent_id)
        .map_or_else(
            || local(agent_id).to_string(),
            |a| agent_name(&a.agent_id, crate::render::shown_kind(a)),
        )
}

fn shown_name(a: &AgentSnapshot) -> (&str, &'static str) {
    (crate::render::shown_kind(a), accent_name(&a.agent_id))
}

/// The name on a decision must identify one agent. A resume normally shows the local id;
/// it can repeat on another machine even when the two agents have different colours.
pub fn decision_label(s: &Snapshot, id: &str, resume: bool) -> String {
    let Some(a) = s.agents.iter().find(|a| a.agent_id == id) else {
        return plain(local(id));
    };
    let shown = shown_name(a);
    let ambiguous = s.agents.iter().any(|other| {
        other.agent_id != id
            && ((resume && local(&other.agent_id) == local(id)) || shown_name(other) == shown)
    });
    if !ambiguous {
        return if resume {
            local(id).to_string()
        } else {
            agent_name(id, shown.0)
        };
    }
    let machine = s
        .nodes
        .iter()
        .find(|n| n.node_id == a.node_id)
        .map_or("", name);
    let mut label = format!("{} · {}", plain(id), agent_name(id, shown.0));
    if !machine.is_empty() && machine != a.node_id {
        label.push_str(" · ");
        label.push_str(&plain(machine));
    }
    label
}

/// ADR-0123 decision 4: the model and the effort an agent runs with, worked out as the window's `modelAndEffort` does, from what it was
/// told: the adapter's current model and its thought-level option, else the launch settings `model` and `effort`, else the snapshot's
/// own (`model` is the first known of those and the model its usage named). Nothing is read from the screen (decision 5): both are empty
/// when no source has one.
pub(crate) fn model_and_effort(a: &AgentSnapshot) -> (String, String) {
    let setting = |id: &str| {
        a.launch_settings
            .iter()
            .find(|s| s.id == id)
            .map_or("", |s| s.value.as_str())
    };
    let named = |list: &[agora_protocol::v1::SessionOption], id: &str| {
        list.iter()
            .find(|o| o.id == id)
            .map(|o| o.name.as_str())
            .filter(|n| !n.is_empty())
            .unwrap_or(id)
            .to_string()
    };
    let current = if a.current_model.is_empty() {
        String::new()
    } else {
        named(&a.models, &a.current_model)
    };
    let level = a.config.iter().find(|o| {
        o.category == agora_protocol::v1::SessionConfigCategory::ThoughtLevel as i32
            && !o.current.is_empty()
    });
    let effort = level.map_or_else(String::new, |o| named(&o.choices, &o.current));
    let first = |values: [&str; 3]| {
        values
            .into_iter()
            .find(|v| !v.is_empty())
            .unwrap_or_default()
            .to_string()
    };
    (
        // ADR-0123 Amendment A (t-12073): the snapshot's model (the hub puts what the agent reported since its start before its
        // launch setting) before the launch setting, so a switch made inside the session shows.
        first([&current, &a.model, setting("model")]),
        first([&effort, &a.effort, setting("effort")]),
    )
}

/// Whether `p` is a plain provider word: lower case letters, digits and `-`, 1 to 32 of them (the window's PROVIDER_WORD).
fn provider_word(p: &str) -> bool {
    (1..=32).contains(&p.len())
        && p.bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
}

/// The provider of a model id that names one as `provider/model` (the first part, lower case, letters, digits and `-`, at most 32); empty
/// otherwise. The window also asks the machine for the kind's own `provider`; the terminal client does not ask, so a model id with no
/// prefix shows no provider here.
pub(crate) fn provider_of(model: &str) -> String {
    let first = model
        .split_once('/')
        .map_or("", |(p, _)| p)
        .to_ascii_lowercase();
    if provider_word(&first) {
        first
    } else {
        String::new()
    }
}

/// ADR-0190 Amendment A, as the window's `chosenProvider` and `providerOf`: the provider the agent says it runs now (a host's `provider`
/// option, category MODEL_CONFIG, which follows a change in its own screen), else the `provider` launch setting it was started with, each
/// only when it is a plain provider word (a bad reported one never hides a good setting), else the model id's prefix.
pub(crate) fn chosen_provider(a: &AgentSnapshot, model: &str) -> String {
    let reported = a
        .config
        .iter()
        .find(|o| {
            o.id == "provider"
                && o.category == agora_protocol::v1::SessionConfigCategory::ModelConfig as i32
        })
        .map(|o| o.current.as_str());
    let setting = a
        .launch_settings
        .iter()
        .find(|s| s.id == "provider")
        .map(|s| s.value.as_str());
    [reported, setting]
        .into_iter()
        .flatten()
        .find(|p| provider_word(p))
        .map_or_else(|| provider_of(model), str::to_string)
}

/// "opus · high": the model and the effort in the UI's words, shorter than the details line; nothing when no model is known.
fn model_chip(a: &AgentSnapshot, t: Text<'_>) -> Option<String> {
    let (model, effort) = model_and_effort(a);
    (!model.is_empty()).then(|| {
        if effort.is_empty() {
            t(
                key!("tui-agent-model"),
                &[("model", Arg::Str(plain(&model)))],
            )
        } else {
            t(
                key!("tui-agent-model-effort"),
                &[
                    ("model", Arg::Str(plain(&model))),
                    ("effort", Arg::Str(plain(&effort))),
                ],
            )
        }
    })
}

/// The details lines for what an agent runs on: its provider, its model and effort ("model not known" when no source has one) and the
/// launch settings other than those two. A launch `model` that is not the one shown (switched inside the session, ADR-0123 Amendment
/// A) is listed with the others, as what it was started with.
fn model_lines(a: &AgentSnapshot, t: Text<'_>) -> Vec<String> {
    let mut lines = Vec::new();
    let (model, _) = model_and_effort(a);
    let provider = chosen_provider(a, &model);
    if !provider.is_empty() {
        let id = format!("tui-provider-{provider}");
        let words = t(&id, &[]);
        // A provider without words of its own is named by its id.
        let shown = if words == id { provider } else { words };
        lines.push(t(
            key!("tui-agent-provider"),
            &[("provider", Arg::Str(plain(&shown)))],
        ));
    }
    lines.push(match model_chip(a, t) {
        Some(chip) => t(key!("tui-agent-model-line"), &[("model", Arg::Str(chip))]),
        None => t(key!("tui-agent-model-unknown"), &[]),
    });
    let others: Vec<String> = a
        .launch_settings
        .iter()
        .filter(|s| {
            !matches!(s.id.as_str(), "effort" | "provider" | "")
                && !(s.id == "model" && s.value == model)
        })
        .map(|s| plain(&format!("{} {}", s.id, s.value)))
        .collect();
    if !others.is_empty() {
        lines.push(t(
            key!("tui-agent-settings"),
            &[("settings", Arg::Str(others.join(" · ")))],
        ));
    }
    lines
}

/// An agent's tokens and, when the hub could price them, what they cost so far ("12.3k in · 4.1k out · 0.02 USD"). Nothing when it
/// reported neither.
fn usage_line(a: &AgentSnapshot, t: Text<'_>) -> Option<String> {
    let short = |n: u64| {
        if n >= 1_000_000 {
            format!("{:.1}M", n as f64 / 1e6)
        } else if n >= 1_000 {
            format!("{:.1}k", n as f64 / 1e3)
        } else {
            n.to_string()
        }
    };
    let mut parts = Vec::new();
    if a.input_tokens.saturating_add(a.output_tokens) > 0 {
        parts.push(t(
            key!("tui-agent-tokens"),
            &[
                ("input", Arg::Str(short(a.input_tokens))),
                ("output", Arg::Str(short(a.output_tokens))),
            ],
        ));
    }
    if let Some(c) = a.cost_micros.filter(|c| *c > 0) {
        let amount = c as f64 / 1e6;
        let amount = if amount >= 0.01 {
            format!("{amount:.2}")
        } else {
            format!("{amount:.4}")
        };
        let currency = if a.currency.is_empty() {
            "USD".to_string()
        } else {
            plain(&a.currency)
        };
        parts.push(t(
            key!("tui-agent-cost"),
            &[
                ("amount", Arg::Str(amount)),
                ("currency", Arg::Str(currency)),
            ],
        ));
    }
    (!parts.is_empty()).then(|| parts.join(" · "))
}

/// The name of the project an agent works in, as the web shows it: the folder name of its project's checkout on its machine, else
/// of the folder it runs in, else the project's id; empty when it has none of them.
pub(crate) fn project_name(s: &Snapshot, a: &AgentSnapshot) -> String {
    let folder = |path: &str| {
        path.trim_end_matches(['/', '\\'])
            .rsplit(['/', '\\'])
            .next()
            .unwrap_or_default()
            .to_string()
    };
    let checkout = s
        .checkouts
        .iter()
        .find(|c| {
            !a.project_id.is_empty()
                && agora_core::same_project(&c.project_id, &a.project_id)
                && c.node_id == a.node_id
        })
        .map(|c| folder(&c.path))
        .filter(|n| !n.is_empty());
    plain(
        &checkout
            .or_else(|| Some(folder(&a.folder)).filter(|n| !n.is_empty()))
            .unwrap_or_else(|| project_from_id(&a.project_id)),
    )
}

/// A readable name from a project id when the machine has no checkout of it: the repository's name of
/// `github.com/owner/Agora#db6f…` ("Agora"), else `project` and the start of its hash, never the bare id.
pub(crate) fn project_from_id(id: &str) -> String {
    let (name, hash) = id.split_once('#').unwrap_or((id, ""));
    let name = name
        .trim_end_matches('/')
        .rsplit('/')
        .next()
        .unwrap_or_default();
    if !name.is_empty() {
        return name.to_string();
    }
    if hash.is_empty() {
        return String::new();
    }
    format!("project {}", hash.chars().take(7).collect::<String>())
}

/// The tree row that heads the old machines (ADR-0073); the palette offers to clean them up when it is there.
pub const OLD_MACHINES: &str = "#old-machines";

/// ADR-0073: a machine not seen for a day (offline, its last word a day ago or never), as the web decides it.
pub fn is_old(n: &agora_protocol::v1::NodeSnapshot, now_ms: u64) -> bool {
    !n.online && now_ms.saturating_sub(n.last_event_ms) >= 86_400_000
}

/// The word for an agent that is not running: "Failed" when it ended with an error (an exit code above 0, as the window's red
/// "Ended with an error" and its Failed count; t-979 F2b), else "Finished".
fn ended_word(a: &AgentSnapshot) -> &'static str {
    if a.exit_code.is_some_and(|c| c > 0) {
        key!("tui-state-failed")
    } else {
        key!("tui-state-finished")
    }
}

/// Whether the machine `node` is known to the hub and offline (ADR-0070: the hub owns presence).
pub(crate) fn machine_offline(s: &Snapshot, node: &str) -> bool {
    s.nodes.iter().any(|n| n.node_id == node && !n.online)
}

/// The name of the machine of the running agent `agent_id` (hub-wide id) while that machine is away, as the tree names it; `None` when
/// the agent is not running or its machine is connected (t-10876: its chat and terminal wait for the machine instead of asking it).
pub fn machine_away(s: &Snapshot, agent_id: &str) -> Option<String> {
    let a = s
        .agents
        .iter()
        .find(|a| a.agent_id == agent_id && a.running)?;
    s.nodes
        .iter()
        .find(|n| n.node_id == a.node_id && !n.online)
        .map(|n| plain(name(n)))
}

/// How many things need the user: each live agent that waits (blocked on a reached machine, or with a request) once, however many
/// ways it waits, and each request that belongs to no agent.
pub fn needs_you_count(s: &Snapshot) -> usize {
    let mut agents: std::collections::HashSet<&str> = s
        .agents
        .iter()
        .filter(|a| a.running && shown_state(s, a) == AgentState::Blocked)
        .map(|a| a.agent_id.as_str())
        .collect();
    let mut other = 0;
    for a in &s.approvals {
        if a.agent_id.is_empty() {
            other += 1;
        } else {
            agents.insert(a.agent_id.as_str());
        }
    }
    agents.len() + other
}

/// The state a running agent is shown in: unknown while its machine is away (what it last reported is not known now, so it is never
/// drawn working, idle or waiting; the window's "Machine away", t-10753), else what it reported.
pub(crate) fn shown_state(s: &Snapshot, a: &AgentSnapshot) -> AgentState {
    if a.running && machine_offline(s, &a.node_id) {
        AgentState::Unspecified
    } else {
        state_of(a)
    }
}

/// An agent's state in words, as its tree row says it: paused, interrupted, failed or finished (not running), offline (its machine is: what it
/// last did is not known now, so it never looks idle or waiting), else what it reported.
pub fn state_text(s: &Snapshot, a: &AgentSnapshot, t: Text<'_>) -> String {
    if crate::render::paused(a) {
        t(key!("tui-paused"), &[])
    } else if a.interrupted && !a.running {
        t(key!("tui-interrupted"), &[])
    } else if !a.running {
        t(ended_word(a), &[])
    } else if machine_offline(s, &a.node_id) {
        t(key!("tui-state-unreachable"), &[])
    } else {
        state_word(state_of(a), t)
    }
}

/// A machine's name as the tree shows it: its host name, else its id.
pub fn machine_name(n: &agora_protocol::v1::NodeSnapshot) -> &str {
    name(n)
}

pub fn app_rows(s: &Snapshot, now_ms: u64, t: Text<'_>) -> Vec<crate::app::Row> {
    app_rows_with_signs(
        s,
        now_ms,
        t,
        &SessionSigns::from_reports(s, &Default::default()),
        false,
    )
}

pub fn app_rows_with_signs(
    s: &Snapshot,
    now_ms: u64,
    t: Text<'_>,
    signs: &SessionSigns,
    viewer: bool,
) -> Vec<crate::app::Row> {
    let mut rows = Vec::new();
    let agent_row = |a: &AgentSnapshot, depth: usize| {
        let st = state_of(a);
        let lead = if depth == 0 {
            String::new()
        } else {
            format!("{}↳ ", "  ".repeat(depth - 1))
        };
        let no_ask = crate::render::badge_with_session(a, t, " ", signs.shows(a));
        let unreachable = a.running && machine_offline(s, &a.node_id);
        // The narrow tree cannot fit the inspector's full explanation. Only offer actions
        // that are available, and never advertise a write to a viewer (ADR-0106).
        let state = if !viewer && crate::render::waits_for_resume(a) && !a.still_running {
            t(
                if crate::render::paused(a) && a.resumable {
                    key!("tui-tree-paused")
                } else if crate::render::paused(a) {
                    key!("tui-tree-paused-again")
                } else if a.resumable {
                    key!("tui-tree-resume")
                } else {
                    key!("tui-tree-again")
                },
                &[],
            )
        } else {
            state_text(s, a, t)
        };
        let asks = s.approvals.iter().any(|x| x.agent_id == a.agent_id);
        // The request its tab's keys answer (its first), never another agent's; ADR-0101: whether it offers an answer the agent remembers
        // (Alt+A answers so in its tab).
        let own = s.approvals.iter().find(|x| x.agent_id == a.agent_id);
        let asks_always = own.is_some_and(|x| crate::client::always_offer(x).is_some());
        crate::app::Row {
            id: a.agent_id.clone(),
            // ADR-0155 (t-11227): its team role right after its name, in the tree and so in its pane's title.
            label: format!(
                " {lead}{}{}{no_ask}{}",
                agent_name(&a.agent_id, crate::render::shown_kind(a)),
                crate::render::role_mark(a, t).map_or_else(String::new, |r| format!(" {r}")),
                model_chip(a, t).map_or_else(String::new, |c| format!("  {c}"))
            ),
            state,
            needs_you: asks || (a.running && !unreachable && st == AgentState::Blocked),
            terminal: s.terminals.iter().any(|x| x.agent_id == a.agent_id),
            header: false,
            group: false,
            request: asks,
            request_always: asks_always,
            approval: own.map(|x| x.approval_id.clone()).unwrap_or_default(),
            running: a.running,
        }
    };
    let mut nodes: Vec<_> = s.nodes.iter().collect();
    nodes.sort_by(|a, b| b.online.cmp(&a.online).then_with(|| name(a).cmp(name(b))));
    // ADR-0073: machines not seen for a day are listed apart, last, under their own heading (as the web's Old machines).
    let (old, recent): (Vec<_>, Vec<_>) = nodes.into_iter().partition(|n| is_old(n, now_ms));
    let first_old = recent.len();
    for (i, n) in recent.into_iter().chain(old.iter().copied()).enumerate() {
        if i == first_old {
            rows.push(crate::app::Row {
                id: OLD_MACHINES.into(),
                label: t(
                    key!("tui-app-old-machines"),
                    &[(
                        "count",
                        Arg::Num(i64::try_from(old.len()).unwrap_or(i64::MAX)),
                    )],
                ),
                state: String::new(),
                needs_you: false,
                terminal: false,
                header: true,
                group: true,
                request: false,
                request_always: false,
                approval: String::new(),
                running: false,
            });
        }
        rows.push(crate::app::Row {
            id: n.node_id.clone(),
            label: format!("{} {}", if n.online { "●" } else { "○" }, name(n)),
            // ADR-0070: an offline machine says when it was last heard from; an online one, its memory in use.
            state: if !n.online {
                crate::render::presence_text(n, now_ms, t)
            } else if n.memory_used_bytes > 0 {
                bytes(n.memory_used_bytes)
            } else {
                String::new()
            },
            needs_you: false,
            terminal: false,
            header: true,
            group: false,
            request: false,
            request_always: false,
            approval: String::new(),
            running: false,
        });
        let mut agents: Vec<&AgentSnapshot> =
            s.agents.iter().filter(|a| a.node_id == n.node_id).collect();
        agents.sort_by(|a, b| by_number(&a.agent_id).cmp(&by_number(&b.agent_id)));
        // As the web's tree: the machine's agents under their project's folder name, the folders in name order; agents of no
        // project and no folder stay right under the machine.
        let mut groups: Vec<(String, Vec<&AgentSnapshot>)> = Vec::new();
        for a in agents {
            let name = project_name(s, a);
            match groups.iter_mut().find(|(g, _)| *g == name) {
                Some((_, list)) => list.push(a),
                None => groups.push((name, vec![a])),
            }
        }
        groups.sort_by(|a, b| {
            (!a.0.is_empty())
                .cmp(&!b.0.is_empty())
                .then_with(|| a.0.cmp(&b.0))
        });
        for (name, list) in groups {
            if !name.is_empty() {
                rows.push(crate::app::Row {
                    id: format!("{}#{name}", n.node_id),
                    label: format!("  {name}/"),
                    state: String::new(),
                    needs_you: false,
                    terminal: false,
                    header: true,
                    group: true,
                    request: false,
                    request_always: false,
                    approval: String::new(),
                    running: false,
                });
            }
            for (a, depth) in crate::render::helper_order(&list) {
                rows.push(agent_row(a, depth));
            }
        }
    }
    let mut rest: Vec<&AgentSnapshot> = s
        .agents
        .iter()
        .filter(|a| !s.nodes.iter().any(|n| n.node_id == a.node_id))
        .collect();
    rest.sort_by(|a, b| by_number(&a.agent_id).cmp(&by_number(&b.agent_id)));
    for a in rest {
        rows.push(agent_row(a, 0));
    }
    tell_apart(&mut rows);
    rows
}

/// An agent id's order in the tree: by machine, then by its number (`agent-2` before `agent-10`, not after it as text).
pub(crate) fn by_number(id: &str) -> (&str, u64, &str) {
    let (machine, local) = id.split_once('/').unwrap_or(("", id));
    let digits = local.trim_start_matches(|c: char| !c.is_ascii_digit());
    (machine, digits.parse().unwrap_or(u64::MAX), local)
}

/// Agents that would read the same (dozens of `shell · rose` once there are many: eight accent names) get their number after the
/// name, so every row says which agent it is.
fn tell_apart(rows: &mut [crate::app::Row]) {
    // Keep the first row's index, not a second copy of its address. Machines may have a
    // long common prefix. Omit only that shared part when it would hide the difference.
    let mut seen = std::collections::HashMap::new();
    for (i, row) in rows.iter().enumerate().filter(|(_, r)| !r.header) {
        let (first, count, shared) = seen
            .entry(row.label.trim().to_string())
            .or_insert((i, 0usize, None));
        *count += 1;
        if *first == i {
            continue;
        }
        fn machine(r: &crate::app::Row) -> &str {
            r.id.split_once('/').map_or("", |(node, _)| node)
        }
        let a = machine(&rows[*first]);
        let b = machine(row);
        if a != b {
            let end = a
                .chars()
                .zip(b.chars())
                .take_while(|(l, r)| l == r)
                .map(|(c, _)| c.len_utf8())
                .sum::<usize>();
            *shared = Some(end.min(shared.unwrap_or(end)));
        }
    }
    for r in rows.iter_mut().filter(|r| !r.header) {
        let mut address = match seen.get(r.label.trim()) {
            Some((_, _, Some(shared))) if *shared >= 5 => format!("…{}", plain(&r.id[*shared..])),
            Some((_, _, Some(_))) => plain(&r.id),
            // A stopped row needs its number before the name too: the resume hint
            // leaves too little room for a number at the end.
            Some((_, count, None)) if *count > 1 && !r.running => plain(local(&r.id)),
            Some((_, count, None)) if *count > 1 => {
                r.label.push(' ');
                r.label.push_str(local(&r.id).trim_start_matches("agent-"));
                continue;
            }
            _ => continue,
        };
        let name = r.label.trim_start();
        let name = name.strip_prefix("↳ ").unwrap_or(name);
        address.push(' ');
        r.label.insert_str(r.label.len() - name.len(), &address);
    }
}

/// What the app shell's inspector shows for the selected agent ([`app_details`]).
pub struct Details {
    /// Existing heading and expiry, for decoration only after deciding what fits.
    pub request_heading: Option<(usize, u64)>,
    pub lines: Vec<String>,
    /// The `agent.start` request y / n would answer, by approval id, and whether all of it is on screen in the inspector (ADR-0057: y
    /// allows a start only once its whole request was in view, here or in the reader).
    pub start: Option<(String, bool)>,
}

/// ADR-0063: the inspector's lines for `selected` in a panel of `width` x `height` (zero when the inspector is hidden). When the
/// request y / n would answer asks to start an agent, the panel shows that request alone, like the old right panel; otherwise the
/// agent's facts, its session line, and the request it waits on.
pub fn app_details(s: &Snapshot, selected: &str, width: u16, height: u16, t: Text<'_>) -> Details {
    details_with_signs(
        s,
        selected,
        width,
        height,
        t,
        false,
        false,
        &SessionSigns::from_reports(s, &Default::default()),
    )
}

/// The inspector of a window that may only watch (ADR-0106), beside the list (`in_tab == false`) or the agent's own tab: the same
/// request, without the keys that answer it (the hub would refuse a viewer's answer and write the refusal down).
pub fn viewer_details(
    s: &Snapshot,
    selected: &str,
    width: u16,
    height: u16,
    t: Text<'_>,
    in_tab: bool,
) -> Details {
    details_with_signs(
        s,
        selected,
        width,
        height,
        t,
        in_tab,
        true,
        &SessionSigns::from_reports(s, &Default::default()),
    )
}

/// The inspector beside the agent's own tab, the keyboard in it: only that agent's request (never another agent's), answered
/// with Alt+Y / Alt+N (a plain y there is typing).
pub fn app_details_in_tab(
    s: &Snapshot,
    selected: &str,
    width: u16,
    height: u16,
    t: Text<'_>,
) -> Details {
    details_with_signs(
        s,
        selected,
        width,
        height,
        t,
        true,
        false,
        &SessionSigns::from_reports(s, &Default::default()),
    )
}

#[allow(clippy::too_many_arguments)]
pub fn details_with_signs(
    s: &Snapshot,
    selected: &str,
    width: u16,
    height: u16,
    t: Text<'_>,
    in_tab: bool,
    viewer: bool,
    signs: &SessionSigns,
) -> Details {
    let room = usize::from(height);
    let answered = if in_tab {
        s.approvals.iter().find(|a| a.agent_id == selected)
    } else {
        crate::client::answered_approval(s, Some(selected))
    };
    if let Some(a) = answered {
        if let Some(mut card) =
            start_card_lines_for(a, usize::from(width).saturating_sub(1), t, viewer)
        {
            if in_tab && !viewer {
                if let Some(hint) = card.last_mut() {
                    *hint = t(key!("tui-tab-answer"), &[]);
                }
            }
            let mut lines = vec![t(key!("tui-attention"), &[])];
            lines.extend(card);
            let whole = width > 0 && lines.len() <= room;
            // Cut only what does not fit: a hidden inspector (no columns, the body's height) is never whole, yet nothing is cut.
            if lines.len() > room && room >= 2 {
                let hidden = lines.len() - (room - 1);
                lines.truncate(room - 1);
                lines.push(t(
                    key!("tui-app-card-more"),
                    &[("count", Arg::Num(i64::try_from(hidden).unwrap_or(i64::MAX)))],
                ));
            }
            return Details {
                request_heading: Some((0, a.expires_at_ms)),
                lines,
                start: Some((a.approval_id.clone(), whole)),
            };
        }
    }
    let mut lines = Vec::new();
    match s.agents.iter().find(|a| a.agent_id == selected) {
        None => lines.push(t(key!("tui-split-pick"), &[])),
        Some(a) => {
            lines.push(agent_name(&a.agent_id, crate::render::shown_kind(a)));
            // Where it runs, in words (the machine's name and the folder), not its id.
            let machine = s
                .nodes
                .iter()
                .find(|n| n.node_id == a.node_id)
                .map_or(a.node_id.as_str(), name);
            lines.push(if a.folder.is_empty() {
                t(
                    key!("tui-agent-on"),
                    &[("machine", Arg::Str(plain(machine)))],
                )
            } else {
                t(
                    key!("tui-agent-on-in"),
                    &[
                        ("machine", Arg::Str(plain(machine))),
                        ("folder", Arg::Str(plain(&a.folder))),
                    ],
                )
            });
            lines.push(if !a.running {
                t(ended_word(a), &[])
            } else if machine_offline(s, &a.node_id) {
                t(key!("tui-state-unreachable"), &[])
            } else {
                state_word(state_of(a), t)
            });
            // ADR-0161: what it is doing now, under its state, while it works without a task.
            if let Some(line) = crate::activity::shown(s, a) {
                lines.push(crate::activity::words(
                    line,
                    usize::from(width).saturating_sub(10),
                    t,
                ));
            }
            if let Some(by) = crate::render::started_by(a, s, t) {
                lines.push(by);
            }
            if crate::render::waits_for_resume(a) {
                lines.push(crate::render::interrupted_text(a, t));
            }
            let badge = crate::render::badge_with_session(a, t, "", signs.shows(a));
            if !badge.is_empty() {
                lines.push(badge);
                if signs.shows(a) {
                    lines.push(t(key!("tui-badge-no-ask-session-detail"), &[]));
                }
            }
            if let Some(l) = crate::render::session_line(a, t) {
                lines.push(l);
            }
            lines.extend(model_lines(a, t));
            // What it changed in its worktree, and what it used: as the web's inspector shows them.
            if let Some(w) = s
                .worktrees
                .iter()
                .find(|w| !a.worktree_id.is_empty() && w.worktree_id == a.worktree_id)
                .filter(|w| w.files_changed > 0)
            {
                lines.push(t(
                    key!("tui-agent-changes"),
                    &[
                        ("files", Arg::Num(i64::from(w.files_changed))),
                        ("plus", Arg::Num(i64::from(w.insertions))),
                        ("minus", Arg::Num(i64::from(w.deletions))),
                    ],
                ));
            }
            if let Some(l) = usage_line(a, t) {
                lines.push(l);
            }
        }
    }
    let request_heading = answered.map(|a| (lines.len() + 1, a.expires_at_ms));
    if let Some(a) = answered {
        lines.push(String::new());
        lines.push(t(key!("tui-attention"), &[]));
        for l in crate::render::permission_lines(a, t) {
            let w = usize::from(width).max(12);
            lines.extend(crate::render::wrap_row(&l, w, w));
        }
        let what = format!("{}: {} {}", agent_label(s, &a.agent_id), a.action, a.detail);
        lines.extend(crate::render::wrap_row(
            what.trim(),
            usize::from(width).max(12),
            usize::from(width).max(12),
        ));
        // ADR-0101: the agent's own words for its always option and what "always" means, read before the keys that answer.
        for l in crate::render::always_lines(a, t) {
            lines.extend(crate::render::wrap_row(
                &l,
                usize::from(width).max(12),
                usize::from(width).max(12),
            ));
        }
        // ADR-0106: a viewer's inspector does not say how to answer (the hub would refuse it).
        if !viewer {
            lines.push(t(
                if in_tab {
                    // ADR-0101: Alt+A, when the request offers an answer the agent remembers.
                    crate::client::answer_hint(
                        a,
                        key!("tui-tab-answer"),
                        key!("tui-tab-answer-always"),
                        key!("tui-tab-answer-always-only"),
                    )
                } else {
                    key!("tui-split-answer")
                },
                &[],
            ));
        }
    }
    Details {
        lines,
        start: None,
        request_heading,
    }
}

/// Memory as people read it (1 decimal from GB down, whole MB below).
fn bytes(b: u64) -> String {
    const MB: u64 = 1 << 20;
    const GB: u64 = 1 << 30;
    if b >= GB {
        format!("{:.1} GB", b as f64 / GB as f64)
    } else {
        format!("{} MB", b.div_ceil(MB))
    }
}

/// One row of the agent's screen, cut to `width` columns, with its colours when `color` is on.
fn screen_row(term: &dyn Terminal, row: u16, width: u16, color: bool) -> String {
    let mut out = String::new();
    let mut current = Style::default();
    let mut used = 0u16;
    let cols = term.size().cols;
    for col in 0..cols.min(width) {
        let Some(cell) = term.cell(row, col) else {
            break;
        };
        if cell.spacer {
            continue;
        }
        // A wide character that would spill over the panel's edge becomes a space.
        let wide = term.cell(row, col + 1).is_some_and(|n| n.spacer);
        let w = if wide { 2 } else { 1 };
        if color && cell.style != current {
            out.push_str(&cell.style.sgr());
            current = cell.style;
        }
        if used + w > width {
            out.push(' ');
            used += 1;
            break;
        }
        out.push(if cell.ch.is_control() { ' ' } else { cell.ch });
        used += w;
    }
    if color && current != Style::default() {
        out.push_str("\x1b[0m");
    }
    if used < width {
        out.extend(std::iter::repeat_n(' ', usize::from(width - used)));
    }
    out
}

/// The whole frame: every row is positioned and cleared to its end, so nothing of the previous frame is left.
pub fn frame(v: &View<'_>, t: Text<'_>) -> String {
    frame_with_signs(
        v,
        t,
        &SessionSigns::from_reports(v.snapshot, &Default::default()),
    )
}

pub fn frame_with_signs(v: &View<'_>, t: Text<'_>, signs: &SessionSigns) -> String {
    frame_with_clock(v, t, signs).0
}

/// The next repaint is due only for a timer the frame actually shows.
pub fn frame_with_clock(v: &View<'_>, t: Text<'_>, signs: &SessionSigns) -> (String, u64) {
    let mut next = u64::MAX;
    let (cols, rows) = (v.cols.max(20), v.rows.max(5));
    let (bold, dim, reset, rev) = if v.color {
        ("\x1b[1m", "\x1b[2m", "\x1b[0m", "\x1b[7m")
    } else {
        ("", "", "", "")
    };
    let left = (cols / 3).clamp(18, 36);
    let right = cols.saturating_sub(left + 1);
    let body = rows - 1; // the last row is the status line
    let s = v.snapshot;
    let agent = s.agents.iter().find(|a| a.agent_id == v.selected);
    // ADR-0057: when the request y / n would answer asks to start an agent, the right panel shows it instead of a screen. One that
    // does not fit says how much is hidden; y refuses it until it was read whole (`start_card_fit`, the reader).
    let card: Option<Vec<String>> = crate::client::answered_approval(s, Some(v.selected))
        .and_then(|a| start_card_lines_for(a, usize::from(right).saturating_sub(3), t, v.viewer))
        .map(|mut lines| {
            let room = usize::from(body.saturating_sub(1)).max(2);
            if lines.len() > room {
                let hidden = lines.len() - (room - 1);
                lines.truncate(room - 1);
                lines.push(t(
                    key!("tui-split-card-more"),
                    &[("count", Arg::Num(i64::try_from(hidden).unwrap_or(i64::MAX)))],
                ));
            }
            lines
        });

    let mut tree = tree(v, t, signs);
    // Keep the selected agent in view when the tree is taller than the panel.
    let at = tree.iter().position(|r| r.selected).unwrap_or(0);
    let first = at
        .saturating_sub(usize::from(body).saturating_sub(2))
        .min(tree.len().saturating_sub(usize::from(body)));

    // Keep the agent name intact. Rows outside the viewport do not wake the loop.
    for (i, a) in s
        .approvals
        .iter()
        .enumerate()
        .skip(first.saturating_sub(1))
        .take(usize::from(body))
    {
        if i + 1 >= first + usize::from(body) {
            break;
        }
        if let Some((left_text, at)) = request_left(a.expires_at_ms, v.now_ms, t) {
            let name = local(&a.agent_id);
            if crate::app::text_width(name) + crate::app::text_width(&left_text) + 6
                <= usize::from(left)
            {
                let row = &mut tree[i + 1].text;
                let prefix = format!("{name}: ");
                if let Some(pos) = row.find(&prefix) {
                    row.insert_str(pos + prefix.len(), &format!("{left_text} "));
                    next = next.min(at);
                }
            }
        }
    }

    // The right panel: a title row, then the agent's screen, bottom rows first when it is taller than the panel.
    let title = match (&card, agent) {
        (Some(_), _) => {
            let mut title = format!(" {}", t(key!("tui-attention"), &[]));
            if let Some((time, at)) = crate::client::answered_approval(s, Some(v.selected))
                .and_then(|a| request_left(a.expires_at_ms, v.now_ms, t))
            {
                let timed = format!("{title} · {time}");
                if crate::app::text_width(&timed) <= usize::from(right) {
                    title = timed;
                    next = next.min(at);
                }
            }
            title
        }
        (None, Some(a)) => {
            let away = a.running && machine_offline(s, &a.node_id);
            let by = crate::render::started_by(a, s, t)
                .map_or_else(String::new, |by| format!("  · {by}"));
            let by = if crate::render::waits_for_resume(a) {
                format!("{by}  · {}", crate::render::interrupted_text(a, t))
            } else {
                by
            };
            let no_ask = crate::render::badge_with_session(a, t, "  ", signs.shows(a));
            format!(
                " {}  {}  {}  {}{by}{no_ask}",
                local(&a.agent_id),
                a.kind,
                a.node_id,
                if away {
                    t(key!("tui-state-unreachable"), &[])
                } else {
                    state_word(state_of(a), t)
                }
            )
        }
        (None, None) => format!(" {}", t(key!("tui-split-pick"), &[])),
    };
    // An agent without a terminal (a chat agent) is talked to in its conversation, which Enter opens.
    let empty_pane = if agent.is_some_and(|a| s.terminals.iter().any(|x| x.agent_id == a.agent_id))
    {
        key!("tui-split-no-screen")
    } else {
        key!("tui-split-chat")
    };
    let pane = body.saturating_sub(1);
    let screen_start = v.screen.map_or(0, |term| {
        let h = term.size().rows;
        if h <= pane {
            0
        } else {
            let below = term.cursor().row.saturating_add(1);
            below.saturating_sub(pane).min(h - pane)
        }
    });

    let mut out = String::from("\x1b[?25l");
    for r in 0..body {
        let _ = write!(out, "\x1b[{};1H", r + 1);
        match tree.get(first + usize::from(r)) {
            Some(row) => {
                let text = fit(&format!(" {}", row.text), usize::from(left));
                if row.selected && v.color {
                    let _ = write!(out, "{rev}{bold}{text}{reset}");
                } else if row.selected {
                    let _ = write!(out, ">{}", fit(&row.text, usize::from(left) - 1));
                } else if v.color && !row.paint.is_empty() {
                    let _ = write!(out, "{}{text}{reset}", row.paint);
                } else {
                    out.push_str(&text);
                }
            }
            None => out.push_str(&" ".repeat(usize::from(left))),
        }
        let _ = write!(out, "{dim}│{reset}");
        if r == 0 {
            let _ = write!(out, "{bold}{}{reset}", fit(&title, usize::from(right)));
        } else if let Some(card) = &card {
            let line = card.get(usize::from(r - 1)).map_or("", String::as_str);
            out.push_str(&fit(&format!(" {line}"), usize::from(right)));
        } else {
            match v.screen {
                Some(term) if (r - 1).saturating_add(screen_start) < term.size().rows => {
                    out.push_str(&screen_row(
                        term,
                        (r - 1).saturating_add(screen_start),
                        right,
                        v.color,
                    ));
                }
                Some(_) => out.push_str(&" ".repeat(usize::from(right))),
                None if r == 2 && agent.is_some() => {
                    let _ = write!(
                        out,
                        "{dim}{}{reset}",
                        fit(&format!(" {}", t(empty_pane, &[])), usize::from(right))
                    );
                }
                None => out.push_str(&" ".repeat(usize::from(right))),
            }
        }
        out.push_str("\x1b[K");
    }

    // The status line: machines, agents, what waits for the user, the keys; or the last thing done.
    let online = s.nodes.iter().filter(|n| n.online).count();
    let running = s.agents.iter().filter(|a| a.running).count();
    let waiting = needs_you_count(s);
    let mut status = t(
        key!("tui-split-status"),
        &[
            ("online", Arg::Num(online as i64)),
            ("total", Arg::Num(s.nodes.len() as i64)),
            ("agents", Arg::Num(running as i64)),
            ("waiting", Arg::Num(waiting as i64)),
        ],
    );
    status.push_str("  ");
    // On a narrow terminal give the whole line to a notice before cutting its next step.
    if !v.notice.is_empty()
        && crate::app::text_width(&status) + crate::app::text_width(v.notice) + 1
            > usize::from(cols)
    {
        status.clear();
    }
    status.push_str(&if v.notice.is_empty() {
        t(
            if v.viewer {
                key!("tui-split-keys-viewer")
            } else {
                key!("tui-split-keys")
            },
            &[],
        )
    } else {
        v.notice.to_string()
    });
    let _ = write!(
        out,
        "\x1b[{};1H{rev}{}{reset}\x1b[K",
        rows,
        fit(&format!(" {status}"), usize::from(cols))
    );
    (out, next)
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests {
    use super::*;
    use agora_protocol::v1::{ApprovalSnapshot, NodeSnapshot};
    use agora_vt::{AlacrittyTerminal, Size};

    fn text(id: &str, args: &[(&str, Arg)]) -> String {
        let mut s = id.to_string();
        for (k, v) in args {
            let v = match v {
                Arg::Num(n) => n.to_string(),
                Arg::Str(s) => s.clone(),
                #[allow(unreachable_patterns)]
                _ => String::new(),
            };
            let _ = write!(s, " {k}={v}");
        }
        s
    }

    fn snapshot() -> Snapshot {
        let node = |id: &str, host: &str, online: bool| NodeSnapshot {
            node_id: id.into(),
            hostname: host.into(),
            online,
            memory_used_bytes: if online { 3 << 29 } else { 0 },
            ..Default::default()
        };
        let agent = |id: &str, node: &str, kind: &str, state: AgentState| AgentSnapshot {
            agent_id: id.into(),
            node_id: node.into(),
            kind: kind.into(),
            state: state as i32,
            running: true,
            ..Default::default()
        };
        Snapshot {
            nodes: vec![node("win", "WHITE", false), node("mac2", "mac2", true)],
            agents: vec![
                agent("mac2/agent-2", "mac2", "codex", AgentState::Working),
                agent("mac2/agent-1", "mac2", "claude-code", AgentState::Blocked),
                agent("win/agent-1", "win", "shell", AgentState::Idle),
            ],
            approvals: vec![ApprovalSnapshot {
                approval_id: "a1".into(),
                agent_id: "mac2/agent-1".into(),
                action: "files.write".into(),
                detail: "src/auth.rs".into(),
                ..Default::default()
            }],
            ..Default::default()
        }
    }

    /// The frame with escapes removed, row by row.
    fn plain_rows(f: &str, rows: u16) -> Vec<String> {
        let mut grid = AlacrittyTerminal::new(Size { cols: 100, rows });
        grid.feed(f.as_bytes());
        (0..rows).map(|r| grid.line(r)).collect()
    }

    /// F518971: a running plain shell reads idle before and after its machine's restart; an agent run inside one, and any other kind,
    /// whose state is not known says so.
    #[test]
    fn a_plain_shell_without_a_state_is_idle() {
        let mut a = snapshot().agents[2].clone();
        a.state = AgentState::Unspecified as i32;
        assert_eq!(state_of(&a), AgentState::Idle);
        for change in [
            |a: &mut AgentSnapshot| a.runs_inside = "codex".into(),
            |a: &mut AgentSnapshot| a.kind = "codex".into(),
            |a: &mut AgentSnapshot| a.running = false,
        ] {
            let mut b = a.clone();
            change(&mut b);
            assert_eq!(state_of(&b), AgentState::Unspecified, "{b:?}");
        }
    }

    /// ADR-0161: the inspector says what a working agent without a task is doing now, under its state.
    #[test]
    fn the_inspector_says_what_a_working_agent_does_under_its_state() {
        use agora_protocol::v1::{AgentActivity, ToolKind};
        let mut s = snapshot();
        assert!(crate::activity::apply(
            &mut s,
            AgentActivity {
                agent_id: "mac2/agent-2".into(),
                tool_kind: ToolKind::Execute as i32,
                ..Default::default()
            }
        ));
        let d = app_details(&s, "mac2/agent-2", 40, 20, &text);
        assert_eq!(
            &d.lines[2..4],
            &[
                "tui-state-working".to_string(),
                "tui-activity-run-none".into()
            ],
            "{:#?}",
            d.lines
        );
        s.agents[0].state = AgentState::Idle as i32;
        let d = app_details(&s, "mac2/agent-2", 40, 20, &text);
        assert!(!d.lines.iter().any(|l| l.starts_with("tui-activity-")));
    }

    #[test]
    fn a_viewers_status_line_shows_only_the_keys_that_read() {
        // ADR-0106: the hub said the person is a viewer.
        let s = snapshot();
        let v = View {
            snapshot: &s,
            selected: "",
            screen: None,
            notice: "",
            color: false,
            cols: 100,
            rows: 16,
            now_ms: 0,
            viewer: true,
        };
        let rows = plain_rows(&frame(&v, &text), 16);
        assert!(rows[15].contains("tui-split-keys-viewer"), "{rows:#?}");
        let v = View { viewer: false, ..v };
        let rows = plain_rows(&frame(&v, &text), 16);
        assert!(
            rows[15].contains("tui-split-keys") && !rows[15].contains("viewer"),
            "{rows:#?}"
        );
    }

    #[test]
    fn a_viewers_list_and_inspector_show_requests_without_the_keys_that_answer_them() {
        // ADR-0106 (#1140): the hub would refuse a viewer's answer and write the refusal down.
        let plain = snapshot();
        let mut start = snapshot();
        start.approvals = vec![ApprovalSnapshot {
            approval_id: "mac2/a9".into(),
            agent_id: "mac2/agent-1".into(),
            action: "agent.start".into(),
            detail: r#"{"node":"mac2","agent":"agent-1","agent_kind":"claude-code","kind":"codex","folder":"/w/proj","inside":true,"worktree":false,"depth":1,"prompt":"Fix the tests."}"#.into(),
            ..Default::default()
        }];
        let keys = |l: &str| l.contains("tui-split-answer") || l.contains("tui-tab-answer");
        for s in [&plain, &start] {
            // The split list: its tree and, for a start, the card on the right.
            let v = View {
                snapshot: s,
                selected: "mac2/agent-1",
                screen: None,
                notice: "",
                color: false,
                cols: 100,
                rows: 24,
                now_ms: 0,
                viewer: false,
            };
            let member = plain_rows(&frame(&v, &text), 24);
            assert!(member.iter().any(|r| keys(r)), "{member:#?}");
            let viewer = plain_rows(&frame(&View { viewer: true, ..v }, &text), 24);
            assert!(!viewer.iter().any(|r| keys(r)), "{viewer:#?}");
            assert!(
                viewer.iter().any(|r| r.contains("tui-attention")),
                "{viewer:#?}"
            );
            // The console's inspector, beside the list and in the agent's tab.
            for in_tab in [false, true] {
                let member = details_with_signs(
                    s,
                    "mac2/agent-1",
                    60,
                    30,
                    &text,
                    in_tab,
                    false,
                    &Default::default(),
                );
                let viewer = viewer_details(s, "mac2/agent-1", 60, 30, &text, in_tab);
                assert!(member.lines.iter().any(|l| keys(l)), "{:#?}", member.lines);
                assert!(!viewer.lines.iter().any(|l| keys(l)), "{:#?}", viewer.lines);
                assert!(
                    viewer.lines.iter().any(|l| l == "tui-attention"),
                    "{:#?}",
                    viewer.lines
                );
            }
        }
        // The reader of a start request.
        let a = &start.approvals[0];
        assert!(start_card_lines(a, 80, &text)
            .unwrap()
            .iter()
            .any(|l| keys(l)));
        let read = start_card_lines_for(a, 80, &text, true).unwrap();
        assert!(!read.iter().any(|l| keys(l)), "{read:#?}");
        assert!(
            read.iter().any(|l| l.contains("Fix the tests.")),
            "{read:#?}"
        );
    }

    #[test]
    fn a_request_to_start_an_agent_is_shown_whole_on_the_right_while_it_is_the_one_answered() {
        // Seen on macOS: the split view listed an `agent.start` request as raw JSON cut to the panel ("agent.start {\"agent\":\"…"),
        // so y signed a start whose prompt and folder were never in view.
        let mut s = snapshot();
        s.approvals = vec![ApprovalSnapshot {
            approval_id: "mac2/a9".into(),
            agent_id: "mac2/agent-1".into(),
            action: "agent.start".into(),
            detail: r#"{"node":"mac2","agent":"agent-1","agent_kind":"claude-code","kind":"codex","folder":"/w/proj","inside":true,"worktree":false,"depth":1,"prompt":"Fix the tests.\nThen open a PR, do not \u001b[2Jmerge."}"#.into(),
            ..Default::default()
        }];
        let v = View {
            snapshot: &s,
            selected: "mac2/agent-2",
            screen: None,
            notice: "",
            color: false,
            cols: 100,
            rows: 16,
            now_ms: 0,
            viewer: false,
        };
        let rows = plain_rows(&frame(&v, &text), 16);
        let left: Vec<&str> = rows
            .iter()
            .map(|r| r.split('│').next().unwrap_or_default())
            .collect();
        let right: String = rows
            .iter()
            .map(|r| r.split_once('│').map_or("", |(_, r)| r).trim_end())
            .collect::<Vec<_>>()
            .join("\n");
        assert!(
            left[1].contains("▶ agent-1: tui-split-asks-sta"),
            "{rows:#?}"
        );
        assert!(
            !rows.iter().any(|r| r.contains("agent.start {")),
            "{rows:#?}"
        );
        assert!(right.contains("tui-attention"), "{right}");
        assert!(
            right.contains("folder=/w/proj") && right.contains("kind=codex"),
            "{right}"
        );
        assert!(
            right.contains("  Fix the tests.") && right.contains("  Then open a PR"),
            "{right}"
        );
        // The escape in the prompt is shown, not obeyed.
        assert!(
            right.contains("\\u{1b}") || right.contains("\\x1b") || right.contains("␛"),
            "{right}"
        );
        assert!(right.contains("tui-split-answer"), "{right}");
        // Any other request keeps the screen side as it was.
        let mut other = s.clone();
        other.approvals[0].action = "files.write".into();
        let v = View {
            snapshot: &other,
            ..v
        };
        let rows = plain_rows(&frame(&v, &text), 16);
        assert!(
            !rows[0].split_once('│').unwrap().1.contains("tui-attention"),
            "{rows:#?}"
        );
    }

    #[test]
    fn addresses_follow_the_helper_mark_and_are_separated_from_unindented_names() {
        let mut rows = app_rows(&snapshot(), 0, &text);
        rows.retain(|r| !r.header);
        let mut parent = rows[0].clone();
        parent.label = " parent".into();
        let mut a = rows[0].clone();
        a.id = "east/agent-1".into();
        let mut b = a.clone();
        b.id = "west/agent-1".into();
        for prefix in ["   ↳ ", ""] {
            a.label = format!("{prefix}codex");
            b.label.clone_from(&a.label);
            let mut list = [parent.clone(), a.clone(), b.clone()];
            tell_apart(&mut list);
            assert_eq!(list[0], parent);
            assert_eq!(list[1].label, format!("{prefix}east/agent-1 codex"));
            assert_eq!(list[2].label, format!("{prefix}west/agent-1 codex"));
        }
    }

    #[test]
    fn a_helper_is_drawn_and_reached_right_under_the_agent_that_started_it() {
        let mut s = snapshot();
        s.approvals.clear();
        s.agents.push(AgentSnapshot {
            agent_id: "mac2/agent-3".into(),
            node_id: "mac2".into(),
            kind: "codex".into(),
            parent_agent_id: "mac2/agent-1".into(),
            running: true,
            ..Default::default()
        });
        // Arrow keys follow the rows: the helper comes right after its parent, before agent-2.
        assert_eq!(
            tree_order(&s),
            [
                "mac2/agent-1",
                "mac2/agent-3",
                "mac2/agent-2",
                "win/agent-1"
            ]
        );
        let v = View {
            snapshot: &s,
            selected: "mac2/agent-3",
            screen: None,
            notice: "",
            color: false,
            cols: 100,
            rows: 10,
            now_ms: 0,
            viewer: false,
        };
        let rows = plain_rows(&frame(&v, &text), 10);
        let at = |id: &str| {
            rows.iter()
                .position(|r| r.split('│').next().unwrap_or("").contains(id))
        };
        let (parent, helper) = (at("agent-1  claude").unwrap(), at("agent-3").unwrap());
        assert_eq!(helper, parent + 1, "{rows:#?}");
        assert!(rows[helper].contains("↳"), "{rows:#?}");
        assert!(rows[0].contains("· tui-started-by agent="), "{rows:#?}");
    }

    #[test]
    fn online_machines_come_first_and_every_agent_is_reachable() {
        assert_eq!(
            tree_order(&snapshot()),
            ["mac2/agent-1", "mac2/agent-2", "win/agent-1"]
        );
    }

    #[test]
    fn t18923_request_time_is_visible_at_eighty_columns() {
        let tr = agora_i18n::Catalog::turkish();
        let say = |id: &str, args: &[(&str, Arg)]| tr.render(id, args).unwrap();
        let mut s = snapshot();
        s.approvals[0].expires_at_ms = 59_001;
        let v = View {
            snapshot: &s,
            selected: "mac2/agent-1",
            screen: None,
            notice: "",
            color: false,
            cols: 80,
            rows: 24,
            now_ms: 1000,
            viewer: false,
        };
        let rows = plain_rows(&frame(&v, &say), 24);
        assert!(rows[1].contains("59 sn kaldı"), "{rows:#?}");
        assert!(rows[1].contains("agent-1"), "{rows:#?}");
        assert_eq!(request_left(0, 1000, &say), None);
        assert_eq!(request_left(999, 1000, &say), None);
        assert_eq!(request_left(1000, 1000, &say), None);
        assert_eq!(
            request_left(61_000, 1000, &say),
            Some(("60 sn kaldı".into(), 2000))
        );
        assert_eq!(
            request_left(61_001, 1000, &say),
            Some(("2 dk kaldı".into(), 2000))
        );
        assert_eq!(
            request_left(3_601_000, 1000, &say),
            Some(("1 sa kaldı".into(), 16000))
        );
    }

    #[test]
    fn a_frame_has_the_tree_the_agents_screen_and_a_status_line() {
        let s = snapshot();
        let mut term = AlacrittyTerminal::new(Size { cols: 40, rows: 6 });
        term.feed(b"\x1b[1;32mok\x1b[0m line one\r\n\x1b[38;2;255;0;0mred\x1b[0m");
        let v = View {
            snapshot: &s,
            selected: "mac2/agent-1",
            screen: Some(&term),
            notice: "",
            color: true,
            cols: 100,
            rows: 12,
            now_ms: 0,
            viewer: false,
        };
        let f = frame(&v, &text);
        let rows = plain_rows(&f, 12);
        assert!(rows[0].contains("tui-attention"), "{rows:#?}");
        // Cut at the panel's edge, with an ellipsis; marked as the one y / n answer (the selected agent's).
        assert!(
            rows[1].contains("▶ agent-1: files.write src/aut…│"),
            "{rows:#?}"
        );
        let tree: Vec<&str> = rows
            .iter()
            .map(|r| r.split('│').next().unwrap_or_default())
            .filter(|r| r.contains("mac2") || r.contains("WHITE"))
            .collect();
        assert!(
            tree[0].contains("mac2") && tree[0].contains("1.5 GB"),
            "{rows:#?}"
        );
        assert!(
            rows[0].contains("│ agent-1  claude-code  mac2  tui-state-needs-you"),
            "{rows:#?}"
        );
        assert!(rows[1].contains("│ok line one"), "{rows:#?}");
        assert!(rows[2].contains("│red"), "{rows:#?}");
        assert!(
            rows[11].contains("tui-split-status online=1 total=2 agents=3 waiting=1"),
            "{rows:#?}"
        );
        // The agent's own colours reach the window: bold green, then 24-bit red.
        assert!(f.contains("\x1b[0;1;32mok"), "{f:?}");
        assert!(f.contains("\x1b[0;38;2;255;0;0mred"), "{f:?}");
        // The selected agent's row is drawn reversed.
        assert!(
            f.contains("\x1b[7m\x1b[1m   ◐ agent-1  claude-code"),
            "{f:?}"
        );
    }

    #[test]
    fn a_lost_reply_keeps_its_next_step_at_eighty_columns() {
        let s = snapshot();
        let tr = agora_i18n::Catalog::turkish();
        let say = |id: &str, args: &[(&str, Arg)]| tr.render(id, args).unwrap();
        for id in [
            "tui-start-uncertain",
            "tui-forget-uncertain",
            "tui-prompt-uncertain",
            "tui-stop-uncertain",
            "tui-config-uncertain",
            "tui-flow-stop-uncertain",
            "tui-run-stop-uncertain",
            "tui-revoke-uncertain",
        ] {
            let notice = say(id, &[("refresh", Arg::Str("r".into()))]);
            let view = View {
                snapshot: &s,
                selected: "mac2/agent-2",
                screen: None,
                notice: &notice,
                color: false,
                cols: 80,
                rows: 10,
                now_ms: 0,
                viewer: false,
            };
            let rows = plain_rows(&frame(&view, &say), 10);
            assert!(rows[9].contains(notice.as_str()), "{id}: {}", rows[9]);
        }
    }

    #[test]
    fn without_colour_there_are_no_escapes_but_positioning() {
        let s = snapshot();
        let v = View {
            snapshot: &s,
            selected: "mac2/agent-2",
            screen: None,
            notice: "done",
            color: false,
            cols: 80,
            rows: 10,
            now_ms: 0,
            viewer: false,
        };
        let f = frame(&v, &text);
        let sgr_free = f.replace("\x1b[?25l", "").replace("\x1b[K", "");
        assert!(
            !sgr_free.contains('m') || !sgr_free.contains("\x1b[0m"),
            "no SGR without colour"
        );
        assert!(!f.contains("\x1b[7m"));
        let rows = plain_rows(&f, 10);
        assert!(
            rows.iter().any(|r| r.starts_with(">  ● agent-2")),
            "{rows:#?}"
        );
        assert!(rows[9].ends_with("done"), "{rows:#?}");
    }

    #[test]
    fn a_tall_screen_shows_the_rows_around_its_cursor_and_a_wide_one_is_cut() {
        let s = snapshot();
        let mut term = AlacrittyTerminal::new(Size {
            cols: 200,
            rows: 30,
        });
        for i in 0..30 {
            term.feed(format!("line {i:02} {}\r\n", "x".repeat(150)).as_bytes());
        }
        term.feed(b"\x1b[30;1Hprompt$ ");
        let v = View {
            snapshot: &s,
            selected: "mac2/agent-1",
            screen: Some(&term),
            notice: "",
            color: true,
            cols: 90,
            rows: 12,
            now_ms: 0,
            viewer: false,
        };
        let rows = plain_rows(&frame(&v, &text), 12);
        // Ten panel rows (12 minus the status line and the title): the last ten of the agent's screen, the prompt at the bottom.
        assert!(rows[10].contains("│prompt$"), "{rows:#?}");
        assert!(rows[1].contains("│line 21"), "{rows:#?}");
        for r in &rows {
            assert!(r.chars().count() <= 90, "{r}");
        }
    }

    #[test]
    fn wide_characters_and_box_drawing_keep_their_columns() {
        let s = snapshot();
        let mut term = AlacrittyTerminal::new(Size { cols: 20, rows: 3 });
        term.feed("┌─┐ 漢字ok\r\n└─┘".as_bytes());
        let v = View {
            snapshot: &s,
            selected: "mac2/agent-1",
            screen: Some(&term),
            notice: "",
            color: false,
            cols: 60,
            rows: 8,
            now_ms: 0,
            viewer: false,
        };
        let rows = plain_rows(&frame(&v, &text), 8);
        assert!(rows[1].contains("│┌─┐ 漢字ok"), "{rows:#?}");
        assert!(rows[2].contains("│└─┘"), "{rows:#?}");
    }

    /// t-979 F2: an agent that ended with an error says Failed (as the window's red "Ended with an error"), one that ended cleanly or with
    /// no code Finished; only running ones count as running for the start panel's "Running now".
    #[test]
    fn an_agent_that_ended_with_an_error_says_failed_and_is_not_running() {
        let mut s = snapshot();
        for (a, code) in s.agents.iter_mut().zip([Some(3), Some(0), None]) {
            a.running = false;
            a.exit_code = code;
        }
        let said: Vec<String> = s.agents.iter().map(|a| state_text(&s, a, &text)).collect();
        assert_eq!(
            said,
            [
                "tui-state-failed",
                "tui-state-finished",
                "tui-state-finished"
            ]
        );
        // Interrupted stays interrupted, whatever its code.
        s.agents[0].interrupted = true;
        assert_eq!(state_text(&s, &s.agents[0], &text), "tui-interrupted");
        let rows = app_rows(&s, 0, &text);
        assert!(rows.iter().all(|r| !r.running), "{rows:?}");
        let running = app_rows(&snapshot(), 0, &text);
        assert!(running.iter().filter(|r| !r.header).all(|r| r.running));
        assert!(running.iter().filter(|r| r.header).all(|r| !r.running));
    }

    #[test]
    fn app_rows_put_each_machine_over_its_agents_and_mark_what_needs_you() {
        let mut s = snapshot();
        s.terminals = vec![agora_protocol::v1::TerminalSnapshot {
            agent_id: "mac2/agent-2".into(),
            ..Default::default()
        }];
        let rows = app_rows(&s, 0, &text);
        let ids: Vec<(&str, bool)> = rows.iter().map(|r| (r.id.as_str(), r.header)).collect();
        assert_eq!(
            ids,
            vec![
                ("mac2", true),
                ("mac2/agent-1", false),
                ("mac2/agent-2", false),
                ("win", true),
                ("win/agent-1", false)
            ]
        );
        assert!(
            rows[0].label.starts_with("● mac2") && rows[0].state == "1.5 GB",
            "{:?}",
            rows[0]
        );
        assert!(rows[3].label.starts_with("○ WHITE"));
        // ADR-0070: the offline machine's heading says when it was last heard from, not its memory.
        assert!(rows[3].state.starts_with("tui-"), "{:?}", rows[3]);
        // agent-1 waits on a request (and is blocked); agent-2 works and has a terminal; agent-1 has none (a chat agent here).
        assert!(rows[1].needs_you && !rows[1].terminal);
        assert!(!rows[2].needs_you && rows[2].terminal);
        assert_eq!(rows[2].state, "tui-state-working");
        assert_eq!(
            rows[1].label,
            format!(" {}", agent_name("mac2/agent-1", "claude-code"))
        );
    }

    /// ADR-0155 (t-11227): each agent's team role is written after its name in the app's tree (and so in its pane's title, which reads
    /// the row's label) and in the split tree; the team's live leader, with its helper, comes first in its machine and its folder, in
    /// the order the keys walk too (`tree_order`); a leader that is not running keeps its place.
    #[test]
    fn the_team_role_follows_the_name_and_the_live_leader_comes_first() {
        use agora_protocol::v1::TeamRole;
        let mut s = snapshot();
        s.agents[0].team_role = TeamRole::Leader as i32; // mac2/agent-2, listed after agent-1 by its number
        s.agents[1].team_role = TeamRole::Reviewer as i32;
        s.agents.push(AgentSnapshot {
            agent_id: "mac2/agent-9".into(),
            node_id: "mac2".into(),
            kind: "codex".into(),
            running: true,
            parent_agent_id: "mac2/agent-2".into(),
            ..Default::default()
        });
        let rows = app_rows(&s, 0, &text);
        let ids: Vec<&str> = rows.iter().map(|r| r.id.as_str()).collect();
        assert_eq!(
            ids,
            vec![
                "mac2",
                "mac2/agent-2",
                "mac2/agent-9",
                "mac2/agent-1",
                "win",
                "win/agent-1"
            ]
        );
        assert_eq!(
            rows[1].label,
            format!(" {} [tui-role-leader]", agent_name("mac2/agent-2", "codex"))
        );
        assert_eq!(
            rows[3].label,
            format!(
                " {} [tui-role-reviewer]",
                agent_name("mac2/agent-1", "claude-code")
            )
        );
        // No role, no mark: the helper and the shell say nothing of a team.
        assert!(!rows[2].label.contains("tui-role") && !rows[5].label.contains("tui-role"));
        assert_eq!(
            tree_order(&s),
            vec![
                "mac2/agent-2",
                "mac2/agent-9",
                "mac2/agent-1",
                "win/agent-1"
            ]
        );
        // A leader whose run ended keeps its mark and its place.
        s.agents[0].running = false;
        let rows = app_rows(&s, 0, &text);
        let ids: Vec<&str> = rows.iter().map(|r| r.id.as_str()).collect();
        assert_eq!(
            ids,
            vec![
                "mac2",
                "mac2/agent-1",
                "mac2/agent-2",
                "mac2/agent-9",
                "win",
                "win/agent-1"
            ]
        );
        assert!(
            rows[2].label.ends_with("[tui-role-leader]"),
            "{:?}",
            rows[2]
        );
    }

    /// ADR-0123 decision 4 (t-6779): an agent's row and details say what it runs on, from each source in the window's order (the adapter's
    /// current model and thought level, the launch settings, the snapshot's own model and effort), and "model not known" when no source
    /// has one; nothing is read from the screen.
    #[test]
    fn a_row_and_the_details_say_what_the_agent_runs_on_from_each_source() {
        use agora_protocol::v1::{
            LaunchSetting, SessionConfigCategory, SessionConfigOption, SessionOption,
        };
        let option = |id: &str, name: &str| SessionOption {
            id: id.into(),
            name: name.into(),
            ..Default::default()
        };
        let mut s = snapshot();
        let id = "mac2/agent-1";
        let set = |s: &mut Snapshot, f: &dyn Fn(&mut AgentSnapshot)| {
            f(s.agents.iter_mut().find(|a| a.agent_id == id).unwrap());
        };
        let row = |s: &Snapshot| {
            app_rows(s, 0, &text)
                .into_iter()
                .find(|r| r.id == id)
                .unwrap()
                .label
        };
        let lines = |s: &Snapshot| app_details(s, id, 80, 30, &text).lines;
        let base = agent_name(id, "claude-code");

        // No source: no chip on the row, and the details say so.
        assert_eq!(row(&s), format!(" {base}"));
        assert!(lines(&s).contains(&"tui-agent-model-unknown".to_string()));
        assert!(!lines(&s)
            .iter()
            .any(|l| l.starts_with("tui-agent-provider")));

        // The snapshot's own model, whose prefix names the provider.
        set(&mut s, &|a| a.model = "anthropic/opus".into());
        assert_eq!(
            row(&s),
            format!(" {base}  tui-agent-model model=anthropic/opus")
        );
        assert!(lines(&s).contains(&"tui-agent-provider provider=anthropic".to_string()));

        // ADR-0123 Amendment A (t-12073): a launch setting is the model only while the snapshot has none (the hub's snapshot model
        // puts what the agent reported since its start before its launch setting), and the effort from its own setting; the other
        // settings are listed.
        set(&mut s, &|a| {
            a.launch_settings = vec![LaunchSetting {
                id: "model".into(),
                value: "opus".into(),
            }];
        });
        assert_eq!(
            row(&s),
            format!(" {base}  tui-agent-model model=anthropic/opus")
        );
        assert!(
            lines(&s).contains(&"tui-agent-settings settings=model opus".to_string()),
            "the details still say the model it was started with"
        );
        set(&mut s, &|a| {
            a.model = String::new();
            a.launch_settings = vec![
                LaunchSetting {
                    id: "model".into(),
                    value: "sonnet".into(),
                },
                LaunchSetting {
                    id: "effort".into(),
                    value: "low".into(),
                },
                LaunchSetting {
                    id: "approval".into(),
                    value: "auto".into(),
                },
            ];
        });
        assert_eq!(
            row(&s),
            format!(" {base}  tui-agent-model-effort model=sonnet effort=low")
        );
        assert!(lines(&s).contains(&"tui-agent-settings settings=approval auto".to_string()));
        assert!(
            !lines(&s)
                .iter()
                .any(|l| l.starts_with("tui-agent-provider")),
            "no provider when the model that is shown names none"
        );

        // The adapter's current model and its thought level come first, in the words it gave them.
        set(&mut s, &|a| {
            a.effort = "from an older answer".into();
            a.models = vec![option("m1", "Opus")];
            a.current_model = "m1".into();
            a.config = vec![SessionConfigOption {
                category: SessionConfigCategory::ThoughtLevel as i32,
                current: "hi".into(),
                choices: vec![option("hi", "High")],
                ..Default::default()
            }];
        });
        assert_eq!(
            row(&s),
            format!(" {base}  tui-agent-model-effort model=Opus effort=High")
        );
        assert!(lines(&s).contains(
            &"tui-agent-model-line model=tui-agent-model-effort model=Opus effort=High".to_string()
        ));
    }

    #[test]
    fn app_details_show_the_agent_and_the_request_it_waits_on() {
        let s = snapshot();
        let d = app_details(&s, "mac2/agent-1", 40, 20, &text);
        assert_eq!(d.start, None);
        assert_eq!(
            &d.lines[..3],
            &[
                agent_name("mac2/agent-1", "claude-code"),
                // Where it runs in words, not its id.
                "tui-agent-on machine=mac2".into(),
                "tui-state-needs-you".into()
            ]
        );
        // The request names the agent as the tree does; at 40 columns it wraps after the action.
        let at = d.lines.iter().position(|l| l == "tui-attention").unwrap();
        assert_eq!(
            &d.lines[at + 1..at + 3],
            &[
                format!("{}: files.write", agent_name("mac2/agent-1", "claude-code")),
                "src/auth.rs".to_string()
            ],
            "{:#?}",
            d.lines
        );
        assert_eq!(d.lines.last().map(String::as_str), Some("tui-split-answer"));
        assert_eq!(
            app_details(&s, "", 40, 20, &text).lines[0],
            "tui-split-pick"
        );
    }

    #[test]
    fn in_its_tab_the_inspector_shows_only_the_agents_own_request_and_the_alt_keys() {
        let s = snapshot();
        // mac2/agent-2 has no request; the list's inspector shows the first one (mac2/agent-1's), which y would answer.
        let list = app_details(&s, "mac2/agent-2", 60, 20, &text);
        assert!(
            list.lines.iter().any(|l| l.contains("files.write")),
            "{:#?}",
            list.lines
        );
        // Beside its own tab it shows none: another agent's request never sits in this agent's tab.
        let tab = app_details_in_tab(&s, "mac2/agent-2", 60, 20, &text);
        assert!(
            !tab.lines.iter().any(|l| l.contains("files.write")),
            "{:#?}",
            tab.lines
        );
        // Its own request is shown with the keys that answer it there.
        let own = app_details_in_tab(&s, "mac2/agent-1", 60, 20, &text);
        assert!(
            own.lines.iter().any(|l| l.contains("files.write")),
            "{:#?}",
            own.lines
        );
        assert_eq!(own.lines.last().map(String::as_str), Some("tui-tab-answer"));
    }

    #[test]
    fn session_warning_uses_reports_newer_than_the_snapshot_in_rows_and_details() {
        let mut s = snapshot();
        s.approvals.clear();
        let id = "mac2/agent-1";
        let a = s.agents.iter_mut().find(|a| a.agent_id == id).unwrap();
        a.always_allowed = vec!["files.write".into()];
        let mut configs = crate::client::Configs::default();
        for (current, expected) in [("free", true), ("ask", false)] {
            configs.modes.insert(
                id.into(),
                (
                    vec![agora_protocol::v1::SessionOption {
                        id: "free".into(),
                        skips_permissions: true,
                        ..Default::default()
                    }],
                    current.into(),
                ),
            );
            let signs = SessionSigns::from_reports(&s, &configs);
            let row = app_rows_with_signs(&s, 0, &text, &signs, false)
                .into_iter()
                .find(|r| r.id == id)
                .unwrap();
            let details = details_with_signs(&s, id, 80, 40, &text, false, false, &signs)
                .lines
                .join(" ");
            for line in [row.label, details] {
                assert_eq!(
                    line.contains("tui-badge-no-ask-session"),
                    expected,
                    "{line}"
                );
                assert_eq!(line.contains("tui-badge-asks-less"), !expected, "{line}");
            }
        }
    }

    /// ADR-0101: the tab's hint grows Alt+A only when the request offers it (and says Alt+Y is not there when it offers only that); the
    /// row knows it; the agent's line says "asks less" while it holds an always answer, never beside "does not ask".
    #[test]
    fn the_always_answer_shows_in_the_hint_the_row_and_the_agent_line() {
        use agora_protocol::v1::ApprovalScope;
        let mut s = snapshot();
        let row = |s: &Snapshot| {
            app_rows(s, 0, &text)
                .into_iter()
                .find(|r| r.id == "mac2/agent-1")
                .unwrap()
        };
        assert!(row(&s).request && !row(&s).request_always);
        s.approvals[0].approval_id = "mac2/a1".into();
        s.approvals[0].scopes = vec![ApprovalScope::Once as i32, ApprovalScope::Always as i32];
        s.approvals[0].always_label = "Always allow edits".into();
        s.approvals[0].always_option_id = "edits".into();
        assert!(row(&s).request_always);
        let own = app_details_in_tab(&s, "mac2/agent-1", 60, 20, &text);
        assert_eq!(
            own.lines.last().map(String::as_str),
            Some("tui-tab-answer-always-kept")
        );
        // The agent's own words and the warning are read before the keys, beside the tab and in the list's inspector.
        assert!(
            own.lines.iter().any(|l| l.starts_with("tui-always-label")),
            "{:#?}",
            own.lines
        );
        assert!(
            own.lines.iter().any(|l| l == "tui-always-warning-kept"),
            "{:#?}",
            own.lines
        );
        let list = app_details(&s, "mac2/agent-1", 60, 20, &text);
        assert!(
            list.lines.iter().any(|l| l == "tui-always-warning-kept"),
            "{:#?}",
            list.lines
        );
        s.approvals[0].scopes = vec![ApprovalScope::Always as i32];
        let own = app_details_in_tab(&s, "mac2/agent-1", 60, 20, &text);
        assert_eq!(
            own.lines.last().map(String::as_str),
            Some("tui-tab-answer-always-only-kept")
        );
        // The list's own hint is unchanged (no always from the list).
        let list = app_details(&s, "mac2/agent-1", 60, 20, &text);
        assert_eq!(
            list.lines.last().map(String::as_str),
            Some("tui-split-answer")
        );

        assert!(!row(&s).label.contains("tui-badge-asks-less"));
        s.agents[1].always_allowed = vec!["files.write".into()];
        assert!(
            row(&s).label.contains("[tui-badge-asks-less]"),
            "{}",
            row(&s).label
        );
        s.agents[1].skips_permissions = true;
        assert!(row(&s).label.contains("[tui-badge-no-ask]"));
        assert!(!row(&s).label.contains("tui-badge-asks-less"));
        s.agents[1].skips_permissions = false;
        s.agents[1].running = false;
        assert!(!row(&s).label.contains("tui-badge-asks-less"));
    }

    #[test]
    fn the_inspector_says_what_an_agent_changed_and_used() {
        let mut s = snapshot();
        s.worktrees = vec![agora_protocol::v1::WorktreeSnapshot {
            worktree_id: "w1".into(),
            files_changed: 3,
            insertions: 12,
            deletions: 4,
            ..Default::default()
        }];
        let a = &mut s.agents[0]; // mac2/agent-2
        a.worktree_id = "w1".into();
        a.input_tokens = 12_345;
        a.output_tokens = 678;
        a.cost_micros = Some(20_000);
        a.currency = "USD".into();
        let d = app_details(&s, "mac2/agent-2", 60, 20, &text);
        assert!(
            d.lines
                .contains(&"tui-agent-changes files=3 plus=12 minus=4".to_string()),
            "{:#?}",
            d.lines
        );
        assert!(
            d.lines.contains(
                &"tui-agent-tokens input=12.3k output=678 · tui-agent-cost amount=0.02 currency=USD"
                    .to_string()
            ),
            "{:#?}",
            d.lines
        );
        // Nothing reported, nothing said (never a guessed zero).
        let d = app_details(&s, "mac2/agent-1", 60, 20, &text);
        assert!(!d
            .lines
            .iter()
            .any(|l| l.contains("tui-agent-tokens") || l.contains("tui-agent-changes")));
    }

    #[test]
    fn agents_that_would_read_the_same_get_their_number() {
        let mut s = snapshot();
        let shell = |id: &str| AgentSnapshot {
            agent_id: id.into(),
            node_id: "mac2".into(),
            kind: "shell".into(),
            running: true,
            ..Default::default()
        };
        // Find two ids whose accent names collide, as dozens of shells do.
        let base = agent_name("mac2/agent-10", "shell");
        let twin = (11..400)
            .map(|i| format!("mac2/agent-{i}"))
            .find(|id| agent_name(id, "shell") == base)
            .unwrap();
        s.agents.push(shell("mac2/agent-10"));
        s.agents.push(shell(&twin));
        let rows = app_rows(&s, 0, &text);
        let labels: Vec<&str> = rows
            .iter()
            .filter(|r| r.id == "mac2/agent-10" || r.id == twin)
            .map(|r| r.label.trim())
            .collect();
        assert_eq!(labels.len(), 2);
        assert_ne!(labels[0], labels[1], "{labels:?}");
        assert!(
            labels.contains(&format!("{base} 10").as_str()),
            "{labels:?}"
        );
        // A name no other agent has stays as it is.
        let codex = rows.iter().find(|r| r.id == "mac2/agent-2").unwrap();
        assert_eq!(codex.label.trim(), agent_name("mac2/agent-2", "codex"));
    }

    #[test]
    fn agents_are_in_number_order() {
        let mut ids = vec!["m/agent-10", "m/agent-2", "m/agent-1", "a/agent-3"];
        ids.sort_by_key(|id| by_number(id));
        assert_eq!(ids, ["a/agent-3", "m/agent-1", "m/agent-2", "m/agent-10"]);
    }

    #[test]
    fn a_project_without_a_checkout_is_named_from_its_id_never_shown_bare() {
        assert_eq!(
            project_from_id("github.com/ersinkoc/Agora#db6f7d11b75c"),
            "Agora"
        );
        assert_eq!(project_from_id("#68539ee0a1b2"), "project 68539ee");
        assert_eq!(project_from_id("local/notes/"), "notes");
        assert_eq!(project_from_id(""), "");
    }

    #[test]
    fn a_machines_agents_sit_under_their_projects_folder_names() {
        let mut s = snapshot();
        s.checkouts = vec![
            agora_protocol::v1::CheckoutSnapshot {
                node_id: "mac2".into(),
                project_id: "p-web".into(),
                path: "/Users/me/code/web/".into(),
                ..Default::default()
            },
            agora_protocol::v1::CheckoutSnapshot {
                node_id: "mac2".into(),
                project_id: "p-api".into(),
                path: "/Users/me/code/api".into(),
                ..Default::default()
            },
        ];
        s.agents[0].project_id = "p-web".into(); // mac2/agent-2
        s.agents[1].project_id = "p-api".into(); // mac2/agent-1
                                                 // No project, a folder of its own (an agent started in a folder): grouped by that folder's name.
        s.agents.push(AgentSnapshot {
            agent_id: "mac2/agent-3".into(),
            node_id: "mac2".into(),
            kind: "shell".into(),
            folder: "/tmp/notes".into(),
            running: true,
            ..Default::default()
        });
        let rows = app_rows(&s, 0, &text);
        let mac2 = rows.iter().position(|r| r.id == "mac2").unwrap();
        let shown: Vec<(&str, bool)> = rows[mac2 + 1..]
            .iter()
            .take_while(|r| !r.header || r.group)
            .map(|r| (r.label.trim(), r.group))
            .collect();
        assert_eq!(
            shown,
            [
                ("api/", true),
                (agent_name("mac2/agent-1", "claude-code").as_str(), false),
                ("notes/", true),
                (agent_name("mac2/agent-3", "shell").as_str(), false),
                ("web/", true),
                (agent_name("mac2/agent-2", "codex").as_str(), false),
            ]
        );
        // A folder heading is a heading: never selected, never "needs you".
        assert!(rows
            .iter()
            .filter(|r| r.group)
            .all(|r| r.header && !r.needs_you));
    }

    #[test]
    fn machines_not_seen_for_a_day_are_listed_last_under_their_own_heading() {
        let mut s = snapshot();
        let now = 10 * 86_400_000;
        // "win" was offline 2 days, mac2 is online; a third machine went quiet an hour ago (not old yet).
        for n in &mut s.nodes {
            if n.node_id == "win" {
                n.last_event_ms = now - 2 * 86_400_000;
            }
        }
        s.nodes.push(NodeSnapshot {
            node_id: "pi".into(),
            hostname: "pi".into(),
            online: false,
            last_event_ms: now - 3_600_000,
            ..Default::default()
        });
        let rows = app_rows(&s, now, &text);
        let heads: Vec<&str> = rows
            .iter()
            .filter(|r| r.header && !r.group || r.id == OLD_MACHINES)
            .map(|r| r.id.as_str())
            .collect();
        assert_eq!(heads, ["mac2", "pi", OLD_MACHINES, "win"]);
        let old = rows.iter().find(|r| r.id == OLD_MACHINES).unwrap();
        assert_eq!(old.label, "tui-app-old-machines count=1");
        // Its agents go with it, under it.
        let at = rows.iter().position(|r| r.id == OLD_MACHINES).unwrap();
        assert!(rows[at..].iter().any(|r| r.id == "win/agent-1"));
        // Nobody old: no heading.
        assert!(!app_rows(&snapshot(), 0, &text)
            .iter()
            .any(|r| r.id == OLD_MACHINES));
    }

    #[test]
    fn an_agent_of_an_offline_machine_never_looks_idle_or_waiting() {
        let mut s = snapshot();
        let node = s.agents[0].node_id.clone();
        let id = s.agents[0].agent_id.clone();
        s.agents[0].running = true;
        s.agents[0].state = AgentState::Blocked as i32;
        s.approvals.retain(|a| a.agent_id != id);
        for n in &mut s.nodes {
            n.online = n.node_id != node;
        }
        let rows = app_rows(&s, 0, &text);
        let row = rows.iter().find(|r| r.id == id).unwrap();
        assert_eq!(row.state, "tui-state-unreachable");
        assert!(!row.needs_you);
        let d = app_details(&s, &id, 40, 20, &text);
        assert!(
            d.lines.contains(&"tui-state-unreachable".to_string()),
            "{:?}",
            d.lines
        );
    }

    /// t-10876: the machine of a running agent is named while it is away, as the tree names it, and only then.
    #[test]
    fn an_away_machine_is_named_for_its_running_agents_only() {
        let mut s = snapshot();
        let node = s.agents[0].node_id.clone();
        let id = s.agents[0].agent_id.clone();
        s.agents[0].running = true;
        for n in &mut s.nodes {
            n.online = n.node_id != node;
            if n.node_id == node {
                n.display_name = "lap\u{1b}[31m".into();
            }
        }
        assert_eq!(machine_away(&s, &id).as_deref(), Some("lap[31m"));
        assert_eq!(machine_away(&s, "nowhere/agent-9"), None);
        s.agents[0].running = false;
        assert_eq!(
            machine_away(&s, &id),
            None,
            "an agent that ended waits for nothing"
        );
        s.agents[0].running = true;
        for n in &mut s.nodes {
            n.online = true;
        }
        assert_eq!(machine_away(&s, &id), None);
    }

    /// t-10874: the classic list and the split frame say "Machine away" for a running agent whose machine is not connected, as the
    /// app's tree does, and never list or count it as waiting for you.
    #[test]
    fn every_view_says_machine_away_and_never_counts_it_as_waiting() {
        let mut s = snapshot();
        s.approvals.clear();
        let frame_rows = |s: &Snapshot| {
            let v = View {
                snapshot: s,
                selected: "mac2/agent-1",
                screen: None,
                notice: "",
                color: false,
                cols: 100,
                rows: 12,
                now_ms: 0,
                viewer: false,
            };
            plain_rows(&frame(&v, &text), 12)
        };
        let classic =
            |s: &Snapshot| crate::render::render(s, false, false, "", "", 0, 0, &text).join("\n");
        // Connected: it needs you, and both views say so.
        let rows = frame_rows(&s);
        assert!(
            rows[0].contains("│ agent-1  claude-code  mac2  tui-state-needs-you"),
            "{rows:#?}"
        );
        assert!(rows[11].contains("waiting=1"), "{rows:#?}");
        assert!(classic(&s).contains("tui-blocked agent=agent-1"));
        // Its machine goes away: the same agent, the same last report.
        for n in &mut s.nodes {
            n.online = false;
        }
        let rows = frame_rows(&s);
        assert!(
            rows[0].contains("│ agent-1  claude-code  mac2  tui-state-unreachable"),
            "{rows:#?}"
        );
        assert!(rows[11].contains("waiting=0"), "{rows:#?}");
        let tree = rows
            .iter()
            .map(|r| r.split('│').next().unwrap_or_default())
            .find(|r| r.contains("agent-1  claude-code"))
            .unwrap();
        assert!(
            tree.contains("◌ agent-1"),
            "the unknown mark, not the waiting one: {rows:#?}"
        );
        let text_now = classic(&s);
        assert!(!text_now.contains("tui-blocked"), "{text_now}");
        assert!(text_now.contains("tui-nothing-waiting"), "{text_now}");
        let line = text_now
            .lines()
            .find(|l| l.contains("agent-1") && l.contains("claude"))
            .unwrap();
        assert!(
            line.contains("tui-state-unreachable") && !line.contains("tui-state-needs-you"),
            "{text_now}"
        );
        // A finished agent of an away machine still says how it ended.
        s.agents[1].running = false;
        s.agents[1].state = AgentState::Done as i32;
        let rows = frame_rows(&s);
        assert!(
            rows[0].contains("│ agent-1  claude-code  mac2  tui-state-finished"),
            "{rows:#?}"
        );
    }

    /// t-10874 (ADR-0190 Amendment A, as the window's chosenProvider): the provider the run reports, then the launch setting, then the
    /// model's prefix; each only as a plain provider word; and it is not listed again among the other settings.
    #[test]
    fn the_provider_follows_the_run_then_the_launch_setting_then_the_model() {
        use agora_protocol::v1::{LaunchSetting, SessionConfigCategory, SessionConfigOption};
        let id = "mac2/agent-2";
        let mut s = snapshot();
        fn agent<'a>(s: &'a mut Snapshot, id: &str) -> &'a mut AgentSnapshot {
            s.agents.iter_mut().find(|a| a.agent_id == id).unwrap()
        }
        let lines = |s: &Snapshot| app_details(s, id, 80, 30, &text).lines;
        let provider = |s: &Snapshot| {
            lines(s)
                .into_iter()
                .find(|l| l.starts_with("tui-agent-provider"))
                .unwrap_or_default()
        };
        let reported = |value: &str, category: SessionConfigCategory| SessionConfigOption {
            id: "provider".into(),
            category: category as i32,
            current: value.into(),
            ..Default::default()
        };
        agent(&mut s, id).model = "anthropic/opus".into();
        assert_eq!(provider(&s), "tui-agent-provider provider=anthropic");
        // Started with a provider: that one, and not again in the settings line.
        agent(&mut s, id).launch_settings = vec![
            LaunchSetting {
                id: "provider".into(),
                value: "openrouter".into(),
            },
            LaunchSetting {
                id: "approval".into(),
                value: "auto".into(),
            },
        ];
        assert_eq!(provider(&s), "tui-agent-provider provider=openrouter");
        assert!(
            lines(&s).contains(&"tui-agent-settings settings=approval auto".to_string()),
            "{:#?}",
            lines(&s)
        );
        // The run says it runs another one now (changed in its own screen): that one.
        agent(&mut s, id).config = vec![reported("groq", SessionConfigCategory::ModelConfig)];
        assert_eq!(provider(&s), "tui-agent-provider provider=groq");
        // An empty or a bad report never hides the launch setting; another category is not the provider.
        for bad in [
            reported("", SessionConfigCategory::ModelConfig),
            reported("https://evil.example", SessionConfigCategory::ModelConfig),
            reported("Groq Cloud", SessionConfigCategory::ModelConfig),
            reported("groq", SessionConfigCategory::Custom),
        ] {
            agent(&mut s, id).config = vec![bad];
            assert_eq!(provider(&s), "tui-agent-provider provider=openrouter");
        }
        // A bad launch setting falls back to the model's prefix.
        agent(&mut s, id).launch_settings = vec![LaunchSetting {
            id: "provider".into(),
            value: "a b".into(),
        }];
        assert_eq!(provider(&s), "tui-agent-provider provider=anthropic");
    }
    #[test]
    fn a_start_request_in_the_inspector_counts_as_read_only_when_all_of_it_fits() {
        let mut s = snapshot();
        s.approvals = vec![ApprovalSnapshot {
            approval_id: "mac2/a9".into(),
            agent_id: "mac2/agent-1".into(),
            action: "agent.start".into(),
            detail: r#"{"node":"mac2","agent":"agent-1","agent_kind":"claude-code","kind":"codex","folder":"/w/proj","inside":true,"worktree":false,"depth":1,"prompt":"Fix the tests.\nThen open a PR."}"#.into(),
            ..Default::default()
        }];
        let tall = app_details(&s, "mac2/agent-2", 40, 30, &text);
        assert_eq!(tall.start, Some(("mac2/a9".into(), true)));
        assert!(
            tall.lines.iter().any(|l| l.contains("Fix the tests.")),
            "{:#?}",
            tall.lines
        );
        // Too short: the rest is counted, and y must wait for the reader.
        let short = app_details(&s, "mac2/agent-2", 40, 4, &text);
        assert_eq!(short.start, Some(("mac2/a9".into(), false)));
        assert_eq!(short.lines.len(), 4);
        assert!(
            short.lines[3].starts_with("tui-app-card-more"),
            "{:#?}",
            short.lines
        );
        // A hidden inspector shows nothing of it: never read here.
        assert_eq!(
            app_details(&s, "mac2/agent-2", 0, 0, &text).start,
            Some(("mac2/a9".into(), false))
        );
        // Hidden, the inspector is still as tall as the body (App::areas): never read, and nothing is cut or counted.
        let hidden = app_details(&s, "mac2/agent-2", 0, 29, &text);
        assert_eq!(hidden.start, Some(("mac2/a9".into(), false)));
        assert!(
            !hidden
                .lines
                .iter()
                .any(|l| l.starts_with("tui-app-card-more")),
            "{:#?}",
            hidden.lines
        );
    }

    #[test]
    fn agents_are_named_as_the_web_window_names_them() {
        // Names seen in the web window for these ids.
        assert_eq!(agent_name("mac/agent-1", "shell"), "shell · amber");
        assert_eq!(agent_name("laptop/agent-1", "shell"), "shell · mint");
        assert_eq!(agent_name("mac.lan/agent-1", "shell"), "shell · violet");
    }

    #[test]
    fn fit_does_not_truncate_when_only_control_characters_exceed_width() {
        assert_eq!(fit("abc\n", 3), "abc");
        assert_eq!(fit("\x07a\nb\x1bc", 3), "abc");
        assert_eq!(fit("abcd\n", 3), "ab…");
        assert_eq!(fit("a\n", 3), "a  ");
    }

    #[test]
    fn fit_makes_hidden_machine_and_agent_text_visible() {
        let shown = fit("co\u{202e}\u{2800}dex", 20);
        assert!(!shown.chars().any(agora_core::text::is_hidden), "{shown:?}");
        assert!(shown.contains("co\\u{2800}dex"), "{shown:?}");
    }

    /// F2419: no row is wider than the reader draws, so `fit` never cuts one, and nothing is lost or moved: a fixed set of shapes
    /// (a zero-width mark or a Hangul vowel before a space, then wide characters) and a thousand generated lines, at many widths.
    #[test]
    fn reader_rows_fit_the_reader_and_keep_every_character() {
        let alphabet = [
            "a",
            "b",
            " ",
            "  ",
            "漢",
            "😀",
            "e\u{301}",
            "\u{301}",
            "\u{1161}",
            "\u{a0}",
            "Ａ",
            "ل",
            "1\u{20e3}",
            "-",
            "/",
            // Sequences whose width is not the sum of their characters' (agent-113's review).
            "❤\u{fe0f}",
            "1\u{fe0f}\u{20e3}",
            "👨\u{200d}👩\u{200d}👧",
            "🇹🇷",
        ];
        let mut lines: Vec<String> = vec![
            format!("\u{301} {}漢", "a".repeat(78)),
            format!("\u{1161} {}字", "b".repeat(18)),
            format!("\u{301}\u{301} {}Ａ", "c".repeat(40)),
            "漢".repeat(30),
            String::new(),
        ];
        let mut seed = 0x5038_9172_u64;
        for _ in 0..1000 {
            let n = 1 + usize::try_from(seed % 60).unwrap();
            let mut line = String::new();
            for _ in 0..n {
                seed ^= seed << 13;
                seed ^= seed >> 7;
                seed ^= seed << 17;
                line.push_str(alphabet[usize::try_from(seed % alphabet.len() as u64).unwrap()]);
            }
            lines.push(line);
        }
        for cols in (3u16..=40).chain([59, 60, 79, 80, 81, 120]) {
            for line in &lines {
                let rows = reader_rows(std::slice::from_ref(line), cols);
                assert_eq!(rows.concat(), *line, "cols {cols}");
                for row in &rows {
                    assert!(
                        crate::app::text_width(row) < usize::from(cols),
                        "cols {cols}: {row:?} of {line:?}"
                    );
                    // `fit` spells hidden characters out (`plain`); the reader's rows are plain already.
                    if plain(row) == *row {
                        assert_eq!(
                            fit(&format!(" {row}"), usize::from(cols)).trim_end(),
                            format!(" {row}").trim_end()
                        );
                    }
                }
            }
        }
        // Too narrow for a wide character: it ends, with the character on a row of its own.
        assert_eq!(reader_rows(&["a漢b".to_string()], 2), ["a", "漢", "b"]);
    }

    #[test]
    fn f450_fit_uses_display_width() {
        let out = fit("あいうえお", 4);
        assert!(crate::app::text_width(&out) <= 4, "{out:?}");
    }
    /// ADR-0073 Amendment A: the owner's name for a machine comes first, then its host name, then its id; blank is no name.
    #[test]
    fn a_machine_is_known_by_the_owners_name_first() {
        let mut n = NodeSnapshot {
            node_id: "n7".into(),
            hostname: "box".into(),
            display_name: "Build box".into(),
            ..Default::default()
        };
        assert_eq!(machine_name(&n), "Build box");
        n.display_name = "  ".into();
        assert_eq!(machine_name(&n), "box");
        n.hostname.clear();
        assert_eq!(machine_name(&n), "n7");
    }

    #[test]
    fn project_name_matches_checkout_across_case_and_git_suffix() {
        let s = Snapshot {
            checkouts: vec![agora_protocol::v1::CheckoutSnapshot {
                node_id: "n1".into(),
                project_id: "github.com/org/repo#1".into(),
                path: "/home/user/MyRepo".into(),
                ..Default::default()
            }],
            ..Default::default()
        };
        let literal = AgentSnapshot {
            node_id: "n1".into(),
            project_id: "github.com/org/repo#1".into(),
            folder: String::new(),
            ..Default::default()
        };
        let folded = AgentSnapshot {
            node_id: "n1".into(),
            project_id: "github.com/Org/Repo.git#1".into(),
            folder: String::new(),
            ..Default::default()
        };
        assert_eq!(project_name(&s, &literal), "MyRepo");
        assert_eq!(project_name(&s, &folded), "MyRepo");
    }

    #[test]
    fn split_status_counts_each_live_waiting_agent_once() {
        let mut s = snapshot();
        // Stopped agent whose last reported state was Blocked must not count as waiting.
        s.agents.push(AgentSnapshot {
            agent_id: "mac2/agent-9".into(),
            node_id: "mac2".into(),
            kind: "shell".into(),
            state: AgentState::Blocked as i32,
            running: false,
            ..Default::default()
        });
        // Second approval for the same agent (mac2/agent-1) still counts as one agent.
        s.approvals.push(ApprovalSnapshot {
            approval_id: "a2".into(),
            agent_id: "mac2/agent-1".into(),
            action: "files.write".into(),
            detail: "src/lib.rs".into(),
            ..Default::default()
        });
        // Approval with no agent counts on its own.
        s.approvals.push(ApprovalSnapshot {
            approval_id: "a3".into(),
            agent_id: String::new(),
            action: "node.grant".into(),
            ..Default::default()
        });
        let v = View {
            snapshot: &s,
            selected: "mac2/agent-1",
            screen: None,
            notice: "",
            color: false,
            cols: 100,
            rows: 12,
            now_ms: 0,
            viewer: false,
        };
        let f = frame(&v, &text);
        let rows = plain_rows(&f, 12);
        assert!(
            rows[11].contains("waiting=2"),
            "expected mac2/agent-1 once plus a3: {}",
            rows[11]
        );
    }
}
