//! Keys and navigation: handling events, tabs, panes, focus, opening and closing.

use super::*;

impl App {
    /// Handles one event and returns what the caller must do, in order.
    pub fn handle(&mut self, event: Event, cx: &Ctx<'_>) -> Vec<Action> {
        self.handle_at(event, cx, std::time::Instant::now())
    }

    /// [`App::handle`] at the time `now` (a chord's second key counts only within [`crate::keys::map::CHORD_WAIT`] of its first).
    pub fn handle_at(
        &mut self,
        event: Event,
        cx: &Ctx<'_>,
        now: std::time::Instant,
    ) -> Vec<Action> {
        let mut out = Vec::new();
        let tab_before = self.active_agent().map(str::to_string);
        // The rows may have changed since the last event (agents come and go): never act on a heading.
        self.selected = settle(
            cx.rows,
            self.selected.min(cx.rows.len().saturating_sub(1)),
            true,
        );
        self.settle_layout(cx.rows);
        // A press the program has is forgotten, with no release, when the program itself switched the mouse off.
        if cx.prog.track == Track::Off {
            self.forwarding = None;
        }
        let mut area = cx.area;
        match event {
            Event::Resize { cols, rows } => {
                area = Rect {
                    width: cols,
                    height: rows,
                    ..area
                }
            }
            Event::Paste(text) => {
                if self.palette.is_some() {
                    self.palette_type(&text, cx);
                } else if self.focus == Focus::Terminal && self.active_agent().is_some() {
                    self.scroll = 0;
                    out.push(Action::Input(paste_bytes(&text, cx.modes.bracketed_paste)));
                }
            }
            Event::Key(k) => self.key(k, cx, &mut out, now),
            Event::Mouse(m) => self.mouse(m, cx, area, &mut out),
        }
        self.settle_layout(cx.rows);
        self.track_pane_focus();
        // The tree (and so the inspector) follows the tab brought to the front.
        let tab_now = self.active_agent().map(str::to_string);
        // A press the program has ends here when its pane is no longer under the pointer's hand: the palette opened, a box covers it,
        // the mouse was given back to the terminal, or another tab came to the front. The program gets its release.
        if self.forwarding.is_some()
            && (self.palette.is_some() || cx.covered || !self.mouse || tab_now != tab_before)
        {
            self.release_press(&mut out);
        }
        if tab_now != tab_before {
            self.selection = None;
            self.scroll = 0;
            if let Some(i) = tab_now
                .as_deref()
                .and_then(|id| cx.rows.iter().position(|r| !r.header && r.id == id))
            {
                self.selected = i;
            }
        }
        // A window narrowed under the inspector takes the keyboard back to the tree.
        if self.focus == Focus::Inspector && self.areas(area).inspector.width == 0 {
            self.focus = Focus::Tree;
        }
        self.selected = settle(
            cx.rows,
            self.selected.min(cx.rows.len().saturating_sub(1)),
            true,
        );
        let term = self.areas(area).terminal;
        let size = (term.width, term.height);
        if self.active_agent().is_some() && self.pane != Some(size) {
            self.pane = Some(size);
            out.push(Action::PaneSize {
                cols: size.0,
                rows: size.1,
            });
        }
        out
    }

