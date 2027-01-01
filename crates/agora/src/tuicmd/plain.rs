//! The plain (non-console) views: attaching to a terminal and the line-based chat.

use super::*;

/// Shows an agent's terminal until the user detaches or the program ends. `Err` is the error code when it could not be opened.
/// `Ok(true)` means the link to the hub was lost while watching.
pub(super) fn attach(
    say: &Say,
    session: &mut Session,
    snapshot: &Snapshot,
    agent: &str,
    rx: &mpsc::Receiver<u8>,
) -> Result<bool, String> {
    let (node, local) = agent.split_once('/').unwrap_or(("", agent));
    // The machine's own terminal id; the snapshot's table says which agent has one.
    if !snapshot.terminals.iter().any(|t| t.agent_id == agent) {
        return Err("terminal.not_found".into());
    }
    let terminal = format!("t-{local}");
    let mut stream = session.terminal_open(node, &terminal)?;
    let mut size = agora_platform::terminal_size();
    if let Some((cols, rows)) = size {
        session.terminal_resize(node, &terminal, cols, rows);
    }
    let mut out = std::io::stdout();
    let _ = write!(out, "\x1b[2J\x1b[H");
    let _ = out.flush();
    let mut lost = false;
    // Follows the paste framing of what was forwarded, so a question asked after a paste's opening marker went out reads the rest
    // of that paste as a paste (its `y` answers nothing).
    let mut forwarded = Parser::default();
    // t-832 F2250: the program's control strings (the clipboard, OSC 52; the title; links; DCS, APC, PM, SOS) never reach the person's
    // terminal; text and CSI pass, so it still draws.
    let mut strings = agora_tui::passthrough::StringFilter::new();
    let mut shown = Vec::new();
    'watch: loop {
        match session.terminal_next(stream, Duration::from_millis(50)) {
            TermEvent::Data(b) | TermEvent::Screen(b) => {
                shown.clear();
                strings.feed(&b, &mut shown);
                let _ = out.write_all(&shown);
                let _ = out.flush();
            }
            TermEvent::Exit(_) | TermEvent::Ended => break,
            TermEvent::Lost => {
                lost = true;
                break;
            }
            // Output was dropped while a question waited: the screen is asked for again.
            TermEvent::Behind => {
                session.terminal_close(stream);
                stream = session.terminal_open(node, &terminal)?;
                let _ = write!(out, "\x1b[2J\x1b[H");
                let _ = out.flush();
            }
            TermEvent::Resized(..) | TermEvent::Quiet => {}
        }
        // What was typed was refused until the owner allows it: ask, and show the screen again either way (the typed keys are lost).
        if session
            .take_grant_wanted()
            .iter()
            .any(|r| r.is_for(node, &terminal))
        {
            let scope = format!("agent:{local}");
            let mut plain = Plain::with(rx, std::mem::take(&mut forwarded));
            let _ = ask_grant(
                say,
                session,
                &mut plain,
                node,
                &scope,
                Site::AttachTyping.commands(),
            );
            forwarded = plain.1;
            session.terminal_close(stream);
            stream = session.terminal_open(node, &terminal)?;
            if let Some((cols, rows)) = size {
                session.terminal_resize(node, &terminal, cols, rows);
            }
            let _ = write!(out, "\x1b[2J\x1b[H");
            let _ = out.flush();
        }
        // A window that was resized is told to the machine, so the agent redraws for the new size.
        let now = agora_platform::terminal_size();
        if now != size {
            size = now;
            if let Some((cols, rows)) = now {
                session.terminal_resize(node, &terminal, cols, rows);
            }
        }
        let mut typed = Vec::new();
        while let Ok(k) = rx.try_recv() {
            if k == DETACH {
                break 'watch;
            }
            typed.push(k);
        }
        if !typed.is_empty() {
            track_forwarded(&mut forwarded, &typed);
            session.terminal_input(node, &terminal, &typed);
        }
        // The terminal closed (window gone, SSH lost): stop watching instead of running on unseen.
        if terminal_gone() {
            break;
        }
    }
    session.terminal_close(stream);
    Ok(lost)
}

