//! Drawing a layout in the terminal client: where each pane goes in the window's middle (pure geometry), which panels this client
//! can draw, and the panes themselves. Render is pure (AGENTS.md): everything here reads the state it is given.
//!
//! Each pane on screen has a one-line bar (the agent or the panel, or the tabs of its group) and its body under it. Panes side by side
//! are parted by a one-column line; stacked panes are parted by the lower one's bar. A window too small to give every pane room
//! draws every pane as the tabs of one group, the one in focus in front (the web's narrow mode), and the stream plan follows it.

use agora_i18n::{key, Arg};
use ratatui::buffer::Buffer;
use ratatui::layout::{Position, Rect};
use ratatui::style::Style;
use ratatui::text::{Line, Span};
use ratatui::widgets::{Paragraph, Widget, Wrap};

use super::engine::{display_root, Workspace};
use super::streams::{agent_of, Bindings};
use super::tree::{Direction, Follow, Node, Pane};
use crate::render::Text;

/// The narrowest body a tiled pane is drawn with, and the fewest rows (its bar included).
pub const MIN_PANE_COLS: u16 = 12;
pub const MIN_PANE_ROWS: u16 = 3;

/// One pane on screen.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Placed {
    pub id: String,
    /// Its bar (one row) and its body.
    pub bar: Rect,
    pub body: Rect,
    /// The tabs of its group, in order, when it is the front tab of one; `None` for a pane on its own.
    pub tabs: Option<Vec<String>>,
}

/// Where everything goes.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Placement {
    /// The panes on screen, in reading order.
    pub panes: Vec<Placed>,
    /// The one-column lines between panes side by side.
    pub dividers: Vec<Rect>,
    /// Too small to tile: every pane as the tabs of one group.
    pub narrow: bool,
}

impl Placement {
    pub fn get(&self, id: &str) -> Option<&Placed> {
        self.panes.iter().find(|p| p.id == id)
    }

    /// The pane whose bar or body holds the cell.
    pub fn at(&self, col: u16, row: u16) -> Option<&Placed> {
        let at = Position { x: col, y: row };
        self.panes
            .iter()
            .find(|p| p.bar.contains(at) || p.body.contains(at))
    }
}

/// `total` cells shared out by `ratios` (largest remainder), each child at least one cell while there are enough.
pub fn shares(total: u16, ratios: &[f64]) -> Vec<u16> {
    let n = ratios.len();
    if n == 0 {
        return Vec::new();
    }
    let sum: f64 = ratios.iter().filter(|r| r.is_finite() && **r > 0.0).sum();
    let exact: Vec<f64> = ratios
        .iter()
        .map(|r| {
            if sum > 0.0 && r.is_finite() && *r > 0.0 {
                r / sum * f64::from(total)
            } else {
                f64::from(total) / n as f64
            }
        })
        .collect();
    // Whole cells, at most `total` (each floor is within it).
    let mut out: Vec<u16> = exact.iter().map(|e| e.floor() as u16).collect();
    let mut left = total.saturating_sub(out.iter().sum());
    let mut order: Vec<usize> = (0..n).collect();
    order.sort_by(|a, b| {
        let (fa, fb) = (exact[*a] - exact[*a].floor(), exact[*b] - exact[*b].floor());
        fb.partial_cmp(&fa).unwrap_or(std::cmp::Ordering::Equal)
    });
    for i in order.iter().cycle().take(n * 2) {
        if left == 0 {
            break;
        }
        out[*i] += 1;
        left -= 1;
    }
    // A child left with nothing takes a cell from the largest, while that one keeps more than one.
    if usize::from(total) >= n {
        for i in 0..n {
            if out[i] == 0 {
                if let Some(j) = (0..n).max_by_key(|j| out[*j]).filter(|j| out[*j] > 1) {
                    out[j] -= 1;
                    out[i] += 1;
                }
            }
        }
    }
    out
}

fn place_node(node: &Node, area: Rect, out: &mut Placement) {
    let split_bar = |area: Rect| {
        (
            Rect {
                height: area.height.min(1),
                ..area
            },
            Rect {
                y: area.y.saturating_add(area.height.min(1)),
                height: area.height.saturating_sub(1),
                ..area
            },
        )
    };
    match node {
        Node::Pane(p) => {
            let (bar, body) = split_bar(area);
            out.panes.push(Placed {
                id: p.id.clone(),
                bar,
                body,
                tabs: None,
            });
        }
        Node::Tabs { active, children } => {
            let (bar, body) = split_bar(area);
            if let Some(front) = children.get(*active) {
                out.panes.push(Placed {
                    id: front.id.clone(),
                    bar,
                    body,
                    tabs: Some(children.iter().map(|c| c.id.clone()).collect()),
                });
            }
        }
        Node::Split {
            direction,
            ratios,
            children,
        } => match direction {
            Direction::Row => {
                let gaps = u16::try_from(children.len().saturating_sub(1)).unwrap_or(u16::MAX);
                let widths = shares(area.width.saturating_sub(gaps), ratios);
                let mut x = area.x;
                for (i, (c, w)) in children.iter().zip(widths).enumerate() {
                    if i > 0 {
                        out.dividers.push(Rect {
                            x,
                            width: 1,
                            ..area
                        });
                        x = x.saturating_add(1);
                    }
                    place_node(
                        c,
                        Rect {
                            x,
                            width: w,
                            ..area
                        },
                        out,
                    );
                    x = x.saturating_add(w);
                }
            }
            Direction::Column => {
                let heights = shares(area.height, ratios);
                let mut y = area.y;
                for (c, h) in children.iter().zip(heights) {
                    place_node(
                        c,
                        Rect {
                            y,
                            height: h,
                            ..area
                        },
                        out,
                    );
                    y = y.saturating_add(h);
                }
            }
        },
    }
}

/// Where each pane on screen goes in `area`. The one function both the drawing and the stream plan read, so what subscribes is
/// exactly what is drawn.
pub fn place(ws: &Workspace, area: Rect) -> Placement {
    let mut p = Placement::default();
    place_node(&display_root(ws, false), area, &mut p);
    let fits = p
        .panes
        .iter()
        .all(|x| x.body.width >= MIN_PANE_COLS && x.bar.height + x.body.height >= MIN_PANE_ROWS);
    if fits {
        return p;
    }
    let mut narrow = Placement {
        narrow: true,
        ..Placement::default()
    };
    place_node(&display_root(ws, true), area, &mut narrow);
    narrow
}

/// What this client does with a panel id.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Draws {
    /// The bound agent's terminal.
    Terminal,
    /// The agent's own view: its terminal, or its conversation for a chat agent.
    Agent,
    /// What needs you.
    Approvals,
    /// The agent list.
    Fleet,
    /// M8.9: the team chat, newest first (`crate::traffic`).
    Messages,
    /// M8.9: tokens, context and plan limits (`crate::usage`).
    Usage,
    /// M8.9: every project's board, read-only (`b` in the agent list gives a task).
    Tasks,
    /// M8.9: the files the pane's agent changed, with their counts (`r` in the agent list shows the whole diff).
    Changes,
    /// M8.9: the pane's chat agent's conversation, read-only here (the pane with the keyboard is where one writes).
    Conversation,
    /// M8.9: the pane's agent's top folder, folders first, the ones holding changes marked (`o` in the agent list browses it).
    Files,
    /// M8.9: the same folder as the file manager's list: each entry's size, and how many folders and files it holds.
    Manager,
    /// M8.9: the map as a tree: the hub, its machines, their agents and helpers, and who wrote to whom lately (ADR-0129).
    Map,
    /// A pane showing nothing yet.
    Empty,
    /// A panel of the window this client does not draw: its name (a Fluent key) and "open in the window".
    Elsewhere(&'static str),
    /// A panel id nobody here knows (a newer client's, or a plugin's): its id and "open in the window".
    Unknown,
}

pub fn draws(panel: &str) -> Draws {
    match panel {
        "terminal" => Draws::Terminal,
        "agent" => Draws::Agent,
        "approvals" => Draws::Approvals,
        "fleet" => Draws::Fleet,
        "empty" => Draws::Empty,
        "conversation" => Draws::Conversation,
        "changes" => Draws::Changes,
        "files" => Draws::Files,
        "manager" => Draws::Manager,
        "tasks" => Draws::Tasks,
        "messages" => Draws::Messages,
        "usage" => Draws::Usage,
        "preview" => Draws::Elsewhere(key!("tui-layout-panel-preview")),
        "map" => Draws::Map,
        "agent-tasks" => Draws::Elsewhere(key!("tui-layout-panel-agent-tasks")),
        "theme" => Draws::Elsewhere(key!("tui-layout-panel-theme")),
        p if p.starts_with("plugin.") => Draws::Elsewhere(key!("tui-layout-panel-plugin")),
        _ => Draws::Unknown,
    }
}

/// Whether a pane of this panel holds a terminal stream.
pub fn streams(panel: &str) -> bool {
    matches!(draws(panel), Draws::Terminal | Draws::Agent)
}

/// What a frame of panes reads: the agents' rows, the screens it has, and the styles of the window.
pub struct Tiles<'a> {
    pub rows: &'a [crate::app::Row],
    /// The screens of the agents on screen, by agent id (the focused pane's is drawn by the app itself).
    pub terminals: &'a [(&'a str, &'a dyn agora_vt::Terminal)],
    pub bindings: &'a Bindings,
    pub focus: Option<&'a str>,
    /// The pane in focus has the keyboard (its bar is in the accent); otherwise it is only marked.
    pub keyboard: bool,
    pub zoomed: bool,
    /// M8.9: what the panels that read the snapshot draw; `None` before the first snapshot.
    pub panels: Option<&'a crate::panels::Panels>,
    pub t: Text<'a>,
}

