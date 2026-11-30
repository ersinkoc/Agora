//! The mouse: clicks and drags in panes, presses, focus that follows the pointer, and tiled clicks.

use super::*;

impl App {
    /// The pointer in the terminal pane and the program's side of it. Returns true when the event is dealt with here:
    /// - Ctrl+click is the link gesture and is never sent to the program;
    /// - Shift keeps the pointer local (selecting, scrolling the history): a program never sees a Shift-held event;
    /// - when the program switched a mouse mode on and the pane is not scrolled back, presses, drags, releases and the wheel go to it
    ///   in the encoding it asked for; a press that went there keeps its drags and its release going there;
    /// - on the alternate screen with no mouse mode, the wheel is arrow keys (three a notch, in the cursor-key form it asked for).
    pub(super) fn pane_mouse(
        &mut self,
        m: Mouse,
        cx: &Ctx<'_>,
        a: &Areas,
        out: &mut Vec<Action>,
    ) -> bool {
        let at = Position { x: m.col, y: m.row };
        let in_pane = a.terminal.contains(at) && self.active_agent().is_some();
        let local = |col: u16, row: u16| {
            (
                col.clamp(a.terminal.x, a.terminal.right().saturating_sub(1)) - a.terminal.x,
                row.clamp(a.terminal.y, a.terminal.bottom().saturating_sub(1)) - a.terminal.y,
            )
        };
        let phase = match m.kind {
            MouseKind::Down => Phase::Press,
            MouseKind::Drag => Phase::Drag,
            MouseKind::Up => Phase::Release,
            MouseKind::Move => Phase::Move,
            MouseKind::ScrollUp => Phase::WheelUp,
            MouseKind::ScrollDown => Phase::WheelDown,
        };
        // Nothing goes to the pane under the palette or a box (a press the program has ends in `handle`, with its release).
        if self.palette.is_some() || cx.covered {
            return false;
        }
        let wheel = matches!(m.kind, MouseKind::ScrollUp | MouseKind::ScrollDown);
        // The rest of a press the program has. A Shift- or Ctrl-held drag or move is dropped, never sent; a Shift- or Ctrl-held
        // release is sent as a plain release (the modifiers cut off), so the program's button does not stay down. The wheel in the
        // middle of a press is the program's too and does not end it; another press ends it with a release first.
        if let Some(press) = self.forwarding.clone() {
            if matches!(m.kind, MouseKind::Drag | MouseKind::Up | MouseKind::Move)
                && !a.terminal.is_empty()
            {
                let held = m.mods & (SHIFT | CTRL) != 0;
                if held && m.kind != MouseKind::Up {
                    return true;
                }
                let (col, row) = local(m.col, m.row);
                let r = Report {
                    phase,
                    button: press.button,
                    mods: if held { 0 } else { m.mods },
                    col,
                    row,
                };
                if let Some(bytes) = encode_mouse(&cx.prog, &r) {
                    out.push(Action::Input(bytes));
                }
                if m.kind == MouseKind::Up {
                    self.forwarding = None;
                } else if let Some(p) = self.forwarding.as_mut() {
                    p.col = col;
                    p.row = row;
                    p.prog = cx.prog;
                }
                return true;
            }
            if !wheel {
                self.release_press(out);
            }
        }
        if !in_pane {
            return false;
        }
        if m.mods & CTRL != 0
            && m.mods & SHIFT == 0
            && !wheel
            && !(m.kind == MouseKind::Up && self.selecting)
        {
            if m.kind == MouseKind::Down && m.button == 0 {
                self.focus = Focus::Terminal;
                out.push(Action::OpenLink {
                    row: m.row - a.terminal.y,
                    col: m.col - a.terminal.x,
                });
            }
            return true;
        }
        if m.mods & SHIFT != 0 || self.scroll > 0 {
            return false;
        }
        let (col, row) = local(m.col, m.row);
        let r = Report {
            phase,
            button: m.button,
            mods: m.mods,
            col,
            row,
        };
        // A drag or a release with no press of the program's in progress (it began elsewhere) is not the program's.
        if matches!(m.kind, MouseKind::Drag | MouseKind::Up) {
            return false;
        }
        if cx.prog.track != Track::Off {
            if m.kind == MouseKind::Down {
                self.focus = Focus::Terminal;
                self.selection = None;
                self.selecting = false;
                let agent = self.active_agent().map(str::to_string);
                self.forwarding = agent.map(|agent| Press {
                    agent,
                    button: m.button,
                    col,
                    row,
                    prog: cx.prog,
                });
            }
            if let Some(bytes) = encode_mouse(&cx.prog, &r) {
                out.push(Action::Input(bytes));
            }
            return true;
        }
        if wheel && cx.modes.alt_screen {
            out.push(Action::Input(wheel_arrows(
                m.kind == MouseKind::ScrollUp,
                cx.modes,
            )));
            return true;
        }
        false
    }

