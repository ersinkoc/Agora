//! Drawing the whole screen from the app's state.

use super::*;

impl App {
    /// Draws the whole window. Reads the state only.
    pub fn draw(&self, f: &mut Frame<'_>, s: &Screen<'_>) {
        self.draw_timed(f, s, None, 0, 0);
    }

    /// The clock is an input. Only timers actually painted request a later frame.
    pub fn draw_timed(
        &self,
        f: &mut Frame<'_>,
        s: &Screen<'_>,
        snapshot: Option<&agora_protocol::v1::Snapshot>,
        now: u64,
        box_expiry: u64,
    ) -> u64 {
        let mut next = u64::MAX;
        let a = self.areas(f.area());
        let whole = f.area();
        let buf = f.buffer_mut();
        let strong = Style::default().add_modifier(Modifier::BOLD);
        // Secondary text and dividers: a fixed mid grey (palette 244) where the terminal has 256 colours, since ConPTY drops DIM and
        // the 16-colour DarkGray is whatever the theme makes it (magenta or yellow-green on some dark themes); DIM with 16 colours.
        let dim = match s.colors {
            ColorMode::Mono => Style::default(),
            ColorMode::Ansi16 => Style::default().add_modifier(Modifier::DIM),
            ColorMode::Full | ColorMode::Ansi256 => Style::default().fg(Color::Indexed(244)),
        };
        // ADR-0113: a theme's colours for each part of the window; without one, the terminal's own (every fill a no-op), as before.
        let chrome = self.look.map(|l| l.chrome).unwrap_or_default();
        let plain = crate::theme::map::Part {
            fill: Style::default(),
            dim,
        };
        let (base, tree, tabs, inspector, footer, chosen, line, title_style) = match &self.look {
            Some(l) => {
                let st = &l.styles;
                (
                    st.base,
                    st.tree,
                    st.tabs,
                    st.inspector,
                    st.footer,
                    st.chosen,
                    st.line,
                    st.tabs.dim,
                )
            }
            None => (
                plain,
                plain,
                plain,
                plain,
                plain,
                Style::default().add_modifier(Modifier::REVERSED),
                dim,
                Style::default().add_modifier(Modifier::DIM),
            ),
        };
        // The floor (ADR-0113 decision 3): what needs the user keeps its own colours under any theme.
        let attention = attention_style(s.colors);
        if self.look.is_some() {
            buf.set_style(whole, base.fill);
            buf.set_style(a.tree_box, tree.fill);
            buf.set_style(a.tabs, tabs.fill);
            buf.set_style(a.inspector_box, inspector.fill);
            buf.set_style(a.footer, footer.fill);
        }
        // ADR-0113 amendment: the rule under the tabs in the active agent's machine colour, with two machines or more.
        let tab_line = match s.frame.and_then(|c| c.color(s.colors)) {
            Some(c) => line.fg(c),
            None => line,
        };
        for (rule, width, style) in [
            (a.tab_rule, a.tabs.width, tab_line),
            (a.footer_rule, whole.width, line),
        ] {
            if let Some(r) = rule {
                Span::styled(chrome.rule().repeat(usize::from(width)), style).render(r, buf);
            }
        }

        // The tree.
        if s.rows.is_empty() {
            Paragraph::new((s.t)(key!("tui-app-tree-empty"), &[]))
                .style(tree.dim)
                .render(a.tree, buf);
        }
        let (top, kept) = tree_window(self.selected, a.tree.height, s.rows);
        let offset = u16::from(kept.is_some());
        let shown = kept.map(|m| (0u16, m)).into_iter().chain(
            (top..s.rows.len())
                .take(usize::from(a.tree.height.saturating_sub(offset)))
                .map(|i| (offset + u16::try_from(i - top).unwrap_or(u16::MAX), i)),
        );
        for (line, i) in shown {
            let row = &s.rows[i];
            let y = a.tree.y.saturating_add(line);
            if row.header {
                let label = clip_to(&row.label, usize::from(a.tree.width));
                let room = usize::from(a.tree.width).saturating_sub(text_width(&label) + 2);
                // A machine in bold; a project under it (its folder) dim, as the web's tree, in its project's colour when the agents
                // work in two projects or more (t-571; the frame colour stays the machine's).
                let project = s
                    .projects
                    .and_then(|p| p.get(&row.id))
                    .and_then(|c| c.color(s.colors))
                    .filter(|_| row.group);
                let mut line = vec![Span::styled(
                    label,
                    match project {
                        Some(c) => tree.dim.fg(c),
                        None if row.group => tree.dim,
                        None => strong,
                    },
                )];
                // What the machine says (its memory, or when it was last seen) is cut with an ellipsis, never mid-word silently.
                if !row.state.is_empty() && room > 1 {
                    line.push(Span::styled(
                        format!("  {}", clip_to(&row.state, room)),
                        tree.dim,
                    ));
                }
                Line::from(line).render(
                    Rect {
                        y,
                        height: 1,
                        ..a.tree
                    },
                    buf,
                );
                continue;
            }
            let open = self.shown(&row.id);
            // M6.7: finished while not on screen, not seen since: the Finished green and its check, never the attention colour (the
            // selected row under a theme keeps the row's own colours, which are checked to read on the accent).
            let unseen = !row.needs_you && self.finished_unseen.contains(&row.id);
            let marker = if row.needs_you {
                "! "
            } else if unseen {
                "✓ "
            } else if open {
                "• "
            } else {
                "  "
            };
            let marker_style = if row.needs_you {
                attention
            } else if unseen && !(i == self.selected && self.look.is_some()) {
                finished_style(s.colors, self.look.as_ref())
            } else {
                Style::default()
            };
            let width = usize::from(a.tree.width);
            let (label, mut gap, mut state) =
                tree_row_fit(width, &row.label, &row.state, row.needs_you);
            // An answer box keeps the tree visible behind it. The same clock repaints both.
            if row.request
                && (s.dialog.is_none() || box_expiry != 0)
                && s.note.is_none()
                && self.palette.is_none()
            {
                if let Some(request) = snapshot
                    .and_then(|ss| ss.approvals.iter().find(|r| r.approval_id == row.approval))
                {
                    if let Some((time, at)) =
                        crate::split::request_left(request.expires_at_ms, now, s.t)
                    {
                        let needed = text_width(&time) + 3;
                        let room = gap + text_width(&state);
                        let waiting = (s.t)(key!("tui-state-needs-you"), &[]);
                        if room > text_width(&waiting) + needed {
                            gap = room - text_width(&waiting) - needed;
                            state = format!("{waiting} · {time}");
                            next = next.min(at);
                        } else if room > text_width(&time) {
                            // The attention marker remains. Never shorten an agent's name for a timer.
                            gap = gap + text_width(&state) - text_width(&time);
                            state = time;
                            next = next.min(at);
                        }
                    }
                }
            }
            let mut spans = vec![Span::styled(marker, marker_style), Span::raw(label)];
            // Under a theme the selected row is in the accent: its secondary text takes the text on the accent, which is checked to read
            // there (without one the row is inverted, which keeps it readable as it is).
            let state_dim =
                if i == self.selected && self.focus == Focus::Tree && self.look.is_some() {
                    Style::default()
                } else {
                    tree.dim
                };
            if !state.is_empty() {
                spans.push(Span::raw(" ".repeat(gap)));
                spans.push(Span::styled(
                    state,
                    if row.needs_you { attention } else { state_dim },
                ));
            }
            let mut line = Line::from(spans);
            if i == self.selected {
                line = line.style(if self.focus == Focus::Tree {
                    chosen
                } else {
                    strong
                });
            }
            line.render(
                Rect {
                    y,
                    height: 1,
                    ..a.tree
                },
                buf,
            );
        }

        // The dividers.
        for (x, dragged) in [
            (a.tree_divider, Divider::Tree),
            (a.inspector_divider, Divider::Inspector),
        ] {
            if let Some(x) = x {
                let style = if self.drag == Some(dragged) {
                    strong
                } else {
                    line
                };
                for y in a.tree.y..a.tree.bottom() {
                    if let Some(cell) = buf.cell_mut(Position { x, y }) {
                        cell.set_symbol(chrome.divider()).set_style(style);
                    }
                }
            }
        }

        if self.tiled.is_none() {
            // The tab bar.
            let mut spans = Vec::new();
            for (i, id) in self.tabs.iter().enumerate() {
                let style = if i == self.active {
                    chosen
                } else {
                    Style::default()
                };
                let needs_you = s.rows.iter().any(|r| r.id == *id && r.needs_you);
                let label = tab_label(i, id, s.rows);
                if label.is_empty() {
                    continue;
                }
                // The floor (ADR-0113 decision 3, audit F1804): under a theme the tab in front is in the accent, but its "!" keeps the
                // "needs you" style on the terminal's own background. Without a theme it is inverted with the rest, as it always was.
                let mark_at = label.find("! ").filter(|_| needs_you && i == self.active);
                match mark_at.filter(|_| self.look.is_some()) {
                    Some(at) => {
                        let (head, rest) = label.split_at(at);
                        let (mark, tail) = rest.split_at(2);
                        spans.push(Span::styled(head.to_string(), style));
                        spans.push(Span::styled(mark.to_string(), attention));
                        spans.push(Span::styled(tail.to_string(), style));
                    }
                    None => spans.push(Span::styled(
                        label,
                        if needs_you && i != self.active {
                            attention
                        } else {
                            style
                        },
                    )),
                }
                // ADR-0113 amendment: right after the tab in front, its machine's colour as a block in place of the space (so the tabs keep
                // their places for the mouse), with two machines or more.
                match s
                    .frame
                    .and_then(|c| c.color(s.colors))
                    .filter(|_| i == self.active)
                {
                    Some(c) => spans.push(Span::styled("\u{258c}", Style::default().fg(c))),
                    None => spans.push(Span::raw(" ")),
                }
            }
            // At the bar's right end: how many agents not in front need the user, so a wait is never missed inside a tab. It has priority
            // over the program's title: it is drawn in a place of its own, and the title takes what is left.
            let used: usize = spans.iter().map(Span::width).sum();
            let note = waiting_note(
                &self.tabs,
                self.active_agent(),
                s.rows,
                used,
                a.tabs.width,
                s.t,
            );
            let note_width = note.as_ref().map_or(0, |(_, w)| *w);
            let note_text = note.map(|(text, _)| text);
            // The program's own title (OSC 0 / 2) after the tabs, escaped and cut to the room by display width: it is the program's
            // text, never drawn raw.
            // ADR-0161: else what the agent is doing now (its words already made plain).
            if let Some(title) = s
                .terminal
                .filter(|_| s.conversation.is_none())
                .and_then(|t| t.title())
                .map(|t| safe_title(&t))
                .filter(|t| !t.is_empty())
                .or_else(|| s.activity.map(safe_title).filter(|t| !t.is_empty()))
            {
                let gap = usize::from(note_width > 0);
                let room = usize::from(a.tabs.width).saturating_sub(used + note_width + gap);
                // The dash and its space come first, then at least a few characters of the title.
                if room > 2 + 3 {
                    spans.push(Span::styled(
                        format!("\u{2014} {}", fit_width(&title, room - 2)),
                        title_style,
                    ));
                }
            }
            let bar = Rect {
                width: a
                    .tabs
                    .width
                    .saturating_sub(u16::try_from(note_width).unwrap_or(0)),
                ..a.tabs
            };
            Line::from(spans).render(bar, buf);
            if let Some(note) = note_text {
                let w = u16::try_from(note_width).unwrap_or(0);
                let at = Rect {
                    x: a.tabs.right().saturating_sub(w),
                    width: w,
                    ..a.tabs
                };
                Span::styled(note, attention).render(at, buf);
            }
        }

        // The terminal, or the conversation of an agent that has none: in the tab's place, or in the body of the pane in focus.
        let focused_body = |buf: &mut ratatui::buffer::Buffer, r: Rect| {
            if let (Some(_), Some(lines)) = (self.active_agent(), s.conversation) {
                let shown: Vec<Line<'_>> = lines.iter().map(|l| Line::raw(l.clone())).collect();
                Paragraph::new(shown).render(r, buf);
            } else {
                match (self.active_agent(), s.terminal) {
                    (None, _) => welcome(s, r, buf, (strong, base.dim, attention)),
                    // A dialog can hide a terminal or a conversation. Neither is opening again.
                    (Some(id), None)
                        if s.dialog.is_some()
                            && s.no_screen.is_none()
                            && s.rows.iter().any(|row| row.id == id) => {}
                    (Some(_), None) => Paragraph::new(
                        s.no_screen
                            .map_or_else(|| (s.t)(key!("tui-app-no-screen"), &[]), str::to_string),
                    )
                    .style(base.dim)
                    .wrap(Wrap { trim: true })
                    .render(r, buf),
                    (Some(_), Some(term)) => {
                        TerminalPane::new(term)
                            .colors(s.colors)
                            .palette(self.look.as_ref().map(|l| &l.styles.pane))
                            .selection(self.selection)
                            .scroll(self.scroll)
                            .render(r, buf);
                        // Scrolled back: say how far, and how to get back, at the pane's top right.
                        let back = self.scroll.min(TerminalPane::max_scroll(term, r.height));
                        if back > 0 {
                            let note = format!(
                                " {} ",
                                (s.t)(
                                    key!("tui-app-scrolled"),
                                    &[("count", Arg::Num(i64::try_from(back).unwrap_or(i64::MAX)))]
                                )
                            );
                            let w = u16::try_from(text_width(&note))
                                .unwrap_or(u16::MAX)
                                .min(r.width);
                            Line::styled(note, chosen).render(
                                Rect {
                                    x: r.right().saturating_sub(w),
                                    width: w,
                                    height: r.height.min(1),
                                    ..r
                                },
                                buf,
                            );
                        }
                    }
                }
            }
        };
        match self.tiled.as_ref() {
            None => focused_body(buf, a.terminal),
            Some(t) => {
                let placement = layout_view::place(&t.ws, a.tiles);
                let panes = layout_tree::panes_of(&t.ws.layout.root);
                let tiles = layout_view::Tiles {
                    rows: s.rows,
                    terminals: s.tiles,
                    bindings: &t.bindings,
                    focus: t.ws.focus.as_deref(),
                    keyboard: self.focus == Focus::Terminal && self.palette.is_none(),
                    zoomed: t.ws.zoom.is_some(),
                    panels: s.panels,
                    t: s.t,
                };
                let styles = layout_view::PaneStyles {
                    strong,
                    dim: base.dim,
                    chosen,
                    attention,
                    line,
                    divider: chrome.divider(),
                    themed: self.look.is_some(),
                };
                let colors = s.colors;
                let palette = self.look.as_ref().map(|l| &l.styles.pane);
                layout_view::draw(
                    buf,
                    &placement,
                    &panes,
                    &tiles,
                    styles,
                    &mut |buf, _pane, r| focused_body(buf, r),
                    &mut |buf, term, r| {
                        TerminalPane::new(term)
                            .colors(colors)
                            .palette(palette)
                            .render(r, buf);
                    },
                );
            }
        }

        // The inspector.
        if a.inspector.width > 0 {
            let lines: Vec<Line<'_>> = s.details.iter().map(|d| Line::raw(d.clone())).collect();
            // Lines longer than the panel wrap (a start request's card is already cut to it, so its fit is unchanged).
            Paragraph::new(lines)
                .wrap(Wrap { trim: false })
                .render(a.inspector, buf);
        }

        // The footer: the keys for where the keyboard is, the mouse state, the last notice.
        // t-19128 N1: "y / n answer" only while a request waits. `y` and `n` themselves go on answering the snapshot's first request
        // when the selected agent has none (`client::answered_approval`), even one of an agent not in the list: only not offered.
        let calm = !s.rows.iter().any(|r| r.request);
        let keys = match (self.palette.is_some(), self.focus) {
            (true, _) => key!("tui-app-keys-palette"),
            (false, Focus::Tree) if self.viewer && self.tiled.is_some() => {
                key!("tui-app-keys-tree-tiled-viewer")
            }
            (false, Focus::Tree) if self.tiled.is_some() && calm => {
                key!("tui-app-keys-tree-tiled-calm")
            }
            (false, Focus::Tree) if self.tiled.is_some() => key!("tui-app-keys-tree-tiled"),
            (false, Focus::Tree) if self.viewer => key!("tui-app-keys-tree-viewer"),
            (false, Focus::Tree) if calm => key!("tui-app-keys-tree-calm"),
            (false, Focus::Tree) => key!("tui-app-keys-tree"),
            (false, Focus::Terminal) if self.viewer => key!("tui-app-keys-terminal-viewer"),
            (false, Focus::Terminal)
                if self
                    .active_agent()
                    .is_some_and(|id| s.rows.iter().any(|r| r.id == id && r.request)) =>
            {
                let start = snapshot
                    .and_then(|ss| {
                        let id = self.active_agent()?;
                        ss.approvals.iter().find(|a| a.agent_id == id)
                    })
                    .is_some_and(|a| a.action == "agent.start");
                if !start {
                    key!("tui-app-keys-terminal-waiting")
                } else if s.notice == (s.t)(key!("tui-tab-answer"), &[]) {
                    key!("tui-tab-answer-back")
                } else if s.notice == (s.t)(key!("tui-tab-answer-read-first"), &[]) {
                    key!("tui-tab-answer-deny")
                } else {
                    key!("tui-tab-answer-start")
                }
            }
            (false, Focus::Terminal) => key!("tui-app-keys-terminal"),
            (false, Focus::Inspector) => key!("tui-app-keys-inspector"),
        };
        let mouse = (s.t)(
            if self.mouse {
                key!("tui-app-mouse-on")
            } else {
                key!("tui-app-mouse-off")
            },
            &[],
        );
        // A notice shown whole in the box above is not repeated here; one too long for the footer is cut with an ellipsis.
        let notice = if s.notice.is_empty() || s.note.is_some() {
            String::new()
        } else {
            format!(
                "{}  ",
                clip_to(
                    &crate::render::plain(s.notice).replace('\n', " "),
                    usize::from(a.footer.width) * 2 / 3,
                )
            )
        };
        let (keys, mouse) = footer_fit(
            usize::from(a.footer.width),
            &notice,
            &(s.t)(keys, &[]),
            &mouse,
            // The person's own key can be longer than the one the footer was made for: it goes before the state does.
            if self
                .keys
                .bound
                .iter()
                .any(|b| b.own && b.command == "window.mouse")
            {
                mouse.split(" (").next().unwrap_or(&mouse)
            } else {
                &mouse
            },
        );
        let mut foot = vec![Span::styled(notice, strong), Span::styled(keys, footer.dim)];
        if let Some(m) = mouse {
            foot.push(Span::styled(m, footer.dim));
        }
        Line::from(foot).render(a.footer, buf);

        // A notice too long for the footer, with its keyboard hint, until the next key.
        if let Some(lines) = s.note {
            let body = Rect {
                height: f.area().height.saturating_sub(1),
                ..f.area()
            };
            let r = note_area(body, lines);
            let buf = f.buffer_mut();
            Clear.render(r, buf);
            buf.set_style(r, base.fill);
            let block = Block::bordered();
            let inner = block.inner(r);
            block.render(r, buf);
            let inner = Rect {
                x: inner.x.saturating_add(1),
                width: inner.width.saturating_sub(2),
                ..inner
            };
            let width = usize::from(inner.width).max(1);
            let wrapped: Vec<Line<'_>> = note_rows(lines, width, usize::from(inner.height))
                .into_iter()
                .map(Line::raw)
                .collect();
            Paragraph::new(wrapped).render(inner, buf);
        }

        // The palette, over everything.
        let mut cursor = None;
        if let Some(p) = &self.palette {
            let cx = Ctx {
                rows: s.rows,
                area: f.area(),
                modes: Modes::default(),
                prog: ProgramModes::default(),
                covered: false,
                t: s.t,
            };
            let items = self.commands(&cx);
            // Keep the query and its cursor in place as filtering changes the longest command.
            let width = f.area().width.saturating_sub(4).min(80);
            let height = u16::try_from(items.len().max(1) + 3)
                .unwrap_or(u16::MAX)
                .min(f.area().height.saturating_sub(2));
            let r = Rect {
                x: f.area()
                    .x
                    .saturating_add((f.area().width.saturating_sub(width)) / 2),
                y: f.area().y.saturating_add(1).min(f.area().bottom()),
                width,
                height,
            }
            .intersection(f.area());
            let buf = f.buffer_mut();
            Clear.render(r, buf);
            buf.set_style(r, base.fill);
            let title = if p.naming {
                key!("tui-layout-name-title")
            } else {
                key!("tui-app-palette-title")
            };
            let block = Block::bordered().title(Span::styled((s.t)(title, &[]), strong));
            let inner = block.inner(r);
            block.render(r, buf);
            let mut lines = vec![Line::raw(format!("> {}", p.query))];
            if items.is_empty() {
                lines.push(Line::styled(
                    (s.t)(key!("tui-app-palette-none"), &[]),
                    base.dim,
                ));
            }
            // The rows under the query line; the list scrolls so the chosen command stays in view.
            let shown = usize::from(inner.height.saturating_sub(1)).max(1);
            let sel = p.selected.min(items.len().saturating_sub(1));
            let first = sel.saturating_sub(shown - 1);
            let room = usize::from(inner.width.saturating_sub(2));
            for (i, (_, label)) in items.iter().enumerate().skip(first).take(shown) {
                let line = Line::from(vec![Span::raw("  "), Span::raw(fit_width(label, room))]);
                lines.push(if i == sel { line.style(chosen) } else { line });
            }
            Paragraph::new(lines).render(inner, buf);
            if !inner.is_empty() {
                let typed = u16::try_from(text_width(&p.query) + 2).unwrap_or(u16::MAX);
                cursor = Some(Position {
                    x: inner
                        .x
                        .saturating_add(typed)
                        .min(inner.right().saturating_sub(1)),
                    y: inner.y,
                });
            }
        } else if self.focus == Focus::Terminal {
            if let (Some(_), Some(lines)) = (self.active_agent(), s.conversation) {
                let row = u16::try_from(lines.len().saturating_sub(1)).unwrap_or(u16::MAX);
                let col = lines.last().map_or(0, |l| text_width(l));
                if row < a.terminal.height && a.terminal.width > 0 {
                    cursor = Some(Position {
                        x: a.terminal.x.saturating_add(
                            u16::try_from(col)
                                .unwrap_or(u16::MAX)
                                .min(a.terminal.width - 1),
                        ),
                        y: a.terminal.y.saturating_add(row),
                    });
                }
            } else if let (Some(_), Some(term)) = (self.active_agent(), s.terminal) {
                // No cursor while scrolled back: it belongs to the live bottom.
                if self.scroll == 0 {
                    cursor = TerminalPane::cursor_position(term, a.terminal);
                }
            }
        }
        if let Some(lines) = s.dialog {
            dialog(f.area(), f.buffer_mut(), lines);
            // The border leaves wrapping, hit testing and the line for an early key untouched.
            if let Some((time, at)) = crate::split::request_left(box_expiry, now, s.t) {
                let (r, _) = dialog_layout(f.area(), lines);
                if r.height >= 2 && text_width(&time) + 4 <= usize::from(r.width) {
                    f.buffer_mut().set_string(r.x + 2, r.y, time, attention);
                    next = next.min(at);
                }
            }
            cursor = None;
        }
        if let Some(p) = cursor {
            f.set_cursor_position(p);
        }
        next
    }
}
