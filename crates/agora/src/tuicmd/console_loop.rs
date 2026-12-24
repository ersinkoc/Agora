//! The console's loop: reading input, typing refusals and grants, and keys.

use super::*;

/// ADR-0063: the console on the app shell. The tree (machines, agents), the open agents as tabs with their live terminals (typing goes
/// to the agent; Ctrl-] or F12 back), the inspector, and the letters of the earlier console for the selected agent (y / n answer, s
/// start, f folder, x stop, u / U resume, d remove), whose questions are asked in a box over the console; the folder picker and the
/// reader of a long start request still take the whole screen.
pub(super) fn console(
    say: &Say,
    session: &mut Session,
    rx: &mpsc::Receiver<u8>,
    hub_arg: &[(&str, Arg)],
    color: bool,
    c: &mut Console,
) -> Next {
    let text = |id: &str, args: &[(&str, Arg)]| say.text(id, args);
    session.follow_live();
    let mut dirty_since: Option<Instant> = None;
    let mut last_refresh = Instant::now();
    let mut preview: Option<Preview> = None;
    // The open chat agent's conversation (one at a time, the active tab's), and an agent whose conversation could not be opened (not
    // tried again until another tab comes to the front).
    let mut chat: Option<ChatPane> = None;
    let mut earlier: Option<EarlierSession> = None;
    // A conversation that could not be opened, and when: tried again after RETRY_OPEN (its machine may be back after a reconnect).
    let mut chat_failed: Option<(String, Instant)> = None;
    // The same for a terminal.
    let mut open_tried: Option<(String, Instant)> = None;
    // ADR-0068: the terminals of the other panes on screen in a tiled layout, those that could not be opened (and when), and the size
    // each was given.
    let mut tiles: agora_tui::layout::streams::Streams<Preview> = Default::default();
    let mut tile_tried: std::collections::HashMap<String, Instant> = Default::default();
    let mut tile_sized: std::collections::HashMap<String, (u16, u16)> = Default::default();
    // A key, a click or a snapshot came: whether the arrangement changed is looked at after it.
    let mut layout_check = false;
    // How many things needed the user at the last turn: a new one clears an old notice so the footer's summary shows it.
    let mut last_waiting = 0usize;

    let mut redraw = true;
    let mut last_draw = Instant::now() - Duration::from_secs(1);
    let mut area = window_area();
    // The agent whose terminal was last sized to the pane, so a tab brought to the front is sized once.
    let mut sized: Option<(String, u16, u16)> = None;
    mouse_mode(c.app.mouse);
    // The console can ask at any time, so pastes are framed for as long as it runs (never tied to the mouse).
    bracketed_paste(true);
    let mut fresh = true;
    // F518222: when this link's first snapshot came, and whether the person has seen a live screen since.
    let mut first_snapshot: Option<Instant> = None;
    let mut live = false;
    let mut typed_at: Option<Instant> = None;
    // A refusal is matched by its session's request numbers, which a new session (a reconnect, also a routine refresh) starts over:
    // a pending refusal stays (typing is still refused there), and any typing the new session gets taken ends it.
    carry_refusal(
        &mut c.typing_refused,
        &mut c.typing_allowed,
        &mut c.typing_taken,
    );
    // ADR-0065: only the hub knows whether this session is the owner's (it answers `PairStatus` to the owner only). ADR-0106: a hub
    // that says the role in its `Welcome` is asked only for the owner, whose pairing may be switched off; a member's or viewer's
    // console asks nothing, so it leaves no refused row in the owner's Activity. An older hub is asked as before (#1099).
    connected_role(session, c);
    // ADR-0130: a new link reads the notices again (the snapshot carries none) and asks a hub that refused them once more.
    c.notices.clear();
    c.notices_read = None;
    c.notices_refused = (false, false);
    c.changes.clear();
    c.listings.clear();
    c.convos.clear();
    let mut pair_seen = c.pair.shown().len();
    loop {
        // Watching a terminal: wake often, so typing echoes and output looks live; with a frame waiting to be drawn, wake when it may
        // be (any frame from the hub wakes this at once anyway).
        let mut wait = Duration::from_millis(
            if preview.is_some() || chat.is_some() || !tiles.is_empty() {
                15
            } else {
                50
            },
        );
        if redraw {
            wait = wait.min(FRAME.saturating_sub(last_draw.elapsed()));
        }
        // Input outranks output (ADR-0022): keys arrive on another channel than the hub's frames, so while the user types (a key in the
        // last second) the wait is short enough that a key is read within a couple of milliseconds; idle, the console sleeps longer.
        if typed_at.is_some_and(|t| t.elapsed() < Duration::from_secs(1)) {
            wait = wait.min(Duration::from_millis(2));
        }
        match session.next(wait) {
            Update::Snapshot(s) => {
                first_snapshot.get_or_insert_with(Instant::now);
                // A machine that is not connected now, or came back with another build, is offered tasks again.
                c.give_lacking.settle(&s);
                // ADR-0068: a pane of an agent that is gone closes (a tab) or shows nothing (a pane of its own).
                let alive = layout_alive(&s, &c.app.workspace());
                layout_check = true;
                c.app
                    .layout_act(agora_tui::layout::engine::Action::Prune { alive });
                c.signs = agora_tui::client::SessionSigns::from_reports(&s, session.configs());
                c.snapshot = Some(*s);
                c.quotas = session.quotas().to_vec();
                list_changed(say, session, c, area);
                dirty_since = None;
                redraw = true;
            }
            Update::Changed => {
                dirty_since.get_or_insert_with(Instant::now);
            }
            Update::Quiet => {}
            Update::Closed => {
                show_notice(say, c, say.text(key!("tui-lost"), hub_arg));
                return Next::Lost;
            }
        }
        // t-13411: what changed on the machines since the snapshot, into it: no new connection for it.
        if let Some(s) = c.snapshot.as_mut() {
            let applied = session.apply_live(s).changed;
            if c.quotas != session.quotas() {
                c.quotas = session.quotas().to_vec();
                redraw = true;
            }
            if applied {
                list_changed(say, session, c, area);
                redraw = true;
            }
        }
        // ADR-0161: the agents' activity lines since the snapshot, into it (the inspector and the tab bar's title read them there).
        if let Some(s) = c.snapshot.as_mut() {
            for line in session.take_activity() {
                redraw |= agora_tui::activity::apply(s, line);
            }
        }
        // ADR-0130: the team chat's notices, read while it is on screen, again after each hint the hub sends.
        if c.snapshot.is_some()
            && c.app
                .shows(|d| d == agora_tui::layout::view::Draws::Messages)
            && c.notices_read != Some(session.notice_hints())
        {
            c.notices_read = Some(session.notice_hints());
            read_notices(session, c);
            redraw = true;
        }
        // M8.9: the Changes panels' diffs, one machine asked per turn of the loop (input outranks output): an agent new on screen, or one
        // whose machine said files changed, at most every 5 s.
        // The Files and File manager panels' folders likewise, in a turn that asked no diff for a Changes panel.
        let (changed, asked) = refresh_changes(session, c);
        redraw |= changed;
        if !asked {
            redraw |= refresh_listings(session, c);
        }
        match follow_convos(session, c) {
            Ok(changed) => redraw |= changed,
            Err(()) => {
                show_notice(say, c, say.text(key!("tui-lost"), hub_arg));
                return Next::Lost;
            }
        }
        // ADR-0113: an edited theme file shows at once.
        let (changed, theme_notice) = reload_theme(say, c);
        if let Some(n) = theme_notice {
            c.notice = n;
        }
        redraw |= changed;
        // ADR-0065: the cards the hub sent an owner's window, and what became of the ones it ended.
        for note in session.take_pair_notes() {
            c.pair.apply(note);
        }
        let waiting_cards = c.pair.shown().len();
        if waiting_cards > pair_seen && !c.note.open {
            c.notice = pair_asked_line(say, waiting_cards);
            redraw = true;
        }
        pair_seen = waiting_cards;
        if let Some((name, ended)) = c.pair.take_end() {
            c.notice = pair_result_line(say, &name, ended);
            redraw = true;
        }
        // ADR-0196 (t-11453): an agent asked its machine to open an address. The footer names it and Shift+O opens it here; a loopback
        // one is the machine's own port, and the line sends the person to Preview in the window. Not over a long notice open above it.
        if let Some(s) = c.snapshot.as_ref() {
            let free = !c.note.open && c.notice.is_empty() && c.typing_refused.is_none();
            if let Some(x) = session.footer_offer(free, now_ms()) {
                c.notice = agora_tui::offered::line(s, &x, c.opens_here, &text);
                c.notice_at = Instant::now();
                c.offered = (!x.loopback).then_some(x);
                redraw = true;
            } else if free {
                // ADR-0088: one preview per free footer. Leave the others queued.
                if let Some(x) = session.next_preview(&mut c.suggested, Instant::now()) {
                    c.notice = agora_tui::suggested::line(s, &x, &text);
                    redraw = true;
                }
            }
        }
        // ADR-0090: the settings the open chat agent reported (the effort on its line, what `/effort` and `/set` take).
        if session.take_configs_changed() {
            if let Some(pane) = chat.as_mut() {
                take_report(pane, session.configs());
            }
            if let Some(s) = &c.snapshot {
                c.signs = agora_tui::client::SessionSigns::from_reports(s, session.configs());
            }
            redraw = true;
        }
        let rows = c
            .snapshot
            .as_ref()
            .map(|s| app_rows_with_signs(s, now_ms(), &text, &c.signs, c.app.viewer))
            .unwrap_or_default();
        if let Some(i) = rows.iter().position(|r| !r.header && r.id == c.selected) {
            c.app.selected = i;
        } else if let Some(id) = c.app.settle_selection(&rows) {
            // Nothing selected yet (the start) or the selected agent is gone: the row the tree shows chosen is the one the inspector
            // and the letters act on, never a heading or nothing.
            c.selected = id.to_string();
            redraw = true;
        }
        // ADR-0068: the panes that follow what needs you or the selection, from the rows as they are now.
        redraw |= c.app.settle_layout(&rows);
        // Motion with no button is asked of this terminal only while the program in front asked for it.
        mouse_motion(
            c.app.mouse
                && preview
                    .as_ref()
                    .filter(|p| Some(p.agent.as_str()) == c.app.active_agent())
                    .is_some_and(|p| p.program_modes().track == agora_tui::termio::Track::Any),
        );
        let mut events = Vec::new();
        let now = window_area();
        if now != area {
            // The window took exactly the size last given to the open tab's terminal: this client runs in that terminal
            // (`agora tui` started in an agent's shell, then that agent opened). Sizing it again would shrink this window again,
            // down to nothing (seen on Windows: 1x17 for good), so that agent's terminal is left at its size from now on. A pane is
            // always smaller than the window, so this never matches an ordinary resize.
            // The same for a terminal of another pane of a tiled layout, sized to its pane.
            let given = sized
                .iter()
                .map(|(a, w, h)| (a, (*w, *h)))
                .chain(tile_sized.iter().map(|(a, s)| (a, *s)));
            if let Some(agent) = given
                .filter(|(a, s)| *s == (now.width, now.height) && !c.not_sized.contains(*a))
                .map(|(a, _)| a.clone())
                .next()
            {
                c.not_sized.insert(agent);
                c.notice = say.text(key!("tui-app-self-terminal"), &[]);
            }
            area = now;
            let _ = c.window.resized();
            // `resized` clears the screen: draw it again now, not at the next key (seen on Windows: blank after a resize).
            redraw = true;
            events.push(AppEvent::Resize {
                cols: area.width,
                rows: area.height,
            });
        }
        let (typed, quit) = if c.blind.on() {
            let (app, keys) = (&c.app, &mut c.quit_keys);
            let quit = c.blind.read(rx, Instant::now(), &mut |k| {
                keys.get_or_insert_with(|| QuitKeys::new(app)).is(app, k)
            });
            if live || first_snapshot.is_some_and(|at| at.elapsed() >= PANE_PATIENCE) {
                if let Some(typed) = c.blind.end() {
                    c.typing_lost |= typed;
                    c.quit_keys = None;
                }
            }
            (false, quit)
        } else {
            let typed = read_keys(
                rx,
                &mut c.parser,
                &mut typed_at,
                Instant::now(),
                &mut events,
            );
            (typed, false)
        };
        if quit || !typed && terminal_gone() {
            if let Some(p) = preview.take() {
                p.close(session);
            }
            tiles.close_all(|p| p.close(session));
            mouse_mode(false);
            bracketed_paste(false);
            return Next::Quit;
        }
        // The footer's question about an address goes when the footer says something else or runs out.
        c.links.check(Instant::now(), &c.notice, NOTICE_FOR);
        // Any key or click closes the box of a long notice (and still does what it does); nothing reaches the program under it.
        let overlay = c.note.open && c.note.drawn && !events.is_empty();
        if overlay {
            c.note.open = false;
            redraw = true;
        }
        c.app.earlier_session = may_open_earlier(c, chat.as_ref());
        if earlier
            .as_ref()
            .is_some_and(|p| !archive_node_available(c, &p.agent))
        {
            earlier = None;
            redraw = true;
        }
        c.asked = false;
        layout_check |= !events.is_empty();
        'batch: for (index, ev) in events.into_iter().enumerate() {
            // Keys typed with the one that opened a question (a command, a chat send) came before it was seen: they are dropped,
            // not handled after it closes (a `y` among them could otherwise answer another request in view).
            if std::mem::take(&mut c.asked) {
                redraw = true;
                break 'batch;
            }
            if let Some(saved) = earlier.as_mut() {
                if ev == AppEvent::Key(agora_tui::app::Key::Esc) {
                    earlier = None;
                    redraw = true;
                    break 'batch;
                }
                redraw |= saved.scroll(say, session, area, &ev);
                continue;
            }
            // A key that only goes to the agent changes nothing on screen until the agent answers: drawing for it would hold the
            // echo back by up to a frame (ADR-0022). Anything else is drawn.
            let before = c.app.clone();
            let modes = preview
                .as_ref()
                .map(|p| p.screen().modes())
                .unwrap_or_default();
            // The program's mouse and focus modes, only of the agent in front (never the one a tab switch just left). The event that
            // closes a box over the pane is not the program's (`covered`: the app also ends a press the program has, with a release).
            let prog = preview
                .as_ref()
                .filter(|p| Some(p.agent.as_str()) == c.app.active_agent())
                .map(Preview::program_modes)
                .unwrap_or_default();
            let covered = overlay && index == 0;
            // The release of the Ctrl+click that showed an address is that click's own; anything else but a Ctrl+click forgets it.
            let ctrl_click = matches!(&ev, AppEvent::Mouse(m)
                if m.kind == agora_tui::app::MouseKind::Down
                    && m.button == 0
                    && m.mods & agora_tui::termio::CTRL != 0);
            match &ev {
                AppEvent::Mouse(m) if m.kind == agora_tui::app::MouseKind::Up => c.links.release(),
                _ if ctrl_click => {}
                _ => c.links.other(),
            }
            // Pointer motion the program asked for is passed on by the console, not typed: a refusal of it asks nothing.
            let passive = passive_input(&ev);
            let palette_was = c.app.palette.is_some();
            let acts = c.app.handle(
                ev,
                &Ctx {
                    rows: &rows,
                    area,
                    modes,
                    prog,
                    covered,
                    t: &text,
                },
            );
            if ctrl_click && !acts.iter().any(|a| matches!(a, Action::OpenLink { .. })) {
                c.links.other();
            }
            // ADR-0068: the commands offer the saved layouts as the folder holds them when the palette opens.
            if !palette_was && c.app.palette.is_some() {
                c.app.saved_layouts = agora_tui::layout::store::list(&layouts_folder());
            }
            // The panes that gained or lost the keyboard: a program that asked for focus events (1004) is told.
            for (agent, gained) in c.app.take_pane_focus() {
                let asked = preview
                    .as_ref()
                    .filter(|p| p.agent == agent)
                    .and_then(|p| agora_tui::termio::focus_bytes(&p.program_modes(), gained));
                if let (Some(bytes), Some((node, local))) = (asked, agent.split_once('/')) {
                    session.terminal_report(node, &format!("t-{local}"), bytes);
                }
            }
            if c.app != before || acts.iter().any(|a| !matches!(a, Action::Input(_))) {
                redraw = true;
            }
            c.selected = rows
                .get(c.app.selected)
                .filter(|r| !r.header)
                .map(|r| r.id.clone())
                .unwrap_or_default();
            for act in acts {
                match act {
                    Action::Input(b) => {
                        let active = c.app.active_agent().map(str::to_string);
                        match chat.as_mut().filter(|p| Some(&p.agent) == active.as_ref()) {
                            // Typing in a chat never answers a request, whatever letters it holds (the TUI review: `maybe`
                            // allowed one): a waiting request is answered with Alt+Y / Alt+N only, and the draft is kept.
                            Some(pane) => {
                                chat_input(say, session, rx, c, pane, &b);
                                if pane.typed.is_empty() {
                                    c.drafts.remove(&pane.agent);
                                } else {
                                    c.drafts.insert(pane.agent.clone(), pane.typed.clone());
                                }
                                // What was typed is drawn: the shell's own state did not change, the pane's did.
                                redraw = true;
                            }
                            None => {
                                if let Some((node, local)) =
                                    active.as_deref().and_then(|a| a.split_once('/'))
                                {
                                    let t = format!("t-{local}");
                                    if passive {
                                        session.terminal_report(node, &t, &b);
                                    } else {
                                        session.terminal_input(node, &t, &b);
                                    }
                                }
                            }
                        }
                    }
                    // The release of a press that ended with its pane: it goes to that agent's terminal, in front or not.
                    Action::InputFor { agent, bytes } => {
                        if let Some((node, local)) = agent.split_once('/') {
                            session.terminal_input(node, &format!("t-{local}"), &bytes);
                        }
                    }
                    Action::PaneSize { .. } => sized = None,
                    Action::MouseCapture(on) => mouse_mode(on),
                    // Ctrl+click on a web address: the first click shows exactly what would open, the second one on the same
                    // address opens it. Never a plain click, never without showing it.
                    Action::OpenLink { row, col } => {
                        let height = c.app.areas(area).terminal.height;
                        let link = preview
                            .as_ref()
                            .filter(|p| Some(p.agent.as_str()) == c.app.active_agent())
                            .and_then(|p| {
                                agora_tui::pane::link_at(p.screen(), height, c.app.scroll, row, col)
                            });
                        match link {
                            Some(url) => {
                                let asked = say.text(
                                    key!("tui-link-confirm"),
                                    &[("url", Arg::Str(url.clone()))],
                                );
                                match c.links.click(&url, &asked, Instant::now(), NOTICE_FOR) {
                                    agora_tui::termio::LinkStep::Confirm => {
                                        c.notice = asked;
                                        // Shown again: the footer's clock starts over.
                                        c.notice_at = Instant::now();
                                    }
                                    agora_tui::termio::LinkStep::Open => {
                                        c.notice = if agora_platform::open_url(&url).is_ok() {
                                            say.text(
                                                key!("tui-link-opened"),
                                                &[("url", Arg::Str(url))],
                                            )
                                        } else {
                                            say.text(
                                                key!("tui-link-failed"),
                                                &[("url", Arg::Str(url))],
                                            )
                                        };
                                    }
                                }
                                redraw = true;
                            }
                            None => c.links.other(),
                        }
                    }
                    Action::Close(id) => {
                        c.notice = closed_tab(say, c.snapshot.as_ref(), &id);
                    }
                    // Text selected in the agent's pane goes to the clipboard through the terminal (OSC 52: over SSH too).
                    Action::Copy(sel) => {
                        let height = c.app.areas(area).terminal.height;
                        let text = preview
                            .as_ref()
                            .filter(|p| Some(p.agent.as_str()) == c.app.active_agent())
                            .map(|p| {
                                agora_tui::pane::selected_text(
                                    p.screen(),
                                    height,
                                    c.app.scroll,
                                    sel,
                                )
                            })
                            .unwrap_or_default();
                        if !text.is_empty() {
                            let mut out = std::io::stdout();
                            let _ = out.write_all(&agora_tui::clip::osc52(&text));
                            let _ = out.flush();
                            c.notice = say.text(
                                key!("tui-copied-text"),
                                &[("count", Arg::Num(text.chars().count() as i64))],
                            );
                        }
                    }
                    // The wheel moved the tab's view (App.scroll): never further back than its screen and history hold.
                    Action::Scroll(step) => {
                        let height = c.app.areas(area).terminal.height;
                        if let Some(p) = preview
                            .as_ref()
                            .filter(|p| Some(p.agent.as_str()) == c.app.active_agent())
                        {
                            c.app.scroll = c.app.scroll.min(
                                agora_tui::pane::TerminalPane::max_scroll(p.screen(), height),
                            );
                        } else if let Some(p) = chat
                            .as_mut()
                            .filter(|p| Some(p.agent.as_str()) == c.app.active_agent())
                        {
                            // M3.3: a conversation scrolls back through what it holds, then through the machine's older pages.
                            older_on_scroll(say, session, c, p, area, step < 0);
                        }
                    }
                    Action::Open(_) => {}
                    // ADR-0068: saved layouts are files in the layouts folder, in the format the web window imports and exports.
                    Action::SaveLayout(name) => {
                        use agora_tui::layout::store;
                        let dir = layouts_folder();
                        c.notice = match store::save(&dir, &name, &c.app.workspace().layout) {
                            Ok(_) => say.text(
                                key!("tui-layout-saved"),
                                &[
                                    ("name", Arg::Str(name)),
                                    ("folder", Arg::Str(layouts_folder_shown())),
                                ],
                            ),
                            Err(_) => say
                                .text(key!("tui-layout-save-failed"), &[("name", Arg::Str(name))]),
                        };
                        c.app.saved_layouts = store::list(&dir);
                    }
                    Action::UseLayout(name) => {
                        match agora_tui::layout::store::load(&layouts_folder(), &name) {
                            Ok(layout) => {
                                c.app.use_layout(layout);
                                c.app.settle_layout(&rows);
                                c.notice =
                                    say.text(key!("tui-layout-used"), &[("name", Arg::Str(name))]);
                            }
                            Err(e) => c.notice = layout_error_text(say, &name, e),
                        }
                    }
                    Action::DeleteLayout(name) => {
                        use agora_tui::layout::store;
                        let dir = layouts_folder();
                        c.notice = match store::delete(&dir, &name) {
                            Ok(()) => {
                                say.text(key!("tui-layout-deleted"), &[("name", Arg::Str(name))])
                            }
                            Err(_) => say.text(
                                key!("tui-layout-delete-failed"),
                                &[("name", Arg::Str(name))],
                            ),
                        };
                        c.app.saved_layouts = store::list(&dir);
                    }
                    Action::Quit => {
                        if let Some(p) = preview.take() {
                            p.close(session);
                        }
                        tiles.close_all(|p| p.close(session));
                        mouse_mode(false);
                        bracketed_paste(false);
                        return Next::Quit;
                    }
                    Action::CleanUpOld => {
                        c.notice = clean_up_old(say, session, c, rx);
                        dirty_since.get_or_insert_with(Instant::now);
                    }
                    Action::RenameMachine => {
                        c.notice = rename_machine(say, session, c, rx);
                        dirty_since.get_or_insert_with(Instant::now);
                    }
                    Action::CleanWorkspaces => {
                        c.notice = clean_workspaces(say, session, c, rx);
                        dirty_since.get_or_insert_with(Instant::now);
                    }
                    Action::RemoveAgentWorkspace => {
                        c.notice = remove_agent_workspace(say, session, c, rx);
                        dirty_since.get_or_insert_with(Instant::now);
                    }
                    Action::ToggleBell => c.notice = toggle_bell(say, c),
                    Action::EarlierSession => {
                        if let Some(p) =
                            chat.as_ref().filter(|_| may_open_earlier(c, chat.as_ref()))
                        {
                            let mut saved = EarlierSession::new(p.agent.clone());
                            saved.load(session, 0);
                            earlier = Some(saved);
                            c.asked = true;
                        }
                    }
                    Action::Command(k) => {
                        // A command's result replaces the last notice: the same long result (the trust command again) opens its
                        // box again instead of staying cut in the footer.
                        c.notice.clear();
                        c.note.seen.clear();
                        if command(say, session, rx, color, c, area, k)
                            | std::mem::take(&mut c.stale)
                        {
                            dirty_since.get_or_insert_with(Instant::now);
                        }
                    }
                    // Alt+Y, Alt+N, Alt+A in an agent's tab: exactly that tab's request, never the tree's selection or another one.
                    Action::Answer {
                        agent,
                        approval,
                        answer,
                    } => {
                        c.notice.clear();
                        c.note.seen.clear();
                        // A chat tab shows its agent's request in place of the input line: it is in view there only when all of it,
                        // the always lines included, fits the pane as drawn (otherwise the box shows it and takes the answer).
                        if let (Some(p), Some(a)) = (
                            chat.as_ref().filter(|p| p.agent == agent),
                            c.snapshot
                                .as_ref()
                                .and_then(|s| {
                                    agora_tui::client::exact_approval(s, &agent, &approval)
                                })
                                .cloned(),
                        ) {
                            let pane = c.app.areas(area).terminal;
                            let head = p
                                .snapshot
                                .as_ref()
                                .and_then(|x| {
                                    agora_tui::chat::session_line(x, &p.options, &|id, args| {
                                        say.text(id, args)
                                    })
                                })
                                .is_some();
                            let width = usize::from(pane.width).max(12);
                            let note_rows = if p.note.is_empty() {
                                0
                            } else {
                                agora_tui::render::wrap_row(&plain(&p.note), width, width).len()
                            };
                            c.shown_request = chat_shows_request(
                                say,
                                &a,
                                (pane.width, pane.height),
                                head,
                                note_rows,
                            )
                            .then(|| approval.clone());
                        }
                        let target = Target::Tab { agent, approval };
                        if answer_command(say, session, rx, c, area, &target, answer)
                            | std::mem::take(&mut c.stale)
                        {
                            dirty_since.get_or_insert_with(Instant::now);
                        }
                    }
                }
            }
        }
        // ADR-0068: the arrangement in use survives a restart; looked at only after a key, a click or a snapshot, and written only
        // when it changed (never per frame).
        let arranged = if std::mem::take(&mut layout_check) {
            layout_text(&c.app)
        } else {
            c.layout_saved.clone()
        };
        if arranged != c.layout_saved {
            if let Some(file) = &c.layout_file {
                let _ = agora_tui::layout::store::save_workspace(file, &c.app.workspace());
            }
            c.layout_saved = arranged;
        }
        // While typing stays refused, its notice stays (or comes back after another one) so the key that asks is never hidden.
        if c.notice.is_empty() && c.typing_refused.is_some() {
            c.notice = c.typing_notice.clone();
        }
        if !c.notice.is_empty()
            && c.notice == c.note.seen
            // A short notice never gets a box to close (`drawn` stays false): it ends with its time too.
            && (!c.note.open || !c.note.drawn)
            && c.notice_at.elapsed() >= NOTICE_FOR
            && !(c.typing_refused.is_some() && c.notice == c.typing_notice)
        {
            // An old notice ("Allowed.") gives the footer back to the summary of machines, agents and what needs the user.
            c.notice.clear();
        }
        if c.notice != c.note.seen {
            c.notice_at = Instant::now();
            c.note.seen = c.notice.clone();
            // Never in a box: it would cover the terminal this line asks the person to look at, and take their next key.
            c.note.open =
                !c.notice.is_empty() && c.notice != say.text(key!("tui-typing-lost"), &[]);
            c.note.drawn = false;
            c.note.copy = trust_command().filter(|cmd| c.notice.contains(cmd.as_str()));
            redraw = true;
        }
        // ADR-0068: the keyboard moved to another pane of a tiled layout: the streams change hands instead of closing and opening
        // again (the agent before stays watched in its own pane while it is on screen; the one now in focus was watched in its pane).
        if c.app.tiled.is_some() {
            let active = c.app.active_agent().map(str::to_string);
            let (left, came) = tiles.hand_over(
                &mut preview,
                |p| p.agent.clone(),
                active.as_deref(),
                |p| p.close(session),
            );
            if let Some((agent, w, h)) = sized.as_ref().filter(|(a, _, _)| left.as_ref() == Some(a))
            {
                tile_sized.insert(agent.clone(), (*w, *h));
            }
            if let Some(a) = active.as_deref().filter(|_| came) {
                sized = tile_sized.remove(a).map(|(w, h)| (a.to_string(), w, h));
            }
        }
        if let Some(s) = &c.snapshot {
            follow(
                session,
                s,
                c.app.active_agent().unwrap_or(""),
                &mut preview,
                &mut open_tried,
            );
            sync_tiles(
                session,
                s,
                c,
                area,
                &mut tiles,
                &mut tile_tried,
                &mut tile_sized,
            );
            match follow_chat(
                session,
                s,
                c.app.active_agent(),
                &mut chat,
                &mut chat_failed,
                &c.drafts,
            ) {
                Err(code) => {
                    c.notice = say.text(key!("tui-opening-failed"), &[("code", Arg::Str(code))]);
                    c.open_failed_notice = Some(c.notice.clone());
                    redraw = true;
                }
                // Opened after all (its machine is back): the old "could not open" no longer holds.
                Ok(true) if c.open_failed_notice.take().is_some_and(|n| n == c.notice) => {
                    c.notice.clear();
                    redraw = true;
                }
                Ok(_) => {}
            }
            // A new request clears an old notice ("Allowed.") so the footer's summary says it.
            let waiting = needs_you_count(s);
            if waiting > last_waiting && !c.note.open {
                c.notice.clear();
                redraw = true;
            }
            last_waiting = waiting;
        }
        if let Some(pane) = chat.as_mut().filter(|p| p.stream != 0) {
            match session.chat_next(pane.stream, Duration::from_millis(1)) {
                // ADR-0090: a later version of an entry replaces the one shown.
                ChatEvent::Lines(lines, replace) => {
                    redraw |= agora_tui::chat::merge_live(
                        &mut pane.entries,
                        &mut pane.older,
                        lines,
                        replace,
                    );
                }
                // t-10876: an agent that still runs keeps its pane (its lines and the line being typed) while the stream is down
                // (its machine went away); `follow_chat` opens it again once the machine is back. One that ended closes it.
                ChatEvent::Ended => {
                    session.terminal_close(pane.stream);
                    pane.stream = 0;
                    let runs = c.snapshot.as_ref().is_some_and(|s| {
                        s.agents
                            .iter()
                            .any(|a| a.agent_id == pane.agent && a.running)
                    });
                    if !runs {
                        chat = None;
                    }
                    redraw = true;
                }
                ChatEvent::Lost => {
                    show_notice(say, c, say.text(key!("tui-lost"), hub_arg));
                    return Next::Lost;
                }
                ChatEvent::Quiet => {}
            }
        }
        // The open agent's terminal takes the pane's size (as `agora terminal attach` takes the window's), once per agent and size.
        let pane = c.app.areas(area).terminal;
        if let Some(active) = c.app.active_agent() {
            let want = (active.to_string(), pane.width, pane.height);
            if sized.as_ref() != Some(&want)
                && pane.width > 0
                && pane.height > 0
                && !c.not_sized.contains(active)
            {
                if let Some((node, local)) = active.split_once('/') {
                    session.terminal_resize(node, &format!("t-{local}"), pane.width, pane.height);
                }
                sized = Some(want);
            }
        }
        if let Some(p) = preview.as_mut() {
            match p.pump(session) {
                Pumped::Nothing => {}
                Pumped::Changed => redraw = true,
                // t-10876: the terminal of an agent that still runs keeps its screen while it is not relayed (its machine went
                // away); `follow` watches it again once the machine is back. One whose agent ended goes.
                Pumped::Ended => {
                    let runs = c.snapshot.as_ref().is_some_and(|s| {
                        s.agents.iter().any(|a| a.agent_id == p.agent && a.running)
                    });
                    if runs {
                        p.stop(session);
                    } else {
                        preview = None;
                    }
                    redraw = true;
                }
                Pumped::Lost => {
                    show_notice(say, c, say.text(key!("tui-lost"), hub_arg));
                    return Next::Lost;
                }
            }
        }
        // The other panes' terminals: each takes at most a small batch per turn, so floods in them never hold up the pane in focus or
        // the keyboard (what does not fit waits for the next turn; a stream that falls too far behind is watched again for its screen).
        let mut tiles_ended = Vec::new();
        let mut tiles_lost = false;
        for (agent, p) in tiles.each_mut() {
            match p.pump_up_to(session, agora_tui::preview::TILE_BATCH) {
                Pumped::Nothing => {}
                Pumped::Changed => redraw = true,
                Pumped::Ended => tiles_ended.push(agent.to_string()),
                Pumped::Lost => tiles_lost = true,
            }
        }
        if tiles_lost {
            show_notice(say, c, say.text(key!("tui-lost"), hub_arg));
            return Next::Lost;
        }
        for agent in tiles_ended {
            tiles.forget(&agent);
            tile_tried.insert(agent, Instant::now());
            redraw = true;
        }
        // ADR-0041: typing into the agent in front was refused until its owner allows it. The footer says so and names the key
        // that asks (Ctrl-] then g); nothing opens by itself, so no key typed to the agent can answer a question. The typed keys are
        // lost. Another tab's refusal is dropped (typing into it again says it there).
        let refused = session.take_grant_wanted();
        for (node, terminal, request) in session.take_typing_taken() {
            let newest = c.typing_taken.entry((node, terminal)).or_insert(request);
            *newest = (*newest).max(request);
        }
        match typing_refusal(
            &mut c.typing_refused,
            &refused,
            &c.typing_taken,
            c.app.active_agent(),
            c.typing_allowed.as_ref(),
        ) {
            Notice::Show => {
                let agent = c
                    .typing_refused
                    .as_ref()
                    .map(|p| p.agent.clone())
                    .unwrap_or_default();
                let name = c.snapshot.as_ref().map_or_else(
                    || agent.clone(),
                    |s| agora_tui::split::agent_label(s, &agent),
                );
                c.typing_notice =
                    say.text(key!("tui-typing-needs-ok"), &[("agent", Arg::Str(name))]);
                c.notice = c.typing_notice.clone();
                // Said again even when the same words were said before (a new refusal after the last one ended).
                c.note.seen.clear();
                redraw = true;
            }
            Notice::End => {
                if c.notice == c.typing_notice {
                    c.notice.clear();
                    redraw = true;
                }
            }
            Notice::Same => {}
        }
        // F518222: said once a live screen is there to look at, never typed again.
        c.typing_lost |= session.take_typing_unsure();
        if c.typing_lost && !c.blind.on() {
            c.typing_lost = false;
            let text = say.text(key!("tui-typing-lost"), &[]);
            if c.notice == text {
                c.notice_at = Instant::now();
            } else {
                c.notice = text;
                c.note.seen.clear();
                redraw = true;
            }
        }
        // M6.7: an agent on screen is seen (its finished mark goes), and an alert that waited for the end of the gap is given if it
        // still holds. What is on screen changes only with something to draw, so it is looked at only then.
        if redraw && !c.app.finished_unseen.is_empty() {
            let on_screen = c.app.on_screen(area);
            let before = c.app.finished_unseen.len();
            c.app.finished_unseen.retain(|id| !on_screen.contains(id));
            redraw |= c.app.finished_unseen.len() != before;
        }
        if c.alerts.waiting() {
            let viewing = c.app.active_agent().map(str::to_string);
            let now_ms = c.alert_clock();
            let ev = c.alerts.due(now_ms, viewing.as_deref());
            give_alert(say, c, ev);
        }
        // At most one frame per FRAME (ADR-0022: an echo within 16 ms), however fast the agent writes; input was handled before this.
        // The first frame of a run is drawn over a cleared screen: lines written meanwhile ("connecting…", a lost link) must not stay
        // under it.
        if redraw && last_draw.elapsed() >= FRAME {
            if std::mem::take(&mut fresh) {
                let _ = c.window.invalidate();
            }
            let archive = earlier.as_ref().map(|saved| saved.lines(say, area));
            draw_console(
                say,
                c,
                &rows,
                preview.as_ref(),
                chat.as_ref(),
                Some(&tiles),
                area,
                archive.as_deref(),
                Some(session),
            );
            last_draw = Instant::now();
            redraw = false;
            live |= first_snapshot.is_some()
                && c.app
                    .active_agent()
                    .is_none_or(|a| shows_agent(c, a, preview.as_ref(), chat.as_ref()));
        }
        // t-6183, t-6444: an offline machine's certificate end, held back from the snapshot because it was still to come, has passed:
        // the machine may have renewed since, which only a snapshot says. One fresh snapshot, as for a change; then the machine needs
        // to join again only if that snapshot still holds the end (`agora_tui::cert_lapse`). Once per machine and end.
        if c.lapse_asked.due(session.cert_ends_held(), now_ms()) {
            dirty_since.get_or_insert_with(Instant::now);
        }
        if dirty_since.is_some() && refresh_due(last_refresh.elapsed(), session.typing_unanswered())
        {
            // The hub answers a new subscription with a fresh snapshot; events that come often are applied instead (`apply_live`).
            if let Some(p) = preview.take() {
                p.close(session);
            }
            tiles.close_all(|p| p.close(session));
            return Next::Reconnect;
        }
        if dirty_since.is_none() {
            last_refresh = Instant::now();
        }
    }
}

