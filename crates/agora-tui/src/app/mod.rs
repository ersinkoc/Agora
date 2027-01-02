//! The terminal client's app shell (ADR-0063 stage 2): one window split into the agent tree, the open agents' terminals as tabs and an
//! inspector, a footer with the keys, and a command palette (the web's Ctrl K).
//!
//! [`App`] is plain state and [`App::handle`] its only reducer: an input event in, the [`Action`]s for the caller out (bytes for the
//! agent, a terminal to open or close, the pane size, the mouse capture to switch). Drawing ([`App::draw`]) reads the state and never
//! changes it (AGENTS.md: render is pure). No I/O happens here: the caller owns the hub session, the agents' screens and the real
//! terminal, which keeps every behaviour testable on ratatui's `TestBackend`.
//!
//! Input outranks output (ADR-0022): a key is turned into its action at once, and the caller forwards [`Action::Input`] before it
//! draws the next frame.

use agora_i18n::{key, Arg};
use agora_vt::{Modes, Terminal};
use ratatui::layout::{Position, Rect};
use ratatui::style::{Color, Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::{Block, Clear, Paragraph, Widget, Wrap};
use ratatui::Frame;

use crate::layout::engine::{self as layout_engine, Preset};
use crate::layout::streams::{self as layout_streams, Bindings};
use crate::layout::tree::{self as layout_tree, Bind, Direction as SplitDirection, Follow};
use crate::layout::view::{self as layout_view, Placement};
use crate::pane::{ColorMode, Selection, TerminalPane};

use crate::render::Text;
use crate::termio::{
    encode_mouse, paste_bytes, safe_title, wheel_arrows, Phase, ProgramModes, Report, Track, CTRL,
    SHIFT,
};
/// The window's area type, for callers that do not depend on ratatui themselves.
pub use ratatui::layout::Rect as Area;

mod draw;
mod input;
mod mouse;
mod palette;

/// Ctrl-]: leaves an agent's terminal for the tree, as in `agora terminal attach` and the earlier client.
pub const DETACH: char = ']';
/// F12 leaves it too: on layouts where `]` needs AltGr (Turkish Q, German) Ctrl-] cannot be typed.
pub const BACK: u8 = 12;
/// Narrowest columns for the tree, the terminal and the inspector; below the sum the inspector goes first, then the tree narrows.
const MIN_TREE: u16 = 12;
const MIN_MIDDLE: u16 = 20;
const MIN_INSPECTOR: u16 = 16;
/// The columns the terminal keeps before the inspector shows itself: an agent's screen narrower than this is hard to use, so a
/// window too narrow for both shows the inspector only when asked (`i`).
const ROOMY_MIDDLE: u16 = 60;
/// Lines a mouse wheel step scrolls an agent's screen.
const WHEEL: i32 = 3;

/// Where the keyboard goes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Focus {
    Tree,
    Terminal,
    Inspector,
}

/// A key as the shell sees it (converted from the terminal's events by the caller, so the shell does not depend on how keys arrive).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Key {
    Char(char),
    Ctrl(char),
    Alt(char),
    Enter,
    Esc,
    Tab,
    BackTab,
    Backspace,
    Delete,
    Up,
    Down,
    Left,
    Right,
    Home,
    End,
    PageUp,
    PageDown,
    /// A function key, F1..F12.
    F(u8),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum MouseKind {
    #[default]
    Down,
    Drag,
    Up,
    ScrollUp,
    ScrollDown,
    /// Motion with no button down (only reported while the window asks for it).
    Move,
}

/// A mouse event at a cell of the whole window.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub struct Mouse {
    pub kind: MouseKind,
    pub col: u16,
    pub row: u16,
    /// 0 left, 1 middle, 2 right (for a press, a drag and a release).
    pub button: u8,
    /// Shift, Alt and Ctrl held, as the mouse protocol adds them (`termio::SHIFT`, `ALT`, `CTRL`).
    pub mods: u8,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Event {
    Key(Key),
    Mouse(Mouse),
    /// Text pasted into the window (the terminal's bracketed paste).
    Paste(String),
    /// The window's new size.
    Resize {
        cols: u16,
        rows: u16,
    },
}

/// What the caller does after an event, in order.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Action {
    /// Bytes for the active agent's terminal: send them before drawing.
    Input(Vec<u8>),
    /// Bytes for the terminal of this agent, which may not be the one in front (the release of a press that ended with its pane).
    InputFor {
        agent: String,
        bytes: Vec<u8>,
    },
    /// Start showing this agent's terminal (it was opened in a new tab).
    Open(String),
    /// Stop showing this agent's terminal (its tab was closed).
    Close(String),
    /// Scroll the active agent's screen by this many lines (negative: back in time).
    Scroll(i32),
    /// The terminal pane's size changed: the active agent's screen is drawn at this size.
    PaneSize {
        cols: u16,
        rows: u16,
    },
    /// Capture the mouse (true) or leave it to the terminal so text can be selected (false).
    MouseCapture(bool),
    /// A letter the shell has no use for, pressed in the tree or the inspector: the caller's command for the selected agent
    /// (start, stop, answer, resume…).
    Command(char),
    /// Alt+Y, Alt+N or (ADR-0101) Alt+A in an agent's tab: answer exactly the request `approval` of `agent` (the tab's, never the tree's
    /// selection, never another request), or nothing if it is no longer there.
    Answer {
        agent: String,
        approval: String,
        answer: crate::client::Answer,
    },
    /// Text was selected with the mouse in the active agent's pane: copy it. In the pane's rows and columns, both ends included (the
    /// caller maps them to the screen's rows as drawn, see [`TerminalPane::first_row`]).
    Copy(Selection),
    /// ADR-0073: forget the old machines (not seen for a day); the caller asks first.
    CleanUpOld,
    /// ADR-0073 Amendment A: give the selected agent's machine a name of the owner's own; the caller asks for the name.
    RenameMachine,
    /// ADR-0064 decision 3 (t-617): clean up the workspaces a machine made for agents that ended; the caller asks first.
    CleanWorkspaces,
    /// t-617: remove the one workspace the selected closed agent's machine made for it; the caller asks first.
    RemoveAgentWorkspace,
    /// Ctrl+click in the active pane at this cell (the pane's rows and columns): the caller looks for a web address there and, if it
    /// finds one, shows it and asks to click again before opening it (never opened by a plain click).
    OpenLink {
        row: u16,
        col: u16,
    },
    /// ADR-0068: save the arrangement in use ([`App::workspace`]) as a layout of this name, use the saved layout of this name, or
    /// delete it. The caller keeps the files ([`crate::layout::store`]) and answers with [`App::use_layout`] and
    /// [`App::saved_layouts`].
    SaveLayout(String),
    UseLayout(String),
    DeleteLayout(String),
    /// M6.7: turn the bell for agents that finish or need you on or off (the palette's command); the caller keeps the setting
    /// (`alerts::FILE`) and answers with [`App::bell`].
    ToggleBell,
    EarlierSession,
    Quit,
}

/// ADR-0101: the command that allows the waiting request always (`A` in the request view, Alt+A in a tab or chat, or the commands). The
/// tree never sends it for a typed `A`.
pub const ALLOW_ALWAYS: char = 'A';

/// ADR-0096: the command that starts Helper, the ready agent of the bundled preset (`crate::helper`). Offered by the commands only: a
/// typed `H` in the tree does nothing, so a start that is signed and asks its questions is never one stray key away.
pub const START_HELPER: char = 'H';
/// ADR-0150: the selected agent's last reply (Shift+R), shown whole; copied only on `c` there.
pub const LAST_REPLY: char = 'R';
/// ADR-0196 (t-11453): open the address the footer last said an agent asked to open (Shift+O), on this computer.
pub const OPEN_OFFERED: char = 'O';
/// The Changes, Files and File manager panels on screen ask their machines again at once (Shift+F).
pub const READ_FILES: char = 'F';

