//! Console commands: themes, the board, helpers, settings, giving and reviewing tasks, and picking a kind.

use super::*;

/// A letter for the selected agent. Returns whether the hub's state will change (a fresh snapshot is wanted).
#[allow(clippy::too_many_arguments)]
pub(super) fn command(
    say: &Say,
    session: &mut Session,
    rx: &mpsc::Receiver<u8>,
    color: bool,
    c: &mut Console,
    area: Area,
    k: char,
) -> bool {
    command_with_backdrop(say, session, rx, color, c, area, k, None)
}

#[allow(clippy::too_many_arguments)]
pub(super) fn command_with_backdrop(
    say: &Say,
    session: &mut Session,
    rx: &mpsc::Receiver<u8>,
    color: bool,
    c: &mut Console,
    area: Area,
    k: char,
    backdrop: Option<&AnswerBackdrop<'_>>,
) -> bool {
    let text = |id: &str, args: &[(&str, Arg)]| say.text(id, args);
    let Some(s) = c.snapshot.clone() else {
        return false;
    };
    let selected = c.selected.clone();
    // ADR-0106: a viewer's window watches. The hub would refuse each of these and write the refusal down; nothing is sent.
    if let Some(line) = watching_notice(say, c.app.viewer, k) {
        c.notice = line;
        return false;
    }
    match k {
        'B' if crate::broadcastcmd::available(session) && everyone::visible(&c.app, area) => {
            c.notice = over_console(say, c, session, None, rx, |session, ask| {
                everyone::compose(say, session, &s, ask)
            });
            true
        }
        'y' | 'n' | ALLOW_ALWAYS => {
            let reply = match k {
                'y' => Answer::Allow,
                ALLOW_ALWAYS => Answer::AllowAlways,
                _ => Answer::Deny,
            };
            answer_command(
                say,
                session,
                rx,
                c,
                area,
                &Target::Selected,
                reply,
                backdrop,
            )
        }
        READ_FILES => {
            read_files_again(c);
            false
        }
        // ADR-0061: ask the person's other devices to approve this terminal (a), or approve one that waits (v).
        'a' => {
            c.notice = ask_approval(say, session);
            false
        }
        // ADR-0065: the first machine that asks to join, read whole and answered with two deliberate keys.
        'p' => {
            c.notice = over_console(say, c, session, None, rx, |session, ask| {
                answer_pair(say, session, ask)
            });
            true
        }
        'v' => {
            let snapshot = c.snapshot.clone();
            c.notice = over_console(say, c, session, None, rx, |session, ask| {
                approve_device(say, session, snapshot.as_ref(), ask)
            });
            true
        }
        'f' => {
            let mut role = c.role;
            c.notice = over_console(say, c, session, None, rx, |session, ask| {
                start_in_folder(say, session, &s, &selected, ask, color, &mut role)
            });
            c.role = role;
            true
        }
        's' => {
            c.notice = over_console(say, c, session, None, rx, |session, ask| {
                start(say, session, &s, &selected, ask)
            });
            true
        }
        // ADR-0096: Helper, the bundled preset's ready agent, started as `f` starts one; its first message waits for it to be ready.
        START_HELPER => {
            let Some(preset) = agora_tui::helper::bundled() else {
                c.notice = say.text(key!("tui-helper-no-preset"), &[]);
                return false;
            };
            let mut role = c.role;
            let mut started = None;
            c.notice = over_console(say, c, session, None, rx, |session, ask| {
                start_folder(
                    say,
                    session,
                    &s,
                    &selected,
                    ask,
                    (color, &mut role),
                    Some(&preset),
                    &mut started,
                )
            });
            c.role = role;
            if let Some(st) = started {
                if let Some(first) = st.first {
                    c.first_messages
                        .queue(&st.agent, &preset.instruction, Instant::now(), first);
                }
            }
            true
        }
        // ADR-0060: an agent that stopped with its machine comes back (u) or starts again in its folder (U).
        'u' | 'U' => {
            let agent = [(
                "agent",
                Arg::Str(agora_tui::split::decision_label(&s, &selected, true)),
            )];
            let byte = if k == 'u' { b'u' } else { b'U' };
            c.notice = match resume_key(&s, &selected, byte, &mut c.armed, Instant::now()) {
                ResumeKey::NotInterrupted => say.text(key!("tui-resume-not-interrupted"), &[]),
                ResumeKey::CannotResume => say.text(key!("tui-resume-cannot"), &[]),
                ResumeKey::StillRunning => say.text(key!("tui-resume-still-running"), &[]),
                ResumeKey::Confirm { fresh: false } => say.text(key!("tui-resume-confirm"), &agent),
                ResumeKey::Confirm { fresh: true } => say.text(key!("tui-again-confirm"), &agent),
                ResumeKey::Go { fresh } => resume(say, session, &s, &selected, fresh),
            };
            true
        }
        'd' if !selected.is_empty() => {
            // A closed agent leaves every client's list; a running one is stopped first (x).
            let running = s.agents.iter().any(|a| a.agent_id == selected && a.running);
            c.notice = if running {
                say.text(key!("tui-forget-running"), &[])
            } else {
                let name = agora_tui::split::decision_label(&s, &selected, false);
                over_console(say, c, session, None, rx, |session, ask| {
                    let question =
                        say.text(key!("tui-forget-confirm"), &[("agent", Arg::Str(name))]);
                    if !confirmed(ask, &question, CONFIRM_WAIT) {
                        return String::new();
                    }
                    forget_notice(say, session.forget_agent(&selected))
                })
            };
            true
        }
        'x' if !selected.is_empty() => {
            let (node, local) = selected.split_once('/').unwrap_or(("", &selected));
            let (node, local) = (node.to_string(), local.to_string());
            let scope = format!("agent:{local}");
            // ADR-0057: an agent that started helpers asks whether they stop too; yes unless the user says no.
            let helpers = s
                .agents
                .iter()
                .filter(|a| a.running && a.parent_agent_id == selected)
                .count();
            let running = s.agents.iter().any(|a| a.agent_id == selected && a.running);
            let name = agora_tui::split::decision_label(&s, &selected, false);
            c.notice = over_console(say, c, session, None, rx, |session, ask| {
                let question = say.text(key!("tui-stop-confirm"), &[("agent", Arg::Str(name))]);
                if running && !confirmed(ask, &question, CONFIRM_WAIT) {
                    return String::new();
                }
                let with_helpers = helpers == 0 || {
                    let question = say.text(
                        key!("tui-stop-helpers"),
                        &[("count", Arg::Num(helpers as i64))],
                    );
                    ask.key(&lines_of(&question), Duration::from_secs(30)) != Some(b'n')
                };
                match with_grant(
                    say,
                    session,
                    ask,
                    (&node, &scope, Site::ConsoleStop.commands()),
                    |s| s.stop_agent_with(&node, &local, helpers > 0 && with_helpers),
                ) {
                    Tried::Done(Ok(())) => say.text(key!("tui-stopped"), &[]),
                    Tried::Done(Err(code)) => stop_error(say, code),
                    Tried::Declined => String::new(),
                    Tried::Line(l) => l,
                }
            });
            true
        }
        // ADR-0150: the selected agent's last reply, read whole before anything is copied (`c` there copies it through the terminal).
        LAST_REPLY if !selected.is_empty() => {
            let (node, local) = selected.split_once('/').unwrap_or(("", &selected));
            let (node, local) = (node.to_string(), local.to_string());
            let name = agora_tui::split::agent_label(&s, &selected);
            c.notice = over_console(say, c, session, None, rx, |session, ask| {
                last_reply_view(say, session, ask, (&node, &local), &name)
            });
            false
        }
        // ADR-0196 (t-11453): the address the footer last said an agent asked to open. The machine gives its full address only now, and
        // it opens on this computer only on the offer's own scheme, host and port; the address is never written down here.
        OPEN_OFFERED => {
            c.notice = match c.offered.clone() {
                None => say.text(key!("tui-open-url-none"), &[]),
                // Over SSH or with no graphical session, "here" is not the person's computer: nothing is taken, so the full address
                // never reaches this terminal (ADR-0196 D1).
                Some(o) if !c.opens_here => say.text(
                    key!("tui-open-url-elsewhere"),
                    &[("address", Arg::Str(o.address()))],
                ),
                Some(o) => open_offered(say, session, &o),
            };
            false
        }
        // What the selected agent changed (the web's review screen): its diff, whole-screen, until q or Esc. Like the console it
        // redraws when the window is resized and says when a new request arrives meanwhile.
        'r' if !selected.is_empty() => {
            let Some((node, target)) = agora_tui::client::place_of(&s, &selected) else {
                c.notice = say.text(key!("tui-review-nowhere"), &[]);
                return false;
            };
            let title = agora_tui::split::agent_label(&s, &selected);
            c.notice = over_console(say, c, session, None, rx, |session, ask| {
                let diff = match session.diff(&node, &target) {
                    Ok(d) => d,
                    Err(code) => {
                        return say.text(key!("tui-review-failed"), &[("code", Arg::Str(code))])
                    }
                };
                use agora_tui::review;
                let full = review::lines_of(&diff, &text);
                // ADR-0071: the files the text does not reach, each readable alone (n / p picks one, Enter reads it, q comes back).
                let (rows, asks) = (review::unread_rows(&full), review::unread_paths(&diff));
                let mut picked: Option<usize> = None;
                let mut alone: Option<(String, Vec<(review::Kind, String)>)> = None;
                let mut failed = String::new();
                let colors = ask.c.colors;
                let (mut top, mut back_to) = (0usize, 0usize);
                let mut view = ViewWait::new(say, ask);
                loop {
                    let room = usize::from(window_area().height.saturating_sub(2)).max(1);
                    let (shown, lines, mark) = match &alone {
                        Some((name, l)) => (name.as_str(), l, None),
                        None => (
                            title.as_str(),
                            &full,
                            picked.and_then(|i| rows.get(i).copied()),
                        ),
                    };
                    let count = lines.len();
                    top = review::clamp_top(top, count, room);
                    let banner = if failed.is_empty() {
                        view.banner.clone()
                    } else {
                        failed.clone()
                    };
                    let _ = ask.c.window.draw(|f| {
                        review::draw(f, shown, lines, top, mark, &banner, colors, &text);
                    });
                    let wake = view.wait(say, ask, session);
                    if matches!(wake, Wake::Key(_)) {
                        failed.clear();
                    }
                    match wake {
                        Wake::Key(b'j') => top += 1,
                        Wake::Key(b'k') => top = top.saturating_sub(1),
                        Wake::Key(b' ' | b'f') => top += room,
                        Wake::Key(b'b') => top = top.saturating_sub(room),
                        Wake::Key(b'g') => top = 0,
                        Wake::Key(b'G') => top = count,
                        Wake::Key(k @ (b'n' | b'p')) if alone.is_none() => {
                            picked = review::step(picked, rows.len(), k == b'n');
                            if let Some(row) = picked.and_then(|i| rows.get(i).copied()) {
                                top = review::reveal(top, row, room);
                            }
                        }
                        Wake::Key(b'\r' | b'\n') if alone.is_none() => {
                            let Some(i) = picked else { continue };
                            let Some(path) = asks.get(i).cloned().flatten() else {
                                failed = say.text(key!("tui-review-read-unnamed"), &[]);
                                continue;
                            };
                            match session.diff_of(&node, &target, &path) {
                                Ok(d) => {
                                    let name =
                                        format!("{title} · {}", agora_tui::render::plain(&path));
                                    alone = Some((name, review::lines_of(&d, &text)));
                                    (back_to, top) = (top, 0);
                                }
                                Err(code) => {
                                    failed = say.text(
                                        key!("tui-review-read-failed"),
                                        &[("code", Arg::Str(code))],
                                    );
                                }
                            }
                        }
                        Wake::Key(b'q' | 0x1b | 0x7f) if alone.is_some() => {
                            alone = None;
                            top = back_to;
                        }
                        Wake::Gone | Wake::Key(b'q' | 0x1b | 3 | 0x7f) => return String::new(),
                        Wake::Key(_) | Wake::Redraw => {}
                    }
                }
            });
            // The console is drawn whole again over the review.
            let _ = c.window.invalidate();
            false
        }
        // The selected agent's files (the web's file browser): its folder's entries, Enter into a folder or a file, ⌫ up, q back.
        'o' if !selected.is_empty() => {
            let Some((node, place)) = agora_tui::client::place_of(&s, &selected) else {
                c.notice = say.text(key!("tui-review-nowhere"), &[]);
                return false;
            };
            let title = agora_tui::split::agent_label(&s, &selected);
            c.notice = over_console(say, c, session, None, rx, |session, ask| {
                browse_files(say, session, ask, &node, &place, &title)
            });
            let _ = c.window.invalidate();
            false
        }
        // ADR-0095: the board of the selected agent's project, whole-screen, and "Give to an agent" on a Backlog task. Like the review
        // it redraws when the window is resized and says when a new request arrives meanwhile.
        'b' if !selected.is_empty() => {
            let Some(project) = agora_tui::board::project_of(&s, &selected) else {
                c.notice = say.text(key!("tui-board-no-project"), &[]);
                return false;
            };
            let snapshot = session.with_overflow(&s);
            let writer = local_board_writer(&snapshot, &selected, &project);
            c.notice = over_console(say, c, session, None, rx, |session, ask| {
                board_view(say, session, ask, &project, writer)
            });
            let _ = c.window.invalidate();
            false
        }
        // M8.9 (ADR-0057, ADR-0119): what the selected agent may still start without asking, with a way to take it back.
        'e' if !selected.is_empty() => {
            c.notice = over_console(say, c, session, None, rx, |session, ask| {
                helpers_view(say, session, ask, &selected)
            });
            let _ = c.window.invalidate();
            false
        }
        // ADR-0113: the theme list, whole-screen; what was chosen is used at once and kept for the next run.
        't' => {
            c.notice = over_console(say, c, session, None, rx, |session, ask| {
                theme_view(say, session, ask)
            });
            let _ = c.window.invalidate();
            false
        }
        // ADR-0041: the grant the footer asked for when typing into the agent in front was refused. Only this key opens the question
        // (from the list, Ctrl-] then g): what follows is meant for it. Without such a refusal it does nothing.
        'g' => {
            let Some((node, local)) =
                grant_key_target(c.typing_refused.as_ref(), c.app.active_agent())
            else {
                return false;
            };
            let scope = format!("agent:{local}");
            let asked = over_console(say, c, session, None, rx, |s, ask| {
                ask_grant(say, s, ask, &node, &scope, Site::GrantKey.commands())
            });
            match asked {
                Ok(true) => {
                    c.typing_allowed = Some((format!("{node}/{local}"), session.last_request()));
                    c.typing_refused = None;
                    if c.notice == c.typing_notice {
                        c.notice.clear();
                    }
                    c.notice = say.text(key!("tui-granted"), &[]);
                }
                Ok(false) => {}
                Err(line) => c.notice = line,
            }
            false
        }
        'c' => {
            if let Some(cmd) = c.note.copy.clone() {
                let mut out = std::io::stdout();
                let _ = out.write_all(&agora_tui::clip::osc52(&cmd));
                let _ = out.flush();
                c.notice = say.text(key!("tui-copied"), &[]);
            }
            false
        }
        _ => false,
    }
}