/// The console's list is another one, by a snapshot or by events applied to it: a Helper that is ready gets its first message, and what
/// finished or needs the user since the last look is marked and said, once each ([`agora_tui::alerts`] compares with that look).
fn list_changed(say: &Say, session: &mut Session, c: &mut Console, area: Area) {
    // ADR-0096: a Helper started here that is now ready gets its first message.
    if let Some(s) = c.snapshot.as_ref() {
        // ADR-0145: one typed into its agent's input box but not entered is said, where it is left for the person.
        if let Some(agent) = send_first_messages(session, s, &mut c.first_messages, Instant::now())
            .into_iter()
            .last()
        {
            let line = say.text(
                key!("tui-helper-first-typed"),
                &[("agent", Arg::Str(agent))],
            );
            show_notice(say, c, line);
        }
    }
    // M6.7: what changed since the last look: the finished marks, and an alert when an agent finished or needs you (never for the
    // agent in focus; the marks are neither set nor kept for one on screen).
    let on_screen = c.app.on_screen(area);
    let viewing = c.app.active_agent().map(str::to_string);
    let now_ms = c.alert_clock();
    if let Some(s) = c.snapshot.as_ref() {
        let ev = c.alerts.look(
            s,
            &mut c.app.finished_unseen,
            &on_screen,
            viewing.as_deref(),
            now_ms,
        );
        give_alert(say, c, ev);
    }
}