/// One agent in the tree, in the order the caller wants them shown. Words are already localised.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Row {
    /// Hub-wide id (`machine/agent-N`).
    pub id: String,
    pub label: String,
    /// The state in words ("working", "needs you"…): monochrome terminals rely on it.
    pub state: String,
    pub needs_you: bool,
    /// Whether the agent has a terminal; one without (a chat agent) is shown as its conversation ([`Screen::conversation`]).
    pub terminal: bool,
    /// A heading (a machine, or a project under it), never selected: the keys and the mouse step over it.
    pub header: bool,
    /// A project's heading under its machine (as the web's folders): drawn dim with a folder mark, where a machine's is bold.
    pub group: bool,
    /// The agent has a request waiting for the user's answer (y / n). An agent can need the user without one: a question on its
    /// own screen, answered by typing there.
    pub request: bool,
    /// ADR-0101: that request offers an answer the agent remembers ("Allow always"): Alt+A answers so in its tab.
    pub request_always: bool,
    /// The id of the request the agent's tab answers (its own first one; empty when none): Alt+Y, Alt+N and Alt+A carry it, so the
    /// answer is signed for exactly that request, whatever row the tree has selected.
    pub approval: String,
    /// The agent runs now; a finished, failed or interrupted one does not (t-979 F2a: the start panel's "Running now" lists only these).
    pub running: bool,
}

/// What an event is handled against: the tree's rows, the window, and the active agent's terminal modes.
pub struct Ctx<'a> {
    pub rows: &'a [Row],
    pub area: Rect,
    pub modes: Modes,
    /// The mouse and focus modes the running program switched on (`termio::ModeScanner`); the defaults for an agent without one.
    pub prog: ProgramModes,
    /// Something is drawn over the pane (a box that closes with this event): no pointer event reaches the program meanwhile.
    pub covered: bool,
    pub t: Text<'a>,
}

/// What a frame shows besides the state.
pub struct Screen<'a> {
    pub rows: &'a [Row],
    /// The active tab's screen, or `None` while it opens or when the agent has no terminal.
    pub terminal: Option<&'a dyn Terminal>,
    /// The inspector's lines for the selected agent.
    pub details: &'a [String],
    /// The last thing that happened, shown in the footer.
    pub notice: &'a str,
    /// What the pane says when the active tab has no screen, instead of "opening" (for example: the agent has finished).
    pub no_screen: Option<&'a str>,
    /// M8.9: what the team chat and the map panels draw (`None` before the first snapshot).
    /// M8.9: what the panels that read the snapshot draw (the team chat, the map, usage, tasks); `None` before the first snapshot.
    pub panels: Option<&'a crate::panels::Panels>,
    /// A chat agent's conversation, drawn in the pane instead of a terminal: its lines as they fit the pane, the last one being the
    /// line being typed (the cursor goes to its end).
    pub conversation: Option<&'a [String]>,
    /// A question asked over the shell (start which agent, allow this machine, stop its helpers too…): its lines, drawn in a box in
    /// the middle over everything else. The keys it takes are in its own lines; the shell does not handle them meanwhile.
    pub dialog: Option<&'a [String]>,
    /// A long notice above the footer until the next key. The last line is its keyboard hint.
    pub note: Option<&'a [String]>,
    /// ADR-0068: the screens of the other agents on screen in a tiled layout, by agent id (the one in focus is [`Screen::terminal`]).
    pub tiles: &'a [(&'a str, &'a dyn Terminal)],
    /// ADR-0113 amendment: the frame colour of the machine the active agent runs on, when the client knows two machines or more; the
    /// rule under the tabs is drawn in it.
    pub frame: Option<crate::machine_colour::MachineColour>,
    /// ADR-0113 amendment (t-571): the colour of each project heading in the tree, by its row id
    /// ([`crate::machine_colour::project_rows`]); the heading's name is drawn in it.
    pub projects:
        Option<&'a std::collections::HashMap<String, crate::machine_colour::MachineColour>>,
    /// ADR-0161: what the active tab's agent is doing now, in words ([`crate::activity::line_of`]): the tab bar's title says it where
    /// the program set no title of its own (a chat agent's tab has none).
    pub activity: Option<&'a str>,
    pub colors: ColorMode,
    pub t: Text<'a>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Divider {
    Tree,
    Inspector,
}

/// A command of the palette.
#[derive(Clone, Debug, PartialEq, Eq)]
enum Command {
    Open(String),
    NextNeedsYou,
    /// One of the caller's letters for the selected agent (y allow, s start, x stop…), so every action can be found here.
    Letter(char),
    ToggleMouse,
    ToggleInspector,
    CloseTab,
    CleanUpOld,
    RenameMachine,
    CleanWorkspaces,
    RemoveAgentWorkspace,
    /// ADR-0068: the layout's commands.
    Preset(Preset),
    Maximize,
    Split(SplitDirection),
    ClosePane,
    NextPane,
    SwapNext,
    MoveToNext,
    TakeOut,
    Grow(SplitDirection, bool),
    ShowHere(String, Option<Bind>),
    NameLayout,
    SaveLayout(String),
    UseLayout(String),
    DeleteLayout(String),
    ResetLayout,
    ToggleBell,
    EarlierSession,
    Quit,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Palette {
    pub query: String,
    pub selected: usize,
    /// ADR-0068: "Save layout as…" was chosen: what is typed is the layout's name, and Enter saves it.
    pub naming: bool,
}

/// The parts of the window, from [`App::areas`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Areas {
    pub tree: Rect,
    pub tabs: Rect,
    pub terminal: Rect,
    /// Zero-sized when the inspector is hidden or does not fit.
    pub inspector: Rect,
    pub footer: Rect,
    /// The column of the divider right of the tree, and left of the inspector (when shown).
    pub tree_divider: Option<u16>,
    pub inspector_divider: Option<u16>,
    /// The tree's and the inspector's whole columns, their room included (a theme's `density: roomy` keeps one column clear on each
    /// side of their text, [`Areas::tree`] and [`Areas::inspector`]).
    pub tree_box: Rect,
    pub inspector_box: Rect,
    /// A theme's lines under the tab bar and above the footer (`pane-borders: always`, ADR-0113).
    pub tab_rule: Option<Rect>,
    pub footer_rule: Option<Rect>,
    /// ADR-0068: the window's middle, where a tiled layout is drawn (the tab bar and the terminal together otherwise).
    pub tiles: Rect,
}

/// Whether the inspector is shown: by default when the window has room for it beside a usable terminal; `i` shows or hides it
/// whatever the width.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Panel {
    #[default]
    Auto,
    Shown,
    Hidden,
}

/// A press the program has: whose pane, which button, where it last was (the pane's cells), and the modes the program had.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Press {
    agent: String,
    button: u8,
    col: u16,
    row: u16,
    prog: ProgramModes,
}

/// ADR-0068: a tiled layout in use. Before any tiling (and whenever the layout is one group of agents' tabs again) the app keeps the
/// arrangement as [`App::tabs`], drawn as before; [`App::workspace`] gives either as a layout.
#[derive(Clone, Debug, PartialEq)]
pub struct Tiled {
    pub ws: layout_engine::Workspace,
    /// What the panes that follow attention or the selection show now ([`App::settle_layout`]).
    pub bindings: Bindings,
}