/// The conversation of an agent that has no terminal, with a line to type the next request on. Ctrl-] leaves it. Same results as
/// [`attach`]. A viewer's (ADR-0106) has no line to type on: what they type is not taken, and the line says why.
pub(super) fn chat(
    say: &Say,
    session: &mut Session,
    agent: &str,
    rx: &mpsc::Receiver<u8>,
    color: bool,
    mut snapshot: Option<agora_protocol::v1::AgentSnapshot>,
) -> Result<bool, String> {
    let (node, local) = agent.split_once('/').unwrap_or(("", agent));
    let stream = session.chat_open(node, local)?;
    let watching = session.person_role() == agora_protocol::v1::PersonRole::Viewer;
    let mut entries: Vec<ChatEntry> = Vec::new();
    let mut typed: Vec<u8> = Vec::new();
    let mut note = String::new();
    let mut lost = false;
    let mut dirty = true;
    // ADR-0058: the line that asked to confirm a mode that does not ask; typing it again switches.
    let mut confirming: Option<String> = None;
    // ADR-0090: the agent's thinking is shown (`/thinking`), and whether its turn was over when last drawn.
    let mut thoughts = false;
    let mut output = false;
    let mut over_drawn: Option<bool> = None;
    'watch: loop {
        match session.chat_next(stream, Duration::from_millis(100)) {
            // ADR-0090: a later version of an entry replaces the one shown (a tool call, a plan, a permission change in place).
            ChatEvent::Lines(lines, replace) => {
                dirty |= agora_tui::chat::merge(&mut entries, lines, replace);
            }
            ChatEvent::Ended => break,
            ChatEvent::Lost => {
                lost = true;
                break;
            }
            ChatEvent::Quiet => {}
        }
        if terminal_gone() {
            break;
        }
        // ADR-0090: a settings report, or the agent's turn starting or ending, is drawn too (this view reads no snapshot of its own:
        // the agent's state comes from the changes since the one it was opened with).
        if session.take_configs_changed() {
            dirty = true;
        }
        let turn_over = plain_turn_over(snapshot.as_ref(), session.agent_state(agent));
        if over_drawn != Some(turn_over) {
            dirty = true;
        }
        while let Ok(k) = rx.try_recv() {
            match chat_key(watching, k) {
                ChatKey::Leave => break 'watch,
                // ADR-0106: a viewer's keys send nothing (the hub would refuse a request or a switch, and write it down).
                ChatKey::Watching => {
                    note = say.text(key!("tui-viewer-watching"), &[]);
                    dirty = true;
                }
                ChatKey::Send => {
                    let line = String::from_utf8_lossy(&typed).trim().to_string();
                    typed.clear();
                    let prior = confirming.take();
                    // ADR-0090: `/stop`, `/thinking`, `/effort` and `/set` first; any other line as before.
                    let options = session
                        .configs()
                        .options
                        .get(agent)
                        .cloned()
                        .unwrap_or_default();
                    let rich = agora_tui::chat::is_rich(&entries, &options);
                    let turn = agora_tui::chat::ask(&line, &options, prior.as_deref(), rich);
                    match turn {
                        agora_tui::chat::Ask::Other => {}
                        agora_tui::chat::Ask::Thinking => {
                            thoughts = !thoughts;
                            note.clear();
                            dirty = true;
                            continue;
                        }
                        agora_tui::chat::Ask::Output => {
                            output = !output;
                            note.clear();
                            dirty = true;
                            continue;
                        }
                        turn => {
                            let (said, done) = turn_command(
                                say,
                                session,
                                &mut Plain::new(rx),
                                (node, local),
                                &turn,
                            );
                            note = said;
                            if done == TurnDone::Confirm {
                                confirming = Some(line);
                            }
                            dirty = true;
                            continue;
                        }
                    }
                    let asked = chat_command(&line, snapshot.as_ref(), prior.as_deref());
                    match asked {
                        ChatCommand::Prompt => {}
                        ChatCommand::Unknown { id, offered } => {
                            note = say.text(
                                key!("tui-option-unknown"),
                                &[("id", Arg::Str(id)), ("ids", Arg::Str(offered.join(", ")))],
                            );
                            dirty = true;
                            continue;
                        }
                        ChatCommand::Confirm { id } => {
                            note = say.text(key!("tui-option-confirm"), &[("id", Arg::Str(id))]);
                            confirming = Some(line);
                            dirty = true;
                            continue;
                        }
                        ChatCommand::Switch { model, id } => {
                            // The same per-agent grant the web client asks for (its `grantFor`): this one switch for this agent.
                            let scope = format!("agent:{local}");
                            let command = if model {
                                "agent.set_model"
                            } else {
                                "agent.set_mode"
                            };
                            note = match with_grant(
                                say,
                                session,
                                &mut Plain::new(rx),
                                (node, &scope, &[command]),
                                |s| s.set_option(node, local, model, &id),
                            ) {
                                Tried::Done(Ok(())) => {
                                    if let Some(a) = snapshot.as_mut() {
                                        agora_tui::render::switched(a, model, &id);
                                    }
                                    say.text(key!("tui-option-switched"), &[])
                                }
                                Tried::Done(Err(code)) if agora_tui::outcome_uncertain(&code) => {
                                    say.text(key!("tui-config-uncertain"), &[])
                                }
                                Tried::Done(Err(code)) => {
                                    say.text(key!("tui-send-failed"), &[("code", Arg::Str(code))])
                                }
                                Tried::Declined => String::new(),
                                Tried::Line(l) => l,
                            };
                            dirty = true;
                            continue;
                        }
                    }
                    if !line.is_empty() {
                        let scope = format!("agent:{local}");
                        note = match with_grant(
                            say,
                            session,
                            &mut Plain::new(rx),
                            (node, &scope, Site::SplitPrompt.commands()),
                            |s| s.prompt(node, local, &line),
                        ) {
                            Tried::Done(Ok(())) | Tried::Declined => String::new(),
                            Tried::Done(Err(code)) => {
                                not_taken(say, &code, false).unwrap_or_else(|| {
                                    if agora_tui::outcome_uncertain(&code) {
                                        return say.text(key!("tui-prompt-uncertain"), &[]);
                                    }
                                    say.text(key!("tui-send-failed"), &[("code", Arg::Str(code))])
                                })
                            }
                            Tried::Line(l) => l,
                        };
                    }
                    dirty = true;
                }
                ChatKey::Back => {
                    // Backspace removes one character, not one byte.
                    while typed.pop().is_some_and(|b| b & 0xC0 == 0x80) {}
                    dirty = true;
                }
                ChatKey::Type(b) => {
                    typed.push(b);
                    dirty = true;
                }
                ChatKey::Nothing => {}
            }
        }
        if dirty {
            dirty = false;
            let size = agora_platform::terminal_size()
                .map_or((80, 24), |(c, r)| (usize::from(c), usize::from(r)));
            let options = session
                .configs()
                .options
                .get(agent)
                .cloned()
                .unwrap_or_default();
            over_drawn = Some(turn_over);
            let view = agora_tui::chat::View {
                thoughts,
                output,
                rich: agora_tui::chat::is_rich(&entries, &options),
                turn_over,
                away: false,
            };
            let lines = plain_chat_lines(
                say,
                &entries,
                local,
                &typed,
                &note,
                snapshot.as_ref(),
                (size, color),
                watching,
                (&options, view),
            );
            let mut out = std::io::stdout();
            let _ = write!(out, "\x1b[H\x1b[2J{}", lines.join("\r\n"));
            let _ = out.flush();
        }
    }
    session.terminal_close(stream);
    Ok(lost)
}