/// The styles a pane is drawn with.
#[derive(Clone, Copy)]
pub struct PaneStyles {
    pub strong: Style,
    pub dim: Style,
    pub chosen: Style,
    pub attention: Style,
    pub line: Style,
    pub divider: &'static str,
    /// A theme is in use: the bar in focus is in its accent, and a "!" there is drawn apart in `attention` (the floor, audit F1804).
    pub themed: bool,
}

/// A pane's name in its bar or tab: the agent's label, or the panel's name.
pub fn pane_title(p: &Pane, tiles: &Tiles<'_>) -> String {
    let t = tiles.t;
    let agent = agent_of(p, tiles.bindings);
    let label = |id: &str| {
        tiles
            .rows
            .iter()
            .find(|r| !r.header && r.id == id)
            .map_or_else(
                || id.split_once('/').map_or(id, |(_, l)| l).to_string(),
                |r| r.label.trim().to_string(),
            )
    };
    match (draws(&p.panel), p.follow()) {
        (Draws::Agent | Draws::Terminal, Some(f)) => {
            let what = t(
                if f == Follow::Attention {
                    key!("tui-layout-follows-attention")
                } else {
                    key!("tui-layout-follows-selection")
                },
                &[],
            );
            match agent {
                Some(a) => format!("{what}: {}", label(a)),
                None => what,
            }
        }
        (Draws::Agent | Draws::Terminal, None) => match agent {
            Some(a) => label(a),
            None => t(key!("tui-layout-panel-empty"), &[]),
        },
        (Draws::Approvals, _) => t(key!("tui-layout-panel-approvals"), &[]),
        (Draws::Fleet, _) => t(key!("tui-layout-panel-fleet"), &[]),
        (Draws::Messages, _) => t(key!("tui-layout-panel-messages"), &[]),
        (Draws::Map, _) => t(key!("tui-layout-panel-map"), &[]),
        (Draws::Usage, _) => t(key!("tui-layout-panel-usage"), &[]),
        (Draws::Tasks, _) => t(key!("tui-layout-panel-tasks"), &[]),
        (which @ (Draws::Changes | Draws::Conversation | Draws::Files | Draws::Manager), _) => {
            let name = t(
                match which {
                    Draws::Changes => key!("tui-layout-panel-changes"),
                    Draws::Files => key!("tui-layout-panel-files"),
                    Draws::Manager => key!("tui-layout-panel-manager"),
                    _ => key!("tui-layout-panel-conversation"),
                },
                &[],
            );
            match agent {
                Some(a) => format!("{name}: {}", label(a)),
                None => name,
            }
        }
        (Draws::Empty, _) => t(key!("tui-layout-panel-empty"), &[]),
        (Draws::Elsewhere(name), _) => t(name, &[]),
        (Draws::Unknown, _) => crate::render::plain(&p.panel).replace('\n', " "),
    }
}

fn needs_you(p: &Pane, tiles: &Tiles<'_>) -> bool {
    agent_of(p, tiles.bindings).is_some_and(|a| tiles.rows.iter().any(|r| r.id == a && r.needs_you))
}

/// Text cut to `width` display columns.
fn cut(s: &str, width: usize) -> String {
    if Span::raw(s).width() <= width {
        return s.to_string();
    }
    if width == 0 {
        return String::new();
    }
    let mut out = String::new();
    for c in s.chars() {
        let mut b = [0u8; 4];
        if Span::raw(out.as_str()).width() + Span::raw(&*c.encode_utf8(&mut b)).width() + 1 > width
        {
            break;
        }
        out.push(c);
    }
    out.push('…');
    out
}

/// The names in a pane's bar, as drawn: each tab (or the pane alone) with the text it takes, cut to the bar's width.
pub fn bar_items(placed: &Placed, panes: &[&Pane], tiles: &Tiles<'_>) -> Vec<(String, String)> {
    let find = |id: &str| panes.iter().copied().find(|p| p.id == id);
    let names: Vec<&Pane> = match &placed.tabs {
        Some(ids) => ids.iter().filter_map(|id| find(id)).collect(),
        None => find(&placed.id).into_iter().collect(),
    };
    let width = usize::from(placed.bar.width);
    let mut used = 0usize;
    let mut out = Vec::new();
    for (i, p) in names.iter().enumerate() {
        let room = width.saturating_sub(used);
        if room == 0 {
            break;
        }
        let mark = if needs_you(p, tiles) { "! " } else { "" };
        let number = if placed.tabs.is_some() {
            format!("{}:", i + 1)
        } else {
            String::new()
        };
        let lead = if i == 0 { " " } else { "" };
        let text = cut(
            &format!("{lead}{mark}{number}{} ", pane_title(p, tiles)),
            room,
        );
        used += Span::raw(text.as_str()).width();
        out.push((p.id.clone(), text));
    }
    out
}

/// The pane whose tab (or own name) is at column `col` of a bar.
pub fn bar_item_at(
    placed: &Placed,
    panes: &[&Pane],
    tiles: &Tiles<'_>,
    col: u16,
) -> Option<String> {
    let mut x = placed.bar.x;
    for (id, text) in bar_items(placed, panes, tiles) {
        let w = u16::try_from(Span::raw(text.as_str()).width()).unwrap_or(u16::MAX);
        if col >= x && col < x.saturating_add(w) {
            return Some(id);
        }
        x = x.saturating_add(w);
    }
    None
}