/// ADR-0113 step 3: the theme list, whole-screen, drawn in the theme the keyboard is on, until q or Esc. Enter on a theme uses it and
/// keeps the choice (`tui-theme`); a file that cannot be used says why below the list and is not offered. The folder is read when the
/// list opens. Answers the line the console shows after it.
pub(super) fn theme_view(say: &Say, session: &mut Session, ask: &mut Over<'_>) -> String {
    use agora_tui::theme::{folder, list};
    let text = |id: &str, args: &[(&str, Arg)]| say.text(id, args);
    let entries = folder::entries(&themes_folder());
    let shown_folder = themes_folder_shown();
    let current = ask.c.theme.choice.clone();
    let mut at = entries
        .iter()
        .position(|e| e.choice().as_ref() == Some(&current))
        .unwrap_or(0);
    let mut notice = String::new();
    let mut view = ViewWait::new(say, ask);
    loop {
        let colors = ask.c.colors;
        let banner = view.banner.clone();
        let _ = ask.c.window.draw(|f| {
            list::draw(
                f,
                &list::ListView {
                    entries: &entries,
                    selected: at,
                    current: &current,
                    folder: &shown_folder,
                    notice: &notice,
                    banner: &banner,
                    colors,
                    t: &text,
                },
            );
        });
        let wake = view.wait(say, ask, session);
        if matches!(wake, Wake::Key(_)) {
            notice.clear();
        }
        match wake {
            Wake::Key(b'j') => at = (at + 1).min(entries.len().saturating_sub(1)),
            Wake::Key(b'k') => at = at.saturating_sub(1),
            Wake::Key(b'\r' | b'\n') => {
                let Some(choice) = entries.get(at).and_then(folder::Entry::choice) else {
                    notice = say.text(key!("tui-theme-cannot-use"), &[]);
                    continue;
                };
                let name = entries
                    .get(at)
                    .map(|e| list::entry_label(e, &text))
                    .unwrap_or_default();
                let fell_back = apply_theme(say, ask.c, choice.clone());
                let saved = folder::save_choice(&home().join(folder::CHOICE_FILE), &choice);
                return match (fell_back, saved) {
                    (Some(n), _) => n,
                    (None, Err(e)) => say.text(
                        key!("tui-theme-not-kept"),
                        &[
                            ("name", Arg::Str(name)),
                            ("code", Arg::Str(format!("{:?}", e.kind()))),
                        ],
                    ),
                    (None, Ok(())) => {
                        say.text(key!("tui-theme-chosen"), &[("name", Arg::Str(name))])
                    }
                };
            }
            Wake::Gone | Wake::Key(b'q' | 0x1b | 3) => return String::new(),
            Wake::Key(_) | Wake::Redraw => {}
        }
    }
}

fn browse_files(
    say: &Say,
    session: &mut Session,
    ask: &mut Over<'_>,
    node: &str,
    place: &agora_tui::client::Place,
    title: &str,
) -> String {
    let text = |id: &str, args: &[(&str, Arg)]| say.text(id, args);
    use agora_tui::files;
    let mut path = String::new();
    let mut notice = String::new();
    let mut view = ViewWait::new(say, ask);
    'folder: loop {
        let entries = match session.files_list(node, place, &path) {
            Ok(e) => files::sorted(e),
            Err(code) if !path.is_empty() => {
                notice = say.text(key!("tui-files-failed"), &[("code", Arg::Str(code))]);
                path = files::parent(&path);
                continue;
            }
            Err(code) => return say.text(key!("tui-files-failed"), &[("code", Arg::Str(code))]),
        };
        let mut at = 0usize;
        loop {
            let banner = view.banner.clone();
            let _ = ask.c.window.draw(|f| {
                files::draw_listing(f, title, &path, &entries, at, &notice, &banner, &text);
            });
            let wake = view.wait(say, ask, session);
            if matches!(wake, Wake::Key(_)) {
                notice.clear();
            }
            let count = entries.len();
            match wake {
                Wake::Key(b'j') if count > 0 => at = (at + 1).min(count - 1),
                Wake::Key(b'k') => at = at.saturating_sub(1),
                Wake::Key(b'\r' | b'\n') => {
                    let Some(e) = entries.get(at) else { continue };
                    // A secret file is not asked for (ADR-0080): the reason is said instead.
                    if !files::openable(e) {
                        notice = say.text(key!("tui-files-secret"), &[]);
                        continue;
                    }
                    let target = files::child(&path, &e.name);
                    if e.is_dir {
                        path = target;
                        continue 'folder;
                    }
                    let content = match session.files_read(node, place, &target) {
                        Ok(data) => files::content(&data),
                        Err(code) => {
                            notice = files::read_failure(&code, &text);
                            continue;
                        }
                    };
                    let count = match &content {
                        files::Content::Text(l) => l.len(),
                        files::Content::Binary(_) => 0,
                    };
                    let mut top = 0usize;
                    loop {
                        let room = usize::from(window_area().height.saturating_sub(2)).max(1);
                        top = top.min(count.saturating_sub(room));
                        let banner = view.banner.clone();
                        let _ = ask.c.window.draw(|f| {
                            files::draw_file(f, title, &target, &content, top, &banner, &text);
                        });
                        match view.wait(say, ask, session) {
                            Wake::Key(b'j') => top += 1,
                            Wake::Key(b'k') => top = top.saturating_sub(1),
                            Wake::Key(b' ' | b'f') => top += room,
                            Wake::Key(b'b') => top = top.saturating_sub(room),
                            Wake::Key(b'g') => top = 0,
                            Wake::Key(b'G') => top = count,
                            Wake::Key(0x7f | 0x08 | b'h' | b'q' | 0x1b) => break,
                            Wake::Gone | Wake::Key(3) => return String::new(),
                            Wake::Key(_) | Wake::Redraw => {}
                        }
                    }
                }
                Wake::Key(0x7f | 0x08 | b'h') if !path.is_empty() => {
                    path = files::parent(&path);
                    continue 'folder;
                }
                Wake::Gone | Wake::Key(b'q' | 0x1b | 3) => return String::new(),
                Wake::Key(_) | Wake::Redraw => {}
            }
        }
    }
}