/// What a new session (a reconnect, also a routine refresh) keeps of the typing refusals: the pending one stays, renumbered, since
/// typing is still refused there; what was allowed or taken was counted in the old session's numbers and ends.
pub(super) fn carry_refusal(
    refused: &mut Option<TypingRefused>,
    allowed: &mut Option<(String, u64)>,
    taken: &mut Taken,
) {
    if let Some(p) = refused.as_mut() {
        p.request = 0;
    }
    *allowed = None;
    taken.clear();
}

/// Typing into `agent` (`node/local`), the agent in front, was refused for want of a grant (its newest refused `request`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct TypingRefused {
    pub(super) agent: String,
    pub(super) request: u64,
}

impl TypingRefused {
    pub(super) fn is_for(&self, node: &str, terminal_id: &str) -> bool {
        terminal_id
            .strip_prefix("t-")
            .is_some_and(|local| self.agent.split_once('/') == Some((node, local)))
    }
}

/// The newest typing each terminal's machine took: (node, terminal) to request.
pub(super) type Taken = std::collections::HashMap<(String, String), u64>;

/// What the footer does about a typing refusal this turn.
#[derive(Debug, PartialEq, Eq)]
pub(super) enum Notice {
    /// Say that typing into the agent in front needs the user's OK, and which key asks.
    Show,
    /// The refusal no longer holds: take the notice away.
    End,
    Same,
}