#[derive(Clone, Debug, PartialEq)]
pub struct App {
    pub focus: Focus,
    pub tree_width: u16,
    pub inspector_width: u16,
    pub inspector: Panel,
    /// Open agents, by hub-wide id, in tab order.
    pub tabs: Vec<String>,
    pub active: usize,
    /// The tree's selected row.
    pub selected: usize,
    pub palette: Option<Palette>,
    /// Whether the window captures the mouse (ADR-0063: on by default, `m` releases it for selecting text).
    pub mouse: bool,
    /// What is selected with the mouse in the active agent's pane, in the pane's rows and columns (kept after it was copied, until
    /// the next click, key or tab).
    pub selection: Option<Selection>,
    selecting: bool,
    /// Lines the active tab is scrolled back from its live bottom (the wheel); 0 follows the agent. The caller clamps it to what the
    /// tab's screen holds ([`TerminalPane::max_scroll`]).
    pub scroll: usize,
    drag: Option<Divider>,
    pane: Option<(u16, u16)>,
    /// A press went to the program (not kept for a local selection), so its drags and its release go there too. It never ends
    /// without the program getting a release (see [`App::release_press`]), unless the program itself switched the mouse off.
    forwarding: Option<Press>,
    /// The agent whose pane has the keyboard now, and the changes not yet taken (see [`App::take_pane_focus`]).
    pane_focus: Option<String>,
    focus_changes: Vec<(String, bool)>,
    /// ADR-0106: the hub said the person is a viewer: the footer shows only the keys that read, and typing is not sent.
    pub viewer: bool,
    /// ADR-0113: the theme in use, mapped to this terminal (`theme::map::Shell`); `None` draws in the terminal's own colours.
    pub look: Option<crate::theme::map::Shell>,
    /// ADR-0068: the tiled layout in use; `None` while the arrangement is the tabs.
    pub tiled: Option<Tiled>,
    /// The saved layouts' names, as the caller last read them from the layouts folder (the commands offer them).
    pub saved_layouts: Vec<String>,
    /// ADR-0068 decision 6: the keys in force, the defaults unless the caller read the person's keybindings file
    /// ([`crate::keys::file::load`], then [`crate::keys::Keymap::new`]).
    pub keys: crate::keys::Keymap,
    /// The first key of a chord, waiting for its second since then.
    chord: Option<(crate::keys::strokes::Stroke, std::time::Instant)>,
    /// M6.7: agents that finished while they were not on screen, not seen since (`alerts::next_unseen`): their tree row has the
    /// finished mark.
    pub finished_unseen: std::collections::BTreeSet<String>,
    /// M6.7: whether the bell rings when an agent finishes or needs you (the palette offers to turn it off or on).
    pub bell: bool,
    /// Whether the active chat can open its earlier saved session.
    pub earlier_session: bool,
}

impl Default for App {
    fn default() -> Self {
        Self {
            focus: Focus::Tree,
            tree_width: 28,
            inspector_width: 32,
            inspector: Panel::Auto,
            tabs: Vec::new(),
            active: 0,
            selected: 0,
            palette: None,
            mouse: true,
            selection: None,
            selecting: false,
            scroll: 0,
            drag: None,
            pane: None,
            forwarding: None,
            pane_focus: None,
            focus_changes: Vec::new(),
            viewer: false,
            look: None,
            tiled: None,
            saved_layouts: Vec::new(),
            keys: crate::keys::Keymap::default(),
            chord: None,
            finished_unseen: std::collections::BTreeSet::new(),
            bell: true,
            earlier_session: false,
        }
    }
}