/// ADR-0095: a project's board, whole-screen (Backlog, Doing, Done; the keyboard on a card), until q or Esc. Enter or `g` on a Backlog
/// task gives it to an agent ([`give_task`]); what that came to stays in the footer. The snapshot is the console's: a task given here
/// is shown under Doing at once, other changes when the board is opened again. Answers the line the console shows after it (none).
pub(super) fn board_view(
    say: &Say,
    session: &mut Session,
    ask: &mut Over<'_>,
    project: &str,
    writer: Option<&str>,
) -> String {
    let text = |id: &str, args: &[(&str, Arg)]| say.text(id, args);
    // Tasks given from here: shown under Doing until the hub's next snapshot says where they are.
    let mut options = agora_tui::board::BoardOptions::default();
    let mut given: Vec<(String, String)> = Vec::new();
    let mut at = 0usize;
    // The task the keyboard is on: it stays on it when the board changes (a task just given moves to Doing).
    let mut on: Option<String> = None;
    let mut notice = String::new();
    let mut view = ViewWait::new(say, ask);
    // ADR-0106: a viewer's board is for reading; giving a task is refused to them (and written down) at the hub.
    let watching = ask.c.app.viewer;
    // ADR-0131: tasks this board marked or unmarked for idle agents, shown so until the board is opened again.
    let mut marked: Vec<(String, bool)> = Vec::new();
    // t-10875: the reports chosen for Accept several, each at the revision it had when chosen; `choosing` while the person chooses.
    let mut batch = agora_tui::board::review_batch::Batch::default();
    let mut choosing = false;
    // A new visit can try again after the board comes back.
    let mut creation_unavailable = false;
    loop {
        let Some(mut b) = ask.c.snapshot.as_ref().map(|s| {
            let snapshot = session.with_overflow(s);
            let mut board = agora_tui::board::board_for_writer(
                &snapshot, project, writer, &given, &options, &text,
            );
            board.partial |= session.board_overflow_truncated();
            board.say_flow_waits(&snapshot, &ask.c.quotas, now_ms(), &text);
            use agora_protocol::handshake::{BOARD_EDIT_V1, BOARD_HISTORY_V1};
            board.task_actions = board.actions(
                session.person_role(),
                session.supports(BOARD_EDIT_V1),
                session.supports(BOARD_HISTORY_V1),
            );
            board.task_actions.create &= !creation_unavailable;
            board
        }) else {
            return String::new();
        };
        for col in &mut b.columns {
            for card in &mut col.cards {
                if let Some((_, on)) = marked.iter().find(|(id, _)| *id == card.task_id) {
                    card.pickup = *on && card.column == agora_tui::board::Column::Backlog;
                }
            }
        }
        // Accept several is the owner's, on a board that takes decisions (as a card's own accept on a machine's board).
        b.may_choose = !watching
            && !b.frozen
            && session.person_role() == agora_protocol::v1::PersonRole::Owner;
        if !b.may_choose {
            choosing = false;
            batch.clear();
        }
        batch.drop_gone(&b);
        for col in &mut b.columns {
            for card in &mut col.cards {
                card.chosen = batch.is_chosen(&card.task_id);
            }
        }
        b.choosing = choosing.then_some(batch.len());
        let cards = b.cards();
        at = b.select(on.as_deref(), at);
        on = cards.get(at).map(|(_, card)| card.task_id.clone());
        let banner = view.banner.clone();
        let _ = ask.c.window.draw(|f| {
            agora_tui::board::draw_board(f, &b, at, &notice, &banner, &text, watching);
        });
        let wake = view.wait(say, ask, session);
        if matches!(wake, Wake::Key(_)) {
            notice.clear();
        }
        match wake {
            // t-10875: Space chooses the Review card (and starts choosing), * chooses all shown or none, A accepts what is chosen, Esc
            // or q stops choosing; none of them while the find line (`/`) is typed, which takes every key.
            Wake::Key(key)
                if agora_tui::board::review_batch::takes_key(
                    key,
                    b.may_choose,
                    choosing,
                    options.finding(),
                ) =>
            {
                match key {
                    b' ' => match cards.get(at).copied() {
                        Some((_, card)) if batch.toggle(card) => choosing = true,
                        Some(_) => notice = say.text(key!("tui-batch-review-only"), &[]),
                        None => {}
                    },
                    b'*' if batch.all_chosen(&b) => batch.clear(),
                    b'*' => batch.choose_all(&b),
                    b'A' => {
                        notice = accept_several(say, session, ask, &b, &mut batch);
                        choosing = !batch.is_empty();
                        let _ = ask.c.window.invalidate();
                    }
                    _ => {
                        choosing = false;
                        batch.clear();
                    }
                }
            }
            Wake::Key(key) if options.handle(key, &b) => {}
            Wake::Key(b'j') if !cards.is_empty() => {
                at = (at + 1).min(cards.len() - 1);
                on = None;
            }
            Wake::Key(b'k') => {
                at = at.saturating_sub(1);
                on = None;
            }
            Wake::Key(b'\r' | b'\n' | b'g') if watching => {
                notice = say.text(key!("tui-viewer-watching"), &[]);
            }
            Wake::Key(b'\r' | b'\n' | b'g') if b.frozen => {
                notice = say.text(key!("tui-board-frozen"), &[]);
            }
            Wake::Key(b'\r' | b'\n' | b'g') => match cards.get(at).copied() {
                Some((agora_tui::board::Column::Backlog, _))
                    if b.writer.as_deref().is_some_and(|writer| {
                        !ask.c
                            .snapshot
                            .as_ref()
                            .is_some_and(|s| agora_tui::board::offers_local_give(s, writer))
                    }) =>
                {
                    notice = say.text(key!("tui-board-local-give-unavailable"), &[]);
                }
                Some((agora_tui::board::Column::Backlog, card)) => {
                    notice = give_task(say, session, ask, &mut view, &b, card, &mut given);
                    let _ = ask.c.window.invalidate();
                }
                Some((agora_tui::board::Column::Review, card)) => {
                    notice = review_task(say, session, ask, &b, card);
                    let _ = ask.c.window.invalidate();
                }
                Some(_) => notice = say.text(key!("tui-board-backlog-only"), &[]),
                None => {}
            },
            Wake::Key(b'N') if b.task_actions.create => {
                match super::board_actions::create(say, session, ask, &b) {
                    super::board_actions::Outcome::Changed(line) => return line,
                    super::board_actions::Outcome::Stay(line) => notice = line,
                    super::board_actions::Outcome::Unavailable(line) => {
                        creation_unavailable = true;
                        notice = line;
                    }
                }
                let _ = ask.c.window.invalidate();
            }
            Wake::Key(b'd') if b.task_actions.read => {
                let card = cards.get(at).map(|(_, card)| *card);
                match super::board_actions::details(say, session, ask, &b, card) {
                    super::board_actions::Outcome::Changed(line) => return line,
                    super::board_actions::Outcome::Stay(line)
                    | super::board_actions::Outcome::Unavailable(line) => notice = line,
                }
                let _ = ask.c.window.invalidate();
            }
            // ADR-0125: r reads the report waiting on a Review card (the owner then accepts or returns it there).
            Wake::Key(b'r') => match cards.get(at).copied() {
                Some((column, card))
                    if column == agora_tui::board::Column::Review
                        || (b.writer.is_some() && card.review_revision != 0) =>
                {
                    notice = review_task(say, session, ask, &b, card);
                    let _ = ask.c.window.invalidate();
                }
                Some(_) => notice = say.text(key!("tui-report-only"), &[]),
                None => {}
            },
            Wake::Key(action @ (b'c' | b'f' | b'h')) => {
                let anchor = cards.get(at).and_then(|(_, card)| card.anchor.as_ref());
                notice = match anchor {
                    Some(anchor) => task_anchor_view(say, session, ask, anchor, action),
                    None => say.text(key!("tui-board-anchor-unavailable"), &[]),
                };
                let _ = ask.c.window.invalidate();
            }
            // ADR-0131: m offers a Backlog task to idle agents, or stops offering it (the owner's).
            Wake::Key(b'm') if b.writer.is_none() => match cards.get(at).copied() {
                Some((agora_tui::board::Column::Backlog, card)) => {
                    let on = !card.pickup;
                    notice = match session.command_info(
                        "",
                        WireCommand::TaskPickupEligibleSet(
                            agora_protocol::v1::TaskPickupEligibleSet {
                                project_id: b.project_id.clone(),
                                task_id: card.task_id.clone(),
                                eligible: on,
                            },
                        ),
                        Duration::from_secs(10),
                    ) {
                        Ok(_) => {
                            marked.retain(|(id, _)| *id != card.task_id);
                            marked.push((card.task_id.clone(), on));
                            ask.c.stale = true;
                            say.text(
                                if on {
                                    key!("tui-board-offered-now")
                                } else {
                                    key!("tui-board-unoffered-now")
                                },
                                &[],
                            )
                        }
                        Err(e) => settings_refusal(say, &e),
                    };
                }
                Some(_) => notice = say.text(key!("tui-board-backlog-only"), &[]),
                None => {}
            },
            // M8.9: S opens the board's owner settings (notices and automatic pickup).
            Wake::Key(b'S') if b.writer.is_none() => {
                notice = board_settings(say, session, ask, &b);
                let _ = ask.c.window.invalidate();
            }
            // ADR-0121: u acknowledges the card's unconfirmed handoff delivery, which frees its place in the queue (the owner's).
            Wake::Key(b'u') => match cards
                .get(at)
                .and_then(|(_, card)| card.handoffs.iter().find(|h| h.acknowledgeable()))
            {
                Some(h) => {
                    notice = match session.command_info(
                        "",
                        agora_tui::board::acknowledge_handoff(&h.delivery_id),
                        Duration::from_secs(15),
                    ) {
                        Ok(_) => {
                            ask.c.stale = true;
                            say.text(key!("tui-board-handoff-acknowledged-now"), &[])
                        }
                        Err(e) => agora_tui::board::review_refusal_text(&e, &text),
                    };
                }
                None => notice = say.text(key!("tui-board-handoff-none"), &[]),
            },
            // ADR-0169 decision 7: the owner stops the flow's run of this task (x) or the whole flow (X).
            Wake::Key(action @ (b'x' | b'X')) if b.task_actions.stop_flow => {
                let card = cards.get(at).map(|(_, card)| *card);
                notice = stop_flow(say, session, ask, &mut view, &b, card, action == b'X');
                let _ = ask.c.window.invalidate();
            }
            Wake::Gone | Wake::Key(b'q' | 0x1b | 3) => return String::new(),
            Wake::Key(_) | Wake::Redraw => {}
        }
    }
}

/// ADR-0169 decision 7: stops one task's flow run (`whole` false) or the flow in force, after a question only a fresh `y` answers.
/// Sends `FlowStop` the way the window does, to the board's writer: the machine of a local board, the hub for a shared one. Answers
/// what happened, or nothing when the owner went back.
fn stop_flow(
    say: &Say,
    session: &mut Session,
    ask: &mut Over<'_>,
    view: &mut ViewWait,
    b: &agora_tui::board::Board,
    card: Option<&agora_tui::board::Card>,
    whole: bool,
) -> String {
    use agora_tui::board;
    let (flow, task, lines) = if whole {
        if b.flow_stop_targets.is_empty() {
            return say.text(key!("tui-board-flow-none"), &[]);
        }
        let flow = if b.flow_stop_targets.len() == 1 {
            &b.flow_stop_targets[0]
        } else {
            let mut at = 0usize;
            let text = |id: &str, args: &[(&str, Arg)]| say.text(id, args);
            loop {
                let banner = view.banner.clone();
                let _ = ask.c.window.draw(|f| {
                    board::draw_flow_picker(f, &b.flow_stop_targets, at, &banner, &text);
                });
                match view.wait(say, ask, session) {
                    Wake::Key(b'j') => at = (at + 1).min(b.flow_stop_targets.len() - 1),
                    Wake::Key(b'k') => at = at.saturating_sub(1),
                    Wake::Key(b'\r' | b'\n') => break &b.flow_stop_targets[at],
                    Wake::Redraw => {}
                    Wake::Gone | Wake::Key(b'q' | 0x1b | 3) => return String::new(),
                    Wake::Key(_) => {}
                }
            }
        };
        (
            flow.clone(),
            "",
            [
                say.text(
                    key!("tui-board-flow-stop-all-title"),
                    &[("name", Arg::Str(flow.name.clone()))],
                ),
                String::new(),
                say.text(key!("tui-board-flow-stop-all-body"), &[]),
            ],
        )
    } else {
        let Some(card) = card else {
            return say.text(key!("tui-board-flow-no-run"), &[]);
        };
        let Some(run) = board::stoppable_run(card) else {
            return say.text(key!("tui-board-flow-no-run"), &[]);
        };
        let target = b
            .flow_stop_targets
            .iter()
            .find(|t| t.sha256 == run.flow_sha256)
            .cloned()
            .unwrap_or_else(|| board::FlowStopTarget {
                name: run.name.clone(),
                sha256: run.flow_sha256.clone(),
                spent: false,
            });
        (
            target,
            card.task_id.as_str(),
            [
                say.text(
                    key!("tui-board-flow-stop-run-title"),
                    &[("title", Arg::Str(card.title.clone()))],
                ),
                String::new(),
                say.text(
                    key!("tui-board-flow-stop-run-body"),
                    &[("name", Arg::Str(run.name.clone()))],
                ),
            ],
        )
    };
    let mut lines = lines.to_vec();
    lines.push(String::new());
    lines.push(say.text(key!("tui-board-flow-stop-confirm-keys"), &[]));
    if ask.answer(&lines, Duration::from_secs(60)) != Some(b'y') {
        return String::new();
    }
    let writer = b.writer.as_deref().unwrap_or_default();
    match session.command_info(
        writer,
        board::flow_stop(&b.project_id, &flow.sha256, task),
        Duration::from_secs(15),
    ) {
        Ok(_) => {
            ask.c.stale = true;
            say.text(
                if whole {
                    key!("tui-board-flow-stopped-all")
                } else {
                    key!("tui-board-flow-stopped-run")
                },
                &[],
            )
        }
        Err(e) => board::stop_refusal_text(&e, &flow, whole, &|id: &str, args: &[(&str, Arg)]| {
            say.text(id, args)
        }),
    }
}