/// ADR-0041: what this turn's answers to typing change. A refusal for the agent in front starts the notice; it ends when another tab
/// comes to the front or that agent's machine takes typing sent after the refusal (the grant was given, here or elsewhere). Nothing
/// is ever asked from here: the question opens only on its own key ([`grant_key_target`]).
pub(super) fn typing_refusal(
    pending: &mut Option<TypingRefused>,
    refused: &[agora_tui::client::Refused],
    taken: &Taken,
    active: Option<&str>,
    allowed: Option<&(String, u64)>,
) -> Notice {
    let taken_after = |node: &str, terminal: &str, request: u64| {
        taken
            .iter()
            .any(|((n, t), r)| n == node && t == terminal && *r > request)
    };
    let mut out = Notice::Same;
    if pending.as_ref().is_some_and(|p| {
        Some(p.agent.as_str()) != active
            || taken
                .iter()
                .any(|((n, t), r)| p.is_for(n, t) && *r > p.request)
    }) {
        *pending = None;
        out = Notice::End;
    }
    let in_front = refused.iter().rev().find(|r| {
        let agent = r
            .terminal_id
            .strip_prefix("t-")
            .map(|local| format!("{}/{local}", r.node));
        agent.as_deref().is_some_and(|a| Some(a) == active)
            && !taken_after(&r.node, &r.terminal_id, r.request)
            // Typing sent before it was allowed here, refused late: not a new refusal.
            && !allowed.is_some_and(|(a, last)| agent.as_deref() == Some(a.as_str()) && r.request <= *last)
    });
    if let (Some(r), Some(agent)) = (in_front, active) {
        match pending {
            Some(p) => p.request = p.request.max(r.request),
            None => {
                *pending = Some(TypingRefused {
                    agent: agent.to_string(),
                    request: r.request,
                });
                out = Notice::Show;
            }
        }
    }
    out
}