impl App {
    /// The selected row moved off a heading (agents come and go): the first agent row from it on, else before it. Returns the
    /// selected agent's id, or `None` when the tree has no agent.
    pub fn settle_selection<'r>(&mut self, rows: &'r [Row]) -> Option<&'r str> {
        self.selected = settle(rows, self.selected.min(rows.len().saturating_sub(1)), true);
        rows.get(self.selected)
            .filter(|r| !r.header)
            .map(|r| r.id.as_str())
    }

    /// t-19128 N6: the row of the agent whose tab is open, selected; `None` (nothing changed) when no tab is open or its agent is not
    /// in the tree. At the start a tab kept from last time is open: the list and the inspector begin at it, not at the first row, so the
    /// inspector never describes another agent beside the open conversation.
    pub fn select_open<'r>(&mut self, rows: &'r [Row]) -> Option<&'r str> {
        let open = self.active_agent()?;
        let i = rows.iter().position(|r| !r.header && r.id == open)?;
        self.selected = i;
        Some(rows[i].id.as_str())
    }

    /// The agent the keyboard goes to: the active tab's, or in a tiled layout the agent of the pane in focus when that pane draws a
    /// terminal or the agent's own view (a pane of another panel has none).
    pub fn active_agent(&self) -> Option<&str> {
        match &self.tiled {
            None => self.tabs.get(self.active).map(String::as_str),
            Some(t) => {
                let pane = layout_engine::find_pane(&t.ws.layout, t.ws.focus.as_deref())?;
                if !layout_view::streams(&pane.panel) {
                    return None;
                }
                layout_streams::agent_of(pane, &t.bindings)
            }
        }
    }

    /// ADR-0068: the arrangement in use as a layout. The tabs (before any tiling) are one tab group of agents, the active one in front.
    pub fn workspace(&self) -> layout_engine::Workspace {
        if let Some(t) = &self.tiled {
            return t.ws.clone();
        }
        if self.tabs.is_empty() {
            return layout_engine::Workspace::of(layout_tree::Layout::default_layout());
        }
        let children: Vec<layout_tree::Pane> = self
            .tabs
            .iter()
            .enumerate()
            .map(|(i, a)| layout_tree::Pane::agent(&format!("p{}", i + 1), a))
            .collect();
        let active = self.active.min(children.len() - 1);
        let focus = children[active].id.clone();
        let ws = layout_engine::Workspace::of(layout_tree::Layout {
            root: layout_tree::Node::Tabs { active, children },
        });
        layout_engine::reduce(&ws, &layout_engine::Action::Focus { pane: focus })
    }

    /// Takes `ws` as the arrangement in use: as the tabs when it is one group of agents' tabs (or nothing), tiled otherwise.
    pub fn set_workspace(&mut self, ws: layout_engine::Workspace) {
        let before = self.active_agent().map(str::to_string);
        let before_focus = self.tiled.as_ref().and_then(|t| t.ws.focus.clone());
        let was_tiled = self.tiled.is_some();
        match classic_of(&ws) {
            Some((tabs, active)) => {
                self.tabs = tabs;
                self.active = active;
                self.tiled = None;
            }
            None => {
                let bindings = self.tiled.take().map(|t| t.bindings).unwrap_or_default();
                self.tabs.clear();
                self.active = 0;
                self.tiled = Some(Tiled { ws, bindings });
            }
        }
        let after = self.active_agent().map(str::to_string);
        let after_focus = self.tiled.as_ref().and_then(|t| t.ws.focus.as_ref());
        let is_tiled = self.tiled.is_some();
        if after != before
            || is_tiled != was_tiled
            || (is_tiled && after_focus != before_focus.as_ref())
        {
            self.selection = None;
            self.selecting = false;
            self.scroll = 0;
            self.drag = None;
        }
        if after.is_none() {
            self.pane = None;
            if self.focus == Focus::Terminal {
                self.focus = Focus::Tree;
            }
        }
    }

    /// Applies one layout action to the arrangement in use; answers whether it changed.
    pub fn layout_act(&mut self, action: layout_engine::Action) -> bool {
        let ws = self.workspace();
        let next = layout_engine::reduce(&ws, &action);
        if next == ws {
            return false;
        }
        self.set_workspace(next);
        true
    }

    /// Uses a saved or imported layout.
    pub fn use_layout(&mut self, layout: layout_tree::Layout) {
        self.layout_act(layout_engine::Action::Replace { layout });
    }

    /// What the panes that follow attention or the selection show, from the rows as they are now: the selected agent, and each
    /// following pane a different agent that needs you (kept while it still does). Answers whether that changed.
    pub fn settle_layout(&mut self, rows: &[Row]) -> bool {
        let selection = rows
            .get(self.selected)
            .filter(|r| !r.header)
            .map(|r| r.id.clone());
        let Some(t) = self.tiled.as_mut() else {
            return false;
        };
        let panes: Vec<String> = layout_tree::panes_of(&t.ws.layout.root)
            .into_iter()
            .filter(|p| p.follow() == Some(Follow::Attention))
            .map(|p| p.id.clone())
            .collect();
        let waiting: Vec<String> = rows
            .iter()
            .filter(|r| !r.header && r.needs_you)
            .map(|r| r.id.clone())
            .collect();
        let next = Bindings {
            selection,
            attention: layout_streams::assign_attention(&panes, &t.bindings.attention, &waiting),
        };
        let changed = next != t.bindings;
        t.bindings = next;
        changed
    }

    /// M8.9: the agents the panes of `which` show (bound, or followed), each once: what a Changes panel asks a diff for.
    pub fn agents_in(&self, which: layout_view::Draws) -> Vec<String> {
        let Some(t) = self.tiled.as_ref() else {
            return Vec::new();
        };
        let mut out: Vec<String> = layout_tree::panes_of(&t.ws.layout.root)
            .iter()
            .filter(|p| layout_view::draws(&p.panel) == which)
            .filter_map(|p| crate::layout::streams::agent_of(p, &t.bindings).map(str::to_string))
            .collect();
        out.sort();
        out.dedup();
        out
    }

    /// M8.9: whether a pane of the tiled layout draws a panel `which` picks (all of its panes, also a tab behind another), so a frame
    /// makes only the text those panels need ([`crate::panels::Panels`]).
    pub fn shows(&self, which: impl Fn(layout_view::Draws) -> bool) -> bool {
        self.tiled.as_ref().is_some_and(|t| {
            layout_tree::panes_of(&t.ws.layout.root)
                .iter()
                .any(|p| which(layout_view::draws(&p.panel)))
        })
    }

    /// Where each pane of the tiled layout goes in a window of `area`; `None` while the arrangement is the tabs.
    pub fn placement(&self, area: Rect) -> Option<Placement> {
        let t = self.tiled.as_ref()?;
        Some(layout_view::place(&t.ws, self.middle(area)))
    }

    /// ADR-0068 decision 7: the agents whose terminals are on screen in the tiled layout and the body each is drawn in, one per agent
    /// (two panes of one agent share its stream), in reading order. Only these are watched; a tab behind another, a pane hidden by a
    /// maximized one, or one the window is too small to tile is not. Empty while the arrangement is the tabs (the active tab's
    /// terminal is the caller's as before).
    pub fn tile_streams(
        &self,
        area: Rect,
        has_terminal: impl Fn(&str) -> bool,
    ) -> Vec<(String, Rect)> {
        let (Some(t), Some(placement)) = (self.tiled.as_ref(), self.placement(area)) else {
            return Vec::new();
        };
        let panes = layout_tree::panes_of(&t.ws.layout.root);
        let visible: Vec<&layout_tree::Pane> = placement
            .panes
            .iter()
            .filter_map(|x| panes.iter().copied().find(|p| p.id == x.id))
            .collect();
        let plan =
            layout_streams::stream_plan(&visible, &t.bindings, layout_view::streams, has_terminal);
        let mut out: Vec<(String, Rect)> = Vec::new();
        for x in &placement.panes {
            if let Some(agent) = plan.get(&x.id) {
                if !out.iter().any(|(a, _)| a == agent) {
                    out.push((agent.clone(), x.body));
                }
            }
        }
        out
    }

    /// M6.7: the agents whose own view is on screen in a window of `area`: the active tab's, or in a tiled layout the agent in focus
    /// and every agent drawn in a visible pane. Seeing one takes its finished mark away (as the web's `onScreen`).
    pub fn on_screen(&self, area: Rect) -> Vec<String> {
        let mut out: Vec<String> = self
            .active_agent()
            .map(str::to_string)
            .into_iter()
            .collect();
        for (agent, _) in self.tile_streams(area, |_| true) {
            if !out.contains(&agent) {
                out.push(agent);
            }
        }
        out
    }

    /// The agents shown somewhere in the arrangement (marked in the tree as open).
    fn shown(&self, id: &str) -> bool {
        match &self.tiled {
            None => self.tabs.iter().any(|t| t == id),
            Some(t) => layout_tree::panes_of(&t.ws.layout.root)
                .iter()
                .any(|p| layout_streams::agent_of(p, &t.bindings) == Some(id)),
        }
    }

    /// The window's middle: the tab bar and the terminal (or a tiled layout).
    fn middle(&self, area: Rect) -> Rect {
        self.areas(area).tiles
    }

    /// Splits the window: footer on the last row; tree | terminal (under its tab bar) | inspector, each divider one column wide.
    pub fn areas(&self, area: Rect) -> Areas {
        let chrome = self.look.map(|l| l.chrome).unwrap_or_default();
        let rules = chrome.borders == crate::theme::map::Borders::Always && area.height >= 6;
        let footer = Rect {
            y: area.bottom().saturating_sub(1),
            height: area.height.min(1),
            ..area
        };
        let footer_rule = rules.then_some(Rect {
            y: footer.y.saturating_sub(1),
            height: 1,
            ..area
        });
        let body = Rect {
            height: area.height.saturating_sub(1 + u16::from(rules)),
            ..area
        };
        // The tree first: it keeps at least MIN_TREE while the terminal can keep MIN_MIDDLE; a window narrower than both gives the
        // terminal what is left. The inspector is shown only in the room left beyond the terminal's minimum.
        let tree_w = if body.width > MIN_TREE + MIN_MIDDLE {
            self.tree_width.clamp(MIN_TREE, body.width - MIN_MIDDLE - 1)
        } else {
            body.width
                .saturating_sub(MIN_MIDDLE + 1)
                .min(self.tree_width)
        };
        let rest = body.width.saturating_sub(tree_w + u16::from(tree_w > 0));
        // The terminal keeps ROOMY_MIDDLE columns before the inspector shows itself; asked for, it keeps only MIN_MIDDLE.
        let keep = match self.inspector {
            // Panes side by side need more room before the inspector takes its share.
            Panel::Auto if self.tiled.is_some() => ROOMY_MIDDLE * 2,
            Panel::Auto => ROOMY_MIDDLE,
            Panel::Shown => MIN_MIDDLE,
            Panel::Hidden => body.width,
        };
        let show_inspector = rest > keep.saturating_add(MIN_INSPECTOR);
        let inspector_w = if show_inspector {
            self.inspector_width.clamp(MIN_INSPECTOR, rest - keep - 1)
        } else {
            0
        };
        let room = body
            .width
            .saturating_sub(if show_inspector { inspector_w + 1 } else { 0 });
        let tree = Rect {
            width: tree_w,
            ..body
        };
        let tree_divider = (tree_w > 0).then_some(body.x.saturating_add(tree_w));
        let middle_x = body
            .x
            .saturating_add(tree_w)
            .saturating_add(u16::from(tree_w > 0));
        let middle_w = room.saturating_sub(tree_w.saturating_add(u16::from(tree_w > 0)));
        let middle = Rect {
            x: middle_x,
            width: middle_w,
            ..body
        };
        let (tabs, tab_rule, terminal) = match &self.tiled {
            // A tiled layout: every pane has its own bar; the terminal is the body of the pane in focus (nothing when that pane is
            // not on screen).
            Some(t) => {
                let placed = layout_view::place(&t.ws, middle);
                let body = t.ws.focus.as_deref().and_then(|f| placed.get(f)).map_or(
                    Rect {
                        width: 0,
                        height: 0,
                        ..middle
                    },
                    |p| p.body,
                );
                (
                    Rect {
                        height: 0,
                        ..middle
                    },
                    None,
                    body,
                )
            }
            None => {
                let tabs = Rect {
                    height: middle.height.min(1),
                    ..middle
                };
                let tab_rule = rules.then_some(Rect {
                    y: middle.y.saturating_add(tabs.height),
                    height: 1,
                    ..middle
                });
                let below_tabs = tabs.height.saturating_add(u16::from(rules));
                let terminal = Rect {
                    y: middle.y.saturating_add(below_tabs),
                    height: middle.height.saturating_sub(below_tabs),
                    ..middle
                };
                (tabs, tab_rule, terminal)
            }
        };
        let (inspector, inspector_divider) = if show_inspector {
            let x = middle.right().saturating_add(1);
            (
                Rect {
                    x,
                    width: inspector_w,
                    ..body
                },
                Some(middle.right()),
            )
        } else {
            (
                Rect {
                    x: middle.right(),
                    width: 0,
                    ..body
                },
                None,
            )
        };
        // `density: roomy`: a column clear on each side of the tree's and the inspector's text, where there is room for it.
        let room = |r: Rect| {
            if chrome.roomy && r.width > 8 {
                Rect {
                    x: r.x.saturating_add(1),
                    width: r.width - 2,
                    ..r
                }
            } else {
                r
            }
        };
        Areas {
            tree: room(tree),
            tabs,
            terminal,
            inspector: room(inspector),
            footer,
            tree_divider,
            inspector_divider,
            tree_box: tree,
            inspector_box: inspector,
            tab_rule,
            footer_rule,
            tiles: middle,
        }
    }
}