    /// Ends the press the program has by telling it the button went up (no modifiers, where it last was), to the pane that has the
    /// press, in the encoding it had then. Nothing is sent when the program had switched the mouse off, or the position does not fit
    /// its encoding.
    pub(super) fn release_press(&mut self, out: &mut Vec<Action>) {
        let Some(p) = self.forwarding.take() else {
            return;
        };
        let r = Report {
            phase: Phase::Release,
            button: p.button,
            mods: 0,
            col: p.col,
            row: p.row,
        };
        if let Some(bytes) = encode_mouse(&p.prog, &r) {
            out.push(Action::InputFor {
                agent: p.agent,
                bytes,
            });
        }
    }

    /// Notes which agent's pane has the keyboard now; a change is kept for [`App::take_pane_focus`].
    pub(super) fn track_pane_focus(&mut self) {
        let now = if self.focus == Focus::Terminal && self.palette.is_none() {
            self.active_agent().map(str::to_string)
        } else {
            None
        };
        if now != self.pane_focus {
            if let Some(old) = self.pane_focus.take() {
                self.focus_changes.push((old, false));
            }
            if let Some(new) = now.clone() {
                self.focus_changes.push((new, true));
            }
            self.pane_focus = now;
        }
    }

    /// The panes that gained (`true`) or lost the keyboard since the last call, in order, as agent ids. The caller tells the program of
    /// each one that asked for it (`termio::focus_bytes`).
    pub fn take_pane_focus(&mut self) -> Vec<(String, bool)> {
        std::mem::take(&mut self.focus_changes)
    }

    /// ADR-0068: a click in a tiled layout. A tab in a pane's bar comes to the front; a click in another pane (its bar or its body)
    /// moves the keyboard there. A click in the body of the pane in focus is the pane's (selection, the program's mouse): not here.
    pub(super) fn tiled_click(&mut self, m: Mouse, cx: &Ctx<'_>, area: Rect) -> bool {
        let target = {
            let (Some(t), Some(placement)) = (self.tiled.as_ref(), self.placement(area)) else {
                return false;
            };
            let Some(placed) = placement.at(m.col, m.row) else {
                return false;
            };
            let on_bar = placed.bar.contains(Position { x: m.col, y: m.row });
            if !on_bar && t.ws.focus.as_deref() == Some(placed.id.as_str()) {
                return false;
            }
            if on_bar {
                let panes = layout_tree::panes_of(&t.ws.layout.root);
                let tiles = layout_view::Tiles {
                    rows: cx.rows,
                    terminals: &[],
                    bindings: &t.bindings,
                    focus: None,
                    keyboard: false,
                    zoomed: false,
                    panels: None,
                    t: cx.t,
                };
                layout_view::bar_item_at(placed, &panes, &tiles, m.col)
                    .unwrap_or_else(|| placed.id.clone())
            } else {
                placed.id.clone()
            }
        };
        self.layout_act(layout_engine::Action::Activate { pane: target });
        self.focus = if self.active_agent().is_some() {
            Focus::Terminal
        } else {
            Focus::Tree
        };
        true
    }