/// Draws the bars and the bodies that are not the focused agent's live view (the app draws that one, with its selection, scroll and
/// cursor), and the lines between panes.
pub fn draw(
    buf: &mut Buffer,
    placement: &Placement,
    panes: &[&Pane],
    tiles: &Tiles<'_>,
    st: PaneStyles,
    focus_body: &mut dyn FnMut(&mut Buffer, &Pane, Rect),
    terminal: &mut dyn FnMut(&mut Buffer, &dyn agora_vt::Terminal, Rect),
) {
    let t = tiles.t;
    let find = |id: &str| panes.iter().copied().find(|p| p.id == id);
    for d in &placement.dividers {
        for y in d.y..d.bottom() {
            if let Some(cell) = buf.cell_mut(Position { x: d.x, y }) {
                cell.set_symbol(st.divider).set_style(st.line);
            }
        }
    }
    for placed in &placement.panes {
        let Some(pane) = find(&placed.id) else {
            continue;
        };
        let focused = tiles.focus == Some(placed.id.as_str());
        // The bar: the tabs of its group, or the pane's own name; the pane in focus is in the accent while it has the keyboard.
        let bar_style = if focused && tiles.keyboard {
            st.chosen
        } else if focused {
            st.strong
        } else {
            st.dim
        };
        buf.set_style(placed.bar, bar_style);
        let width = usize::from(placed.bar.width);
        let mut spans: Vec<Span<'_>> = Vec::new();
        let mut used = 0usize;
        for (id, text) in bar_items(placed, panes, tiles) {
            let Some(p) = find(&id) else { continue };
            let front = p.id == placed.id;
            let waits = needs_you(p, tiles);
            used += Span::raw(text.as_str()).width();
            let in_accent = front && focused && tiles.keyboard;
            let style = if waits && !in_accent {
                st.attention
            } else if front && placed.tabs.is_some() {
                bar_style.patch(st.strong)
            } else {
                bar_style
            };
            // The floor (ADR-0113 decision 3, audit F1804): in the theme's accent, the "!" keeps the "needs you" style on the
            // terminal's own background. Without a theme the bar in focus is inverted with its mark, as the tab bar's is.
            match text.find("! ").filter(|_| waits && in_accent && st.themed) {
                Some(at) => {
                    let (head, rest) = text.split_at(at);
                    let (mark, tail) = rest.split_at(2);
                    spans.push(Span::styled(head.to_string(), style));
                    spans.push(Span::styled(mark.to_string(), st.attention));
                    spans.push(Span::styled(tail.to_string(), style));
                }
                None => spans.push(Span::styled(text, style)),
            }
        }
        if focused && tiles.zoomed {
            let note = format!(" {} ", t(key!("tui-layout-maximized"), &[]));
            if used + Span::raw(note.as_str()).width() <= width {
                spans.push(Span::styled(note, bar_style));
            }
        }
        Line::from(spans).render(placed.bar, buf);
        // The body.
        let body = placed.body;
        if body.is_empty() {
            continue;
        }
        let say = |buf: &mut Buffer, text: String, style: Style| {
            Paragraph::new(text)
                .style(style)
                .wrap(Wrap { trim: true })
                .render(body, buf);
        };
        match draws(&pane.panel) {
            Draws::Agent | Draws::Terminal => {
                let agent = agent_of(pane, tiles.bindings);
                if focused && agent.is_some() {
                    focus_body(buf, pane, body);
                    continue;
                }
                let row = agent.and_then(|a| tiles.rows.iter().find(|r| !r.header && r.id == a));
                match (agent, row) {
                    (None, _) => say(
                        buf,
                        t(
                            match pane.follow() {
                                Some(Follow::Attention) => key!("tui-layout-nothing-waiting"),
                                Some(Follow::Selection) => key!("tui-layout-nothing-selected"),
                                None => key!("tui-layout-empty-hint"),
                            },
                            &[],
                        ),
                        st.dim,
                    ),
                    (Some(a), _) => match tiles.terminals.iter().find(|(id, _)| *id == a) {
                        Some((_, term)) => terminal(buf, *term, body),
                        None if row.is_some_and(|r| !r.terminal) => {
                            match conversation(tiles, a)
                                .filter(|_| draws(&pane.panel) == Draws::Agent)
                            {
                                Some(entries) => {
                                    let label = row.map_or(a, |r| r.label.trim());
                                    conversation_lines(buf, entries, label, body, t);
                                }
                                None => say(
                                    buf,
                                    t(
                                        if draws(&pane.panel) == Draws::Agent {
                                            key!("tui-layout-chat-focus")
                                        } else {
                                            key!("tui-layout-no-terminal")
                                        },
                                        &[],
                                    ),
                                    st.dim,
                                ),
                            }
                        }
                        None => say(buf, t(key!("tui-app-no-screen"), &[]), st.dim),
                    },
                }
            }
            Draws::Approvals => {
                let waiting: Vec<&crate::app::Row> = tiles
                    .rows
                    .iter()
                    .filter(|r| !r.header && (r.needs_you || r.request))
                    .collect();
                if waiting.is_empty() {
                    say(buf, t(key!("tui-layout-approvals-none"), &[]), st.dim);
                    continue;
                }
                let lines: Vec<Line<'_>> = waiting
                    .iter()
                    .take(usize::from(body.height))
                    .map(|r| {
                        // Reserve space for the name even when the translated state fills the pane.
                        let room = usize::from(body.width).saturating_sub(4);
                        let full_state = Span::raw(r.state.as_str()).width();
                        let name_room = room.saturating_sub(full_state).max((room / 2).min(6));
                        let name = Span::raw(cut(r.label.trim(), name_room));
                        let state = cut(&r.state, room.saturating_sub(name.width()));
                        Line::from(vec![
                            Span::styled("! ", st.attention),
                            name,
                            Span::raw("  "),
                            Span::styled(state, st.attention),
                        ])
                    })
                    .collect();
                Paragraph::new(lines).render(body, buf);
            }
            Draws::Fleet => {
                let lines: Vec<Line<'_>> = tiles
                    .rows
                    .iter()
                    .take(usize::from(body.height))
                    .map(|r| {
                        if r.header {
                            Line::styled(
                                cut(&r.label, usize::from(body.width)),
                                if r.group { st.dim } else { st.strong },
                            )
                        } else {
                            let mark = if r.needs_you { "! " } else { "  " };
                            Line::from(vec![
                                Span::styled(
                                    mark,
                                    if r.needs_you {
                                        st.attention
                                    } else {
                                        Style::default()
                                    },
                                ),
                                Span::raw(cut(r.label.trim(), usize::from(body.width) / 2)),
                                Span::raw("  "),
                                Span::styled(
                                    r.state.clone(),
                                    if r.needs_you { st.attention } else { st.dim },
                                ),
                            ])
                        }
                    })
                    .collect();
                if lines.is_empty() {
                    say(buf, t(key!("tui-app-tree-empty"), &[]), st.dim);
                } else {
                    Paragraph::new(lines).render(body, buf);
                }
            }
            Draws::Messages => {
                let mut lines = tiles
                    .panels
                    .and_then(|p| p.traffic.as_ref())
                    .map(|tr| team_chat(tr, body.width, t, &st))
                    .unwrap_or_default();
                let empty = lines.is_empty();
                if empty {
                    lines.push(Line::styled(t(key!("tui-messages-none"), &[]), st.dim));
                }
                if tiles.panels.is_some_and(|p| p.message_everyone) {
                    lines.insert(
                        0,
                        Line::styled(t(key!("tui-everyone-open"), &[]), st.strong),
                    );
                }
                let mut paragraph = Paragraph::new(lines);
                if empty {
                    paragraph = paragraph.wrap(Wrap { trim: true });
                }
                paragraph.render(body, buf);
            }
            Draws::Map => {
                let lines = tiles
                    .panels
                    .and_then(|p| p.traffic.as_ref())
                    .map(|tr| map(tr, body.width, t, &st))
                    .unwrap_or_default();
                if lines.is_empty() {
                    say(buf, t(key!("tui-app-tree-empty"), &[]), st.dim);
                } else {
                    Paragraph::new(lines).render(body, buf);
                }
            }
            Draws::Usage => match tiles
                .panels
                .and_then(|p| p.usage.as_ref())
                .filter(|u| !u.is_empty())
            {
                Some(u) => Paragraph::new(usage(u, body.width, t, &st)).render(body, buf),
                None => say(buf, t(key!("tui-usage-none"), &[]), st.dim),
            },
            Draws::Tasks => match tiles
                .panels
                .and_then(|p| p.tasks.as_deref().map(|boards| (boards, p.tasks_partial)))
                .filter(|(boards, partial)| !boards.is_empty() || *partial)
            {
                Some((boards, partial)) => {
                    Paragraph::new(tasks(boards, partial, body.width, t, &st)).render(body, buf);
                }
                None => say(buf, t(key!("tui-tasks-none"), &[]), st.dim),
            },
            Draws::Conversation => {
                let agent = agent_of(pane, tiles.bindings);
                let row = agent.and_then(|a| tiles.rows.iter().find(|r| !r.header && r.id == a));
                match (agent, agent.and_then(|a| conversation(tiles, a))) {
                    (None, _) => say(buf, t(key!("tui-layout-empty-hint"), &[]), st.dim),
                    (Some(_), None) if row.is_some_and(|r| r.terminal) => say(
                        buf,
                        t(key!("tui-layout-conversation-terminal"), &[]),
                        st.dim,
                    ),
                    (Some(_), None) => say(buf, t(key!("tui-app-no-screen"), &[]), st.dim),
                    (Some(a), Some(entries)) => {
                        let label = row.map_or(a, |r| r.label.trim());
                        conversation_lines(buf, entries, label, body, t);
                    }
                }
            }
            Draws::Changes => {
                use crate::panels::Changes;
                let agent = agent_of(pane, tiles.bindings);
                let got = agent.and_then(|a| {
                    tiles
                        .panels
                        .and_then(|p| p.changes.iter().find(|(id, _)| id == a))
                        .map(|(_, c)| c)
                });
                match (agent, got) {
                    (None, _) => say(buf, t(key!("tui-layout-empty-hint"), &[]), st.dim),
                    (Some(_), None | Some(Changes::Asking)) => {
                        say(buf, t(key!("tui-changes-asking"), &[]), st.dim)
                    }
                    (Some(_), Some(Changes::Nowhere)) => {
                        say(buf, t(key!("tui-review-nowhere"), &[]), st.dim)
                    }
                    (Some(_), Some(Changes::Failed(code))) => say(
                        buf,
                        t(
                            key!("tui-review-failed"),
                            &[("code", Arg::Str(code.clone()))],
                        ),
                        st.dim,
                    ),
                    (Some(_), Some(Changes::Files(files))) if files.is_empty() => {
                        say(buf, t(key!("tui-review-none"), &[]), st.dim)
                    }
                    (Some(_), Some(Changes::Files(files))) => {
                        Paragraph::new(changes(files, body.width, t, &st)).render(body, buf)
                    }
                }
            }
            which @ (Draws::Files | Draws::Manager) => {
                use crate::panels::Listing;
                let agent = agent_of(pane, tiles.bindings);
                let got = agent.and_then(|a| {
                    tiles
                        .panels
                        .and_then(|p| p.listings.iter().find(|(id, _)| id == a))
                        .map(|(_, l)| l)
                });
                match (agent, got) {
                    (None, _) => say(buf, t(key!("tui-layout-empty-hint"), &[]), st.dim),
                    (Some(_), None | Some(Listing::Asking)) => {
                        say(buf, t(key!("tui-panel-files-asking"), &[]), st.dim)
                    }
                    (Some(_), Some(Listing::Nowhere)) => {
                        say(buf, t(key!("tui-panel-files-nowhere"), &[]), st.dim)
                    }
                    (Some(_), Some(Listing::Failed(code))) => say(
                        buf,
                        t(
                            key!("tui-files-failed"),
                            &[("code", Arg::Str(code.clone()))],
                        ),
                        st.dim,
                    ),
                    (Some(_), Some(Listing::Entries { entries, changed })) => {
                        let lines = if which == Draws::Files {
                            folder(entries, changed, body.width, t, &st)
                        } else {
                            manager(entries, changed, body.width, t, &st)
                        };
                        Paragraph::new(lines).render(body, buf);
                    }
                }
            }
            Draws::Empty => say(buf, t(key!("tui-layout-empty-hint"), &[]), st.dim),
            Draws::Elsewhere(name) => say(
                buf,
                t(
                    key!("tui-layout-elsewhere"),
                    &[("panel", Arg::Str(t(name, &[])))],
                ),
                st.dim,
            ),
            Draws::Unknown => say(
                buf,
                t(
                    key!("tui-layout-unknown"),
                    &[("panel", Arg::Str(pane.panel.clone()))],
                ),
                st.dim,
            ),
        }
    }
}

/// How long ago `then_ms` was, at `now_ms`, in words.
fn ago(now_ms: u64, then_ms: u64, t: Text<'_>) -> String {
    let s = now_ms.saturating_sub(then_ms) / 1000;
    let (unit, n) = match s {
        0..=59 => ("s", s),
        60..=3599 => ("min", s / 60),
        3600..=86_399 => ("h", s / 3600),
        _ => ("d", s / 86_400),
    };
    t(
        key!("tui-ago"),
        &[
            ("unit", Arg::Str(unit.into())),
            ("n", Arg::Num(i64::try_from(n).unwrap_or(i64::MAX))),
        ],
    )
}