/// Whether the agent's turn is over for the plain list's full-screen chat: its state as the last change said it, else as it was when
/// the conversation was opened ([`agora_tui::chat::turn_over`]: blocked or not known is still in the turn).
pub(super) fn plain_turn_over(
    opened: Option<&agora_protocol::v1::AgentSnapshot>,
    state: Option<i32>,
) -> bool {
    opened.is_some_and(|a| {
        let mut a = a.clone();
        if let Some(s) = state {
            a.state = s;
        }
        agora_tui::chat::turn_over(&a)
    })
}

/// The plain list's full-screen chat as drawn at `size`: what the agent runs with, its conversation, the note and the line being typed.
/// A viewer's (`watching`, ADR-0106) has no line to type on, and the note goes last.
#[allow(clippy::too_many_arguments)]
pub(super) fn plain_chat_lines(
    say: &Say,
    entries: &[ChatEntry],
    local: &str,
    typed: &[u8],
    note: &str,
    snapshot: Option<&agora_protocol::v1::AgentSnapshot>,
    (size, color): ((usize, usize), bool),
    watching: bool,
    (options, view): (
        &[agora_protocol::v1::SessionConfigOption],
        agora_tui::chat::View,
    ),
) -> Vec<String> {
    let text = |id: &str, args: &[(&str, Arg)]| say.text(id, args);
    let mut lines = render_chat_view(
        entries,
        local,
        &String::from_utf8_lossy(typed),
        size,
        color,
        &text,
        watching,
        view,
    );
    if !note.is_empty() {
        // Above the line being typed; a viewer's has none.
        let at = lines.len().saturating_sub(usize::from(!watching));
        lines.insert(at, plain(note));
    }
    // What the agent runs with: as it was when the conversation was opened, and every switch made here since (ADR-0058), with the
    // effort it reports (ADR-0090).
    if let Some(s) = snapshot.and_then(|a| agora_tui::chat::session_line(a, options, &text)) {
        lines.insert(0, plain(&s));
    }
    lines
}

/// What a key typed in the plain list's full-screen chat does.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum ChatKey {
    /// Ctrl-]: back to the list.
    Leave,
    /// ADR-0106: any other key of a viewer's: it only says why nothing is typed or sent.
    Watching,
    /// Enter: sends the line (or switches the mode or model it names).
    Send,
    /// Backspace.
    Back,
    /// A byte of the line being typed.
    Type(u8),
    Nothing,
}

/// The full-screen chat's keys, decided before anything is done: a viewer's (ADR-0106) chat has no line to type on, so only leaving
/// stays theirs; the hub would refuse their request or switch and write the refusal down.
pub(super) fn chat_key(watching: bool, k: u8) -> ChatKey {
    match k {
        DETACH => ChatKey::Leave,
        _ if watching => ChatKey::Watching,
        b'\r' | b'\n' => ChatKey::Send,
        0x7f | 0x08 => ChatKey::Back,
        b if b >= 0x20 => ChatKey::Type(b),
        _ => ChatKey::Nothing,
    }
}