/// The agent (node, local id) the grant key asks for: the one in front, and only while its typing is refused. `None`: the key does
/// nothing (no grant is wanted there).
pub(super) fn grant_key_target(
    pending: Option<&TypingRefused>,
    active: Option<&str>,
) -> Option<(String, String)> {
    let p = pending.filter(|p| Some(p.agent.as_str()) == active)?;
    let (node, local) = p.agent.split_once('/')?;
    Some((node.to_string(), local.to_string()))
}

/// Whether what `ev` sends to the program is passed on by the console rather than typed: pointer motion with no button (a press, a
/// drag, the wheel, keys and pastes are the user's).
pub(super) fn passive_input(ev: &AppEvent) -> bool {
    matches!(ev, AppEvent::Mouse(m) if m.kind == agora_tui::app::MouseKind::Move)
}

/// How long after its last byte an unfinished escape sequence is read as the keys typed (a lone ESC as Esc). The reader thread hands
/// bytes over one at a time, so a turn of the loop can come between two bytes of one key; only a pause this long ends a sequence.
pub(super) const KEY_GAP: Duration = Duration::from_millis(10);

/// The bytes the keyboard's reader thread handed over since the last turn, read as the console's events (added to `events`), with
/// `typed_at` moved to `now` when any came. Returns whether any came.
pub(super) fn read_keys(
    rx: &mpsc::Receiver<u8>,
    parser: &mut Parser,
    typed_at: &mut Option<Instant>,
    now: Instant,
    events: &mut Vec<AppEvent>,
) -> bool {
    let mut bytes = Vec::new();
    while let Ok(b) = rx.try_recv() {
        bytes.push(b);
    }
    if bytes.is_empty() {
        // A turn that found nothing is not yet a pause (an arrow was read as Esc and `[A`): flush once KEY_GAP passed.
        if typed_at.is_none_or(|t| now.saturating_duration_since(t) >= KEY_GAP) {
            events.extend(parser.flush());
        }
        return false;
    }
    // The console keeps its parser across a reconnect. A byte already waiting on the first
    // turn must not turn a lone Escape from the previous connection into an Alt shortcut.
    if typed_at.is_none() {
        events.extend(parser.take_lone_escape());
    }
    *typed_at = Some(now);
    events.extend(parser.push(&bytes));
    true
}

