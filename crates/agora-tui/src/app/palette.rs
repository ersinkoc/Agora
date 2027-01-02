//! The command palette: its commands, the layout commands, and typing in it.

use super::*;

impl App {
    pub(super) fn commands(&self, cx: &Ctx<'_>) -> Vec<(Command, String)> {
        let t = cx.t;
        // Naming a layout to save: one row, saving under what is typed once it can be a name.
        if let Some(p) = self.palette.as_ref().filter(|p| p.naming) {
            let name = p.query.trim().to_string();
            return vec![if crate::layout::store::file_name(&name).is_some() {
                (
                    Command::SaveLayout(name.clone()),
                    t(key!("tui-layout-cmd-save"), &[("name", Arg::Str(name))]),
                )
            } else {
                (
                    Command::SaveLayout(String::new()),
                    t(key!("tui-layout-name-hint"), &[]),
                )
            }];
        }
        let mut all: Vec<(Command, String)> = cx
            .rows
            .iter()
            .filter(|r| !r.header)
            .map(|r| {
                (
                    Command::Open(r.id.clone()),
                    t(
                        key!("tui-app-cmd-open"),
                        &[("name", Arg::Str(r.label.trim().to_string()))],
                    ),
                )
            })
            .collect();
        all.push((Command::NextNeedsYou, t(key!("tui-app-cmd-next"), &[])));
        if self.earlier_session {
            all.push((
                Command::EarlierSession,
                t(key!("tui-chat-archive-title"), &[]),
            ));
        }
        // t-19128 N1: allow and deny are offered only while a request waits (`y` and `n` still answer, as the footer says).
        let waiting = cx.rows.iter().any(|r| r.request);
        for (c, label) in [
            ('y', key!("tui-app-cmd-allow")),
            ('n', key!("tui-app-cmd-deny")),
            ('s', key!("tui-app-cmd-start")),
            ('f', key!("tui-app-cmd-folder")),
            (START_HELPER, key!("tui-app-cmd-helper")),
            ('x', key!("tui-app-cmd-stop")),
            ('u', key!("tui-app-cmd-resume")),
            ('U', key!("tui-app-cmd-again")),
            ('r', key!("tui-app-cmd-review")),
            ('o', key!("tui-app-cmd-files")),
            ('b', key!("tui-app-cmd-board")),
            ('e', key!("tui-app-cmd-helpers")),
            ('d', key!("tui-app-cmd-remove")),
            ('a', key!("tui-app-cmd-ask")),
            ('v', key!("tui-app-cmd-devices")),
            ('g', key!("tui-app-cmd-grant")),
            ('p', key!("tui-app-cmd-pair")),
            ('t', key!("tui-app-cmd-theme")),
            (LAST_REPLY, key!("tui-app-cmd-last-reply")),
            (OPEN_OFFERED, key!("tui-app-cmd-open-offered")),
            (READ_FILES, key!("tui-app-cmd-read-files")),
        ] {
            if !waiting && matches!(c, 'y' | 'n') {
                continue;
            }
            all.push((Command::Letter(c), t(label, &[])));
        }
        // ADR-0101: offered while a request in the tree offers an answer the agent remembers.
        if cx.rows.iter().any(|r| r.request_always) {
            all.push((
                Command::Letter(ALLOW_ALWAYS),
                t(
                    crate::client::always_text(key!("tui-app-cmd-allow-always"), false),
                    &[],
                ),
            ));
        }
        all.push((Command::ToggleMouse, t(key!("tui-app-cmd-mouse"), &[])));
        all.push((
            Command::ToggleInspector,
            t(key!("tui-app-cmd-inspector"), &[]),
        ));
        if !self.tabs.is_empty() {
            all.push((Command::CloseTab, t(key!("tui-app-cmd-close"), &[])));
        }
        all.extend(self.layout_commands(cx));
        // ADR-0073: offered when the tree lists old machines.
        if cx.rows.iter().any(|r| r.id == crate::split::OLD_MACHINES) {
            all.push((Command::CleanUpOld, t(key!("tui-app-cmd-cleanup"), &[])));
        }
        all.push((
            Command::RenameMachine,
            t(key!("tui-app-cmd-rename-machine"), &[]),
        ));
        all.push((
            Command::CleanWorkspaces,
            t(key!("tui-app-cmd-workspaces"), &[]),
        ));
        all.push((
            Command::RemoveAgentWorkspace,
            t(key!("tui-app-cmd-remove-workspace"), &[]),
        ));
        all.push((
            Command::ToggleBell,
            t(
                if self.bell {
                    key!("tui-app-cmd-bell-off")
                } else {
                    key!("tui-app-cmd-bell-on")
                },
                &[],
            ),
        ));
        all.push((Command::Quit, t(key!("tui-app-cmd-quit"), &[])));
        let query = self
            .palette
            .as_ref()
            .map(|p| p.query.to_lowercase())
            .unwrap_or_default();
        all.retain(|(_, label)| matches(&label.to_lowercase(), &query));
        all
    }