/// The team chat: the newest message first, each as who wrote to whom and how long ago, then its text cut to two lines (as the web
/// window's rows). Agent text is drawn as plain text only.
fn team_chat(
    tr: &crate::traffic::Traffic,
    width: u16,
    t: Text<'_>,
    st: &PaneStyles,
) -> Vec<Line<'static>> {
    let width = usize::from(width);
    let mut lines = Vec::new();
    // ADR-0130: the hub's notices sit among the messages by time; each newer than a message comes before it.
    let mut notices = tr.notices.iter().collect::<Vec<_>>();
    notices.sort_by_key(|n| std::cmp::Reverse(n.at_ms));
    let mut notices = notices.into_iter().peekable();
    let notice_lines = |lines: &mut Vec<Line<'static>>, n: &crate::traffic::NoticeRow| {
        // ADR-0169 Amendment B: a flow's message to the person says its flow, then its text (plain, one line) where a task's title goes.
        let head = if let Some(f) = &n.flow {
            format!(
                "» {} · {}",
                t(
                    key!("tui-notice-flow"),
                    &[("flow", Arg::Str(f.name.clone()))]
                ),
                t(key!("tui-notice-flow-to"), &[])
            )
        } else {
            let who = if n.personal {
                t(key!("tui-notice-yours"), &[])
            } else {
                n.channel.clone()
            };
            format!("✓ {who} · {}", t(key!("tui-notice-accepted"), &[]))
        };
        let when = ago(tr.now_ms, n.at_ms, t);
        lines.push(Line::from(vec![
            Span::styled(
                cut(
                    &head,
                    width.saturating_sub(Span::raw(when.as_str()).width() + 2),
                ),
                st.strong,
            ),
            Span::styled(format!("  {when}"), st.dim),
        ]));
        let title = match (&n.flow, &n.title) {
            (Some(f), _) => f.text.clone(),
            (None, Some(title)) if title.is_empty() => t(key!("tui-board-untitled"), &[]),
            (None, Some(title)) => title.clone(),
            (None, None) => t(key!("tui-notice-unseen"), &[]),
        };
        lines.push(Line::raw(format!(
            "  {}",
            cut(&format!("{title} · {}", n.project), width.saturating_sub(2))
        )));
    };
    for m in tr.messages.iter().rev() {
        while let Some(n) = notices.next_if(|n| n.at_ms > m.at_ms) {
            notice_lines(&mut lines, n);
        }
        let to = if m.to.starts_with('#') {
            crate::render::plain(&m.to).replace('\n', " ")
        } else {
            tr.name(&m.to)
        };
        let mut head = t(
            key!("tui-messages-from-to"),
            &[("from", Arg::Str(tr.name(&m.from))), ("to", Arg::Str(to))],
        );
        if m.between_machines() {
            head = format!("{head} · {}", t(key!("tui-messages-between"), &[]));
        }
        if let Some(via) = &m.via {
            head = format!(
                "{head} · {}",
                t(
                    key!("tui-messages-via"),
                    &[(
                        "machine",
                        Arg::Str(crate::render::plain(via).replace('\n', " "))
                    )]
                )
            );
        }
        let when = ago(tr.now_ms, m.at_ms, t);
        lines.push(Line::from(vec![
            Span::styled(
                cut(
                    &head,
                    width.saturating_sub(Span::raw(when.as_str()).width() + 2),
                ),
                st.strong,
            ),
            Span::styled(format!("  {when}"), st.dim),
        ]));
        let text = crate::render::plain(&m.body);
        let mut body: Vec<&str> = text
            .lines()
            .map(str::trim)
            .filter(|l| !l.is_empty())
            .collect();
        let more = body.len() > 2;
        body.truncate(2);
        for (i, l) in body.iter().enumerate() {
            let last = i + 1 == body.len();
            let l = if last && more {
                format!("{l} …")
            } else {
                (*l).to_string()
            };
            lines.push(Line::raw(format!("  {}", cut(&l, width.saturating_sub(2)))));
        }
    }
    for n in notices {
        notice_lines(&mut lines, n);
    }
    lines
}

/// The map as a tree: the hub, its machines (an offline one dim, with when it was last seen), each machine's agents with their helpers
/// under them, and how many of the recent messages each agent wrote or got.
fn map(
    tr: &crate::traffic::Traffic,
    width: u16,
    t: Text<'_>,
    st: &PaneStyles,
) -> Vec<Line<'static>> {
    use crate::traffic::Place;
    let width = usize::from(width);
    tr.map
        .iter()
        .map(|l| {
            let room = width.saturating_sub(Span::raw(l.lead.as_str()).width());
            let lead = Span::styled(l.lead.clone(), st.dim);
            match &l.place {
                Place::Hub { machines, agents } => Line::styled(
                    cut(
                        &t(
                            key!("tui-map-hub"),
                            &[
                                (
                                    "machines",
                                    Arg::Num(i64::try_from(*machines).unwrap_or(i64::MAX)),
                                ),
                                (
                                    "agents",
                                    Arg::Num(i64::try_from(*agents).unwrap_or(i64::MAX)),
                                ),
                            ],
                        ),
                        width,
                    ),
                    st.strong,
                ),
                Place::Machine { online, presence } => {
                    let name = crate::render::plain(&l.name).replace('\n', " ");
                    let text = if *online {
                        format!("● {name}")
                    } else {
                        format!("○ {name}  {presence}")
                    };
                    Line::from(vec![
                        lead,
                        Span::styled(cut(&text, room), if *online { st.strong } else { st.dim }),
                    ])
                }
                Place::Agent {
                    needs_you,
                    running,
                    state,
                    traffic,
                } => {
                    let mark = if *needs_you { "! " } else { "" };
                    let talk = if *traffic > 0 {
                        format!(
                            "  {}",
                            t(
                                key!("tui-map-traffic"),
                                &[(
                                    "count",
                                    Arg::Num(i64::try_from(*traffic).unwrap_or(i64::MAX))
                                )],
                            )
                        )
                    } else {
                        String::new()
                    };
                    let name = crate::render::plain(&l.name).replace('\n', " ");
                    let text = format!("{mark}{name}  {state}{talk}");
                    let style = if *needs_you {
                        st.attention
                    } else if *running {
                        Style::default()
                    } else {
                        st.dim
                    };
                    Line::from(vec![lead, Span::styled(cut(&text, room), style)])
                }
            }
        })
        .collect()
}

/// Every project's board, read-only: the project's name, then its columns as the board shows them (`crate::board::board_lines`), and
/// how to give a task. Task text is drawn as plain text on one line.
fn tasks(
    boards: &[crate::board::Board],
    partial: bool,
    width: u16,
    t: Text<'_>,
    st: &PaneStyles,
) -> Vec<Line<'static>> {
    use crate::board::LineKind;
    let width = usize::from(width);
    let mut lines = Vec::new();
    if partial {
        lines.push(Line::styled(
            cut(&t(key!("tui-board-partial"), &[]), width),
            st.dim,
        ));
    }
    for b in boards {
        lines.push(Line::styled(cut(&b.project, width), st.strong));
        for (kind, text) in crate::board::board_lines(b, t) {
            let style = match kind {
                LineKind::Heading => st.strong,
                LineKind::Card(_) => Style::default(),
                LineKind::Quiet => st.dim,
            };
            lines.push(Line::styled(cut(&format!("  {text}"), width), style));
        }
    }
    lines.push(Line::styled(
        cut(&t(key!("tui-tasks-give"), &[]), width),
        st.dim,
    ));
    lines
}

/// The conversation followed for `agent`, if there is one.
fn conversation<'a>(
    tiles: &'a Tiles<'_>,
    agent: &str,
) -> Option<&'a [agora_protocol::v1::ChatEntry]> {
    tiles
        .panels?
        .conversations
        .iter()
        .find(|(id, _)| id == agent)
        .map(|(_, e)| e.as_slice())
}

/// A chat agent's conversation drawn in a pane that has not the keyboard: its last lines that fit, and the hint to move there.
fn conversation_lines(
    buf: &mut Buffer,
    entries: &[agora_protocol::v1::ChatEntry],
    label: &str,
    body: Rect,
    t: Text<'_>,
) {
    let view = crate::chat::View {
        rich: crate::chat::is_rich(entries, &[]),
        ..Default::default()
    };
    let lines: Vec<Line<'_>> = crate::render::render_chat_elsewhere(
        entries,
        label,
        (usize::from(body.width), usize::from(body.height)),
        t,
        view,
    )
    .into_iter()
    .map(|l| Line::raw(cut(&l, usize::from(body.width))))
    .collect();
    Paragraph::new(lines).render(body, buf);
}

/// The Changes panel: how many files changed, then each with its lines added and removed (a secret file's content is never shown,
/// only its counts), and how to see the whole diff.
fn changes(
    files: &[crate::review::FileChange],
    width: u16,
    t: Text<'_>,
    st: &PaneStyles,
) -> Vec<Line<'static>> {
    let width = usize::from(width);
    let mut lines = vec![Line::styled(
        cut(
            &t(key!("tui-review-files"), &[("count", num(files.len()))]),
            width,
        ),
        st.strong,
    )];
    for f in files {
        let counts = if f.unread {
            String::new()
        } else {
            format!("+{} -{}", f.added, f.removed)
        };
        let note = if f.unread {
            t(key!("tui-changes-unread"), &[])
        } else if f.hidden {
            format!("  {}", t(key!("tui-changes-hidden"), &[]))
        } else {
            String::new()
        };
        let room = width.saturating_sub(
            Span::raw(counts.as_str()).width() + Span::raw(note.as_str()).width() + 4,
        );
        lines.push(Line::from(vec![
            Span::raw(format!("  {}  ", cut(&f.path, room))),
            Span::styled(counts, st.dim),
            Span::styled(note, st.dim),
        ]));
    }
    lines.push(Line::styled(
        cut(&t(key!("tui-changes-whole"), &[]), width),
        st.dim,
    ));
    lines
}