    pub(super) fn mouse(&mut self, m: Mouse, cx: &Ctx<'_>, area: Rect, out: &mut Vec<Action>) {
        if !self.mouse || self.palette.is_some() || cx.covered {
            if matches!(m.kind, MouseKind::Up) {
                self.drag = None;
                self.selecting = false;
                self.selection = None;
            }
            return;
        }
        let a = self.areas(area);
        let at = Position { x: m.col, y: m.row };
        if self.pane_mouse(m, cx, &a, out) {
            return;
        }
        match m.kind {
            // Only the left button selects and clicks in this window; the rest goes to a program that asked for it (above).
            MouseKind::Move => {}
            MouseKind::Down | MouseKind::Drag | MouseKind::Up if m.button != 0 => {}
            MouseKind::Down => {
                self.selection = None;
                self.selecting = false;
                if self.tiled_click(m, cx, area) {
                    return;
                }
                if m.row < a.footer.y && Some(m.col) == a.tree_divider {
                    self.drag = Some(Divider::Tree);
                } else if m.row < a.footer.y && Some(m.col) == a.inspector_divider {
                    self.drag = Some(Divider::Inspector);
                } else if a.tree.contains(at) {
                    let (top, kept) = tree_window(self.selected, a.tree.height, cx.rows);
                    let y = usize::from(m.row - a.tree.y);
                    let offset = usize::from(kept.is_some());
                    // The kept heading on the first line is a heading: a click there selects nothing.
                    let i = if y < offset {
                        usize::MAX
                    } else {
                        top + y - offset
                    };
                    if i < cx.rows.len() && !cx.rows[i].header {
                        // A click on the selected row opens it (so a double click opens and stays open).
                        if i == self.selected {
                            self.enter(&cx.rows[i].clone(), out);
                        } else {
                            self.selected = i;
                            self.focus = Focus::Tree;
                        }
                    }
                } else if a.tabs.contains(at) {
                    let used = tabs_width(&self.tabs, cx.rows);
                    let note_width = waiting_note(
                        &self.tabs,
                        self.active_agent(),
                        cx.rows,
                        used,
                        a.tabs.width,
                        cx.t,
                    )
                    .map_or(0, |(_, w)| w);
                    let bar = Rect {
                        width: a
                            .tabs
                            .width
                            .saturating_sub(u16::try_from(note_width).unwrap_or(0)),
                        ..a.tabs
                    };
                    if let Some(i) = tab_at(&self.tabs, cx.rows, bar, m.col) {
                        self.active = i;
                        self.focus = Focus::Terminal;
                    }
                } else if a.terminal.contains(at) && self.active_agent().is_some() {
                    self.focus = Focus::Terminal;
                    // A press in the pane starts a selection; a drag makes it, the release copies it.
                    let cell = (m.row - a.terminal.y, m.col - a.terminal.x);
                    self.selection = Some(Selection {
                        from: cell,
                        to: cell,
                    });
                    self.selecting = true;
                } else if a.inspector.contains(at) {
                    self.focus = Focus::Inspector;
                }
            }
            MouseKind::Drag => match self.drag {
                Some(Divider::Tree) => self.tree_width = m.col.saturating_sub(area.x).max(MIN_TREE),
                Some(Divider::Inspector) => {
                    // A width the user chose: kept even where the inspector would leave the terminal less than ROOMY_MIDDLE.
                    self.inspector = Panel::Shown;
                    self.inspector_width = area
                        .right()
                        .saturating_sub(m.col.saturating_add(1))
                        .max(MIN_INSPECTOR);
                }
                None if self.selecting => {
                    let t = a.terminal;
                    // The window may have shrunk since the press until the pane has no cell to clamp the drag into.
                    if let Some(sel) = self.selection.as_mut().filter(|_| !t.is_empty()) {
                        sel.to = (
                            m.row.clamp(t.y, t.bottom().saturating_sub(1)) - t.y,
                            m.col.clamp(t.x, t.right().saturating_sub(1)) - t.x,
                        );
                    }
                }
                None => {}
            },
            MouseKind::Up => {
                self.drag = None;
                if std::mem::take(&mut self.selecting) {
                    match self.selection {
                        Some(sel) if sel.from != sel.to => out.push(Action::Copy(sel)),
                        // A plain click selects nothing.
                        _ => self.selection = None,
                    }
                }
            }
            MouseKind::ScrollUp | MouseKind::ScrollDown => {
                let up = m.kind == MouseKind::ScrollUp;
                if a.terminal.contains(at) && self.active_agent().is_some() {
                    // Back into the tab's history and forward again; a selection made at the old place is dropped.
                    let step = usize::try_from(WHEEL).unwrap_or(3);
                    self.scroll = if up {
                        self.scroll.saturating_add(step)
                    } else {
                        self.scroll.saturating_sub(step)
                    };
                    self.selection = None;
                    out.push(Action::Scroll(if up { -WHEEL } else { WHEEL }));
                } else if a.tree.contains(at) {
                    self.selected = step_row(cx.rows, self.selected, !up);
                }
            }
        }
        // A drag shows its result at once; the widths are clamped again when drawn.
        if self.drag.is_some() {
            let fitted = self.areas(area);
            self.tree_width = fitted.tree_box.width.max(MIN_TREE.min(self.tree_width));
            if fitted.inspector_box.width > 0 {
                self.inspector_width = fitted.inspector_box.width;
            }
        }
    }
}