/// ADR-0068: the tabs a layout is when it is one group of agents' tabs (or nothing), as the app keeps them before any tiling: the
/// agents in order and the one in front. `None` for anything else (a split, another panel, a pane following something, a maximized
/// pane, the same agent twice).
fn classic_of(ws: &layout_engine::Workspace) -> Option<(Vec<String>, usize)> {
    if ws.zoom.is_some() {
        return None;
    }
    let agent = |p: &layout_tree::Pane| {
        (p.panel == "agent")
            .then(|| p.bound_agent())
            .flatten()
            .map(str::to_string)
    };
    match &ws.layout.root {
        layout_tree::Node::Pane(p) if p.panel == "empty" && p.bind.is_none() => {
            Some((Vec::new(), 0))
        }
        layout_tree::Node::Pane(p) => agent(p).map(|a| (vec![a], 0)),
        layout_tree::Node::Tabs { active, children } => {
            let agents: Vec<String> = children.iter().map(agent).collect::<Option<_>>()?;
            let mut unique = agents.clone();
            unique.sort();
            unique.dedup();
            let clamped = (*active).min(agents.len().saturating_sub(1));
            (unique.len() == agents.len()).then_some((agents, clamped))
        }
        layout_tree::Node::Split { .. } => None,
    }
}

/// The footer's keys as they fit beside the notice: whole items (the words between ` · `), as many as fit from the first, never a
/// word cut in half; and the mouse state after them, kept when the footer has room for it and a few keys too (whether the mouse is
/// held is what decides whether text can be selected), or `state`, the same without its key, where the whole does not fit. The notice
/// is never shortened here.
fn footer_fit(
    width: usize,
    notice: &str,
    keys: &str,
    mouse: &str,
    state: &str,
) -> (String, Option<String>) {
    let mut room = width.saturating_sub(text_width(notice));
    let mouse = [mouse, state]
        .into_iter()
        .map(|m| format!(" · {m}"))
        .find(|m| room >= text_width(m) + FOOTER_KEYS);
    room -= mouse.as_deref().map_or(0, text_width);
    let mut shown = String::new();
    for item in keys.split(" · ") {
        let add = if shown.is_empty() {
            item.to_string()
        } else {
            format!(" · {item}")
        };
        if text_width(&add) > room {
            break;
        }
        room -= text_width(&add);
        shown.push_str(&add);
    }
    (shown, mouse)
}

/// The columns the footer keeps for keys before it shows the mouse state too.
const FOOTER_KEYS: usize = 40;

/// What needs the user, in a colour that reads on a dark and on a light background alike (the review: yellow was unreadable on
/// white): a burnt orange (palette 166, #d75f00) where there are 256 colours, red with 16 (yellow is the theme's, often pale), bold
/// in every mode, bold alone without colour.
///
/// It is the floor of ADR-0113 (decision 3): never a theme's colour, and on the user's terminal's own background (`Color::Reset`)
/// whatever background a theme gives the part of the window it is in, so no theme can hide it.
pub fn attention_style(colors: ColorMode) -> Style {
    let bold = Style::default()
        .add_modifier(Modifier::BOLD)
        .bg(Color::Reset);
    match colors {
        ColorMode::Mono => bold,
        ColorMode::Ansi16 => bold.fg(Color::Red),
        ColorMode::Full | ColorMode::Ansi256 => bold.fg(Color::Indexed(166)),
    }
}

/// M6.7: the finished mark's colour: the Finished green (the theme's `state-finished`, readable on its agents list, under a theme;
/// the terminal's green otherwise), the check alone without colour (plain, where "needs you" is bold); never the attention style, so it cannot be read as
/// "needs you".
pub fn finished_style(colors: ColorMode, look: Option<&crate::theme::map::Shell>) -> Style {
    match (colors, look) {
        (ColorMode::Mono, _) => Style::default(),
        (_, Some(l)) => Style::default().fg(l.styles.finished),
        _ => Style::default().fg(Color::Green),
    }
}

/// Nothing open (as the web's welcome): what to do first, the agents running now (those that need the user marked), and the two
/// keys that find everything else. Centred in the pane, at most 64 columns wide.
fn welcome(
    s: &Screen<'_>,
    area: Rect,
    buf: &mut ratatui::buffer::Buffer,
    (strong, dim, attention): (Style, Style, Style),
) {
    let width = area.width.min(64);
    let inner = Rect {
        x: area.x.saturating_add((area.width - width) / 2),
        width,
        ..area
    };
    let w = usize::from(width);
    let mut lines: Vec<Line<'_>> = vec![Line::styled(
        (s.t)(key!("tui-app-welcome-title"), &[]),
        strong,
    )];
    for l in wrap(&(s.t)(key!("tui-app-no-agent"), &[]), w) {
        lines.push(Line::styled(l, dim));
    }
    lines.push(Line::raw(""));
    lines.push(Line::from(vec![
        Span::styled("s  ", strong),
        Span::raw((s.t)(key!("tui-app-welcome-start"), &[])),
    ]));
    lines.push(Line::raw(""));
    lines.push(Line::styled(
        (s.t)(key!("tui-app-welcome-running"), &[]),
        strong,
    ));
    let agents: Vec<&Row> = s.rows.iter().filter(|r| !r.header && r.running).collect();
    if agents.is_empty() {
        lines.push(Line::styled((s.t)(key!("tui-app-welcome-none"), &[]), dim));
    }
    // Those that need the user first, then the others, as many as there is room for (six, like the web).
    let mut shown: Vec<&&Row> = agents.iter().filter(|r| r.needs_you).collect();
    shown.extend(agents.iter().filter(|r| !r.needs_you));
    for r in shown.into_iter().take(6) {
        let (label, gap, state) = tree_row_fit(w, r.label.trim_start(), &r.state, r.needs_you);
        let mark = if r.needs_you { "! " } else { "  " };
        lines.push(Line::from(vec![
            Span::styled(
                mark,
                if r.needs_you {
                    attention
                } else {
                    Style::default()
                },
            ),
            Span::raw(label),
            Span::raw(" ".repeat(gap)),
            Span::styled(state, if r.needs_you { attention } else { dim }),
        ]));
    }
    lines.push(Line::raw(""));
    for (k, what) in [
        ("Ctrl K", key!("tui-app-welcome-search")),
        ("N", key!("tui-app-welcome-next")),
    ] {
        lines.push(Line::from(vec![
            Span::styled(format!("{k:<8}"), strong),
            Span::styled((s.t)(what, &[]), dim),
        ]));
    }
    // A little air above it when the pane is tall enough.
    let top = u16::try_from(lines.len())
        .ok()
        .and_then(|n| area.height.checked_sub(n))
        .map_or(0, |free| (free / 3).min(4));
    let inner = Rect {
        y: inner.y.saturating_add(top),
        height: inner.height.saturating_sub(top),
        ..inner
    };
    Paragraph::new(lines).render(inner, buf);
}