/// The Files panel: the top folder's entries, folders first with a trailing `/`, each holding or being a changed file marked, a secret
/// file marked private (ADR-0080), then how to browse it.
fn folder(
    entries: &[agora_protocol::v1::FileEntry],
    changed: &[String],
    width: u16,
    t: Text<'_>,
    st: &PaneStyles,
) -> Vec<Line<'static>> {
    let width = usize::from(width);
    let mut lines: Vec<Line<'static>> = Vec::new();
    if entries.is_empty() {
        lines.push(Line::styled(
            cut(&t(key!("tui-files-empty"), &[]), width),
            st.dim,
        ));
    }
    let changed_mark = t(key!("tui-panel-files-changed"), &[]);
    let private = t(key!("tui-files-private"), &[]);
    for e in entries {
        let name = crate::render::plain(&e.name);
        let name = if e.is_dir { format!("{name}/") } else { name };
        let mut note = Vec::new();
        if changed.contains(&e.name) {
            note.push(changed_mark.as_str());
        }
        if e.secret && !e.is_dir {
            note.push(private.as_str());
        }
        let note = if note.is_empty() {
            String::new()
        } else {
            format!("  {}", note.join(" · "))
        };
        let room = width.saturating_sub(Span::raw(note.as_str()).width() + 2);
        lines.push(Line::from(vec![
            Span::styled(
                format!("  {}", cut(&name, room)),
                if e.is_dir {
                    st.strong
                } else {
                    Style::default()
                },
            ),
            Span::styled(note, st.dim),
        ]));
    }
    lines.push(Line::styled(
        cut(&t(key!("tui-panel-files-open"), &[]), width),
        st.dim,
    ));
    lines
}

/// The File manager panel: a heading, each entry with its size on the right (a folder none, a secret file "private"), the changed ones
/// marked, then how many folders and files and their size, and how to browse it.
fn manager(
    entries: &[agora_protocol::v1::FileEntry],
    changed: &[String],
    width: u16,
    t: Text<'_>,
    st: &PaneStyles,
) -> Vec<Line<'static>> {
    let width = usize::from(width);
    let row = |left: String, right: String, style: Style, right_style: Style| {
        let right_w = Span::raw(right.as_str()).width();
        let left = cut(&left, width.saturating_sub(right_w + 1));
        let gap = width
            .saturating_sub(Span::raw(left.as_str()).width() + right_w)
            .max(1);
        Line::from(vec![
            Span::styled(left, style),
            Span::raw(" ".repeat(gap)),
            Span::styled(right, right_style),
        ])
    };
    let mut lines = vec![row(
        t(key!("tui-manager-name"), &[]),
        t(key!("tui-manager-size"), &[]),
        st.strong,
        st.strong,
    )];
    if entries.is_empty() {
        lines.push(Line::styled(
            cut(&t(key!("tui-files-empty"), &[]), width),
            st.dim,
        ));
    }
    let private = t(key!("tui-files-private"), &[]);
    for e in entries {
        let mark = if changed.contains(&e.name) {
            "* "
        } else {
            "  "
        };
        let name = crate::render::plain(&e.name);
        let name = if e.is_dir {
            format!("{mark}{name}/")
        } else {
            format!("{mark}{name}")
        };
        let right = if e.is_dir {
            String::new()
        } else if e.secret {
            private.clone()
        } else {
            crate::files::size(e.size_bytes)
        };
        lines.push(row(
            name,
            right,
            if e.is_dir {
                st.strong
            } else {
                Style::default()
            },
            st.dim,
        ));
    }
    let folders = entries.iter().filter(|e| e.is_dir).count();
    let files: Vec<_> = entries.iter().filter(|e| !e.is_dir).collect();
    let bytes = files
        .iter()
        .filter(|e| !e.secret)
        .fold(0u64, |n, e| n.saturating_add(e.size_bytes));
    lines.push(Line::styled(
        cut(
            &t(
                key!("tui-manager-count"),
                &[
                    ("folders", num(folders)),
                    ("files", num(files.len())),
                    ("size", Arg::Str(crate::files::size(bytes))),
                ],
            ),
            width,
        ),
        st.dim,
    ));
    if !changed.is_empty() {
        lines.push(Line::styled(
            cut(&t(key!("tui-manager-changed"), &[]), width),
            st.dim,
        ));
    }
    lines.push(Line::styled(
        cut(&t(key!("tui-panel-files-open"), &[]), width),
        st.dim,
    ));
    lines
}

fn num(n: impl TryInto<i64>) -> Arg {
    Arg::Num(n.try_into().unwrap_or(i64::MAX))
}

/// "1 h 20 min", "3 d 4 h": the time until a reset, never seconds (the web's `untilText`).
pub(crate) fn until(ms: u64, t: Text<'_>) -> String {
    let min = ms.div_ceil(60_000).max(1);
    if min >= 2880 {
        t(
            key!("tui-quota-span-days"),
            &[("days", num(min / 1440)), ("hours", num((min % 1440) / 60))],
        )
    } else if min < 60 {
        t(key!("tui-quota-span-minutes"), &[("minutes", num(min))])
    } else {
        t(
            key!("tui-quota-span-hours"),
            &[("hours", num(min / 60)), ("minutes", num(min % 60))],
        )
    }
}

/// A window's name from its length: "Five hours", "Seven days", "45 minutes".
pub(crate) fn window_name(window: &str, t: Text<'_>) -> String {
    match (window, crate::usage::window_minutes(window)) {
        ("five_hour", _) => t(key!("tui-quota-window-five-hour"), &[]),
        ("seven_day", _) => t(key!("tui-quota-window-seven-day"), &[]),
        (_, Some(minutes)) => t(
            key!("tui-quota-window-minutes"),
            &[("minutes", num(minutes))],
        ),
        (w, None) => crate::render::plain(w).replace('\n', " "),
    }
}

/// A ten-cell meter of a percentage.
fn meter(pct: u32) -> String {
    let full = usize::try_from(pct.min(100).div_ceil(10)).unwrap_or(10);
    format!("{}{}", "■".repeat(full), "□".repeat(10 - full))
}