fn task_anchor_view(
    say: &Say,
    session: &mut Session,
    ask: &mut Over<'_>,
    anchor: &agora_tui::board::Anchor,
    action: u8,
) -> String {
    let unavailable = || say.text(key!("tui-board-anchor-unavailable"), &[]);
    let Some((node, _)) = anchor
        .wire
        .agent_id
        .split_once('/')
        .filter(|_| anchor.online)
    else {
        return unavailable();
    };
    let Some(context) = &anchor.wire.context else {
        return unavailable();
    };
    let mut view = ViewWait::new(say, ask);
    match action {
        b'c' if context.conversation_id.len() == 16 => {
            use agora_tui::app::{Event, Key};
            let mut reader = super::console_loop::EarlierSession::for_task(
                anchor.wire.agent_id.clone(),
                context.conversation_id.clone(),
            );
            reader.load(session, 0);
            loop {
                let area = window_area();
                ask.show(&reader.lines(say, area));
                let key = match view.wait(say, ask, session) {
                    Wake::Key(b'k') => Key::Up,
                    Wake::Key(b'j') => Key::Down,
                    Wake::Key(b'b') => Key::PageUp,
                    Wake::Key(b' ' | b'f') => Key::PageDown,
                    Wake::Gone | Wake::Key(b'q' | 0x1b | 3) => break,
                    _ => continue,
                };
                reader.scroll(say, session, area, &Event::Key(key));
            }
        }
        b'f' => {
            let Some(place) = &anchor.place else {
                return unavailable();
            };
            return browse_files(say, session, ask, node, place, &anchor.workspace);
        }
        b'h' if !context.head.is_empty() => {
            let Some(place) = &anchor.place else {
                return unavailable();
            };
            let Ok(commits) = session.task_anchor_git_log(node, place, &context.head) else {
                return unavailable();
            };
            if commits.is_empty() {
                return unavailable();
            }
            let lines: Vec<String> = commits
                .into_iter()
                .map(|c| {
                    format!(
                        "{} · {}",
                        agora_tui::render::plain(&c.id.chars().take(8).collect::<String>()),
                        agora_tui::render::plain(&c.subject)
                    )
                })
                .collect();
            let title = say.text(key!("tui-board-anchor-history"), &[]);
            let keys = say.text(key!("tui-chat-archive-keys"), &[]);
            let mut top = 0usize;
            loop {
                let room = usize::from(window_area().height.saturating_sub(8)).max(1);
                top = top.min(lines.len().saturating_sub(room));
                let mut shown = vec![title.clone(), keys.clone()];
                shown.extend(lines.iter().skip(top).take(room).cloned());
                ask.show(&shown);
                match view.wait(say, ask, session) {
                    Wake::Key(b'j') => top += 1,
                    Wake::Key(b'k') => top = top.saturating_sub(1),
                    Wake::Key(b' ' | b'f') => top += room,
                    Wake::Key(b'b') => top = top.saturating_sub(room),
                    Wake::Gone | Wake::Key(b'q' | 0x1b | 3) => break,
                    _ => {}
                }
            }
        }
        _ => return unavailable(),
    }
    String::new()
}

/// ADR-0150: an agent's last reply, whole-screen until q or Esc: its size, what pasting it into a shell does, the text wrapped to the
/// window (no line runs out of sight sideways), and `c` to copy it through the terminal (OSC 52). A reply that holds a control,
/// invisible or direction-changing character is shown with those spelled out and is never copied. Answers the console's next line.
fn last_reply_view(
    say: &Say,
    session: &mut Session,
    ask: &mut Over<'_>,
    (node, local): (&str, &str),
    name: &str,
) -> String {
    let reply = match session.last_reply(node, local) {
        Ok(r) => r,
        Err(code) => {
            return match code.as_str() {
                "agent.no_reply" => say.text(
                    key!("tui-last-reply-none"),
                    &[("agent", Arg::Str(name.to_string()))],
                ),
                "agent.reply_unsupported" => say.text(key!("tui-last-reply-unsupported"), &[]),
                "protocol.capability_missing" => say.text(key!("tui-last-reply-old"), &[]),
                _ => say.text(key!("tui-last-reply-failed"), &[("code", Arg::Str(code))]),
            }
        }
    };
    let (text, longer) = agora_tui::clip::bounded(&reply.text);
    let offered = agora_tui::clip::offerable(text);
    let shown = offered
        .clone()
        .unwrap_or_else(|| agora_core::text::visible(text));
    let mut head = vec![say.text(
        key!("tui-last-reply-title"),
        &[("agent", Arg::Str(name.to_string()))],
    )];
    let (lines, count) = (
        agora_tui::clip::line_count(&shown),
        shown.chars().count() as i64,
    );
    head.push(if lines > 1 {
        say.text(
            key!("tui-last-reply-size"),
            &[
                ("lines", Arg::Num(lines as i64)),
                ("count", Arg::Num(count)),
            ],
        )
    } else {
        say.text(key!("tui-last-reply-length"), &[("count", Arg::Num(count))])
    });
    if offered.is_none() {
        head.push(say.text(key!("tui-last-reply-refused"), &[]));
    } else {
        if lines > 1 {
            head.push(say.text(
                key!("tui-last-reply-lines-warning"),
                &[("lines", Arg::Num(lines as i64))],
            ));
        }
        if shown.ends_with('\n') {
            head.push(say.text(key!("tui-last-reply-ends-with-break"), &[]));
        }
    }
    if reply.cut || longer {
        head.push(say.text(key!("tui-last-reply-cut"), &[]));
    }
    let keys = say.text(
        if offered.is_some() {
            key!("tui-last-reply-keys")
        } else {
            key!("tui-last-reply-keys-refused")
        },
        &[],
    );
    let body: Vec<String> = shown.split('\n').map(agora_tui::render::plain).collect();
    let mut view = ViewWait::new(say, ask);
    let mut top = 0usize;
    loop {
        let mut foot = vec![keys.clone()];
        if !view.banner.is_empty() {
            foot.push(view.banner.clone());
        }
        let (page, settled, room) =
            agora_tui::app::text_page(window_area(), &head, &body, top, &foot);
        top = settled;
        ask.show(&page);
        match view.wait(say, ask, session) {
            Wake::Key(b'j') => top += 1,
            Wake::Key(b'k') => top = top.saturating_sub(1),
            Wake::Key(b' ' | b'f') => top += room,
            Wake::Key(b'b') => top = top.saturating_sub(room),
            Wake::Key(b'c') => {
                if let Some(text) = &offered {
                    let mut out = std::io::stdout();
                    let _ = out.write_all(&agora_tui::clip::osc52(text));
                    let _ = out.flush();
                    return say.text(
                        key!("tui-last-reply-copied"),
                        &[("count", Arg::Num(text.chars().count() as i64))],
                    );
                }
            }
            Wake::Gone | Wake::Key(b'q' | 0x1b | 3) => break,
            _ => {}
        }
    }
    String::new()
}

/// M8.9: the helper permissions of `agent_id` (ADR-0057: its own machine's grants for it; ADR-0119: the standing grants other machines
/// keep for it or the chain it roots), asked of every machine that is connected, in a box; `x` revokes the chosen one at the machine that
/// keeps it (ending access needs no signature), `r` asks again. A machine that does not answer is said, not hidden.
pub(super) fn helpers_view(
    say: &Say,
    session: &mut Session,
    ask: &mut Over<'_>,
    agent_id: &str,
) -> String {
    use agora_protocol::v1::{command_ok, command_request::Command, GrantList, GrantRevoke};
    use agora_tui::{board, grants};
    let text = |id: &str, args: &[(&str, Arg)]| say.text(id, args);
    let Some((node, local)) = agent_id.split_once('/') else {
        return String::new();
    };
    let list = |session: &mut Session, machine: &str, wait: u64| match session.command_info(
        machine,
        Command::GrantList(GrantList {}),
        Duration::from_secs(wait),
    ) {
        Ok(ok) => match ok.result {
            Some(command_ok::Result::GrantList(l)) => Some(l),
            _ => Some(agora_protocol::v1::GrantListResult::default()),
        },
        Err(_) => None,
    };
    let mut notice = String::new();
    let mut at = 0usize;
    loop {
        let Some(s) = ask.c.snapshot.clone() else {
            return notice;
        };
        let agent = s
            .agents
            .iter()
            .find(|a| a.agent_id == agent_id)
            .map_or_else(|| local.to_string(), |a| board::agent_name(&s, a));
        let mut failed = false;
        let mut all = Vec::new();
        match list(session, node, 10) {
            Some(l) => all.extend(grants::local_grants(
                &l,
                node,
                &board::machine_label(&s, node, &text),
                local,
            )),
            None => failed = true,
        }
        // Each other connected machine, with a short time of its own, so one slow machine never holds the list for long.
        for n in s.nodes.iter().filter(|n| n.online && n.node_id != node) {
            match list(session, &n.node_id, 5) {
                Some(l) => all.extend(grants::standing_grants(
                    &l,
                    &n.node_id,
                    &board::machine_label(&s, &n.node_id, &text),
                    node,
                    local,
                )),
                None => failed = true,
            }
        }
        at = at.min(all.len().saturating_sub(1));
        loop {
            let mut lines = grants::lines(&agent, &all, at, failed, &text);
            if !notice.is_empty() {
                lines.insert(1, notice.clone());
            }
            match ask.key(&lines, Duration::from_secs(600)) {
                Some(b'j') if !all.is_empty() => at = (at + 1).min(all.len() - 1),
                Some(b'k') => at = at.saturating_sub(1),
                Some(b'x') if ask.c.app.viewer => {
                    notice = say.text(key!("tui-viewer-watching"), &[])
                }
                Some(b'x') => {
                    let Some(g) = all.get(at) else { continue };
                    notice = match session.command_info(
                        &g.machine,
                        Command::GrantRevoke(GrantRevoke {
                            grant_id: g.grant_id.clone(),
                        }),
                        Duration::from_secs(10),
                    ) {
                        Ok(_) => say.text(key!("tui-helpers-revoked"), &[]),
                        Err(e) => revoke_error(say, &e),
                    };
                    break;
                }
                Some(GRANTS_REFRESH) => {
                    notice.clear();
                    break;
                }
                Some(b'q' | 0x1b | 3) | None => return notice,
                Some(_) => {}
            }
        }
    }
}

/// What a refused board setting comes to: the owner's own, or the code's sentence.
pub(super) fn settings_refusal(say: &Say, e: &ErrorInfo) -> String {
    let text = |id: &str, args: &[(&str, Arg)]| say.text(id, args);
    if e.code == "auth.forbidden" {
        say.text(key!("tui-settings-forbidden"), &[])
    } else {
        agora_tui::board::code_text(e, &text)
    }
}

/// M8.9: a Review-enabled shared board's owner settings, in a box (ADR-0130 Amendments A and B, ADR-0131): Enter or Space on a line
/// changes it, and each change is saved and read back from the hub, as the web board card does. Answers the last thing it came to.
pub(super) fn board_settings(
    say: &Say,
    session: &mut Session,
    ask: &mut Over<'_>,
    b: &agora_tui::board::Board,
) -> String {
    use agora_protocol::v1::{
        command_ok::Result as R, ProjectNoticesSettingsGet, ProjectNoticesSettingsSet,
        TaskPickupSettingsGet, TaskPickupSettingsSet,
    };
    use agora_tui::board_settings as bs;
    let text = |id: &str, args: &[(&str, Arg)]| say.text(id, args);
    let project = b.project_id.clone();
    let read = |session: &mut Session| -> Result<
        (
            agora_protocol::v1::ProjectNoticesSettings,
            agora_protocol::v1::TaskPickupSettings,
        ),
        ErrorInfo,
    > {
        let wait = Duration::from_secs(10);
        let n = session.command_info(
            "",
            WireCommand::ProjectNoticesSettingsGet(ProjectNoticesSettingsGet {
                project_id: project.clone(),
            }),
            wait,
        )?;
        let p = session.command_info(
            "",
            WireCommand::TaskPickupSettingsGet(TaskPickupSettingsGet {
                project_id: project.clone(),
            }),
            wait,
        )?;
        match (n.result, p.result) {
            (Some(R::ProjectNoticesSettings(n)), Some(R::TaskPickupSettings(p))) => Ok((n, p)),
            _ => Err(ErrorInfo {
                code: "protocol.invalid_message".into(),
                ..Default::default()
            }),
        }
    };
    let (mut n, mut p) = match read(session) {
        Ok(x) => x,
        Err(e) => return settings_refusal(say, &e),
    };
    let mut at = 0usize;
    let mut notice = String::new();
    loop {
        let Some(s) = ask.c.snapshot.clone() else {
            return notice;
        };
        let c = bs::choices(&s, &project, Some(&n), Some(&p));
        let items = bs::items(&c);
        at = at.min(items.len().saturating_sub(1));
        let lines = bs::lines(&b.project, &n, &p, &c, at, &notice, &text);
        match ask.key(&lines, Duration::from_secs(600)) {
            Some(b'j') => at = (at + 1).min(items.len().saturating_sub(1)),
            Some(b'k') => at = at.saturating_sub(1),
            Some(b'\r' | b'\n' | b' ') => {
                let Some(item) = items.get(at) else { continue };
                let sent = if let Some(next) = bs::next_notices(&n, &c, item) {
                    session.command_info(
                        "",
                        WireCommand::ProjectNoticesSettingsSet(ProjectNoticesSettingsSet {
                            project_id: project.clone(),
                            dispatcher: next.dispatcher,
                            channel: next.channel,
                        }),
                        Duration::from_secs(10),
                    )
                } else if let Some(next) = bs::next_pickup(&p, item) {
                    session.command_info(
                        "",
                        WireCommand::TaskPickupSettingsSet(TaskPickupSettingsSet {
                            project_id: project.clone(),
                            enabled: next.enabled,
                            node_ids: next.node_ids,
                            agent_kinds: next.agent_kinds,
                        }),
                        Duration::from_secs(10),
                    )
                } else {
                    continue;
                };
                // Read back: what the hub keeps is what is shown, whatever was sent.
                notice = match sent.and_then(|_| read(session)) {
                    Ok((rn, rp)) => {
                        (n, p) = (rn, rp);
                        say.text(key!("tui-settings-saved"), &[])
                    }
                    Err(e) => settings_refusal(say, &e),
                };
            }
            Some(b'q' | 0x1b | 3) | None => return String::new(),
            Some(_) => {}
        }
    }
}