/// Fit the label, gap and right-aligned state to the row's display width, including two marker cells.
/// A waiting agent keeps room for its name even in a narrow tree. Other labels keep up to ten
/// columns before the state, which disappears when fewer than three columns remain for it.
fn tree_row_fit(
    width: usize,
    label: &str,
    state: &str,
    needs_you: bool,
) -> (String, usize, String) {
    let room = width.saturating_sub(2);
    if state.is_empty() {
        return (clip_to(label, room), 0, String::new());
    }
    let (label, state) = if needs_you {
        // The marker already signals attention. Don't spend the last name cells on indentation.
        let keep = (room / 2).min(6);
        let label = if room < text_width(state) + 1 + keep {
            label.trim_start()
        } else {
            label
        };
        if room < 4 {
            return (clip_to(label, room), 0, String::new());
        }
        let state_room = room.saturating_sub(keep.min(text_width(label)) + 1);
        (label, clip_to(state, state_room))
    } else {
        let keep = text_width(label).min(10);
        let state_room = room.saturating_sub(keep + 1);
        if state_room < 3 {
            return (clip_to(label, room), 0, String::new());
        }
        (label, clip_to(state, state_room))
    };
    let label_room = room.saturating_sub(text_width(&state) + 1);
    let label = if label_room == 0 {
        String::new()
    } else {
        clip_to(label, label_room)
    };
    let gap = room.saturating_sub(text_width(&label) + text_width(&state));
    (label, gap, state)
}

/// `s` cut to `most` columns, with an ellipsis when it was longer.
pub(crate) fn clip_to(s: &str, most: usize) -> String {
    if most == 0 {
        return String::new();
    }
    if text_width(s) <= most {
        return s.to_string();
    }
    let mut out = String::new();
    for c in s.chars() {
        let mut b = [0u8; 4];
        if text_width(&out) + text_width(c.encode_utf8(&mut b)) + 1 > most {
            break;
        }
        out.push(c);
    }
    out.push('…');
    out
}

/// A long notice grows upwards from the footer until the body is full.
pub fn note_area(body: Rect, lines: &[String]) -> Rect {
    let width = body.width.saturating_sub(2).max(1).min(body.width);
    let inner = usize::from(width.saturating_sub(4)).max(1);
    let rows: usize = lines.iter().map(|l| wrap(l, inner).len()).sum();
    let height = u16::try_from(rows + 2).unwrap_or(u16::MAX).min(body.height);
    Rect {
        x: body.x.saturating_add((body.width - width) / 2),
        y: body.bottom().saturating_sub(height),
        width,
        height,
    }
}

/// Reserve the copy or close hint first. Mark a cut message at its last visible row.
fn note_rows(lines: &[String], width: usize, height: usize) -> Vec<String> {
    let Some((hint, body)) = lines.split_last() else {
        return Vec::new();
    };
    let mut hint = wrap(hint, width);
    let room = height.saturating_sub(hint.len());
    let mut rows: Vec<_> = body
        .iter()
        .flat_map(|line| wrap(line, width))
        .take(room + 1)
        .collect();
    for (part, limit) in [(&mut rows, room), (&mut hint, height)] {
        if part.len() > limit {
            part.truncate(limit);
            if let Some(last) = part.last_mut() {
                last.push('…');
                *last = clip_to(last, width);
            }
        }
    }
    rows.extend(hint);
    rows
}

/// The box a question is asked in, in the middle of `area`, and its lines wrapped to the box: as wide as its longest line (up to the
/// screen less a margin), as tall as the wrapped lines. Lines that do not fit the screen's height are cut at the bottom.
pub fn dialog_layout(area: Rect, lines: &[String]) -> (Rect, Vec<String>) {
    let most = area.width.saturating_sub(4).max(1).min(area.width);
    let longest = lines.iter().map(|l| text_width(l)).max().unwrap_or(0);
    let width = u16::try_from(longest + 4)
        .unwrap_or(u16::MAX)
        .clamp(24.min(most), most);
    let inner = usize::from(width.saturating_sub(4)).max(1);
    let wrapped: Vec<String> = lines.iter().flat_map(|l| wrap(l, inner)).collect();
    let height = u16::try_from(wrapped.len() + 2)
        .unwrap_or(u16::MAX)
        .min(area.height.saturating_sub(2).max(1).min(area.height));
    let r = Rect {
        x: area.x.saturating_add((area.width - width) / 2),
        y: area.y.saturating_add((area.height - height) / 2),
        width,
        height,
    };
    (r, wrapped)
}

/// Whether a question's box shows every one of its lines in `area` (a box taller than the window is cut at its bottom). ADR-0101 with
/// Codex's re-review: an "always" answer is taken only from a box that shows all of it.
pub fn dialog_fits(area: Rect, lines: &[String]) -> bool {
    let (r, wrapped) = dialog_layout(area, lines);
    usize::from(r.height) >= wrapped.len() + 2
}

/// ADR-0150: one page of a long text in a question's box, so the box shows every line it is given: the `head` lines, a blank line, the
/// rows of `body` from row `top` (each line wrapped to the box; its leading spaces kept, as no-break spaces, so an indented line stays
/// indented) and the `foot` lines. Returns the lines to show, the `top` it settled on (never past the last page) and how many body
/// rows a page holds.
pub fn text_page(
    area: Rect,
    head: &[String],
    body: &[String],
    top: usize,
    foot: &[String],
) -> (Vec<String>, usize, usize) {
    let most = area.width.saturating_sub(4).max(1).min(area.width);
    let inner = usize::from(most.saturating_sub(4)).max(1);
    let rows =
        |lines: &[String]| -> Vec<String> { lines.iter().flat_map(|l| wrap(l, inner)).collect() };
    let (head, foot) = (rows(head), rows(foot));
    let body: Vec<String> = body
        .iter()
        .flat_map(|l| {
            let indent = l.len() - l.trim_start_matches(' ').len();
            wrap(
                &format!("{}{}", "\u{a0}".repeat(indent), &l[indent..]),
                inner,
            )
        })
        .collect();
    let capacity =
        usize::from(area.height.saturating_sub(2).max(1).min(area.height)).saturating_sub(2);
    let room = capacity.saturating_sub(head.len() + foot.len() + 1).max(1);
    let top = top.min(body.len().saturating_sub(room));
    let mut out = head;
    out.push(String::new());
    out.extend(body.into_iter().skip(top).take(room));
    out.extend(foot);
    (out, top, room)
}

pub fn text_width(s: &str) -> usize {
    Span::raw(s).width()
}