/// The Usage panel: the totals, the machines (when more than one), each project's agents heaviest first with their context, and the
/// plan limits each tool reported (fresh, out of date, or reset with no new reading), as the web window's. No money anywhere.
fn usage(u: &crate::usage::Usage, width: u16, t: Text<'_>, st: &PaneStyles) -> Vec<Line<'static>> {
    use crate::usage::{short, LimitState, CRITICAL_PERCENT, WARN_PERCENT};
    let width = usize::from(width);
    let mut lines = vec![Line::styled(
        cut(
            &t(
                key!("tui-usage-totals"),
                &[
                    ("tokens", Arg::Str(short(u.total_tokens))),
                    ("agents", num(u.agents)),
                ],
            ),
            width,
        ),
        st.strong,
    )];
    let heading = |lines: &mut Vec<Line<'static>>, id: &'static str| {
        lines.push(Line::raw(""));
        lines.push(Line::styled(cut(&t(id, &[]), width), st.strong));
    };
    if u.by_machine.len() > 1 {
        heading(&mut lines, key!("tui-usage-by-machine"));
        for m in &u.by_machine {
            lines.push(Line::raw(cut(
                &format!(
                    "  {}  {}",
                    m.machine,
                    t(
                        key!("tui-usage-machine"),
                        &[
                            ("tokens", Arg::Str(short(m.tokens))),
                            ("agents", num(m.agents))
                        ]
                    )
                ),
                width,
            )));
        }
    }
    if u.total_tokens > 0
        || u.by_project
            .iter()
            .any(|g| g.agents.iter().any(|a| a.context_pct.is_some()))
    {
        heading(&mut lines, key!("tui-usage-by-project"));
        for g in &u.by_project {
            lines.push(Line::from(vec![
                Span::raw(cut(&format!("  {}", g.project), width / 2)),
                Span::styled(cut(&format!("  {}", g.machine), width / 2), st.dim),
            ]));
            for a in &g.agents {
                let tokens = if a.tokens > 0 {
                    short(a.tokens)
                } else {
                    "—".into()
                };
                let context = a
                    .context_pct
                    .map(|p| {
                        format!(
                            "  {} {}",
                            meter(p),
                            t(key!("tui-usage-context"), &[("percent", num(p))])
                        )
                    })
                    .unwrap_or_default();
                let name = crate::render::plain(&a.name).replace('\n', " ");
                lines.push(Line::styled(
                    cut(&format!("    {name}  {tokens}{context}"), width),
                    if a.running { Style::default() } else { st.dim },
                ));
            }
        }
    }
    if !u.limits.is_empty() || !u.unknown.is_empty() {
        heading(&mut lines, key!("tui-usage-limits"));
        for tool in &u.limits {
            // ADR-0156 Amendment A: machines whose readings agree are one card, the other machines one card each.
            let mut cards: Vec<(String, Vec<crate::usage::Bar>, bool)> = Vec::new();
            for (i, (machine, bars)) in tool.machines.iter().enumerate() {
                match tool.folds.iter().find(|f| f.contains(&i)) {
                    Some(f) if f[0] == i => {
                        let names: Vec<&str> =
                            f.iter().map(|&m| tool.machines[m].0.as_str()).collect();
                        cards.push((
                            names.join(", "),
                            crate::usage::merged_bars(&tool.machines, f),
                            true,
                        ));
                    }
                    Some(_) => {}
                    None => cards.push((machine.clone(), bars.clone(), false)),
                }
            }
            for (machine, bars, folded) in &cards {
                lines.push(Line::raw(cut(
                    &format!(
                        "  {} · {machine}",
                        crate::render::plain(&tool.tool).replace('\n', " ")
                    ),
                    width,
                )));
                if *folded {
                    lines.push(Line::styled(
                        cut(
                            &format!("    {}", t(key!("tui-quota-same-account"), &[])),
                            width,
                        ),
                        st.dim,
                    ));
                }
                for b in bars {
                    let what = window_name(&b.window, t);
                    let (text, style) = match (b.state, b.percent) {
                        (LimitState::Reset, _) | (_, None) => (
                            format!(
                                "{} · {}",
                                t(key!("tui-quota-reset"), &[]),
                                t(key!("tui-quota-reset-note"), &[])
                            ),
                            st.dim,
                        ),
                        (LimitState::Stale, Some(p)) => (
                            format!("{} {}% · {}", meter(p), p, t(key!("tui-quota-stale"), &[])),
                            st.dim,
                        ),
                        (LimitState::Fresh, Some(p)) => (
                            format!(
                                "{} {}% · {}",
                                meter(p),
                                p,
                                t(
                                    key!("tui-quota-resets"),
                                    &[(
                                        "time",
                                        Arg::Str(until(b.resets_at_ms.saturating_sub(u.now_ms), t))
                                    )]
                                )
                            ),
                            if p >= CRITICAL_PERCENT {
                                st.attention.patch(st.strong)
                            } else if p >= WARN_PERCENT {
                                st.attention
                            } else {
                                Style::default()
                            },
                        ),
                    };
                    lines.push(Line::styled(
                        cut(&format!("    {what}  {text}"), width),
                        style,
                    ));
                }
            }
        }
        if !u.unknown.is_empty() {
            let kinds: Vec<String> = u
                .unknown
                .iter()
                .map(|k| crate::render::plain(k).replace('\n', " "))
                .collect();
            lines.push(Line::styled(
                cut(
                    &format!(
                        "  {}",
                        t(
                            key!("tui-quota-unknown"),
                            &[("kinds", Arg::Str(kinds.join(", ")))]
                        )
                    ),
                    width,
                ),
                st.dim,
            ));
        }
    }
    lines
}

#[cfg(test)]
mod tests {
    use super::super::engine::{reduce, Action, Preset};
    use super::super::tree::Layout;
    use super::*;

    /// ADR-0169 Amendment B (t-6526): a flow's message to the person says its flow and "to you", then its text as one plain line (an
    /// escape is shown, never applied) with the project, and no "task accepted".
    #[test]
    fn a_flows_message_to_the_person_is_its_flow_and_its_plain_text() {
        let notices = [crate::traffic::Notice {
            notice_id: "f1".into(),
            project_id: "p".into(),
            task_id: "t1".into(),
            channel: String::new(),
            personal: true,
            accepted_ms: 1_000,
            created_ms: 1_000,
            flow: Some(crate::traffic::FlowSays {
                name: "triage".into(),
                text: "Look\n  at\x1b[2J it".into(),
            }),
        }];
        let tr = crate::traffic::Traffic::of(
            &agora_protocol::v1::Snapshot::default(),
            &[],
            &|_| String::new(),
            61_000,
            &notices,
        );
        let text = |id: &str, args: &[(&str, Arg)]| {
            let args: Vec<String> = args
                .iter()
                .map(|(k, v)| match v {
                    Arg::Str(s) => format!("{k}={s}"),
                    Arg::Num(n) => format!("{k}={n}"),
                })
                .collect();
            format!("{id}({})", args.join(","))
        };
        let st = PaneStyles {
            strong: Style::default(),
            dim: Style::default(),
            chosen: Style::default(),
            attention: Style::default(),
            line: Style::default(),
            divider: "│",
            themed: false,
        };
        let lines: Vec<String> = team_chat(&tr, 120, &text, &st)
            .iter()
            .map(|l| l.spans.iter().map(|s| s.content.as_ref()).collect())
            .collect();
        let all = lines.join("\n");
        assert!(
            lines[0].starts_with("» tui-notice-flow(flow=triage) · tui-notice-flow-to()"),
            "{all}"
        );
        assert!(lines[1].contains("Look at[2J it · p"), "{all}");
        assert!(!all.contains('\x1b'), "{all}");
        assert!(!all.contains("tui-notice-accepted"), "{all}");
    }

    fn waiting_rows(cols: u16, locale: &str, session: bool) -> Vec<String> {
        let catalog = agora_i18n::Catalog::for_locale(locale);
        let text = |id: &str, args: &[(&str, Arg)]| catalog.render(id, args).unwrap_or_default();
        let rows = ["Ada", "Bob", "gmktec-ubuntu Ada"].map(|name| crate::app::Row {
            id: format!("m/{name}"),
            label: if session {
                format!("{name} [{}]", text(key!("tui-badge-no-ask-session"), &[]))
            } else {
                name.to_string()
            },
            state: text(key!("tui-state-needs-you"), &[]),
            needs_you: true,
            terminal: true,
            header: false,
            group: false,
            request: false,
            request_always: false,
            approval: String::new(),
            running: true,
        });
        let mut ws = grid(Preset::TwoByOne, 0);
        let pane = super::super::tree::panes_of(&ws.layout.root)[0].id.clone();
        ws = reduce(
            &ws,
            &Action::Bind {
                pane,
                bind: None,
                panel: Some("approvals".into()),
            },
        );
        let area = Rect::new(0, 0, 2 * cols + 1, 8);
        let placement = place(&ws, area);
        let panes = super::super::tree::panes_of(&ws.layout.root);
        let tiles = Tiles {
            rows: &rows,
            terminals: &[],
            bindings: &Bindings::default(),
            focus: None,
            keyboard: false,
            zoomed: false,
            panels: None,
            t: &text,
        };
        let st = PaneStyles {
            strong: Style::default(),
            dim: Style::default(),
            chosen: Style::default(),
            attention: Style::default(),
            line: Style::default(),
            divider: "│",
            themed: false,
        };
        let mut buf = Buffer::empty(area);
        draw(
            &mut buf,
            &placement,
            &panes,
            &tiles,
            st,
            &mut |_, _, _| {},
            &mut |_, _, _| {},
        );
        let body = placement.panes[0].body;
        assert_eq!(body.width, cols);
        (body.y..body.y + 3)
            .map(|y| {
                (body.x..body.right())
                    .map(|x| buf[(x, y)].symbol())
                    .collect::<String>()
                    .trim_end()
                    .to_owned()
            })
            .collect()
    }

    #[test]
    fn narrow_approval_panes_keep_names_before_the_session_warning() {
        for locale in ["en", "tr"] {
            for width in [30, 33] {
                let rows = waiting_rows(width, locale, true);
                assert!(
                    rows[0].starts_with("! Ada [") && rows[1].starts_with("! Bob ["),
                    "{rows:?}"
                );
            }
        }
    }

    #[test]
    fn narrow_approval_panes_keep_the_waiting_agents_names() {
        for locale in ["en", "tr"] {
            for width in [12, 16, 17, 19, 48] {
                let rows = waiting_rows(width, locale, false);
                assert!(
                    rows[0].starts_with("! Ada ") && rows[1].starts_with("! Bob "),
                    "{rows:?}"
                );
                if width == 16 {
                    let state = if locale == "tr" {
                        "Sizi …"
                    } else {
                        "Needs…"
                    };
                    assert_eq!(rows[2], format!("! gmkte…  {state}"));
                }
                assert!(rows[..2].iter().all(|l| l.contains(if locale == "tr" {
                    "Sizi"
                } else {
                    "Need"
                })));
                if width == 48 {
                    assert!(rows[0].ends_with(if locale == "tr" {
                        "Sizi bekliyor"
                    } else {
                        "Needs you"
                    }));
                }
            }
        }
    }

    fn grid(preset: Preset, n: usize) -> Workspace {
        reduce(
            &Workspace::of(Layout::default_layout()),
            &Action::Preset {
                preset,
                agents: (0..n).map(|i| format!("m/agent-{i}")).collect(),
            },
        )
    }

    #[test]
    fn shares_add_up_and_give_every_child_a_cell() {
        assert_eq!(shares(10, &[0.5, 0.5]), [5, 5]);
        assert_eq!(shares(11, &[0.5, 0.5]).iter().sum::<u16>(), 11);
        assert_eq!(shares(10, &[1.0 / 3.0; 3]).iter().sum::<u16>(), 10);
        assert_eq!(shares(3, &[0.98, 0.01, 0.01]), [1, 1, 1]);
        assert_eq!(shares(0, &[0.5, 0.5]), [0, 0]);
        assert!(shares(5, &[]).is_empty());
    }

    #[test]
    fn a_two_by_two_fills_the_area_with_four_panes_and_a_line_between_columns() {
        let ws = grid(Preset::TwoByTwo, 4);
        let area = Rect::new(10, 0, 81, 20);
        let p = place(&ws, area);
        assert!(!p.narrow);
        let rects: Vec<(u16, u16, u16, u16)> = p
            .panes
            .iter()
            .map(|x| (x.bar.x, x.bar.y, x.body.width, x.body.height))
            .collect();
        // Two columns of 40 with a line between them; two rows of 10, each a bar and nine rows.
        assert_eq!(
            rects,
            [
                (10, 0, 40, 9),
                (51, 0, 40, 9),
                (10, 10, 40, 9),
                (51, 10, 40, 9)
            ]
        );
        assert_eq!(p.dividers.len(), 2);
        assert!(p.dividers.iter().all(|d| d.x == 50 && d.width == 1));
    }

    #[test]
    fn a_window_too_small_to_tile_draws_the_panes_as_tabs() {
        let ws = grid(Preset::ThreeByTwo, 6);
        let p = place(&ws, Rect::new(0, 0, 30, 20));
        assert!(p.narrow);
        assert_eq!(p.panes.len(), 1);
        assert_eq!(p.panes[0].tabs.as_ref().map(Vec::len), Some(6));
        assert_eq!(p.panes[0].body, Rect::new(0, 1, 30, 19));
    }

    #[test]
    fn a_tab_group_shows_its_front_tab_under_the_tabs() {
        let ws = grid(Preset::TwoByOne, 3);
        let p = place(&ws, Rect::new(0, 0, 61, 10));
        assert_eq!(p.panes.len(), 2);
        assert_eq!(p.panes[1].tabs.as_ref().map(Vec::len), Some(2));
    }

    #[test]
    fn panels_the_terminal_client_cannot_draw_are_placeholders() {
        for (id, want) in [
            ("terminal", Draws::Terminal),
            ("agent", Draws::Agent),
            ("approvals", Draws::Approvals),
            ("fleet", Draws::Fleet),
            ("messages", Draws::Messages),
            ("map", Draws::Map),
            ("usage", Draws::Usage),
            ("tasks", Draws::Tasks),
            ("changes", Draws::Changes),
            ("conversation", Draws::Conversation),
            ("files", Draws::Files),
            ("manager", Draws::Manager),
            ("empty", Draws::Empty),
            ("machines-map", Draws::Unknown),
        ] {
            assert_eq!(draws(id), want, "{id}");
        }
        for id in ["agent-tasks", "theme", "plugin.x.y"] {
            assert!(matches!(draws(id), Draws::Elsewhere(_)), "{id}");
            assert!(!streams(id));
        }
        assert!(streams("agent") && streams("terminal") && !streams("approvals"));
        assert!(!streams("map") && !streams("messages"));
    }

    #[test]
    fn the_map_and_the_team_chat_draw_from_the_snapshot_as_plain_text() {
        use agora_protocol::v1::{
            event::Body, AgentSnapshot, Event, MessagePosted, NodeSnapshot, PositionedEvent,
            Snapshot,
        };
        let posted = |pos: u64, from: &str, to: &str, body: &str| PositionedEvent {
            pos,
            event: Some(Event {
                producer_id: "mac".into(),
                at_ms: 1_000,
                body: Some(Body::MessagePosted(MessagePosted {
                    message_id: format!("m{pos}"),
                    from_agent_id: from.into(),
                    to: to.into(),
                    body: body.into(),
                })),
                ..Default::default()
            }),
        };
        let s = Snapshot {
            pos: 9,
            nodes: vec![NodeSnapshot {
                node_id: "mac".into(),
                hostname: "mac".into(),
                online: true,
                ..Default::default()
            }],
            agents: (1..=2)
                .map(|i| AgentSnapshot {
                    agent_id: format!("mac/agent-{i}"),
                    node_id: "mac".into(),
                    kind: "shell".into(),
                    running: true,
                    ..Default::default()
                })
                .collect(),
            recent_messages: vec![
                posted(1, "agent-1", "agent-2", "first\x1b[2Jline\nsecond\nthird"),
                posted(2, "agent-2", "#build", "green"),
            ],
            ..Default::default()
        };
        let row = |i: usize| crate::app::Row {
            id: format!("mac/agent-{i}"),
            label: format!(" a{i}"),
            state: "idle".into(),
            needs_you: false,
            terminal: true,
            header: false,
            group: false,
            request: false,
            request_always: false,
            approval: String::new(),
            running: true,
        };
        let rows = vec![row(1), row(2)];
        let notices = [crate::traffic::Notice {
            notice_id: "n1".into(),
            project_id: "p".into(),
            task_id: "t1".into(),
            channel: "#ship".into(),
            personal: false,
            accepted_ms: 1_500,
            created_ms: 1_500,
            flow: None,
        }];
        let panels = crate::panels::Panels {
            traffic: Some(crate::traffic::Traffic::of(
                &s,
                &rows,
                &|_| String::new(),
                61_000,
                &notices,
            )),
            ..Default::default()
        };
        let mut ws = grid(Preset::TwoByOne, 0);
        let ids: Vec<String> = super::super::tree::panes_of(&ws.layout.root)
            .iter()
            .map(|p| p.id.clone())
            .collect();
        for (id, panel) in ids.iter().zip(["map", "messages"]) {
            ws = reduce(
                &ws,
                &Action::Bind {
                    pane: id.clone(),
                    bind: None,
                    panel: Some(panel.into()),
                },
            );
        }
        let area = Rect::new(0, 0, 180, 12);
        let placement = place(&ws, area);
        let panes = super::super::tree::panes_of(&ws.layout.root);
        let text = |id: &str, args: &[(&str, Arg)]| {
            let args: Vec<String> = args
                .iter()
                .map(|(k, v)| match v {
                    Arg::Str(s) => format!("{k}={s}"),
                    Arg::Num(n) => format!("{k}={n}"),
                })
                .collect();
            format!("{id}({})", args.join(","))
        };
        let tiles = Tiles {
            rows: &rows,
            terminals: &[],
            bindings: &Bindings::default(),
            focus: None,
            keyboard: false,
            zoomed: false,
            panels: Some(&panels),
            t: &text,
        };
        let st = PaneStyles {
            strong: Style::default(),
            dim: Style::default(),
            chosen: Style::default(),
            attention: Style::default(),
            line: Style::default(),
            divider: "│",
            themed: false,
        };
        let mut buf = Buffer::empty(area);
        draw(
            &mut buf,
            &placement,
            &panes,
            &tiles,
            st,
            &mut |_, _, _| {},
            &mut |_, _, _| {},
        );
        let screen: Vec<String> = (0..area.height)
            .map(|y| {
                (0..area.width)
                    .map(|x| buf[(x, y)].symbol().to_string())
                    .collect()
            })
            .collect();
        let all = screen.join("\n");
        // The map: the hub, the machine, its agents with how many messages each wrote or got.
        assert!(all.contains("tui-map-hub(machines=1,agents=2)"), "{all}");
        assert!(
            all.contains("├─ ● mac") || all.contains("└─ ● mac"),
            "{all}"
        );
        assert!(all.contains("a1  idle  tui-map-traffic(count=1)"), "{all}");
        assert!(all.contains("a2  idle  tui-map-traffic(count=2)"), "{all}");
        // The team chat: newest first, the text as plain lines, at most two.
        let newest = screen
            .iter()
            .position(|l| l.contains("from=a2,to=#build"))
            .unwrap_or_else(|| panic!("{all}"));
        let older = screen
            .iter()
            .position(|l| l.contains("from=a1,to=a2"))
            .unwrap_or_else(|| panic!("{all}"));
        assert!(newest < older, "{all}");
        assert!(screen[older].contains("tui-ago(unit=min,n=1)"), "{all}");
        assert!(
            screen[older + 1].contains("first[2Jline"),
            "the escape is dropped: {all}"
        );
        assert!(screen[older + 2].contains("second …"), "{all}");
        assert!(!all.contains("third"), "{all}");
        // A notice newer than every message comes first, its task not known to this snapshot.
        let notice = screen
            .iter()
            .position(|l| l.contains("✓ #ship · tui-notice-accepted()"))
            .unwrap_or_else(|| panic!("{all}"));
        assert!(notice < newest, "{all}");
        assert!(
            screen[notice + 1].contains("tui-notice-unseen() · "),
            "{all}"
        );
    }

    #[test]
    fn the_changes_panel_lists_files_with_counts_and_never_a_secrets_content() {
        let text = |id: &str, args: &[(&str, Arg)]| {
            let args: Vec<String> = args
                .iter()
                .map(|(k, v)| match v {
                    Arg::Str(s) => format!("{k}={s}"),
                    Arg::Num(n) => format!("{k}={n}"),
                })
                .collect();
            format!("{id}({})", args.join(","))
        };
        let st = PaneStyles {
            strong: Style::default(),
            dim: Style::default(),
            chosen: Style::default(),
            attention: Style::default(),
            line: Style::default(),
            divider: "│",
            themed: false,
        };
        let files = [
            crate::review::FileChange {
                path: "src/a.rs".into(),
                added: 2,
                removed: 1,
                ..Default::default()
            },
            crate::review::FileChange {
                path: ".env".into(),
                added: 4,
                removed: 1,
                hidden: true,
                ..Default::default()
            },
            crate::review::FileChange {
                path: "big.bin".into(),
                unread: true,
                ..Default::default()
            },
        ];
        let lines: Vec<String> = changes(&files, 80, &text, &st)
            .iter()
            .map(|l| l.spans.iter().map(|s| s.content.as_ref()).collect())
            .collect();
        assert_eq!(lines[0], "tui-review-files(count=3)");
        assert_eq!(lines[1], "  src/a.rs  +2 -1");
        assert_eq!(lines[2], "  .env  +4 -1  tui-changes-hidden()");
        // ADR-0071: a file the diff text does not reach says so in place of counts.
        assert_eq!(lines[3], "  big.bin  tui-changes-unread()");
        assert_eq!(lines[4], "tui-changes-whole()");
    }

    #[test]
    fn the_files_and_manager_panels_list_the_top_folder_with_changes_marked_and_a_secret_never_sized(
    ) {
        let text = |id: &str, args: &[(&str, Arg)]| {
            let args: Vec<String> = args
                .iter()
                .map(|(k, v)| match v {
                    Arg::Str(s) => format!("{k}={s}"),
                    Arg::Num(n) => format!("{k}={n}"),
                })
                .collect();
            format!("{id}({})", args.join(","))
        };
        let st = PaneStyles {
            strong: Style::default(),
            dim: Style::default(),
            chosen: Style::default(),
            attention: Style::default(),
            line: Style::default(),
            divider: "│",
            themed: false,
        };
        let entry = |name: &str, is_dir: bool, size_bytes: u64, secret: bool| {
            agora_protocol::v1::FileEntry {
                name: name.into(),
                is_dir,
                size_bytes,
                secret,
            }
        };
        let crate::panels::Listing::Entries { entries, changed } = crate::panels::Listing::of(
            vec![
                entry(".env", false, 99, true),
                entry("src", true, 0, false),
                entry("README.md", false, 2048, false),
                entry("bad\u{1b}[2J", false, 3, false),
            ],
            &["src/main.rs".into()],
        ) else {
            panic!("entries");
        };
        let flat = |lines: Vec<Line<'static>>| -> Vec<String> {
            lines
                .iter()
                .map(|l| l.spans.iter().map(|s| s.content.as_ref()).collect())
                .collect()
        };
        let lines = flat(folder(&entries, &changed, 40, &text, &st));
        assert_eq!(lines[0], "  src/  tui-panel-files-changed()");
        assert_eq!(lines[1], "  .env  tui-files-private()");
        assert_eq!(lines[2], "  README.md");
        assert_eq!(lines[3], "  bad[2J", "plain text only");
        assert_eq!(lines[4], "tui-panel-files-open()");
        let lines = flat(manager(&entries, &changed, 60, &text, &st));
        assert_eq!(
            lines[0].split_whitespace().collect::<Vec<_>>(),
            ["tui-manager-name()", "tui-manager-size()"]
        );
        assert_eq!(lines[1].trim_end(), "* src/");
        assert!(
            lines[2].starts_with("  .env") && lines[2].ends_with("tui-files-private()"),
            "{}",
            lines[2]
        );
        assert!(lines[3].ends_with("2.0 kB"), "{}", lines[3]);
        assert_eq!(lines[3].chars().count(), 60);
        assert_eq!(
            lines[5], "tui-manager-count(folders=1,files=3,size=2.0 kB)",
            "a secret's size is not counted"
        );
        assert_eq!(lines[6], "tui-manager-changed()");
        assert_eq!(lines[7], "tui-panel-files-open()");
        let empty = flat(folder(&[], &[], 40, &text, &st));
        assert_eq!(empty, ["tui-files-empty()", "tui-panel-files-open()"]);
    }

    #[test]
    fn the_tasks_panel_lists_each_projects_columns_and_says_how_to_give_a_task() {
        use agora_protocol::v1::{Snapshot, TaskSnapshot};
        let s = Snapshot {
            tasks: vec![TaskSnapshot {
                project_id: "p".into(),
                task_id: "t1".into(),
                title: "Fix the header".into(),
                ..Default::default()
            }],
            ..Default::default()
        };
        let text = |id: &str, _: &[(&str, Arg)]| id.to_string();
        let st = PaneStyles {
            strong: Style::default(),
            dim: Style::default(),
            chosen: Style::default(),
            attention: Style::default(),
            line: Style::default(),
            divider: "│",
            themed: false,
        };
        let boards = crate::panels::boards(&s, &text);
        let lines: Vec<String> = tasks(&boards, false, 80, &text, &st)
            .iter()
            .map(|l| l.spans.iter().map(|s| s.content.as_ref()).collect())
            .collect();
        assert_eq!(lines[1], "  tui-board-col-backlog");
        assert_eq!(lines[2], "    Fix the header · t1");
        assert_eq!(lines.last().map(String::as_str), Some("tui-tasks-give"));
    }

    #[test]
    fn the_usage_panel_draws_tokens_context_and_plan_limits_without_money() {
        use crate::usage::{Bar, Group, LimitState, ToolLimits, Usage, UsageAgent};
        let h = 3_600_000;
        let u = Usage {
            total_tokens: 12_500,
            agents: 2,
            by_project: vec![Group {
                project: "api".into(),
                machine: "beta".into(),
                tokens: 12_500,
                agents: vec![UsageAgent {
                    name: "codex · teal".into(),
                    tokens: 12_500,
                    context_pct: Some(62),
                    running: true,
                }],
            }],
            limits: vec![ToolLimits {
                tool: "codex".into(),
                folds: Vec::new(),
                machines: vec![(
                    "beta".into(),
                    vec![
                        Bar {
                            window: "five_hour".into(),
                            state: LimitState::Fresh,
                            percent: Some(82),
                            resets_at_ms: 10 * h + 80 * 60_000,
                            age_ms: 0,
                        },
                        Bar {
                            window: "seven_day".into(),
                            state: LimitState::Reset,
                            percent: None,
                            resets_at_ms: 0,
                            age_ms: 0,
                        },
                    ],
                )],
            }],
            unknown: vec!["claude-code".into()],
            now_ms: 10 * h,
            ..Usage::default()
        };
        let text = |id: &str, args: &[(&str, Arg)]| {
            let args: Vec<String> = args
                .iter()
                .map(|(k, v)| match v {
                    Arg::Str(s) => format!("{k}={s}"),
                    Arg::Num(n) => format!("{k}={n}"),
                })
                .collect();
            format!("{id}({})", args.join(","))
        };
        let st = PaneStyles {
            strong: Style::default(),
            dim: Style::default(),
            chosen: Style::default(),
            attention: Style::default(),
            line: Style::default(),
            divider: "│",
            themed: false,
        };
        let lines: Vec<String> = usage(&u, 200, &text, &st)
            .iter()
            .map(|l| l.spans.iter().map(|s| s.content.as_ref()).collect())
            .collect();
        let all = lines.join("\n");
        assert!(
            lines[0].contains("tui-usage-totals(tokens=12.5k,agents=2)"),
            "{all}"
        );
        assert!(
            !all.contains("tui-usage-by-machine"),
            "one machine: no list of machines: {all}"
        );
        assert!(
            all.contains("    codex · teal  12.5k  ■■■■■■■□□□ tui-usage-context(percent=62)"),
            "{all}"
        );
        assert!(all.contains("  codex · beta"), "{all}");
        assert!(
            all.contains("tui-quota-window-five-hour()  ■■■■■■■■■□ 82% · tui-quota-resets(time=tui-quota-span-hours(hours=1,minutes=20))"),
            "{all}"
        );
        assert!(
            all.contains(
                "tui-quota-window-seven-day()  tui-quota-reset() · tui-quota-reset-note()"
            ),
            "a reset window shows no old number: {all}"
        );
        assert!(
            all.contains("tui-quota-unknown(kinds=claude-code)"),
            "{all}"
        );
        assert!(!all.contains('$') && !all.contains("USD"), "{all}");
    }

    /// ADR-0156 Amendment A: machines whose readings agree are one card naming them, with the freshest reading per window; the others
    /// keep a card each.
    #[test]
    fn the_usage_panel_shows_machines_of_one_account_once() {
        use crate::usage::{Bar, LimitState, ToolLimits, Usage};
        let bar = |window: &str, percent: u32, age_ms: u64| Bar {
            window: window.into(),
            state: LimitState::Fresh,
            percent: Some(percent),
            resets_at_ms: 10_000_000,
            age_ms,
        };
        let u = Usage {
            limits: vec![ToolLimits {
                tool: "codex".into(),
                machines: vec![
                    ("alpha".into(), vec![bar("seven_day", 40, 90_000)]),
                    ("beta".into(), vec![bar("seven_day", 42, 10_000)]),
                    ("gamma".into(), vec![bar("seven_day", 10, 10_000)]),
                ],
                folds: vec![vec![0, 1]],
            }],
            now_ms: 1_000_000,
            ..Usage::default()
        };
        let text = |id: &str, _args: &[(&str, Arg)]| id.to_string();
        let st = PaneStyles {
            strong: Style::default(),
            dim: Style::default(),
            chosen: Style::default(),
            attention: Style::default(),
            line: Style::default(),
            divider: "│",
            themed: false,
        };
        let lines: Vec<String> = usage(&u, 200, &text, &st)
            .iter()
            .map(|l| l.spans.iter().map(|s| s.content.as_ref()).collect())
            .collect();
        let all = lines.join("\n");
        assert_eq!(all.matches("codex · ").count(), 2, "{all}");
        assert!(all.contains("codex · alpha, beta"), "{all}");
        assert!(all.contains("tui-quota-same-account"), "{all}");
        assert!(all.contains("codex · gamma"), "{all}");
        // The folded card shows the freshest reading (beta's 42 %), once.
        assert_eq!(all.matches("42%").count(), 1, "{all}");
        assert_eq!(all.matches("40%").count(), 0, "{all}");
    }

    #[test]
    fn f411_f415_manager_and_folder_wide_width_fit() {
        let entries = vec![agora_protocol::v1::FileEntry {
            name: "日本語テストファイル.txt".into(),
            is_dir: false,
            size_bytes: 1024,
            secret: false,
        }];
        let st = PaneStyles {
            strong: Style::default(),
            dim: Style::default(),
            chosen: Style::default(),
            attention: Style::default(),
            line: Style::default(),
            divider: "│",
            themed: false,
        };
        let lines = manager(&entries, &[], 24, &|k, _| k.into(), &st);
        assert!(
            lines[1].width() <= 24,
            "manager row overflowed: {}",
            lines[1].width()
        );

        let secret_entries = vec![agora_protocol::v1::FileEntry {
            name: "very_long_secret_file_name.txt".into(),
            is_dir: false,
            size_bytes: 10,
            secret: true,
        }];
        let folder_lines = folder(
            &secret_entries,
            &[],
            20,
            &|k, _| {
                if k == "tui-files-private" {
                    "非公開".into()
                } else {
                    k.into()
                }
            },
            &st,
        );
        assert!(
            folder_lines[0].width() <= 20,
            "folder row overflowed: {}",
            folder_lines[0].width()
        );
    }
}