/// ADR-0125: the report waiting on a Review card, read from the hub and shown in a box; the owner accepts it into Done with `a` or
/// returns it for changes with `x`, each a key pressed after the report is on the screen (keys typed before are set aside). The
/// hub answers both to the owner only; anyone else reads the refusal. Answers what happened, or nothing when the user went back.
pub(super) fn review_task(
    say: &Say,
    session: &mut Session,
    ask: &mut Over<'_>,
    b: &agora_tui::board::Board,
    card: &agora_tui::board::Card,
) -> String {
    use agora_tui::board;
    let text = |id: &str, args: &[(&str, Arg)]| say.text(id, args);
    let writer = b.writer.as_deref().unwrap_or_default();
    let report = match read_report(say, session, b, card, card.review_revision) {
        Ok(report) => report,
        Err(line) => return line,
    };
    // Local decisions require the owner's device key and a writable board.
    let local_device = if !writer.is_empty()
        && !b.frozen
        && card.column == board::Column::Review
        && session.person_role() == agora_protocol::v1::PersonRole::Owner
    {
        device()
    } else {
        None
    };
    let decide = card.reviews.is_none()
        && if writer.is_empty() {
            !ask.c.app.viewer
        } else {
            local_device.is_some()
        };
    let waits = card
        .fields
        .as_ref()
        .is_some_and(|f| f.waits_on_review || f.waits);
    // ADR-0125 Amendment E (t-17665): `x` returns at once, with the same presses as before; where the board's keeper takes the words,
    // `X` returns with them. In its field every key is a word; Enter sends, Esc goes back to the report with nothing sent.
    let takes_note = decide
        && ask.c.snapshot.as_ref().is_some_and(|s| {
            board::takes_return_note(
                s,
                writer,
                session.supports(agora_protocol::handshake::BOARD_REVIEW_NOTE_V1),
            )
        });
    let lines = board::review_lines_noted(
        &card.title,
        &report,
        decide.then_some(card),
        waits,
        takes_note,
        &text,
    );
    let Some((accept, note)) = review_choice(say, ask, &lines, decide, takes_note) else {
        return String::new();
    };
    use agora_protocol::v1::{LocalTaskReviewDecide, TaskReviewDecision};
    let local = LocalTaskReviewDecide {
        project_id: b.project_id.clone(),
        task_id: card.task_id.clone(),
        report_revision: card.review_revision,
        decision: if accept {
            TaskReviewDecision::Accept
        } else {
            TaskReviewDecision::Return
        } as i32,
        authorization: None,
        return_note: note.clone(),
    };
    let hub = board::review_decide(&b.project_id, card, accept, &note);
    let response = match decide_report(say, session, ask, b, local_device.as_ref(), local, hub) {
        Decided::Done(response) => response,
        Decided::Declined => return String::new(),
        Decided::Line(line) => return line,
    };
    match response {
        Ok(()) => {
            // The board changed: the console asks for a fresh snapshot once the board is closed.
            ask.c.stale = true;
            say.text(
                if accept {
                    key!("tui-report-accepted")
                } else if board::stoppable_run(card).is_some() {
                    key!("tui-report-returned-flow")
                } else {
                    key!("tui-report-returned")
                },
                &[],
            )
        }
        Err(e) => board::review_refusal_text(&e, &text),
    }
}

/// What the owner chose in a report's box (`lines`): `(true, "")` Accept, `(false, words)` Return, `None` back with nothing decided. `a`
/// and `x` count only where the owner may `decide`, `X` only where the board `takes_note`; Esc in `X`'s field comes back to the report.
pub(super) fn review_choice(
    say: &Say,
    ask: &mut Over<'_>,
    lines: &[String],
    decide: bool,
    takes_note: bool,
) -> Option<(bool, String)> {
    loop {
        match ask.answer(lines, Duration::from_secs(600)) {
            Some(b'a') if decide => return Some((true, String::new())),
            Some(b'x') if decide => return Some((false, String::new())),
            Some(b'X') if decide && takes_note => {
                if let Some(note) = return_note(say, ask) {
                    return Some((false, note));
                }
            }
            Some(b'q' | b'n' | 0x1b | 0x7f | 3) | None => return None,
            Some(_) => {}
        }
    }
}

/// ADR-0125 Amendment E (t-17665): the words of a Return, typed in their own field. `None` on Esc: back to the report, nothing sent. A
/// piece of text with a tab or another control character, or one that would make the words too long, is refused as it came and not put
/// in; what was typed before stays.
pub(super) fn return_note(say: &Say, ask: &mut Over<'_>) -> Option<String> {
    super::board_actions::edit_text_keyed(
        say,
        ask,
        RETURN_NOTE_LABELS,
        agora_protocol::local_review::RETURN_NOTE_MAX_BYTES,
        true,
        (
            agora_tui::board::return_note_problem,
            agora_tui::board::return_note_problem,
        ),
    )
    .map(|note| note.trim().to_string())
}

/// The return words' field: its label and its keys.
pub(super) const RETURN_NOTE_LABELS: (&str, &str) = (
    key!("tui-report-return-note-input"),
    key!("tui-report-return-note-keys"),
);

/// ADR-0125: the report waiting on `card` at `revision`, read from its board's keeper (the hub, or a machine's own board); the line to
/// show when it cannot be read.
fn read_report(
    say: &Say,
    session: &mut Session,
    b: &agora_tui::board::Board,
    card: &agora_tui::board::Card,
    revision: u64,
) -> Result<agora_protocol::v1::TaskReviewReport, String> {
    let text = |id: &str, args: &[(&str, Arg)]| say.text(id, args);
    let writer = b.writer.as_deref().unwrap_or_default();
    let read = if writer.is_empty() {
        WireCommand::TaskReviewRead(agora_protocol::v1::TaskReviewRead {
            project_id: b.project_id.clone(),
            task_id: card.task_id.clone(),
            report_revision: revision,
        })
    } else {
        WireCommand::LocalTaskReviewRead(agora_protocol::v1::LocalTaskReviewRead {
            project_id: b.project_id.clone(),
            task_id: card.task_id.clone(),
            report_revision: revision,
        })
    };
    match session.command_info(writer, read, Duration::from_secs(15)) {
        Ok(ok) => match ok.result {
            Some(agora_protocol::v1::command_ok::Result::TaskReviewReport(r)) => Ok(r),
            _ => Err(say.text(key!("tui-report-read-failed"), &[])),
        },
        Err(e) => Err(agora_tui::board::review_refusal_text(&e, &text)),
    }
}

/// What one decision on a report came to.
enum Decided {
    Done(Result<(), agora_protocol::v1::ErrorInfo>),
    /// The person did not allow the machine's grant question.
    Declined,
    /// Asking the grant question failed: the line to show.
    Line(String),
}

/// ADR-0125: one decision on a report, as a card's own accept or return sends it and Accept several sends it per card (t-10875). On a
/// machine's own board (`device`) the request is signed right before its own send, inside the grant question's retry (a refusal can spend
/// the nonce), and never earlier; on the hub's board `hub` goes to the hub. Both name the revision the caller chose.
fn decide_report(
    say: &Say,
    session: &mut Session,
    ask: &mut Over<'_>,
    b: &agora_tui::board::Board,
    device: Option<&Device>,
    local: agora_protocol::v1::LocalTaskReviewDecide,
    hub: WireCommand,
) -> Decided {
    let writer = b.writer.as_deref().unwrap_or_default();
    let Some(device) = device else {
        return Decided::Done(
            session
                .command_info(writer, hub, Duration::from_secs(15))
                .map(|_| ()),
        );
    };
    let scope = format!("project:{}", b.project_id);
    match with_grant(
        say,
        session,
        ask,
        (writer, &scope, &["board.local_review.decide"]),
        |session| {
            // A refusal can spend the nonce before the grant is issued.
            let request = device
                .sign_local_review(writer, local.clone(), now_ms())
                .ok_or_else(|| "client.sign".to_owned())?;
            session
                .command_info(
                    writer,
                    WireCommand::LocalTaskReviewDecide(request),
                    Duration::from_secs(15),
                )
                .map_err(|error| error.code)
        },
    ) {
        Tried::Done(result) => {
            Decided::Done(
                result
                    .map(|_| ())
                    .map_err(|code| agora_protocol::v1::ErrorInfo {
                        code,
                        ..Default::default()
                    }),
            )
        }
        Tried::Declined => Decided::Declined,
        Tried::Line(line) => Decided::Line(line),
    }
}

/// t-10875: Accept several, as the window's (docs/ux/task-board.md "Accept several"). A question lists the chosen reports and what
/// follows; `r` reads them one by one; only a `y` pressed after it is shown sends. Then each card gets the decision its own accept sends,
/// one at a time, at the revision it had when it was chosen ([`agora_tui::board::review_batch`]). Before each send the card is looked
/// up on the board as the console knows it (`b`, built just before; the snapshot does not move during the run, so this skips only what
/// it already showed): one out of Review or with a newer report is not sent, and the keeper refuses a stale revision in any case. `s`,
/// `q` or Esc stops between cards (the one in flight finishes); a machine's grant question that is not allowed stops the run. What was
/// not accepted stays chosen. Answers the line to show, or nothing when the person went back.
pub(super) fn accept_several(
    say: &Say,
    session: &mut Session,
    ask: &mut Over<'_>,
    b: &agora_tui::board::Board,
    batch: &mut agora_tui::board::review_batch::Batch,
) -> String {
    use agora_tui::board::review_batch::{self as rb, Outcome};
    let text = |id: &str, args: &[(&str, Arg)]| say.text(id, args);
    let list: Vec<rb::Choice> = batch.chosen().to_vec();
    if list.is_empty() {
        return say.text(key!("tui-batch-none"), &[]);
    }
    // A machine's own board takes decisions signed with this console's device key.
    let device = if b.writer.is_some() {
        match device() {
            Some(device) => Some(device),
            None => return say.text(key!("tui-batch-no-key"), &[]),
        }
    } else {
        None
    };
    loop {
        match ask.answer(&rb::confirm_lines(&list, &text), Duration::from_secs(600)) {
            Some(b'y') => break,
            Some(b'r') => read_chosen(say, session, ask, b, &list),
            _ => return String::new(),
        }
    }
    let mut outcomes: Vec<(String, Outcome)> = Vec::new();
    // ADR-0195: a card refused because a task it builds on is not accepted yet is tried again after the others, pass after pass, while
    // a pass accepts something and at most once per chosen card (the window's `acceptInTurn`); its last outcome stands.
    let mut left: Vec<&rb::Choice> = list.iter().collect();
    'passes: for _ in 0..=list.len() {
        let mut blocked = Vec::new();
        let mut accepted = 0usize;
        for choice in left {
            let lines = rb::running_lines(&list, &outcomes, &text);
            ask.show(&lines);
            // A key typed since the run began stops it (read without being set aside: stopping is always safe).
            if matches!(
                ask.answer_more(&lines, Duration::from_millis(1)),
                Some(b's' | b'q' | 0x1b | 3)
            ) {
                break 'passes;
            }
            let outcome = match rb::standing(choice, b) {
                Some(outcome) => outcome,
                None => {
                    let local = rb::local_accept(&b.project_id, choice);
                    let hub = rb::accept(&b.project_id, choice);
                    match decide_report(say, session, ask, b, device.as_ref(), local, hub) {
                        Decided::Done(Ok(())) => Outcome::Accepted,
                        Decided::Done(Err(e)) => Outcome::of_error(&e),
                        Decided::Declined | Decided::Line(_) => Outcome::Grant,
                    }
                }
            };
            if outcome == Outcome::Accepted {
                // The board changed: the console asks for a fresh snapshot.
                ask.c.stale = true;
                accepted += 1;
            }
            if outcome == Outcome::Blocked {
                blocked.push(choice);
            }
            match outcomes.iter_mut().find(|(id, _)| *id == choice.task_id) {
                Some(seen) => seen.1 = outcome,
                None => outcomes.push((choice.task_id.clone(), outcome)),
            }
            if !outcome.goes_on() {
                break 'passes;
            }
        }
        if accepted == 0 || blocked.is_empty() {
            break;
        }
        left = blocked;
    }
    batch.keep_after(&outcomes);
    let result = rb::result_lines(&list, &outcomes, &text);
    let _ = ask.answer(&result, Duration::from_secs(600));
    result[0].clone()
}