    /// The row of the agent in front (its tab) when it has a request of its own waiting: what its Alt keys answer.
    pub(super) fn tab_request<'r>(&self, rows: &'r [Row]) -> Option<&'r Row> {
        let id = self.active_agent()?;
        rows.iter()
            .find(|r| r.id == id && r.request && !r.approval.is_empty())
    }

    pub(super) fn key(
        &mut self,
        k: Key,
        cx: &Ctx<'_>,
        out: &mut Vec<Action>,
        now: std::time::Instant,
    ) {
        if self.selection.is_some() {
            self.selection = None;
        }
        if self.palette.is_some() {
            self.chord = None;
            self.palette_key(k, cx, out);
            return;
        }
        // ADR-0068 decision 6: the commands' keys, as the keybindings file leaves them (by default Alt+1..9 pick a tab, Alt+K opens
        // the commands and Alt+M takes or releases the mouse wherever the keyboard is; inside a tab every other key is the agent's).
        let tab = self.focus == Focus::Terminal;
        let stroke = crate::keys::strokes::stroke_of(&k);
        match self.keys.press(
            stroke.as_ref(),
            self.focus == Focus::Tree,
            tab,
            now,
            &mut self.chord,
        ) {
            crate::keys::Press::Run(act) => {
                self.run_act(act, cx, out);
                return;
            }
            crate::keys::Press::Wait | crate::keys::Press::Taken => return,
            crate::keys::Press::Pass => {}
        }
        match k {
            // ADR-0101: Alt+A asks to allow the request of the agent in front always (the request box confirms it with one key), only
            // while that request offers it; otherwise it is the agent's key, as Alt+Y and Alt+N are without a request.
            Key::Alt('a' | 'A') if self.focus == Focus::Terminal => {
                if let Some(r) = self.tab_request(cx.rows).filter(|r| r.request_always) {
                    out.push(Action::Answer {
                        agent: r.id.clone(),
                        approval: r.approval.clone(),
                        answer: crate::client::Answer::AllowAlways,
                    });
                    return;
                }
            }
            // Alt+Y / Alt+N answer the request of the agent in front (the caller shows it first when it is not in view); without
            // one they are the agent's keys, never an answer to another agent's request.
            Key::Alt(c @ ('y' | 'Y' | 'n' | 'N')) if self.focus == Focus::Terminal => {
                if let Some(r) = self.tab_request(cx.rows) {
                    out.push(Action::Answer {
                        agent: r.id.clone(),
                        approval: r.approval.clone(),
                        answer: if c.eq_ignore_ascii_case(&'y') {
                            crate::client::Answer::Allow
                        } else {
                            crate::client::Answer::Deny
                        },
                    });
                    return;
                }
            }
            _ => {}
        }
        match self.focus {
            Focus::Terminal => match k {
                Key::Ctrl(DETACH) | Key::F(BACK) => self.focus = Focus::Tree,
                k if self.active_agent().is_some() => {
                    if let Some(bytes) = key_bytes(&k, cx.modes) {
                        // Typing goes to the agent at its live bottom.
                        self.scroll = 0;
                        out.push(Action::Input(bytes));
                    }
                }
                _ => self.focus = Focus::Tree,
            },
            Focus::Tree => match k {
                Key::Up | Key::Char('k') => self.selected = step_row(cx.rows, self.selected, false),
                Key::Down | Key::Char('j') => {
                    self.selected = step_row(cx.rows, self.selected, true)
                }
                Key::Home => self.selected = settle(cx.rows, 0, true),
                Key::End => self.selected = settle(cx.rows, cx.rows.len().saturating_sub(1), false),
                Key::Enter => {
                    if let Some(row) = cx.rows.get(self.selected) {
                        self.enter(&row.clone(), out);
                    }
                }
                // N (the next that needs you, as in the web window) and w (close the tab) are commands ([`crate::keys`]); a
                // lowercase n stays the caller's ("no" to a request).
                Key::Char('<') => self.tree_width = self.tree_width.saturating_sub(2).max(MIN_TREE),
                Key::Char('>') => {
                    self.tree_width = self.tree_width.saturating_add(2);
                    let max_w = self.areas(cx.area).tree_box.width;
                    self.tree_width = self
                        .tree_width
                        .min(max_w.max(MIN_TREE.min(self.tree_width)));
                }
                k => self.common(k, cx, out),
            },
            Focus::Inspector => match k {
                Key::Esc => self.focus = Focus::Tree,
                k => self.common(k, cx, out),
            },
        }
    }

    /// Keys shared by the tree and the inspector. The commands' keys (the layout presets 1-6, z, h, l, Ctrl+K, m, i, q and the
    /// caller's letters) were looked up before ([`crate::keys`]); what is left moves the keyboard, answers, or goes to the caller.
    pub(super) fn common(&mut self, k: Key, cx: &Ctx<'_>, out: &mut Vec<Action>) {
        let area = cx.area;
        match k {
            Key::Tab => self.focus = self.next_focus(true, area),
            Key::BackTab => self.focus = self.next_focus(false, area),
            // Alt+Y / Alt+N answer in the list as y / n do (the same keys as inside a tab).
            Key::Alt(c @ ('y' | 'Y' | 'n' | 'N')) => {
                out.push(Action::Command(c.to_ascii_lowercase()))
            }
            Key::Ctrl('c') => out.push(Action::Quit),
            // ADR-0101: never "always" from the list, where `a` is Ask: a one-letter case difference must not be the gap between a single
            // and a remembered answer. Enter opens the request (its tab, where Alt+A answers so), or the commands name it.
            Key::Char(ALLOW_ALWAYS | START_HELPER) => {}
            Key::Char(c) if c.is_alphanumeric() => out.push(Action::Command(c)),
            _ => {}
        }
    }

    /// Takes or releases the mouse (`m`, Alt+M).
    pub(super) fn toggle_mouse(&mut self, out: &mut Vec<Action>) {
        self.mouse = !self.mouse;
        self.drag = None;
        out.push(Action::MouseCapture(self.mouse));
    }

    /// The tab at place `n` (from 0): in a tiled layout, of the pane group in focus.
    pub(super) fn pick_tab(&mut self, n: usize) {
        match &self.tiled {
            Some(t) => {
                let tab =
                    t.ws.focus
                        .as_deref()
                        .and_then(|f| layout_engine::tabs_of(&t.ws.layout, f))
                        .and_then(|tabs| tabs.get(n))
                        .map(|p| p.id.clone());
                if let Some(pane) = tab {
                    self.layout_act(layout_engine::Action::Activate { pane });
                }
            }
            None if n < self.tabs.len() => self.active = n,
            None => {}
        }
    }

    /// Runs a command its key named ([`crate::keys::commands`]).
    pub(super) fn run_act(
        &mut self,
        act: crate::keys::commands::Act,
        cx: &Ctx<'_>,
        out: &mut Vec<Action>,
    ) {
        use crate::keys::commands::Act;
        match act {
            Act::Palette => self.palette = Some(Palette::default()),
            Act::NextNeedsYou => self.next_needs_you(cx.rows, out),
            Act::Tab(n) => self.pick_tab(n),
            Act::Mouse => self.toggle_mouse(out),
            Act::Inspector => self.toggle_inspector(cx.area),
            Act::CloseTab => self.close_tab(out),
            Act::CleanUpOld => out.push(Action::CleanUpOld),
            Act::CleanWorkspaces => out.push(Action::CleanWorkspaces),
            Act::RemoveAgentWorkspace => out.push(Action::RemoveAgentWorkspace),
            Act::Quit => out.push(Action::Quit),
            Act::Letter(c) => out.push(Action::Command(c)),
            Act::Preset(p) => self.apply_preset(p, cx.rows),
            Act::Maximize => self.toggle_maximize(),
            Act::StepPane(forward) => self.step_pane(forward, cx.area),
            Act::Split(d) => self.layout_command(Command::Split(d), cx, out),
            Act::ClosePane => self.layout_command(Command::ClosePane, cx, out),
            Act::SwapNext => self.layout_command(Command::SwapNext, cx, out),
            Act::MoveToNext => self.layout_command(Command::MoveToNext, cx, out),
            Act::TakeOut => self.layout_command(Command::TakeOut, cx, out),
            Act::Grow(d, more) => self.layout_command(Command::Grow(d, more), cx, out),
            Act::SaveLayoutAs => self.layout_command(Command::NameLayout, cx, out),
            Act::ResetLayout => self.layout_command(Command::ResetLayout, cx, out),
        }
    }

    /// ADR-0068: a preset over the agents already shown, then the others that have a terminal, in the tree's order.
    pub(super) fn apply_preset(&mut self, preset: Preset, rows: &[Row]) {
        let ws = self.workspace();
        let mut agents: Vec<String> = layout_tree::panes_of(&ws.layout.root)
            .iter()
            .filter_map(|p| p.bound_agent().map(str::to_string))
            .collect();
        for r in rows {
            if !r.header && r.terminal && !agents.contains(&r.id) {
                agents.push(r.id.clone());
            }
        }
        self.layout_act(layout_engine::Action::Preset { preset, agents });
    }

    /// Maximizes the pane in focus, or restores the layout when one is maximized.
    pub(super) fn toggle_maximize(&mut self) {
        let Some(t) = &self.tiled else { return };
        let action = match (&t.ws.zoom, &t.ws.focus) {
            (Some(_), _) => layout_engine::Action::Restore,
            (None, Some(f)) => layout_engine::Action::Maximize { pane: f.clone() },
            (None, None) => return,
        };
        self.layout_act(action);
    }

    /// The pane after (or before) the one in focus among those on screen, wrapping; in a window too small to tile, the next tab.
    pub(super) fn next_pane(&self, forward: bool, area: Rect) -> Option<String> {
        let t = self.tiled.as_ref()?;
        let placement = layout_view::place(&t.ws, self.middle(area));
        let order: Vec<String> = if placement.narrow {
            layout_tree::panes_of(&t.ws.layout.root)
                .iter()
                .map(|p| p.id.clone())
                .collect()
        } else {
            placement.panes.iter().map(|p| p.id.clone()).collect()
        };
        let n = order.len();
        if n < 2 {
            return None;
        }
        let at = order
            .iter()
            .position(|id| Some(id) == t.ws.focus.as_ref())
            .unwrap_or(0);
        Some(
            order[if forward {
                (at + 1) % n
            } else {
                (at + n - 1) % n
            }]
            .clone(),
        )
    }

    /// `h` / `l`: the keyboard's pane moves to the one before / after.
    pub(super) fn step_pane(&mut self, forward: bool, area: Rect) {
        if let Some(pane) = self.next_pane(forward, area) {
            self.layout_act(layout_engine::Action::Activate { pane });
        }
    }

    /// The split around the pane in focus that lays its children out in `direction`, and the child holding the pane: what Wider,
    /// Narrower, Taller and Shorter resize.
    pub(super) fn grow(&mut self, direction: SplitDirection, more: bool) {
        let Some(t) = &self.tiled else { return };
        let Some(focus) = t.ws.focus.clone() else {
            return;
        };
        let Some(path) = layout_engine::path_of(&t.ws.layout.root, &focus) else {
            return;
        };
        // The nearest split of that direction above the pane.
        let mut node = &t.ws.layout.root;
        let mut found: Option<(Vec<usize>, usize, usize)> = None;
        for (depth, &i) in path.iter().enumerate() {
            match node {
                layout_tree::Node::Split {
                    direction: d,
                    children,
                    ..
                } => {
                    if *d == direction {
                        found = Some((path[..depth].to_vec(), i, children.len()));
                    }
                    node = &children[i];
                }
                _ => break,
            }
        }
        let Some((split, i, n)) = found else { return };
        const STEP: f64 = 0.05;
        let action = if i + 1 < n {
            layout_engine::Action::Resize {
                path: split,
                index: i,
                delta: if more { STEP } else { -STEP },
            }
        } else {
            let Some(prev) = i.checked_sub(1) else {
                return;
            };
            layout_engine::Action::Resize {
                path: split,
                index: prev,
                delta: if more { -STEP } else { STEP },
            }
        };
        self.layout_act(action);
    }

    /// `i`: hides the inspector when it is in view, shows it (even in a narrow window) when it is not.
    pub(super) fn toggle_inspector(&mut self, area: Rect) {
        self.drag = None;
        self.inspector = if self.areas(area).inspector.width > 0 {
            Panel::Hidden
        } else {
            Panel::Shown
        };
        if self.focus == Focus::Inspector && self.inspector == Panel::Hidden {
            self.focus = Focus::Tree;
        }
    }

    pub(super) fn next_focus(&self, forward: bool, area: Rect) -> Focus {
        let mut order = vec![Focus::Tree];
        if self.active_agent().is_some() {
            order.push(Focus::Terminal);
        }
        if self.areas(area).inspector.width > 0 {
            order.push(Focus::Inspector);
        }
        let at = order.iter().position(|f| *f == self.focus).unwrap_or(0);
        let n = order.len();
        order[if forward {
            (at + 1) % n
        } else {
            (at + n - 1) % n
        }]
    }

    /// Enter on a row: its terminal in a tab, or its conversation when it has no terminal.
    pub(super) fn enter(&mut self, row: &Row, out: &mut Vec<Action>) {
        if !row.header {
            self.open(&row.id, out);
        }
    }

    /// Opens an agent in a tab (or brings its tab to the front) and gives it the keyboard. In a tiled layout: where it is shown, else
    /// in the pane in focus (filling it when it is empty, as a new tab there otherwise).
    pub(super) fn open(&mut self, id: &str, out: &mut Vec<Action>) {
        if self.tiled.is_some() {
            self.layout_act(layout_engine::Action::Open {
                agent: id.to_string(),
                background: false,
            });
            if self.active_agent().is_some() {
                self.focus = Focus::Terminal;
            }
            return;
        }
        if let Some(at) = self.tabs.iter().position(|t| t == id) {
            self.active = at;
        } else {
            self.tabs.push(id.to_string());
            self.active = self.tabs.len() - 1;
            out.push(Action::Open(id.to_string()));
        }
        self.focus = Focus::Terminal;
    }

    pub(super) fn close_tab(&mut self, out: &mut Vec<Action>) {
        if let Some(t) = &self.tiled {
            // The pane in focus closes; its agent keeps running (the caller says so).
            let Some(focus) = t.ws.focus.clone() else {
                return;
            };
            let agent = self.active_agent().map(str::to_string);
            if self.layout_act(layout_engine::Action::Close { pane: focus }) {
                if let Some(id) = agent.filter(|id| !self.shown(id)) {
                    out.push(Action::Close(id));
                }
            }
            return;
        }
        if self.active < self.tabs.len() {
            out.push(Action::Close(self.tabs.remove(self.active)));
            self.active = self.active.min(self.tabs.len().saturating_sub(1));
            if self.tabs.is_empty() {
                self.pane = None;
                if self.focus == Focus::Terminal {
                    self.focus = Focus::Tree;
                }
            }
        }
    }

    /// The next agent after the selected one that needs the user, wrapping around; it is selected and opened.
    pub(super) fn next_needs_you(&mut self, rows: &[Row], out: &mut Vec<Action>) {
        let n = rows.len();
        if let Some(i) = (1..=n)
            .map(|d| (self.selected + d) % n)
            .find(|&i| rows[i].needs_you && !rows[i].header)
        {
            self.selected = i;
            self.enter(&rows[i].clone(), out);
        }
    }
}