/// `s` cut to at most `max` display columns (wide characters count two), with an ellipsis when something was cut.
fn fit_width(s: &str, max: usize) -> String {
    if text_width(s) <= max {
        return s.to_string();
    }
    let mut out = String::new();
    let mut used = 0;
    for c in s.chars() {
        let w = text_width(c.encode_utf8(&mut [0; 4]));
        if used + w + 1 > max {
            break;
        }
        out.push(c);
        used += w;
    }
    out.push('…');
    out
}

/// One line broken at spaces into lines at most `width` columns wide; a word longer than that is broken where it reaches the edge.
fn wrap(line: &str, width: usize) -> Vec<String> {
    let mut out = Vec::new();
    let mut now = String::new();
    for word in line.split(' ') {
        let gap = usize::from(!now.is_empty());
        if !now.is_empty() && text_width(&now) + gap + text_width(word) > width {
            out.push(std::mem::take(&mut now));
        } else if gap == 1 {
            now.push(' ');
        }
        for c in word.chars() {
            let mut b = [0u8; 4];
            if text_width(&now) + text_width(c.encode_utf8(&mut b)) > width && !now.is_empty() {
                out.push(std::mem::take(&mut now));
            }
            now.push(c);
        }
    }
    out.push(now);
    out
}

/// Which of a question's lines is at a cell of the window: `None` outside the box (a click there cancels), `Some(None)` on the box
/// but not on a line (its border, a cut line), `Some(Some(i))` on line `i` (any of its wrapped rows).
pub fn dialog_line_at(area: Rect, lines: &[String], col: u16, row: u16) -> Option<Option<usize>> {
    let (r, _) = dialog_layout(area, lines);
    if !r.contains(Position { x: col, y: row }) {
        return None;
    }
    let inner = usize::from(r.width.saturating_sub(4)).max(1);
    let last = r.y.saturating_add(r.height.saturating_sub(1));
    if row <= r.y || row >= last {
        return Some(None);
    }
    let mut at = usize::from(row - r.y - 1);
    for (i, l) in lines.iter().enumerate() {
        let rows = wrap(l, inner).len();
        if at < rows {
            return Some(Some(i));
        }
        at -= rows;
    }
    Some(None)
}

/// The key a question reads for an event while it is open, as the questions read keys (arrows as `j` / `k`, Left and Backspace as
/// DEL, Right and Enter as CR): a click outside the box is Esc, a click on a numbered line (`3  Codex`) is its number.
pub fn dialog_key(event: &Event, area: Rect, lines: &[String]) -> Option<u8> {
    match event {
        Event::Key(k) => match *k {
            Key::Char(c) if c.is_ascii() => u8::try_from(c).ok(),
            Key::Ctrl(c) if c.is_ascii_alphabetic() => {
                u8::try_from(c.to_ascii_lowercase()).ok().map(|b| b & 0x1f)
            }
            Key::Enter | Key::Right => Some(b'\r'),
            Key::Esc => Some(0x1b),
            Key::Up => Some(b'k'),
            Key::Down => Some(b'j'),
            Key::Left | Key::Backspace => Some(0x7f),
            _ => None,
        },
        Event::Mouse(Mouse {
            kind: MouseKind::Down,
            col,
            row,
            button: 0,
            ..
        }) => match dialog_line_at(area, lines, *col, *row) {
            None => Some(0x1b),
            Some(Some(i)) => {
                let line = lines[i].trim_start();
                let mut chars = line.chars();
                match (chars.next(), chars.next()) {
                    (Some(d @ '1'..='9'), Some(' ')) => u8::try_from(d).ok(),
                    _ => None,
                }
            }
            Some(None) => None,
        },
        _ => None,
    }
}

/// [`dialog_key`] for a box with a line typed into (the start's typed setting): the arrows are no key there, so they never stand for
/// the letters (k, j) or the Backspace and Enter they are in a list.
pub fn text_dialog_key(event: &Event, area: Rect, lines: &[String]) -> Option<u8> {
    match event {
        Event::Key(Key::Up | Key::Down | Key::Left | Key::Right) => None,
        e => dialog_key(e, area, lines),
    }
}

/// A label on the bottom border, away from the deadline and outside the question's lines.
pub struct PausedView {
    rect: Rect,
    word: String,
}

impl PausedView {
    pub fn for_box(area: Rect, lines: &[String], t: Text<'_>) -> Option<Self> {
        let (rect, _) = dialog_layout(area, lines);
        let word = t(key!("tui-view-paused"), &[]);
        (rect.height >= 3 && text_width(&word) + 4 <= usize::from(rect.width))
            .then_some(Self { rect, word })
    }

    pub fn paint(self, f: &mut Frame<'_>) {
        f.buffer_mut().set_string(
            self.rect.x + 2,
            self.rect.bottom() - 1,
            self.word,
            Style::default().add_modifier(Modifier::BOLD),
        );
    }
}

fn dialog(area: Rect, buf: &mut ratatui::buffer::Buffer, lines: &[String]) {
    let (r, wrapped) = dialog_layout(area, lines);
    Clear.render(r, buf);
    let block = Block::bordered();
    let inner = block.inner(r);
    block.render(r, buf);
    let inner = Rect {
        x: inner.x.saturating_add(1),
        width: inner.width.saturating_sub(2),
        ..inner
    };
    Paragraph::new(wrapped.into_iter().map(Line::raw).collect::<Vec<_>>()).render(inner, buf);
}

/// The shell's event for a terminal event read with crossterm; `None` for what the shell does not use (key releases, focus changes,
/// mouse moves without a button).
pub fn event_from(ev: &crossterm::event::Event) -> Option<Event> {
    use crossterm::event::{
        Event as E, KeyCode, KeyEventKind, KeyModifiers, MouseButton, MouseEventKind,
    };
    Some(match ev {
        E::Key(k) if k.kind != KeyEventKind::Release => {
            let ctrl = k.modifiers.contains(KeyModifiers::CONTROL);
            let alt = k.modifiers.contains(KeyModifiers::ALT);
            Event::Key(match k.code {
                // AltGr arrives as Ctrl+Alt with the character it makes (`@`, `{`, `]`, and `i` on Turkish Q): that is text, not a
                // shortcut.
                KeyCode::Char(c) if ctrl && alt => Key::Char(c),
                // A terminal sends Ctrl-\\ ] ^ _ as 0x1c..0x1f, which crossterm reports as Ctrl with the digits 4..7.
                KeyCode::Char(c @ '4'..='7') if ctrl => {
                    Key::Ctrl(['\\', ']', '^', '_'][usize::from(c as u8 - b'4')])
                }
                KeyCode::Char(c) if ctrl => Key::Ctrl(c.to_ascii_lowercase()),
                KeyCode::Char(c) if alt => Key::Alt(c),
                KeyCode::Char(c) => Key::Char(c),
                KeyCode::Enter => Key::Enter,
                KeyCode::Esc => Key::Esc,
                KeyCode::Tab => Key::Tab,
                KeyCode::BackTab => Key::BackTab,
                KeyCode::Backspace => Key::Backspace,
                KeyCode::Delete => Key::Delete,
                KeyCode::Up => Key::Up,
                KeyCode::Down => Key::Down,
                KeyCode::Left => Key::Left,
                KeyCode::Right => Key::Right,
                KeyCode::Home => Key::Home,
                KeyCode::End => Key::End,
                KeyCode::PageUp => Key::PageUp,
                KeyCode::PageDown => Key::PageDown,
                KeyCode::F(n) => Key::F(n),
                _ => return None,
            })
        }
        E::Mouse(m) => {
            let kind = match m.kind {
                MouseEventKind::Down(MouseButton::Left) => MouseKind::Down,
                MouseEventKind::Drag(MouseButton::Left) => MouseKind::Drag,
                MouseEventKind::Up(MouseButton::Left) => MouseKind::Up,
                MouseEventKind::ScrollUp => MouseKind::ScrollUp,
                MouseEventKind::ScrollDown => MouseKind::ScrollDown,
                _ => return None,
            };
            let mut mods = 0u8;
            if m.modifiers.contains(KeyModifiers::SHIFT) {
                mods |= SHIFT;
            }
            if m.modifiers.contains(KeyModifiers::ALT) {
                mods |= crate::termio::ALT;
            }
            if m.modifiers.contains(KeyModifiers::CONTROL) {
                mods |= CTRL;
            }
            Event::Mouse(Mouse {
                kind,
                col: m.column,
                row: m.row,
                mods,
                ..Default::default()
            })
        }
        E::Paste(text) => Event::Paste(text.clone()),
        E::Resize(cols, rows) => Event::Resize {
            cols: *cols,
            rows: *rows,
        },
        _ => return None,
    })
}