/// `r` on Accept several's question: the chosen reports one by one, each at the revision it was chosen at, read only (Space or Enter for
/// the next, q or Esc back to the question).
fn read_chosen(
    say: &Say,
    session: &mut Session,
    ask: &mut Over<'_>,
    b: &agora_tui::board::Board,
    list: &[agora_tui::board::review_batch::Choice],
) {
    let text = |id: &str, args: &[(&str, Arg)]| say.text(id, args);
    for (n, choice) in list.iter().enumerate() {
        let Some((_, card)) = b
            .cards()
            .into_iter()
            .find(|(_, card)| card.task_id == choice.task_id)
        else {
            continue;
        };
        let mut lines = match read_report(say, session, b, card, choice.revision) {
            Ok(report) => {
                agora_tui::board::review_lines(&choice.title, &report, None, false, &text)
            }
            Err(line) => vec![line, String::new()],
        };
        lines.pop();
        lines.push(say.text(
            key!("tui-batch-read-keys"),
            &[
                ("at", Arg::Num(i64::try_from(n + 1).unwrap_or(0))),
                ("total", Arg::Num(i64::try_from(list.len()).unwrap_or(0))),
            ],
        ));
        loop {
            match ask.answer(&lines, Duration::from_secs(600)) {
                Some(b' ' | b'\r' | b'\n') => break,
                Some(b'q' | 0x1b | 3) | None => return,
                Some(_) => {}
            }
        }
    }
}

/// "Give to an agent" for one Backlog task (ADR-0095 decisions 3, 4, 8): a picker of the project's agents that can take it, then a
/// confirmation that only a fresh `g` answers (not Enter, the key that chose the agent, so a held key never gives it; keys typed before
/// it was on the screen, a paste, or several keys at once never answer it), then the command to the agent's machine. A machine that
/// wants a grant first gets the console's one-hour question for that agent. Answers what happened, or nothing when the user went back.
pub(super) fn give_task(
    say: &Say,
    session: &mut Session,
    ask: &mut Over<'_>,
    view: &mut ViewWait,
    b: &agora_tui::board::Board,
    task: &agora_tui::board::Card,
    given: &mut Vec<(String, String)>,
) -> String {
    use agora_tui::board;
    let text = |id: &str, args: &[(&str, Arg)]| say.text(id, args);
    let mut at = 0usize;
    'pick: loop {
        let Some(s) = ask.c.snapshot.clone() else {
            return String::new();
        };
        let configs = session.configs().clone();
        let choices: Vec<(String, String)> =
            board::candidates(&s, &b.project_id, &ask.c.give_lacking)
                .into_iter()
                .filter(|(agent, _)| {
                    b.writer
                        .as_ref()
                        .is_none_or(|writer| &agent.node_id == writer)
                })
                .map(|(a, depth)| {
                    (
                        a.agent_id.clone(),
                        board::choice_line(&s, a, depth, &configs, &text),
                    )
                })
                .collect();
        at = at.min(choices.len().saturating_sub(1));
        let banner = view.banner.clone();
        let _ = ask.c.window.draw(|f| {
            board::draw_picker(f, &task.title, &b.project, &choices, at, "", &banner, &text);
        });
        let agent_id = match view.wait(say, ask, session) {
            Wake::Key(b'j') if !choices.is_empty() => {
                at = (at + 1).min(choices.len() - 1);
                continue;
            }
            Wake::Key(b'k') => {
                at = at.saturating_sub(1);
                continue;
            }
            Wake::Key(b'\r' | b'\n') => match choices.get(at) {
                Some((id, _)) => id.clone(),
                None => continue,
            },
            Wake::Gone | Wake::Key(b'q' | 0x1b | 3 | 0x7f | 0x08) => return String::new(),
            Wake::Key(_) | Wake::Redraw => continue,
        };
        // The confirmation, from the agent as it is now.
        {
            let Some(s) = ask.c.snapshot.clone() else {
                return String::new();
            };
            let Some(a) = s
                .agents
                .iter()
                .find(|a| a.agent_id == agent_id)
                .filter(|a| board::can_take(&s, a, &b.project_id, &ask.c.give_lacking))
            else {
                return board::cannot_take_text(&s, &agent_id, &ask.c.give_lacking, &text);
            };
            // The hub keeps being read while it waits: a report that changes the agent's options or mode redraws it.
            let mut source = GiveConfirm {
                say,
                session: &mut *session,
                s: &s,
                agent: a,
                task: &task.title,
                project: &b.project,
                kept: None,
                stale: false,
            };
            let given = confirm_give(ask, Duration::from_secs(120), &window_area, &mut source);
            let (kept, stale) = (source.kept, source.stale);
            if let Some(new) = kept {
                ask.c.give_lacking.settle(&new);
                ask.c.snapshot = Some(new);
            }
            ask.c.stale |= stale;
            if !given {
                continue 'pick;
            }
        }
        // Checked again at the moment of sending: it may have stopped, been closed or interrupted, or left the project meanwhile.
        let Some(s) = ask.c.snapshot.clone() else {
            return String::new();
        };
        let Some(a) = s
            .agents
            .iter()
            .find(|a| a.agent_id == agent_id)
            .filter(|a| board::can_take(&s, a, &b.project_id, &ask.c.give_lacking))
        else {
            return board::cannot_take_text(&s, &agent_id, &ask.c.give_lacking, &text);
        };
        let name = board::agent_name(&s, a);
        // A local board's card: still only while its writer's link carries it.
        if b.writer
            .as_deref()
            .is_some_and(|writer| !board::offers_local_give(&s, writer))
        {
            return say.text(key!("tui-board-local-give-unavailable"), &[]);
        }
        let (node, request) =
            board::give_request(a, &b.project_id, &task.task_id, b.writer.as_deref());
        let scope = format!(
            "agent:{}",
            agent_id
                .split_once('/')
                .map_or(agent_id.as_str(), |(_, l)| l)
        );
        let mut refusal: Option<ErrorInfo> = None;
        let tried = with_grant(
            say,
            session,
            ask,
            (&node, &scope, Site::BoardGive.commands()),
            |session| {
                session
                    .command_info(&node, request.clone(), Duration::from_secs(15))
                    .map_err(|e| {
                        let code = e.code.clone();
                        refusal = Some(e);
                        code
                    })
            },
        );
        return match tried {
            Tried::Done(Ok(ok)) => {
                given.push((task.task_id.clone(), agent_id.clone()));
                // The board changed: the console asks for a fresh snapshot once the board is closed.
                ask.c.stale = true;
                let result = match &ok.result {
                    Some(agora_protocol::v1::command_ok::Result::TaskDispatch(r)) => Some(r),
                    _ => None,
                };
                board::result_text(result, &name, &text)
            }
            Tried::Done(Err(code)) => {
                let e = refusal.unwrap_or(ErrorInfo {
                    code,
                    ..Default::default()
                });
                if board::lacks_give(&e) {
                    ask.c.give_lacking.note(&s, &node);
                }
                if b.writer.is_some() && e.code == "board.unavailable" {
                    // The machine no longer keeps this board as it was: frozen, moved to the shared board, or gone.
                    say.text(key!("tui-give-refused-local-board"), &[])
                } else {
                    board::refusal_text(&e, &text)
                }
            }
            Tried::Declined => say.text(key!("tui-give-grant-declined"), &[]),
            Tried::Line(l) => l,
        };
    }
}

/// What "Give to an agent"'s confirmation reads while it waits ([`confirm_give`]).
pub(super) trait ConfirmSource {
    /// Reads what the hub said meanwhile: whether the confirmation may read differently now (an agent's config options or mode
    /// changed), or the link is gone.
    fn poll(&mut self) -> Refresh;
    /// The confirmation as it reads now in a window of `area`; `Err` when the window cannot show what must be read before `g`.
    fn lines(&self, area: Area) -> Result<Vec<String>, Vec<String>>;
}

/// What the hub said while the confirmation waited.
#[derive(Debug, PartialEq, Eq)]
pub(super) enum Refresh {
    Same,
    /// Something the confirmation shows may have changed.
    Changed,
    /// The link to the hub is gone.
    Gone,
}

/// The confirmation of a give from the board: the agent as the snapshot shows it and its options and mode as its machine reported
/// them since. A snapshot or a change read while it waits is kept for the console.
pub(super) struct GiveConfirm<'a> {
    pub(super) say: &'a Say,
    pub(super) session: &'a mut Session,
    pub(super) s: &'a Snapshot,
    pub(super) agent: &'a agora_protocol::v1::AgentSnapshot,
    pub(super) task: &'a str,
    pub(super) project: &'a str,
    pub(super) kept: Option<Snapshot>,
    pub(super) stale: bool,
}

impl ConfirmSource for GiveConfirm<'_> {
    fn poll(&mut self) -> Refresh {
        match self.session.next(Duration::ZERO) {
            Update::Snapshot(new) => self.kept = Some(*new),
            Update::Changed => self.stale = true,
            Update::Closed => return Refresh::Gone,
            Update::Quiet => {}
        }
        if self.session.take_configs_changed() {
            Refresh::Changed
        } else {
            Refresh::Same
        }
    }

    fn lines(&self, area: Area) -> Result<Vec<String>, Vec<String>> {
        let text = |id: &str, args: &[(&str, Arg)]| self.say.text(id, args);
        agora_tui::board::confirm_lines(
            self.s,
            self.agent,
            self.session.configs(),
            self.task,
            self.project,
            area,
            &text,
        )
    }
}

/// The answer to "Give to an agent"'s confirmation: true only for a `g` pressed after it is on the screen ([`Asker::answer`]: keys typed
/// before it are set aside, a paste or several keys at once never answer). `n`, Esc, q, ⌫ or no answer in `wait` go back; any other
/// key (Enter repeated by a held key, the key that chose the agent) asks again.
///
/// While it waits it reads the hub ([`ConfirmSource::poll`]) and the window's size (`area`). When the confirmation reads differently
/// (the agent now acts without asking, or no longer does; the window was resized) it is drawn again and only a `g` pressed after that
/// gives the task: a `g` pressed while the old one was shown, even in the same moment the change was read, does not. A window too small
/// for the lines that must be read says so, and `g` gives nothing there.
pub(super) fn confirm_give(
    ask: &mut dyn Asker,
    wait: Duration,
    area: &dyn Fn() -> Area,
    source: &mut dyn ConfirmSource,
) -> bool {
    let start = Instant::now();
    let mut at = area();
    let mut fit = source.lines(at);
    let mut fresh = true;
    loop {
        let left = wait.saturating_sub(start.elapsed());
        if left.is_zero() {
            return false;
        }
        let slice = left.min(CONFIRM_SLICE);
        let shown = match &fit {
            Ok(l) | Err(l) => l.clone(),
        };
        let got = if std::mem::take(&mut fresh) {
            ask.answer(&shown, slice)
        } else {
            ask.answer_more(&shown, slice)
        };
        let changed = match source.poll() {
            Refresh::Gone => return false,
            Refresh::Changed => true,
            Refresh::Same => false,
        };
        let now = area();
        if changed || now != at {
            at = now;
            let new = source.lines(at);
            if new != fit {
                fit = new;
                fresh = true;
                continue;
            }
        }
        match got {
            Some(b'g') if fit.is_ok() => return true,
            Some(b'n' | b'q' | 0x1b | 0x7f) => return false,
            // Any other key (Enter repeated by a held key, the key that chose the agent, g where it cannot be given) asks again.
            Some(_) => fresh = true,
            None => {}
        }
    }
}