    /// ADR-0068: the layout's commands, each offered where it can act.
    pub(super) fn layout_commands(&self, cx: &Ctx<'_>) -> Vec<(Command, String)> {
        let t = cx.t;
        let mut all = Vec::new();
        for (p, label) in [
            (Preset::One, key!("tui-layout-cmd-1x1")),
            (Preset::TwoByOne, key!("tui-layout-cmd-2x1")),
            (Preset::OneByTwo, key!("tui-layout-cmd-1x2")),
            (Preset::TwoByTwo, key!("tui-layout-cmd-2x2")),
            (Preset::Focus, key!("tui-layout-cmd-focus")),
            (Preset::ThreeByTwo, key!("tui-layout-cmd-3x2")),
        ] {
            all.push((Command::Preset(p), t(label, &[])));
        }
        if let Some(tiled) = &self.tiled {
            let many = layout_tree::panes_of(&tiled.ws.layout.root).len() > 1;
            let in_tabs = tiled
                .ws
                .focus
                .as_deref()
                .and_then(|f| layout_engine::tabs_of(&tiled.ws.layout, f))
                .is_some_and(|tabs| tabs.len() > 1);
            all.push((
                Command::Maximize,
                t(
                    if tiled.ws.zoom.is_some() {
                        key!("tui-layout-cmd-restore")
                    } else {
                        key!("tui-layout-cmd-maximize")
                    },
                    &[],
                ),
            ));
            all.push((
                Command::Split(SplitDirection::Row),
                t(key!("tui-layout-cmd-split-right"), &[]),
            ));
            all.push((
                Command::Split(SplitDirection::Column),
                t(key!("tui-layout-cmd-split-down"), &[]),
            ));
            all.push((
                Command::ClosePane,
                t(key!("tui-layout-cmd-close-pane"), &[]),
            ));
            if many {
                all.push((Command::NextPane, t(key!("tui-layout-cmd-next-pane"), &[])));
                all.push((Command::SwapNext, t(key!("tui-layout-cmd-swap"), &[])));
                all.push((Command::MoveToNext, t(key!("tui-layout-cmd-move"), &[])));
            }
            if in_tabs {
                all.push((Command::TakeOut, t(key!("tui-layout-cmd-take-out"), &[])));
            }
            for (d, more, label) in [
                (SplitDirection::Row, true, key!("tui-layout-cmd-wider")),
                (SplitDirection::Row, false, key!("tui-layout-cmd-narrower")),
                (SplitDirection::Column, true, key!("tui-layout-cmd-taller")),
                (
                    SplitDirection::Column,
                    false,
                    key!("tui-layout-cmd-shorter"),
                ),
            ] {
                all.push((Command::Grow(d, more), t(label, &[])));
            }
            for (panel, bind, label) in [
                ("approvals", None, key!("tui-layout-cmd-show-approvals")),
                ("fleet", None, key!("tui-layout-cmd-show-fleet")),
                (
                    "agent",
                    Some(Bind::Follow(Follow::Attention)),
                    key!("tui-layout-cmd-follow-attention"),
                ),
                (
                    "agent",
                    Some(Bind::Follow(Follow::Selection)),
                    key!("tui-layout-cmd-follow-selection"),
                ),
            ] {
                all.push((Command::ShowHere(panel.to_string(), bind), t(label, &[])));
            }
        }
        all.push((Command::NameLayout, t(key!("tui-layout-cmd-save-as"), &[])));
        for name in &self.saved_layouts {
            all.push((
                Command::UseLayout(name.clone()),
                t(
                    key!("tui-layout-cmd-use"),
                    &[("name", Arg::Str(name.clone()))],
                ),
            ));
        }
        for name in &self.saved_layouts {
            all.push((
                Command::DeleteLayout(name.clone()),
                t(
                    key!("tui-layout-cmd-delete"),
                    &[("name", Arg::Str(name.clone()))],
                ),
            ));
        }
        if self.tiled.is_some() || !self.tabs.is_empty() {
            all.push((Command::ResetLayout, t(key!("tui-layout-cmd-reset"), &[])));
        }
        all
    }