/// Whether the frame just drawn shows `agent` as it is now: its screen or conversation, or that there is none to wait for.
fn shows_agent(
    c: &Console,
    agent: &str,
    preview: Option<&Preview>,
    chat: Option<&ChatPane>,
) -> bool {
    preview.is_some_and(|p| p.agent == agent && p.painted())
        || chat.is_some_and(|p| p.agent == agent && p.stream != 0)
        || c.snapshot.as_ref().is_some_and(|s| {
            agora_tui::split::machine_away(s, agent).is_some()
                || !s.agents.iter().any(|a| a.agent_id == agent && a.running)
        })
}

fn archive_node_available(c: &Console, agent: &str) -> bool {
    let Some((node, _)) = agent.split_once('/') else {
        return false;
    };
    c.snapshot.as_ref().is_some_and(|s| {
        s.agents.iter().any(|a| a.agent_id == agent)
            && s.nodes.iter().any(|n| {
                n.node_id == node
                    && n.online
                    && n.capabilities.as_ref().is_some_and(|caps| {
                        caps.names
                            .iter()
                            .any(|cap| cap == agora_protocol::handshake::CHAT_EARLIER_HISTORY_V1)
                    })
            })
    })
}

fn may_open_earlier(c: &Console, pane: Option<&ChatPane>) -> bool {
    pane.is_some_and(|p| {
        Some(p.agent.as_str()) == c.app.active_agent()
            && archive_node_available(c, &p.agent)
            && p.entries.iter().any(|e| e.code == "agent.started_again")
    })
}