/// How often the confirmation looks for a change while it waits.
pub(super) const CONFIRM_SLICE: Duration = Duration::from_millis(200);

/// ADR-0073 "Clean up old machines": the machines not seen for a day, each with when it was last seen, in a box that asks once:
/// y forgets them, r forgets them and refuses them if they connect again, any other key keeps them. Returns the line to show.
pub(super) fn clean_up_old(
    say: &Say,
    session: &mut Session,
    c: &mut Console,
    rx: &mpsc::Receiver<u8>,
) -> String {
    // ADR-0106: forgetting a machine is the owner's; the hub refuses `node.forget` to anyone else and writes it down. A viewer or
    // a member is told only the owner can, with nothing sent (not the viewer's line, which says a member's role is enough; review
    // of #1221). An older hub (role not said) is asked.
    match session.person_role() {
        agora_protocol::v1::PersonRole::Viewer | agora_protocol::v1::PersonRole::Member => {
            return say.text(key!("tui-cleanup-role"), &[]);
        }
        agora_protocol::v1::PersonRole::Owner | agora_protocol::v1::PersonRole::Unspecified => {}
    }
    let now = now_ms();
    let text = |id: &str, args: &[(&str, Arg)]| say.text(id, args);
    let old: Vec<(String, String)> = c
        .snapshot
        .as_ref()
        .map(|s| {
            s.nodes
                .iter()
                .filter(|n| agora_tui::split::is_old(n, now))
                .map(|n| {
                    let name = agora_tui::split::machine_name(n);
                    (
                        n.node_id.clone(),
                        format!(
                            "  {}  {}",
                            plain(name),
                            agora_tui::render::presence_text(n, now, &text)
                        ),
                    )
                })
                .collect()
        })
        .unwrap_or_default();
    if old.is_empty() {
        return say.text(key!("tui-cleanup-none"), &[]);
    }
    let count = [(
        "count",
        Arg::Num(i64::try_from(old.len()).unwrap_or(i64::MAX)),
    )];
    let mut lines = vec![say.text(key!("tui-cleanup-title"), &count), String::new()];
    lines.extend(old.iter().map(|(_, l)| l.clone()));
    lines.push(String::new());
    lines.push(say.text(key!("tui-cleanup-explain"), &[]));
    lines.push(say.text(key!("tui-cleanup-keys"), &[]));
    let answer = over_console(say, c, session, None, rx, |_, ask| {
        ask.key(&lines, Duration::from_secs(120))
    });
    let refuse = match answer {
        Some(b'y') => false,
        Some(b'r') => true,
        _ => return String::new(),
    };
    let mut forgotten = 0i64;
    for (id, _) in &old {
        match session.forget_node(id, refuse) {
            Ok(()) => forgotten += 1,
            Err(e) => {
                return say.text(
                    key!("tui-cleanup-failed"),
                    &[("code", Arg::Str(e.code)), ("count", Arg::Num(forgotten))],
                )
            }
        }
    }
    say.text(key!("tui-cleanup-done"), &[("count", Arg::Num(forgotten))])
}

/// What one key does to a name being typed (ADR-0073 Amendment A): a byte at a time, as the question reads them (a letter outside the
/// ASCII range arrives as its bytes). Enter ends it with what was typed, Esc ends it with nothing, Backspace takes off the last letter
/// whole, and a control byte types nothing. At most 256 bytes are kept; the hub keeps the name to 64 characters and says so.
#[derive(Debug, PartialEq, Eq)]
pub(super) enum NameStep {
    Typing,
    Done(String),
    Cancelled,
}

pub(super) fn name_key(typed: &mut Vec<u8>, k: u8) -> NameStep {
    match k {
        b'\r' | b'\n' => NameStep::Done(String::from_utf8_lossy(typed).trim().to_string()),
        0x1b => NameStep::Cancelled,
        0x7f | 0x08 => {
            while let Some(b) = typed.pop() {
                if b & 0xC0 != 0x80 {
                    break;
                }
            }
            NameStep::Typing
        }
        k if k >= 0x20 && typed.len() < 256 => {
            typed.push(k);
            NameStep::Typing
        }
        _ => NameStep::Typing,
    }
}

/// ADR-0073 Amendment A: the owner names the machine of the selected agent (or the selected machine) in the console, as `agora hub
/// machines rename` and the window do; an empty name clears it. A viewer or a member is told only the owner can, with nothing sent (the
/// hub refuses `node.rename` to anyone else). Says the line to show.
pub(super) fn rename_machine(
    say: &Say,
    session: &mut Session,
    c: &mut Console,
    rx: &mpsc::Receiver<u8>,
) -> String {
    match session.person_role() {
        agora_protocol::v1::PersonRole::Viewer | agora_protocol::v1::PersonRole::Member => {
            return say.text(key!("tui-rename-role"), &[]);
        }
        agora_protocol::v1::PersonRole::Owner | agora_protocol::v1::PersonRole::Unspecified => {}
    }
    // The hub offers the action with `node.rename.v1`; an older one has no such command.
    if !session.supports(agora_protocol::handshake::NODE_RENAME_V1) {
        return say.text(key!("tui-rename-old-hub"), &[]);
    }
    let Some(snapshot) = c.snapshot.clone() else {
        return say.text(key!("tui-rename-nowhere"), &[]);
    };
    let selected = c.selected.clone();
    let node = snapshot
        .agents
        .iter()
        .find(|a| a.agent_id == selected)
        .map(|a| a.node_id.clone())
        .or_else(|| {
            snapshot
                .nodes
                .iter()
                .find(|n| n.node_id == selected)
                .map(|n| n.node_id.clone())
        });
    let Some(machine) = node.and_then(|id| snapshot.nodes.iter().find(|n| n.node_id == id)) else {
        return say.text(key!("tui-rename-nowhere"), &[]);
    };
    let (id, shown) = (
        machine.node_id.clone(),
        agora_tui::split::machine_name(machine).to_string(),
    );
    let name = over_console(say, c, session, None, rx, |_, ask| {
        let mut typed: Vec<u8> = Vec::new();
        loop {
            let lines = vec![
                say.text(
                    key!("tui-rename-title"),
                    &[("machine", Arg::Str(plain(&shown)))],
                ),
                format!("> {}", plain(&String::from_utf8_lossy(&typed))),
                say.text(key!("tui-rename-keys"), &[]),
            ];
            match name_key(&mut typed, ask.text_key(&lines, Duration::from_secs(120))?) {
                NameStep::Typing => {}
                NameStep::Done(name) => return Some(name),
                NameStep::Cancelled => return None,
            }
        }
    });
    let Some(name) = name else {
        return String::new();
    };
    let sent = session.command(
        "",
        agora_protocol::v1::command_request::Command::NodeRename(agora_protocol::v1::NodeRename {
            node_id: id.clone(),
            display_name: name.clone(),
        }),
        Duration::from_secs(15),
    );
    match sent {
        Ok(()) if name.is_empty() => say.text(
            key!("tui-rename-cleared"),
            &[("machine", Arg::Str(plain(&id)))],
        ),
        Ok(()) => say.text(key!("tui-rename-done"), &[("name", Arg::Str(plain(&name)))]),
        Err(code) => say.text(key!("tui-rename-failed"), &[("code", Arg::Str(code))]),
    }
}

/// ADR-0064 decision 3 (t-617): cleans up the workspaces one machine made for agents that ended, as the web window's "Clean up
/// workspaces" does. The owner only (the hub refuses anyone else; a member or viewer is told, nothing sent). The machine is the selected
/// agent's when it answers the clean-up, else the first that does; `m` goes to the next. Its listing and the clean-up are signed by this
/// device (`directory-action-v1` with the operation `workspaces`, then `workspaces-clean-v1` over the exact paths). `y` removes what
/// may go (nothing would be lost), `b` only the build output of those that stay, anything else keeps them. Says the line to show.
pub(super) fn clean_workspaces(
    say: &Say,
    session: &mut Session,
    c: &mut Console,
    rx: &mpsc::Receiver<u8>,
) -> String {
    clean_workspaces_of(say, session, c, rx, false)
}

/// The workspace a closed agent's machine made for it: its machine, folder and branch as the snapshot says them (an `agent/` branch
/// only, as the window's "Remove workspace…"). `None`: the selected agent is running, unknown, or worked in a folder of its own.
pub(super) fn own_workspace(snapshot: &Snapshot, agent: &str) -> Option<(String, String, String)> {
    let a = snapshot
        .agents
        .iter()
        .find(|a| a.agent_id == agent && !a.running)?;
    if a.worktree_id.is_empty() {
        return None;
    }
    let qualified = format!("{}/{}", a.node_id, a.worktree_id);
    let w = snapshot
        .worktrees
        .iter()
        .find(|w| w.worktree_id == a.worktree_id || w.worktree_id == qualified)?;
    (w.branch.starts_with("agent/") && !w.path.is_empty())
        .then(|| (a.node_id.clone(), w.path.clone(), w.branch.clone()))
}

/// t-617: "Remove the selected agent's workspace…": the clean-up of [`clean_workspaces`] narrowed to the one workspace the machine made
/// for the selected closed agent, matched by exact folder and branch in the machine's own listing (anything else is none: two
/// repositories may share a branch name).
pub(super) fn remove_agent_workspace(
    say: &Say,
    session: &mut Session,
    c: &mut Console,
    rx: &mpsc::Receiver<u8>,
) -> String {
    clean_workspaces_of(say, session, c, rx, true)
}