    /// Runs one of the layout's commands from the palette.
    pub(super) fn layout_command(&mut self, c: Command, cx: &Ctx<'_>, out: &mut Vec<Action>) {
        let focus = self.tiled.as_ref().and_then(|t| t.ws.focus.clone());
        let next = |app: &App| app.next_pane(true, cx.area);
        match c {
            Command::Preset(p) => self.apply_preset(p, cx.rows),
            Command::Maximize => self.toggle_maximize(),
            Command::Split(direction) => {
                if let Some(pane) = focus {
                    self.layout_act(layout_engine::Action::Split {
                        pane,
                        direction,
                        panel: None,
                        bind: None,
                    });
                }
            }
            Command::ClosePane => self.close_tab(out),
            Command::NextPane => self.step_pane(true, cx.area),
            Command::SwapNext => {
                if let (Some(a), Some(b)) = (focus, next(self)) {
                    self.layout_act(layout_engine::Action::Swap { a, b });
                }
            }
            Command::MoveToNext => {
                if let (Some(pane), Some(target)) = (focus, next(self)) {
                    self.layout_act(layout_engine::Action::Move {
                        pane,
                        target,
                        place: layout_engine::Place::Center,
                    });
                }
            }
            Command::TakeOut => {
                if let Some(pane) = focus {
                    self.layout_act(layout_engine::Action::Detach { pane });
                }
            }
            Command::Grow(d, more) => self.grow(d, more),
            Command::NameLayout => {
                self.palette = Some(Palette {
                    naming: true,
                    ..Palette::default()
                })
            }
            Command::ShowHere(panel, bind) => {
                if let Some(pane) = focus {
                    self.layout_act(layout_engine::Action::Bind {
                        pane,
                        bind,
                        panel: Some(panel),
                    });
                }
            }
            // An empty name is the row that says how to name one: it does nothing.
            Command::SaveLayout(name) if name.is_empty() => {}
            Command::SaveLayout(name) => out.push(Action::SaveLayout(name)),
            Command::UseLayout(name) => out.push(Action::UseLayout(name)),
            Command::DeleteLayout(name) => out.push(Action::DeleteLayout(name)),
            Command::ResetLayout => {
                self.set_workspace(layout_engine::Workspace::of(
                    layout_tree::Layout::default_layout(),
                ));
            }
            _ => {}
        }
        self.settle_layout(cx.rows);
    }

    pub(super) fn palette_type(&mut self, text: &str, cx: &Ctx<'_>) {
        if let Some(p) = self.palette.as_mut() {
            p.query.extend(text.chars().filter(|c| !c.is_control()));
            p.selected = 0;
        }
        let _ = cx;
    }

    pub(super) fn palette_key(&mut self, k: Key, cx: &Ctx<'_>, out: &mut Vec<Action>) {
        let commands = self.commands(cx);
        let count = commands.len();
        let Some(p) = self.palette.as_mut() else {
            return;
        };
        match k {
            Key::Esc | Key::Ctrl('k') => self.palette = None,
            Key::Up => p.selected = p.selected.min(count.saturating_sub(1)).saturating_sub(1),
            Key::Down => {
                p.selected =
                    (p.selected.min(count.saturating_sub(1)) + 1).min(count.saturating_sub(1))
            }
            // t-19128 N4: a page of the list at a time, as the lines the palette shows, and Ctrl-U empties the filter as it does a
            // shell's line.
            Key::PageUp | Key::PageDown => {
                let page = usize::from(cx.area.height.saturating_sub(6)).max(1);
                let at = p.selected.min(count.saturating_sub(1));
                p.selected = if k == Key::PageUp {
                    at.saturating_sub(page)
                } else {
                    (at + page).min(count.saturating_sub(1))
                };
            }
            Key::Ctrl('u') => {
                p.query.clear();
                p.selected = 0;
            }
            Key::Backspace => {
                p.query.pop();
                p.selected = 0;
            }
            Key::Char(c) => {
                p.query.push(c);
                p.selected = 0;
            }
            Key::Enter => {
                let sel = p.selected.min(count.saturating_sub(1));
                let chosen = commands.into_iter().nth(sel).map(|(c, _)| c);
                self.palette = None;
                match chosen {
                    Some(Command::Open(id)) => {
                        if let Some(i) = cx.rows.iter().position(|r| r.id == id) {
                            self.selected = i;
                            self.enter(&cx.rows[i].clone(), out);
                        }
                    }
                    Some(Command::NextNeedsYou) => self.next_needs_you(cx.rows, out),
                    Some(Command::Letter(c)) => out.push(Action::Command(c)),
                    Some(Command::ToggleMouse) => self.toggle_mouse(out),
                    Some(Command::ToggleInspector) => self.toggle_inspector(cx.area),
                    Some(Command::CloseTab) => self.close_tab(out),
                    Some(Command::CleanUpOld) => out.push(Action::CleanUpOld),
                    Some(Command::RenameMachine) => out.push(Action::RenameMachine),
                    Some(Command::CleanWorkspaces) => out.push(Action::CleanWorkspaces),
                    Some(Command::RemoveAgentWorkspace) => out.push(Action::RemoveAgentWorkspace),
                    Some(Command::ToggleBell) => out.push(Action::ToggleBell),
                    Some(Command::EarlierSession) => out.push(Action::EarlierSession),
                    Some(Command::Quit) => out.push(Action::Quit),
                    Some(c) => self.layout_command(c, cx, out),
                    None => {}
                }
            }
            _ => {}
        }
    }
}