pub(super) struct EarlierSession {
    agent: String,
    entries: Vec<agora_protocol::v1::ChatEntry>,
    version: Vec<u8>,
    task_conversation: Option<Vec<u8>>,
    older: agora_tui::chat::Older,
    back: usize,
    error: Option<String>,
}

impl EarlierSession {
    fn new(agent: String) -> Self {
        Self {
            agent,
            entries: Vec::new(),
            version: Vec::new(),
            task_conversation: None,
            older: Default::default(),
            back: 0,
            error: None,
        }
    }

    pub(super) fn for_task(agent: String, id: Vec<u8>) -> Self {
        Self {
            task_conversation: Some(id),
            ..Self::new(agent)
        }
    }

    pub(super) fn load(&mut self, session: &mut Session, before: u64) {
        let Some((node, agent)) = self.agent.split_once('/') else {
            return;
        };
        let answer = match &self.task_conversation {
            Some(id) => session.task_anchor_history(node, agent, id.clone(), before),
            None => session.chat_earlier_history(node, agent, before, self.version.clone()),
        };
        match answer {
            Ok(page) => {
                self.error = None;
                self.version = page.archive_version;
                agora_tui::chat::prepend_older(
                    &mut self.entries,
                    &mut self.older,
                    page.entries,
                    page.more,
                );
            }
            Err(code) => {
                if matches!(
                    code.as_str(),
                    "chat.history_changed"
                        | "chat.history_unavailable"
                        | "protocol.capability_missing"
                        | "agent.not_found"
                        | "auth.forbidden"
                ) {
                    self.entries.clear();
                    self.older.more = false;
                }
                self.older.failed = true;
                self.error = Some(code);
            }
        }
    }