fn clean_workspaces_of(
    say: &Say,
    session: &mut Session,
    c: &mut Console,
    rx: &mpsc::Receiver<u8>,
    own: bool,
) -> String {
    use agora_protocol::v1::command_request::Command as Cmd;
    use agora_tui::workspaces as ws;
    match session.person_role() {
        agora_protocol::v1::PersonRole::Viewer | agora_protocol::v1::PersonRole::Member => {
            return say.text(key!("tui-workspaces-role"), &[]);
        }
        // A hub older than roles says none: asked anyway, and it refuses anyone but its owner itself.
        agora_protocol::v1::PersonRole::Owner | agora_protocol::v1::PersonRole::Unspecified => {}
    }
    let Some(snapshot) = c.snapshot.clone() else {
        return say.text(key!("tui-workspaces-nowhere"), &[]);
    };
    let machines: Vec<&agora_protocol::v1::NodeSnapshot> = snapshot
        .nodes
        .iter()
        .filter(|n| {
            n.online
                && n.capabilities
                    .as_ref()
                    .is_some_and(|c| c.names.iter().any(|x| x == ws::CAPABILITY))
        })
        .collect();
    if machines.is_empty() {
        return say.text(key!("tui-workspaces-nowhere"), &[]);
    }
    let Some(device) = device() else {
        return say.text(
            key!("tui-answer-failed"),
            &[("code", Arg::Str("device".into()))],
        );
    };
    let selected = c.selected.clone();
    let only = if own {
        match own_workspace(&snapshot, &selected) {
            Some(o) if machines.iter().any(|n| n.node_id == o.0) => Some(o),
            _ => return say.text(key!("tui-workspaces-not-made"), &[]),
        }
    } else {
        None
    };
    let mut at = snapshot
        .agents
        .iter()
        .find(|a| a.agent_id == selected)
        .and_then(|a| machines.iter().position(|n| n.node_id == a.node_id))
        .unwrap_or(0);
    let text = |id: &str, args: &[(&str, Arg)]| say.text(id, args);
    let failed = |code: &str| match code {
        "approval.signature_invalid" => None,
        "client.sign" => Some(say.text(
            key!("tui-answer-failed"),
            &[("code", Arg::Str(code.into()))],
        )),
        _ => Some(say.text(ws::error_key(code), &[("code", Arg::Str(code.into()))])),
    };
    const WAIT: Duration = Duration::from_secs(30);
    loop {
        let node = machines[at];
        let name = if node.hostname.is_empty() {
            &node.node_id
        } else {
            &node.hostname
        };
        let Some(auth) = device.authorize(
            &node.node_id,
            "workspaces",
            "",
            "",
            "",
            false,
            false,
            now_ms(),
        ) else {
            return say.text(
                key!("tui-answer-failed"),
                &[("code", Arg::Str("client.sign".into()))],
            );
        };
        let list = match session.command_ok(
            &node.node_id,
            Cmd::WorkspacesList(agora_protocol::v1::WorkspacesList {
                authorization: Some(auth),
            }),
            WAIT,
        ) {
            Ok(ok) => match ok.result {
                Some(agora_protocol::v1::command_ok::Result::WorkspacesList(l)) => l.workspaces,
                _ => return say.text(key!("tui-workspaces-failed-unsupported"), &[]),
            },
            Err(code) => {
                return failed(&code).unwrap_or_else(|| {
                    not_trusted(
                        say,
                        &device,
                        node_binary(&snapshot, &node.node_id).as_deref(),
                        node_os(&snapshot, &node.node_id),
                    )
                })
            }
        };
        let list: Vec<_> = match &only {
            None => list,
            Some((_, path, branch)) => {
                let exact: Vec<_> = list
                    .into_iter()
                    .filter(|w| &w.path == path && &w.branch == branch)
                    .collect();
                if exact.len() != 1 {
                    return say.text(key!("tui-workspaces-not-made"), &[]);
                }
                exact
            }
        };
        let lines = ws::question(name, &list, only.is_none() && machines.len() > 1, &text);
        let answer = over_console(say, c, session, None, rx, |_, ask| {
            ask.key(&lines, Duration::from_secs(120))
        });
        let offer = ws::offer(&list);
        let (paths, build_only) = match answer {
            Some(b'm') if only.is_none() && machines.len() > 1 => {
                at = (at + 1) % machines.len();
                continue;
            }
            Some(b'y') if !offer.goes.is_empty() => (offer.goes, false),
            Some(b'b') if !offer.builds.is_empty() => (offer.builds, true),
            _ => return String::new(),
        };
        let Some(auth) =
            device.authorize_workspaces_clean(&node.node_id, &paths, build_only, now_ms())
        else {
            return say.text(
                key!("tui-answer-failed"),
                &[("code", Arg::Str("client.sign".into()))],
            );
        };
        return match session.command_ok(
            &node.node_id,
            Cmd::WorkspacesClean(agora_protocol::v1::WorkspacesClean {
                paths,
                build_output_only: build_only,
                dry_run: false,
                authorization: Some(auth),
            }),
            Duration::from_secs(120),
        ) {
            Ok(ok) => match ok.result {
                Some(agora_protocol::v1::command_ok::Result::WorkspacesClean(r)) => {
                    ws::done(&r.outcomes, &text)
                }
                _ => say.text(key!("tui-workspaces-failed-unsupported"), &[]),
            },
            Err(code) => failed(&code).unwrap_or_else(|| {
                not_trusted(
                    say,
                    &device,
                    node_binary(&snapshot, &node.node_id).as_deref(),
                    node_os(&snapshot, &node.node_id),
                )
            }),
        };
    }
}

/// Asks which of a machine's installed `kinds` to start (`s`, `f`), up to nine to a page numbered from 1 (fewer when a page of nine
/// would not fit a window of `area`, #1150): one key picks, `n` turns to the next page (after the last, the first again) when there is
/// more than one, and the question says so; any other key, or none in `wait`, cancels, so no kind is ever chosen for the person
/// (#1134). `under_title` goes below the question (the folder `f` starts in). The index into `kinds`, or `None`.
#[allow(clippy::too_many_arguments)]
pub(super) fn pick_kind(
    say: &Say,
    ask: &mut dyn Asker,
    machine: &str,
    under_title: &[String],
    kinds: &[(String, String)],
    missing: Option<&str>,
    area: Area,
    wait: Duration,
) -> Option<usize> {
    // Sized once for the window the question opens in: a window resized meanwhile redraws the box, but keeps the page size, so the
    // numbers already on the screen never change under the person's finger (a smaller window can cut the page again, as before).
    let per = kind_page(say, machine, under_title, kinds, missing, area);
    let pages = kinds.len().div_ceil(per);
    let mut page = 0;
    loop {
        let (menu, shown) = kind_menu(say, machine, under_title, kinds, missing, per, page);
        match ask.key(&menu, wait)? {
            b'n' if pages > 1 => page = (page + 1) % pages,
            k @ b'1'..=b'9' => {
                let i = usize::from(k - b'1');
                return (i < shown).then_some(page * per + i);
            }
            _ => return None,
        }
    }
}

/// How many kinds one page of [`pick_kind`] numbers at most.
pub(super) const KIND_PAGE: usize = 9;

/// How many kinds a page of [`pick_kind`] numbers in a window of `area`: the most, up to [`KIND_PAGE`], for which every page's box
/// shows all of its lines (#1150: before, a page taller than the window was cut at its bottom, the line naming the missing agents
/// first, then the last kinds). One when even that does not fit. Pure.
pub(super) fn kind_page(
    say: &Say,
    machine: &str,
    under_title: &[String],
    kinds: &[(String, String)],
    missing: Option<&str>,
    area: Area,
) -> usize {
    (1..=KIND_PAGE)
        .rev()
        .find(|&per| {
            (0..kinds.len().div_ceil(per).max(1)).all(|page| {
                let (menu, _) = kind_menu(say, machine, under_title, kinds, missing, per, page);
                agora_tui::app::dialog_fits(area, &menu)
            })
        })
        .unwrap_or(1)
}

/// The lines of one page of [`pick_kind`], and how many kinds it numbers. `kinds` come as [`split_kinds`] orders them: the ACP
/// registry's (untested in Agora, ADR-0092) after the hand-made ones, so an "Untested" heading stands before the first of them on a
/// page; it takes no number. Pure: it reads nothing and draws nothing.
pub(super) fn kind_menu(
    say: &Say,
    machine: &str,
    under_title: &[String],
    kinds: &[(String, String)],
    missing: Option<&str>,
    per: usize,
    page: usize,
) -> (Vec<String>, usize) {
    let per = per.clamp(1, KIND_PAGE);
    let pages = kinds.len().div_ceil(per);
    let machine = ("machine", Arg::Str(machine.to_string()));
    let title = if pages > 1 {
        say.text(
            key!("tui-start-pick-page"),
            &[
                machine,
                ("page", Arg::Num(page as i64 + 1)),
                ("pages", Arg::Num(pages as i64)),
            ],
        )
    } else {
        say.text(key!("tui-start-pick"), &[machine])
    };
    let from = (page * per).min(kinds.len());
    let shown = &kinds[from..((page + 1) * per).min(kinds.len())];
    let mut menu = vec![title];
    menu.extend_from_slice(under_title);
    menu.push(String::new());
    let mut marked = false;
    for (i, (kind, name)) in shown.iter().enumerate() {
        if !marked && agora_tui::client::is_registry_kind(kind) {
            marked = true;
            if i > 0 {
                menu.push(String::new());
            }
            menu.push(say.text(key!("tui-start-group-untested"), &[]));
        }
        menu.push(say.text(
            key!("tui-start-item"),
            &[
                ("n", Arg::Num(i as i64 + 1)),
                ("name", Arg::Str(plain(name))),
            ],
        ));
    }
    if let Some(m) = missing {
        menu.push(String::new());
        menu.push(m.to_string());
    }
    (menu, shown.len())
}

/// #1133: whether the machine starts `kind` only on a signed start: an ACP registry kind (`registry-*`) whose program is a package
/// runner (the node's own rule, `agora_node::manifests::needs_signed_start`, seen from what the machine reports).
pub(super) fn needs_signed_start(kind: &str, program: &str) -> bool {
    agora_tui::client::is_registry_kind(kind)
        && agora_adapters::registry_convert::is_package_runner(program)
}

/// A machine's agents split into the ones it can start (numbered in the menu: the hand-made ones, then the ACP registry's, untested
/// in Agora, each in the machine's order, #1134) and one line naming the hand-made ones whose program the machine cannot find in its
/// `PATH`, each with the program it looked for (ADR-0069) when the machine says it. A registry kind that is not installed is left out
/// (the window's Settings → Agents lists them under "Add an agent").
pub(super) fn split_kinds(
    say: &Say,
    all: Vec<agora_tui::client::Kind>,
) -> (Vec<(String, String)>, Option<String>) {
    let groups = agora_tui::client::start_kinds(all);
    // t-5516 step 7: a manifest names the program ("Antigravity"); where two listed kinds share a name, each says how it runs.
    let mut count: std::collections::HashMap<String, usize> = std::collections::HashMap::new();
    for k in groups
        .installed
        .iter()
        .chain(&groups.untested)
        .chain(&groups.missing)
    {
        *count.entry(k.name.clone()).or_default() += 1;
    }
    let named = |k: &agora_tui::client::Kind| -> String {
        if count.get(&k.name).copied().unwrap_or(0) < 2 {
            return k.name.clone();
        }
        // The wire's integration levels 3 (ACP) and 4 (adapter) have a conversation; the rest run in a terminal.
        let runs = if matches!(k.level, 3 | 4) {
            say.text(key!("tui-kind-runs-chat"), &[])
        } else {
            say.text(key!("tui-kind-runs-terminal"), &[])
        };
        say.text(
            key!("tui-kind-named"),
            &[("name", Arg::Str(plain(&k.name))), ("runs", Arg::Str(runs))],
        )
    };
    let installed = groups
        .installed
        .iter()
        .chain(&groups.untested)
        .map(|k| (k.kind.clone(), named(k)))
        .collect();
    let mut missing = Vec::new();
    for k in &groups.missing {
        if k.program.is_empty() {
            missing.push(plain(&named(k)));
        } else {
            missing.push(say.text(
                key!("tui-start-missing-item"),
                &[
                    ("name", Arg::Str(plain(&named(k)))),
                    ("program", Arg::Str(plain(&k.program))),
                ],
            ));
        }
    }
    let line = (!missing.is_empty()).then(|| {
        say.text(
            key!("tui-start-missing"),
            &[("names", Arg::Str(missing.join(", ")))],
        )
    });
    (installed, line)
}

pub(super) fn local_board_writer<'a>(
    snapshot: &agora_protocol::v1::Snapshot,
    selected: &'a str,
    project: &str,
) -> Option<&'a str> {
    selected
        .split_once('/')
        .map(|(node, _)| node)
        .filter(|writer| {
            snapshot.local_review_boards.iter().any(|board| {
                board.node_id == *writer && agora_core::same_project(&board.project_id, project)
            })
        })
}

/// ADR-0196 (t-11453): takes an offer's full address from its machine and opens it here; the footer's line for what happened.
fn open_offered(say: &Say, session: &mut Session, o: &agora_tui::offered::Offered) -> String {
    let address = ("address", Arg::Str(o.address()));
    let take = agora_protocol::v1::command_request::Command::OpenUrlTake(
        agora_protocol::v1::OpenUrlTake {
            agent_id: o.agent_id.clone(),
            offer_id: o.offer_id.clone(),
        },
    );
    let url = match session.command_ok(&o.node, take, Duration::from_secs(10)) {
        Ok(ok) => match ok.result {
            Some(agora_protocol::v1::command_ok::Result::OpenUrlTaken(t)) => t.url,
            _ => String::new(),
        },
        Err(code) if code == "open_url.refused" => {
            return say.text(key!("tui-open-url-gone"), &[address]);
        }
        Err(code) => {
            return say.text(
                key!("tui-open-url-failed"),
                &[address, ("code", Arg::Str(code))],
            );
        }
    };
    match agora_tui::offered::taken(o, &url) {
        Some(url)
            if agora_platform::is_openable_url(&url) && agora_platform::open_url(&url).is_ok() =>
        {
            say.text(key!("tui-open-url-opened"), &[address])
        }
        Some(_) => say.text(key!("tui-open-url-not-opened"), &[address]),
        None => say.text(
            key!("tui-open-url-failed"),
            &[address, ("code", Arg::Str("open_url.refused".into()))],
        ),
    }
}