/// The next selectable row after (or before) `at`; `at` itself when there is none that way.
fn step_row(rows: &[Row], at: usize, down: bool) -> usize {
    let found = if down {
        (at + 1..rows.len()).find(|&i| !rows[i].header)
    } else {
        (0..at).rev().find(|&i| !rows[i].header)
    };
    found.unwrap_or(at)
}

/// `at`, or the nearest selectable row from it (first in the preferred direction) when `at` is a heading.
fn settle(rows: &[Row], at: usize, down: bool) -> usize {
    match rows.get(at) {
        Some(r) if r.header => {
            let first = step_row(rows, at, down);
            if first == at {
                step_row(rows, at, !down)
            } else {
                first
            }
        }
        _ => at,
    }
}

/// Whether every word of the query appears in the label (case already folded by the caller).
fn matches(label: &str, query: &str) -> bool {
    query.split_whitespace().all(|w| label.contains(w))
}

/// The first tree row shown, so the selected row stays on screen.
/// The tree's rows in view: the first one shown, and the machine heading kept at the top while that machine's agents scroll below
/// it (TUI review: headings scrolled out of view). With a kept heading the rows start one line lower.
fn tree_window(selected: usize, height: u16, rows: &[Row]) -> (usize, Option<usize>) {
    let top = tree_top(selected, height, rows.len());
    if top == 0 || height < 3 {
        return (top, None);
    }
    let first = tree_top(selected, height - 1, rows.len());
    match rows[..=first.min(rows.len().saturating_sub(1))]
        .iter()
        .rposition(|r| r.header && !r.group)
    {
        Some(m) if m < first => (first, Some(m)),
        _ => (top, None),
    }
}

fn tree_top(selected: usize, height: u16, rows: usize) -> usize {
    let h = usize::from(height.max(1));
    if rows <= h {
        0
    } else {
        selected.saturating_sub(h - 1).min(rows - h)
    }
}

/// A tab's text: its Alt number (1..9) and the agent's label (its id when the tree does not list it any more).
fn tab_label(i: usize, id: &str, rows: &[Row]) -> String {
    // t-19446: no hub has answered yet (no rows at all): a tab kept from last time is not shown, rather than as its raw id
    // ("laptop/agent-2"); it comes back with its name once the hub answers.
    if rows.is_empty() {
        return String::new();
    }
    let name = rows
        .iter()
        .find(|r| r.id == id)
        .map_or(id, |r| r.label.trim_start());
    // An agent that needs the user says so in its tab too.
    let mark = if rows.iter().any(|r| r.id == id && r.needs_you) {
        "! "
    } else {
        ""
    };
    if i < 9 {
        format!(" {} {mark}{name} ", i + 1)
    } else {
        format!(" {mark}{name} ")
    }
}

fn tabs_width(tabs: &[String], rows: &[Row]) -> usize {
    // A tab that is not shown (t-19446) takes no room and no gap.
    let (sum, shown) = tabs
        .iter()
        .enumerate()
        .map(|(i, id)| text_width(&tab_label(i, id, rows)))
        .filter(|w| *w > 0)
        .fold((0usize, 0usize), |(sum, n), w| (sum + w, n + 1));
    sum.saturating_add(shown.saturating_sub(1))
}

fn waiting_note(
    tabs: &[String],
    active: Option<&str>,
    rows: &[Row],
    used: usize,
    bar_width: u16,
    t: Text<'_>,
) -> Option<(String, usize)> {
    if tabs.is_empty() {
        return None;
    }
    let waiting = rows
        .iter()
        .filter(|r| !r.header && r.needs_you && Some(r.id.as_str()) != active)
        .count();
    if waiting == 0 {
        return None;
    }
    let full = format!(
        "! {}",
        t(
            key!("tui-app-tabs-waiting"),
            &[(
                "count",
                Arg::Num(i64::try_from(waiting).unwrap_or(i64::MAX))
            )]
        )
    );
    let free = usize::from(bar_width).saturating_sub(used);
    let note = if text_width(&full) < free {
        full
    } else {
        format!("! {waiting}")
    };
    let width = text_width(&note).min(usize::from(bar_width));
    Some((note, width))
}

/// The tab under a column of the tab bar, with the widths [`App::draw`] gives them.
fn tab_at(tabs: &[String], rows: &[Row], bar: Rect, col: u16) -> Option<usize> {
    if col >= bar.right() {
        return None;
    }
    let mut x = bar.x;
    for (i, id) in tabs.iter().enumerate() {
        let w = u16::try_from(text_width(&tab_label(i, id, rows))).unwrap_or(u16::MAX);
        if w == 0 {
            continue;
        }
        if col >= x && col < x.saturating_add(w) {
            return Some(i);
        }
        x = x.saturating_add(w).saturating_add(1);
    }
    None
}

/// The bytes an xterm-style terminal sends for a key; arrows follow the agent's cursor-key mode.
fn key_bytes(k: &Key, modes: Modes) -> Option<Vec<u8>> {
    let csi = |s: &str| format!("\x1b[{s}").into_bytes();
    let arrow = |c: char| {
        if modes.application_cursor {
            format!("\x1bO{c}").into_bytes()
        } else {
            format!("\x1b[{c}").into_bytes()
        }
    };
    Some(match k {
        Key::Char(c) => c.to_string().into_bytes(),
        Key::Ctrl(c) => {
            let b = u8::try_from(*c).ok()?;
            match b {
                b'@'..=b'_' => vec![b - b'@'],
                b'a'..=b'z' => vec![b - b'a' + 1],
                b' ' => vec![0],
                _ => return None,
            }
        }
        Key::Alt(c) => {
            let mut v = vec![0x1b];
            v.extend(c.to_string().into_bytes());
            v
        }
        Key::Enter => vec![b'\r'],
        Key::Esc => vec![0x1b],
        Key::Tab => vec![b'\t'],
        Key::BackTab => csi("Z"),
        Key::Backspace => vec![0x7f],
        Key::Delete => csi("3~"),
        Key::Up => arrow('A'),
        Key::Down => arrow('B'),
        Key::Right => arrow('C'),
        Key::Left => arrow('D'),
        Key::Home => arrow('H'),
        Key::End => arrow('F'),
        Key::PageUp => csi("5~"),
        Key::PageDown => csi("6~"),
        Key::F(n @ 1..=4) => format!("\x1bO{}", char::from(b'P' + n - 1)).into_bytes(),
        Key::F(n @ 5..=12) => csi(&format!(
            "{}~",
            [15, 17, 18, 19, 20, 21, 23, 24][usize::from(n - 5)]
        )),
        Key::F(_) => return None,
    })
}

#[cfg(test)]
mod tests;