    fn rows(
        say: &Say,
        area: Area,
        entries: &[agora_protocol::v1::ChatEntry],
        agent: &str,
    ) -> Vec<String> {
        let text = |id: &str, args: &[(&str, Arg)]| say.text(id, args);
        agora_tui::render::chat_archive_rows(
            entries,
            agent,
            usize::from(area.width.saturating_sub(8)),
            &text,
        )
    }

    fn room(area: Area) -> usize {
        usize::from(area.height.saturating_sub(8)).max(1)
    }

    pub(super) fn scroll(
        &mut self,
        say: &Say,
        session: &mut Session,
        area: Area,
        event: &AppEvent,
    ) -> bool {
        use agora_tui::app::{Key, MouseKind};
        let room = Self::room(area);
        let (up, step) = match event {
            AppEvent::Key(Key::Up) => (true, 1),
            AppEvent::Key(Key::Down) => (false, 1),
            AppEvent::Key(Key::PageUp) => (true, room),
            AppEvent::Key(Key::PageDown) => (false, room),
            AppEvent::Mouse(m) if m.kind == MouseKind::ScrollUp => (true, 3),
            AppEvent::Mouse(m) if m.kind == MouseKind::ScrollDown => (false, 3),
            AppEvent::Resize { .. } => return true,
            _ => return false,
        };
        let max = Self::rows(say, area, &self.entries, &self.agent)
            .len()
            .saturating_sub(room);
        self.back = if up {
            self.back.saturating_add(step).min(max)
        } else {
            self.back.saturating_sub(step).min(max)
        };
        if !up && self.back < max {
            self.older.failed = false;
        }
        if up && self.back == max {
            if let Some(before) = agora_tui::chat::older_ask(&self.entries, &self.older) {
                self.load(session, before);
            }
        }
        true
    }

    pub(super) fn lines(&self, say: &Say, area: Area) -> Vec<String> {
        let mut lines = vec![
            say.text(
                if self.task_conversation.is_some() {
                    key!("tui-board-anchor-conversation")
                } else {
                    key!("tui-chat-archive-title")
                },
                &[],
            ),
            say.text(key!("tui-chat-archive-keys"), &[]),
        ];
        if let Some(code) = self.error.as_deref() {
            let error = match code {
                "chat.history_changed" => key!("tui-chat-archive-changed"),
                "chat.history_unavailable"
                | "protocol.capability_missing"
                | "agent.not_found"
                | "auth.forbidden" => {
                    key!("tui-chat-archive-unavailable")
                }
                _ => key!("tui-chat-archive-failed"),
            };
            lines.push(say.text(error, &[]));
        }
        let rows = Self::rows(say, area, &self.entries, &self.agent);
        let room = Self::room(area);
        let end = rows
            .len()
            .saturating_sub(self.back.min(rows.len().saturating_sub(room)));
        lines.extend_from_slice(&rows[end.saturating_sub(room)..end]);
        lines
    }
}

/// M3.3 (ADR-0089 decision 4): the wheel moved the conversation `p` (`up` or down). Clamped to what it holds; at its top, going up,
/// the page before the oldest entry held is asked of the machine and put above it, the reader's line staying where it was (the
/// offset counts from the live bottom). A failed ask is said once and not repeated until the reader leaves the top.
fn older_on_scroll(
    say: &Say,
    session: &mut Session,
    c: &mut Console,
    p: &mut ChatPane,
    area: Area,
    up: bool,
) {
    let pane = c.app.areas(area).terminal;
    let max = conversation_max_back(say, c, p, pane);
    c.app.scroll = c.app.scroll.min(max);
    if c.app.scroll < max {
        p.older.failed = false;
        return;
    }
    // t-10876: a pane that is not open (its machine is away) asks nothing; earlier messages load once it is back.
    if !up || p.stream == 0 {
        return;
    }
    let Some(before) = agora_tui::chat::older_ask(&p.entries, &p.older) else {
        return;
    };
    let (node, local) = p.agent.split_once('/').unwrap_or(("", p.agent.as_str()));
    match session.chat_history(node, local, before, agora_tui::chat::OLDER_PAGE) {
        Ok((page, more)) => {
            agora_tui::chat::prepend_older(&mut p.entries, &mut p.older, page, more);
        }
        Err(code) => {
            p.older.failed = true;
            c.notice = say.text(key!("tui-chat-older-failed"), &[("reason", Arg::Str(code))]);
        }
    }
}

pub(super) fn closed_tab(say: &Say, snapshot: Option<&Snapshot>, id: &str) -> String {
    if let Some(s) = snapshot {
        if let Some(agent) = s.agents.iter().find(|a| a.agent_id == id && a.running) {
            if s.nodes
                .iter()
                .any(|n| n.node_id == agent.node_id && n.online)
            {
                let name = agora_tui::split::agent_label(s, id);
                return say.text(key!("tui-tab-closed"), &[("agent", Arg::Str(name))]);
            }
        }
    }
    say.text(key!("tui-tab-closed-view"), &[])
}
