//! Drawing the console: the conversation, requests, and the chat pane's input and sends.

use super::*;

/// What the open tab says in place of a terminal that is not there, before the machine's own reasons (t-19446).
#[derive(Debug, PartialEq, Eq)]
pub(super) enum PaneNote {
    /// Its agent finished.
    Ended,
    /// A try to reach the hub failed and no snapshot came: nothing can open.
    Unreachable,
}

/// [`PaneNote`] for an agent that `ended`, with no snapshot yet (`no_snapshot`) after a failed try (`unanswered`); `None` leaves it to
/// the machine's away sentence or to "opening".
pub(super) fn pane_note(ended: bool, no_snapshot: bool, unanswered: bool) -> Option<PaneNote> {
    if ended {
        Some(PaneNote::Ended)
    } else if no_snapshot && unanswered {
        Some(PaneNote::Unreachable)
    } else {
        None
    }
}

/// A chat agent's conversation as it fits its pane (`pane`): what it runs with first, then its lines, a note, a request that waits and
/// the line being typed. A viewer's (ADR-0106) has no line to type on, and its request shows without the keys that answer it.
pub(super) fn conversation_lines(say: &Say, c: &Console, p: &ChatPane, pane: Area) -> Vec<String> {
    let text = |id: &str, args: &[(&str, Arg)]| say.text(id, args);
    let f = conversation_frame(say, c, p, pane);
    let watching = f.watching;
    // M3.3: scrolled back as far as the wheel took the tab (`App.scroll`, clamped on a copy).
    let mut lines = agora_tui::render::render_chat_view_back_with(
        &p.entries,
        &f.speaker,
        &String::from_utf8_lossy(&p.typed),
        f.size,
        false,
        &text,
        watching,
        f.view,
        c.app.scroll,
        &p.commands,
    );
    let (head, waiting) = (f.head, f.waiting);
    // What goes above the line being typed; a viewer's chat has none (ADR-0106).
    let input = usize::from(!watching);
    if !p.note.is_empty() {
        let at = lines.len().saturating_sub(input);
        let width = usize::from(pane.width).max(12);
        lines.splice(
            at..at,
            agora_tui::render::wrap_row(&plain(&p.note), width, width),
        );
    }
    // The request goes above the line being typed, which stays in view (the draft is kept while it waits).
    if !waiting.is_empty() {
        let at = lines.len().saturating_sub(input);
        lines.splice(at..at, waiting);
    }
    if let Some(a) = f.away {
        lines.insert(0, a);
    }
    if let Some(h) = head {
        lines.insert(0, h);
    }
    lines
}

/// What the footer says for `notice` in a window `width` columns wide. The sentence about typing that may be lost never opens in a box (it
/// would cover the screen it asks the person to look at), so where the footer would cut it, a shorter one stands (t-13411, F518222).
pub(super) fn footer_notice(say: &Say, notice: &str, width: u16) -> String {
    let cut = agora_tui::app::text_width(notice) > usize::from(width) * 2 / 3;
    if cut && notice == say.text(key!("tui-typing-lost"), &[]) {
        return say.text(key!("tui-typing-lost-short"), &[]);
    }
    notice.to_string()
}

// The screens it draws come from three places (the agent in front, its chat, the other panes of a tiled layout): one argument each.
#[allow(clippy::too_many_arguments)]
pub(super) fn draw_console(
    say: &Say,
    c: &mut Console,
    rows: &[Row],
    preview: Option<&Preview>,
    chat: Option<&ChatPane>,
    tiles: Option<&agora_tui::layout::streams::Streams<Preview>>,
    area: Area,
    dialog: Option<&[String]>,
    session: Option<&Session>,
) {
    let text = |id: &str, args: &[(&str, Arg)]| say.text(id, args);
    // ADR-0068: the screens of the agents on screen in a tiled layout (the one in focus is drawn from `term` below).
    let tile_screens: Vec<_> = tiles
        .into_iter()
        .flat_map(|t| t.iter())
        .map(|(a, p)| (a, p.screen()))
        .chain(preview.map(|p| (p.agent.as_str(), p.screen())))
        .collect();
    let (mut details, start, heading) = c
        .snapshot
        .as_ref()
        .map(|s| inspector_details(c, s, area, &text))
        .map(|d| (d.lines, d.start, d.request_heading))
        .unwrap_or_default();
    // M6.7: the finished mark in words, under the selected agent's name (a check alone says little without colours). Only when the
    // inspector shows no request: a request there is judged in view from the lines `inspector_details` gives, so nothing may push it.
    let shows_request = c.snapshot.as_ref().is_some_and(|s| {
        displayed_request(
            s,
            &c.selected,
            c.app.focus == agora_tui::app::Focus::Terminal,
        )
        .is_some()
    });
    if !shows_request && c.app.finished_unseen.contains(&c.selected) {
        details.insert(
            details.len().min(1),
            say.text(key!("tui-finished-unseen"), &[]),
        );
    }
    // The footer's notice: the last thing done, or the hub's counts (machines, agents, what needs the user).
    let notice = if c.notice.is_empty() {
        c.snapshot.as_ref().map_or_else(String::new, |s| {
            let waiting = needs_you_count(s) + c.pair.shown().len();
            say.text(
                key!("tui-split-status"),
                &[
                    (
                        "online",
                        Arg::Num(s.nodes.iter().filter(|n| n.online).count() as i64),
                    ),
                    ("total", Arg::Num(s.nodes.len() as i64)),
                    (
                        "agents",
                        Arg::Num(s.agents.iter().filter(|a| a.running).count() as i64),
                    ),
                    ("waiting", Arg::Num(waiting as i64)),
                ],
            )
        })
    } else {
        footer_notice(say, &c.notice, area.width)
    };
    let term = preview
        .filter(|p| Some(p.agent.as_str()) == c.app.active_agent())
        .map(Preview::screen);
    // An open tab whose agent has finished says so, instead of "opening".
    let ended = c.app.active_agent().is_some_and(|id| {
        c.snapshot
            .as_ref()
            .is_some_and(|s| s.agents.iter().any(|a| a.agent_id == id && !a.running))
    });
    let ended_text = say.text(key!("tui-state-finished"), &[]);
    // t-10876: one whose machine is away says when its screen will show, instead of "opening" while nothing is asked.
    let away_text = c
        .app
        .active_agent()
        .and_then(|id| agora_tui::split::machine_away(c.snapshot.as_ref()?, id))
        .map(|m| say.text(key!("tui-shown-when-back"), &[("machine", Arg::Str(m))]));
    // t-19446: a try to reach the hub failed and no snapshot came yet: the open tab's terminal cannot open, so say that, not "opening"
    // for ever. While the first try is under way (or connected, before the first snapshot) "opening" is true and stays.
    let unreachable_text = say.text(key!("tui-app-no-screen-unreachable"), &[]);
    let no_screen = match pane_note(ended, c.snapshot.is_none(), c.unanswered) {
        Some(PaneNote::Ended) => Some(ended_text.as_str()),
        Some(PaneNote::Unreachable) => Some(unreachable_text.as_str()),
        None => away_text.as_deref(),
    };
    // M8.9: the panels that read the snapshot (team chat, map, usage, tasks), only those a pane shows.
    let changes: Vec<_> = c
        .changes
        .iter()
        .map(|(a, ch, ..)| (a.clone(), ch.clone()))
        .collect();
    let convos: Vec<_> = c
        .convos
        .iter()
        .map(|cv| (cv.agent.clone(), cv.entries.clone()))
        .collect();
    let listings: Vec<_> = c
        .listings
        .iter()
        .map(|(a, l, ..)| (a.clone(), l.clone()))
        .collect();
    let panels = c.snapshot.as_ref().map(|s| {
        let board_session =
            session.filter(|_| c.app.shows(|d| d == agora_tui::layout::view::Draws::Tasks));
        let snapshot = board_session.map(|session| session.with_overflow(s));
        let mut panels = agora_tui::panels::Panels::of(
            snapshot.as_deref().unwrap_or(s),
            rows,
            agora_tui::panels::Asked {
                quotas: &c.quotas,
                notices: &c.notices,
                changes: &changes,
                conversations: &convos,
                listings: &listings,
                board_overflow_truncated: board_session
                    .is_some_and(Session::board_overflow_truncated),
            },
            &|d| c.app.shows(|x| x == d),
            now_ms(),
            &text,
        );
        panels.message_everyone = session.is_some_and(crate::broadcastcmd::available);
        panels
    });
    // A chat agent's conversation as it fits the pane: what it runs with first, then its lines, a note, and the line being typed.
    let pane = c.app.areas(area).terminal;
    let conversation = chat
        .filter(|p| Some(p.agent.as_str()) == c.app.active_agent())
        .map(|p| conversation_lines(say, c, p, pane));
    let chat_whole = chat
        .filter(|p| Some(p.agent.as_str()) == c.app.active_agent())
        .and_then(|p| {
            let a = waiting_for(c.snapshot.as_ref()?, &p.agent)?;
            chat_shows_whole(say, p, a, pane).then(|| a.approval_id.clone())
        });
    // A notice too long for the footer, whole in a box while it is new.
    let note: Option<Vec<String>> = (c.note.open
        && agora_tui::app::text_width(&notice) > usize::from(area.width) * 2 / 3)
        .then(|| {
            let mut lines = lines_of(&notice);
            lines.push(say.text(
                if c.note.copy.is_some() {
                    key!("tui-note-copy")
                } else {
                    key!("tui-note-close")
                },
                &[],
            ));
            lines
        });
    if note.is_some() {
        c.note.drawn = true;
    }
    // ADR-0113 amendment: the active agent's machine colour, when the client knows two machines or more.
    let frame = c
        .snapshot
        .as_ref()
        .and_then(|s| agora_tui::machine_colour::frame_of(s, c.app.active_agent()?));
    // t-571: the project headings' colours, when the agents work in two projects or more.
    let projects = c
        .snapshot
        .as_ref()
        .map(agora_tui::machine_colour::project_rows)
        .unwrap_or_default();
    // ADR-0161: what the active tab's agent is doing now, for the tab bar's title.
    let activity = c.snapshot.as_ref().and_then(|s| {
        agora_tui::activity::line_of(s, c.app.active_agent()?, usize::from(area.width) / 2, &text)
    });
    // A box over the console hides what is under it: a request stands on the screen from the picture after the box.
    let requests = if dialog.is_some() || note.is_some() {
        Vec::new()
    } else {
        console_requests(c, &details, start.as_ref(), area, chat_whole.as_deref())
    };
    let now = now_ms();
    let mut next = u64::MAX;
    // The original details have already decided what stood in view. Decorate only a fitting heading.
    if dialog.is_none() && note.is_none() && c.app.palette.is_none() {
        if let Some((index, expires)) = heading {
            let inspector = c.app.areas(area).inspector;
            let width = usize::from(inspector.width);
            if width > 0 && index < usize::from(inspector.height) {
                if let Some((time, at)) = agora_tui::split::request_left(expires, now, &text) {
                    let timed = format!("{} · {time}", details[index]);
                    if agora_tui::app::text_width(&timed) <= width {
                        details[index] = timed;
                        next = at;
                    }
                }
            }
        }
    }
    let snapshot = c.snapshot.as_ref();
    let expiry = c.box_expiry;
    let (app, colors) = (&c.app, c.colors);
    let drawn = c.window.draw(|f| {
        // A live console frame has its session. A box can only borrow the previous picture.
        let paused = session.is_none() && dialog.is_some() && !tile_screens.is_empty();
        let marker = dialog
            .filter(|_| paused && area == f.area())
            .and_then(|lines| agora_tui::app::PausedView::for_box(area, lines, &text));
        let show = !paused || marker.is_some();
        next = next.min(app.draw_timed(
            f,
            &AppScreen {
                rows,
                terminal: if show { term } else { None },
                details: &details,
                notice: &notice,
                no_screen,
                panels: panels.as_ref(),
                conversation: conversation.as_deref(),
                dialog,
                note: note.as_deref(),
                tiles: if show { &tile_screens } else { &[] },
                frame,
                projects: Some(&projects),
                activity: activity.as_deref(),
                colors,
                t: &text,
            },
            snapshot,
            now,
            expiry,
        ));
        if let Some(marker) = marker {
            marker.paint(f);
        }
    });
    c.request_tick = if drawn.is_ok() { next } else { u64::MAX };
    let requests = if drawn.is_ok() { requests } else { Vec::new() };
    if drawn.is_ok() && (dialog.is_some() || note.is_some()) {
        c.drawn_requests.cover();
    } else if c.app.palette.is_some() {
        c.drawn_requests.show_covered(requests, Instant::now());
    } else {
        c.drawn_requests.show(requests, Instant::now());
    }
    // The footer with the question about an address is on screen now: a second Ctrl+click may open it.
    if drawn.is_ok() && !c.notice.is_empty() {
        c.links.drawn();
    }
}

/// How many things need the user: each agent that waits (blocked, or with a request) once, however many ways it waits, and each
/// request that belongs to no agent.
pub(super) fn needs_you_count(s: &Snapshot) -> usize {
    let mut agents: std::collections::HashSet<&str> = s
        .agents
        .iter()
        .filter(|a| {
            a.running
                && a.state == agora_protocol::v1::AgentState::Blocked as i32
                // An agent of an offline machine is not known to wait now (its row says the machine is offline).
                && !s.nodes.iter().any(|n| n.node_id == a.node_id && !n.online)
        })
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

/// The request of `agent` that waits for an answer, if one does (only its own, never another agent's).
pub(super) fn waiting_for<'a>(
    s: &'a Snapshot,
    agent: &str,
) -> Option<&'a agora_protocol::v1::ApprovalSnapshot> {
    s.approvals.iter().find(|a| a.agent_id == agent)
}

/// The block a chat agent's request takes in place of its input line: what it asks (at most four rows), ADR-0101's always lines (the
/// agent's own words and what "always" means) and the keys that answer. The flag says whether the request's own text is there whole.
/// `watching` (a viewer's window, ADR-0106): the request without the keys that answer it (the hub would refuse the answer).
pub(super) fn chat_request_block(
    say: &Say,
    a: &agora_protocol::v1::ApprovalSnapshot,
    width: usize,
    watching: bool,
) -> (Vec<String>, bool) {
    let text = |id: &str, args: &[(&str, Arg)]| say.text(id, args);
    let width = width.max(12);
    let what = plain(format!("{} {}", a.action, a.detail).trim());
    // Never displace the original in the four-row preview. A clipped summary also requires the full box.
    let mut rows = agora_tui::render::wrap_row(&what, width, width);
    for line in agora_tui::render::permission_lines(a, &text) {
        rows.extend(agora_tui::render::wrap_row(&line, width, width));
    }
    let whole = rows.len() <= CHAT_REQUEST_ROWS;
    let mut block = vec![say.text(key!("tui-attention"), &[])];
    block.extend(rows.into_iter().take(CHAT_REQUEST_ROWS));
    for l in agora_tui::render::always_lines(a, &text) {
        block.extend(agora_tui::render::wrap_row(&l, width, width));
    }
    if watching {
        return (block, whole);
    }
    block.extend(agora_tui::render::wrap_row(
        &say.text(
            agora_tui::client::answer_hint(
                a,
                key!("tui-chat-answer"),
                key!("tui-chat-answer-always"),
                key!("tui-chat-answer-always-only"),
            ),
            &[],
        ),
        width,
        width,
    ));
    (block, whole)
}

/// The most rows a chat agent's request takes of its pane; a longer one is read in the box.
pub(super) const CHAT_REQUEST_ROWS: usize = 4;

/// Whether a chat pane of `width` x `height` shows `a`'s block whole (Codex's re-review of ADR-0101 part B): the request's text uncut
/// and every line of the block on screen, under the pane's head line (`head`) and note (`note`) and above at least the input line and
/// one conversation row (the conversation keeps two rows; more lines than the pane are cut at its bottom). Only then is the request in
/// view there; otherwise its answer is taken in the box, which shows it all.
pub(super) fn chat_shows_request(
    say: &Say,
    a: &agora_protocol::v1::ApprovalSnapshot,
    (width, height): (u16, u16),
    head: bool,
    note_rows: usize,
) -> bool {
    let (block, whole) = chat_request_block(say, a, usize::from(width), false);
    whole
        && usize::from(head) + note_rows + block.len() + 2 <= usize::from(height)
        && block.iter().all(|line| {
            !line.contains('\n') && agora_tui::app::text_width(line) <= usize::from(width)
        })
}

/// [`chat_shows_request`] for the conversation `p` in its pane as it is now.
pub(super) fn chat_shows_whole(
    say: &Say,
    p: &ChatPane,
    a: &agora_protocol::v1::ApprovalSnapshot,
    pane: Area,
) -> bool {
    let head = p
        .snapshot
        .as_ref()
        .and_then(|x| agora_tui::chat::session_line(x, &p.options, &|id, args| say.text(id, args)))
        .is_some();
    let width = usize::from(pane.width).max(12);
    let note_rows = if p.note.is_empty() {
        0
    } else {
        agora_tui::render::wrap_row(&plain(&p.note), width, width).len()
    };
    chat_shows_request(say, a, (pane.width, pane.height), head, note_rows)
}

/// What [`conversation_lines`] fits a conversation with: the line of what it runs with, a request that waits, who speaks, the size
/// left for the conversation, how it reads, and whether the window only watches.
struct ConversationFrame {
    head: Option<String>,
    /// t-10876: the line that stands for a conversation not read yet while its machine is away ("Shown when lap is back").
    away: Option<String>,
    waiting: Vec<String>,
    speaker: String,
    size: (usize, usize),
    view: agora_tui::chat::View,
    watching: bool,
}

fn conversation_frame(say: &Say, c: &Console, p: &ChatPane, pane: Area) -> ConversationFrame {
    let text = |id: &str, args: &[(&str, Arg)]| say.text(id, args);
    let local = p.agent.split_once('/').map_or(p.agent.as_str(), |(_, l)| l);
    let head = p
        .snapshot
        .as_ref()
        .and_then(|a| agora_tui::chat::session_line(a, &p.options, &text))
        .map(|l| plain(&l));
    // t-10876: an agent whose machine is away waits for it; a conversation not read yet says when it will show.
    let machine = c
        .snapshot
        .as_ref()
        .and_then(|s| agora_tui::split::machine_away(s, &p.agent));
    let away = machine.as_ref().filter(|_| p.entries.is_empty()).map(|m| {
        say.text(
            key!("tui-shown-when-back"),
            &[("machine", Arg::Str(m.clone()))],
        )
    });
    let room = usize::from(pane.height).saturating_sub(
        usize::from(head.is_some()) + usize::from(!p.note.is_empty()) + usize::from(away.is_some()),
    );
    // A request of this agent that waits takes the input line's place: what it asks, and the keys that answer it.
    let watching = c.app.viewer;
    let waiting: Vec<String> = c
        .snapshot
        .as_ref()
        .and_then(|s| waiting_for(s, &p.agent))
        .map(|a| chat_request_block(say, a, usize::from(pane.width), watching).0)
        .unwrap_or_default();
    let room = room.saturating_sub(waiting.len());
    // The agent speaks under its name (as in the tree), not its id.
    let speaker = p.snapshot.as_ref().map_or_else(
        || local.to_string(),
        |a| agora_tui::split::agent_name(&a.agent_id, &a.kind),
    );
    // ADR-0090: the agent's live state says whether its turn is over (a call still running then is shown stopped); blocked on a
    // request, or in a state not known, it is not (the web window reads it the same way).
    let turn_over = c.snapshot.as_ref().is_some_and(|s| {
        s.agents
            .iter()
            .any(|a| a.agent_id == p.agent && agora_tui::chat::turn_over(a))
    });
    ConversationFrame {
        head,
        away,
        waiting,
        speaker,
        size: (usize::from(pane.width), room.max(2)),
        view: agora_tui::chat::View {
            thoughts: p.thoughts,
            output: p.output,
            rich: agora_tui::chat::is_rich(&p.entries, &p.options),
            turn_over,
            away: machine.is_some(),
        },
        watching,
    }
}

/// M3.3: how far back the conversation in `pane` can be scrolled: at this, the reader is at the top of what is held.
pub(super) fn conversation_max_back(say: &Say, c: &Console, p: &ChatPane, pane: Area) -> usize {
    let text = |id: &str, args: &[(&str, Arg)]| say.text(id, args);
    let f = conversation_frame(say, c, p, pane);
    agora_tui::render::chat_max_back_with(
        &p.entries,
        &f.speaker,
        &String::from_utf8_lossy(&p.typed),
        f.size,
        &text,
        f.watching,
        f.view,
        &p.commands,
    )
}

/// A chat agent's conversation shown in the console's pane (ADR-0063): its stream, what came, and the line being typed.
pub(super) struct ChatPane {
    pub(super) agent: String,
    /// The conversation's stream; 0 while it is not open (t-10876: its machine is away, or its stream ended while the agent runs).
    pub(super) stream: u32,
    pub(super) entries: Vec<ChatEntry>,
    pub(super) typed: Vec<u8>,
    pub(super) note: String,
    /// ADR-0058: the line that asked to confirm a mode that does not ask; typing it again switches.
    pub(super) confirming: Option<String>,
    /// What it runs with, as opened and as switched here.
    pub(super) snapshot: Option<agora_protocol::v1::AgentSnapshot>,
    /// ADR-0090: the settings the agent reported last (and switched here since), and whether its thinking is shown.
    pub(super) options: Vec<agora_protocol::v1::SessionConfigOption>,
    /// ADR-0090: the commands the agent offers (`AgentCommands`), for the `/` rows under the line being typed.
    pub(super) commands: Vec<agora_protocol::v1::AgentCommand>,
    pub(super) thoughts: bool,
    /// ADR-0090 TUI slice 4: every row of a tool call's output is shown (`/output`), not its first rows.
    pub(super) output: bool,
    /// M3.3: the pages read from the machine before what the live conversation holds.
    pub(super) older: agora_tui::chat::Older,
}

/// The conversation follows the active tab: opened when a chat agent's tab comes to the front, closed when another does. An agent
/// whose conversation could not be opened is not tried again until another tab has been in front.
///
/// t-10876: while the agent's machine is away nothing is asked of it (the hub would only answer `node.offline`): the tab keeps a pane
/// that is not open (stream 0), with the lines it already read and the line being typed, and its hint says it waits for the machine.
/// A pane whose stream ended while its agent runs stays the same way; either is opened by itself once the machine is back, and reads
/// the conversation afresh. Answers whether a stream was opened.
pub(super) fn follow_chat(
    session: &mut Session,
    s: &Snapshot,
    active: Option<&str>,
    chat: &mut Option<ChatPane>,
    failed: &mut Option<(String, Instant)>,
    drafts: &std::collections::HashMap<String, Vec<u8>>,
) -> Result<bool, String> {
    let wanted = active.filter(|id| {
        s.agents.iter().any(|a| a.agent_id == *id && a.running)
            && !s.terminals.iter().any(|t| t.agent_id == *id)
    });
    let same = chat.as_ref().map(|p| p.agent.as_str()) == wanted;
    if same && chat.as_ref().is_some_and(|p| p.stream != 0) {
        return Ok(false);
    }
    if !same {
        if let Some(p) = chat.take() {
            if p.stream != 0 {
                session.terminal_close(p.stream);
            }
        }
    }
    let Some(id) = wanted else {
        *failed = None;
        return Ok(false);
    };
    if agora_tui::split::machine_away(s, id).is_some() {
        if chat.is_none() {
            *chat = Some(new_pane(session, s, id, drafts));
        }
        return Ok(false);
    }
    if failed
        .as_ref()
        .is_some_and(|(f, at)| f == id && at.elapsed() < RETRY_OPEN)
    {
        return Ok(false);
    }
    let (node, local) = id.split_once('/').unwrap_or(("", id));
    match session.chat_open(node, local) {
        Ok(stream) => {
            // What a waiting pane held is read again from the machine (the live conversation first, earlier pages on the wheel).
            let p = chat.get_or_insert_with(|| new_pane(session, s, id, drafts));
            p.stream = stream;
            p.entries.clear();
            p.older = agora_tui::chat::Older::default();
            p.note.clear();
            *failed = None;
            Ok(true)
        }
        // The machine left before the hub's snapshot said so: the pane waits as for an away machine, nothing to report.
        Err(code) if code == "node.offline" => {
            if chat.is_none() {
                *chat = Some(new_pane(session, s, id, drafts));
            }
            *failed = Some((id.to_string(), Instant::now()));
            Ok(false)
        }
        Err(code) => {
            *failed = Some((id.to_string(), Instant::now()));
            Err(code)
        }
    }
}

/// A chat pane for `id` that is not open yet (stream 0): what the agent runs with, its settings and commands as last reported, and the
/// line typed for it before.
fn new_pane(
    session: &Session,
    s: &Snapshot,
    id: &str,
    drafts: &std::collections::HashMap<String, Vec<u8>>,
) -> ChatPane {
    ChatPane {
        agent: id.to_string(),
        stream: 0,
        entries: Vec::new(),
        typed: drafts.get(id).cloned().unwrap_or_default(),
        note: String::new(),
        confirming: None,
        snapshot: s.agents.iter().find(|a| a.agent_id == id).cloned(),
        options: session
            .configs()
            .options
            .get(id)
            .cloned()
            .unwrap_or_default(),
        commands: session
            .configs()
            .commands
            .get(id)
            .cloned()
            .unwrap_or_default(),
        thoughts: false,
        output: false,
        older: agora_tui::chat::Older::default(),
    }
}

/// One key (or a paste) typed into a chat agent's tab: text goes to the line, Backspace takes a character back, Enter sends it (or
/// switches the mode or model it names, as the full-screen chat did). Keys that are escape sequences (arrows) are ignored.
pub(super) fn chat_input(
    say: &Say,
    session: &mut Session,
    rx: &mpsc::Receiver<u8>,
    c: &mut Console,
    pane: &mut ChatPane,
    bytes: &[u8],
) {
    if bytes.first() == Some(&0x1b) {
        return;
    }
    // ADR-0106: a viewer's chat tab has no line to type on; nothing typed is kept or sent (the hub would refuse a request, a mode or a
    // model switch, and write the refusal down). The footer says why, as for the list's keys.
    if c.app.viewer {
        c.notice = say.text(key!("tui-viewer-watching"), &[]);
        return;
    }
    // A paste is one chunk of several bytes: its line breaks are spaces, it is sent with Enter like typed text.
    let paste = bytes.len() > 1 && std::str::from_utf8(bytes).is_ok_and(|t| t.chars().count() > 1);
    // ADR-0090: Tab on a `/word` line puts the first matching command of the agent in the line, `/name `, and sends nothing; with no
    // match (or in a paste, whose tabs were never kept) it is as it was: ignored.
    if bytes == b"\t" {
        if let Some(line) =
            agora_tui::chat::complete_slash(&pane.commands, &String::from_utf8_lossy(&pane.typed))
        {
            pane.typed = line.into_bytes();
        }
        return;
    }
    let away = c
        .snapshot
        .as_ref()
        .and_then(|s| agora_tui::split::machine_away(s, &pane.agent));
    for &b in bytes {
        match b {
            b'\r' | b'\n' if paste => pane.typed.push(b' '),
            // t-10876: the agent's machine is away: nothing goes out (the hub would refuse it); the line stays for when it is back.
            b'\r' | b'\n' if away.is_some() => {
                pane.note = say.text(
                    key!("tui-chat-away-kept"),
                    &[("machine", Arg::Str(away.clone().unwrap_or_default()))],
                );
            }
            // A request of this agent waits: the draft stays until it is answered (Alt+Y / Alt+N), so no message goes out with a
            // permission pending. Stop turn and showing the thinking still work then (ADR-0090: a turn that waits for an answer is the
            // one a person most wants to stop; the node withdraws its requests).
            b'\r' | b'\n'
                if c.snapshot
                    .as_ref()
                    .and_then(|s| waiting_for(s, &pane.agent))
                    .is_some()
                    && !passes_a_request(pane) =>
            {
                pane.note = say.text(key!("tui-chat-answer-first"), &[]);
            }
            b'\r' | b'\n' => chat_send(say, session, rx, c, pane),
            0x7f | 0x08 => {
                // Backspace removes one character, not one byte.
                while pane.typed.pop().is_some_and(|b| b & 0xC0 == 0x80) {}
            }
            b if b >= 0x20 => pane.typed.push(b),
            _ => {}
        }
    }
}

/// ADR-0090: the agent's settings as its last report says them, put in `pane`. Called only when a report came
/// (`Session::take_configs_changed`), so a switch made here (`chat::switched`) shows until the agent's own report replaces it.
pub(super) fn take_report(pane: &mut ChatPane, configs: &agora_tui::client::Configs) {
    pane.options = configs
        .options
        .get(&pane.agent)
        .cloned()
        .unwrap_or_default();
    pane.commands = configs
        .commands
        .get(&pane.agent)
        .cloned()
        .unwrap_or_default();
}

/// Whether the line typed in `pane` is Stop turn or showing the thinking, which go through while the agent's request waits.
pub(super) fn passes_a_request(pane: &ChatPane) -> bool {
    let line = String::from_utf8_lossy(&pane.typed);
    matches!(
        agora_tui::chat::ask(
            &line,
            &pane.options,
            pane.confirming.as_deref(),
            agora_tui::chat::is_rich(&pane.entries, &pane.options),
        ),
        agora_tui::chat::Ask::Stop { .. }
            | agora_tui::chat::Ask::Thinking
            | agora_tui::chat::Ask::Output
    )
}

/// Grants a cancel or a setting asks for: one command each, for this agent (#810).
pub(super) const CANCEL_TURN: [&str; 1] = ["agent.cancel_turn"];
pub(super) const SET_CONFIG: [&str; 1] = ["agent.set_config"];

/// What [`turn_command`] did, besides its note.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum TurnDone {
    Nothing,
    /// The line asked to be confirmed: typed again, it is sent.
    Confirm,
    /// The machine took the setting.
    Set,
}

/// ADR-0090 step 7: does what `/stop`, `/stop all`, `/effort` or `/set` asked ([`agora_tui::chat::ask`]) for the agent `local` on
/// `node`, with the same per-agent grant the web asks for when the machine wants one. Answers the note to show and what was done.
/// A viewer's session sends nothing (`Session` refuses it).
pub(super) fn turn_command(
    say: &Say,
    session: &mut Session,
    ask: &mut dyn Asker,
    (node, local): (&str, &str),
    turn: &agora_tui::chat::Ask,
) -> (String, TurnDone) {
    use agora_tui::chat::{self, Ask, ConfigAsk};
    let text = |id: &str, args: &[(&str, Arg)]| say.text(id, args);
    let scope = format!("agent:{local}");
    match turn {
        Ask::Stop { drop_queue } => {
            let said = match with_grant(say, session, ask, (node, &scope, &CANCEL_TURN), |s| {
                s.cancel_turn(node, local, *drop_queue)
            }) {
                Tried::Done(r) => chat::stop_answer(
                    r.as_ref().map(|_| ()).map_err(String::as_str),
                    *drop_queue,
                    &text,
                ),
                Tried::Declined => String::new(),
                Tried::Line(l) => l,
            };
            (said, TurnDone::Nothing)
        }
        Ask::Config(ConfigAsk::Set {
            config_id, value, ..
        }) => {
            match with_grant(say, session, ask, (node, &scope, &SET_CONFIG), |s| {
                s.set_config(node, local, config_id, value)
                    .map_err(|e| e.code)
            }) {
                Tried::Done(Ok(())) => (chat::config_answer(Ok(()), &text), TurnDone::Set),
                Tried::Done(Err(code)) => (
                    chat::config_answer(
                        Err(&ErrorInfo {
                            code,
                            ..Default::default()
                        }),
                        &text,
                    ),
                    TurnDone::Nothing,
                ),
                Tried::Declined => (String::new(), TurnDone::Nothing),
                Tried::Line(l) => (l, TurnDone::Nothing),
            }
        }
        Ask::Config(other) => (
            chat::config_note(other, &text),
            if matches!(other, ConfigAsk::Confirm { .. }) {
                TurnDone::Confirm
            } else {
                TurnDone::Nothing
            },
        ),
        Ask::Thinking | Ask::Output | Ask::Other => (String::new(), TurnDone::Nothing),
    }
}

pub(super) fn chat_send(
    say: &Say,
    session: &mut Session,
    rx: &mpsc::Receiver<u8>,
    c: &mut Console,
    pane: &mut ChatPane,
) {
    let line = String::from_utf8_lossy(&pane.typed).trim().to_string();
    pane.typed.clear();
    let (node, local) = pane.agent.split_once('/').unwrap_or(("", &pane.agent));
    let (node, local) = (node.to_string(), local.to_string());
    let scope = format!("agent:{local}");
    let prior = pane.confirming.take();
    // ADR-0090: `/stop`, `/thinking`, `/effort` and `/set` first; any other line as before.
    let rich = agora_tui::chat::is_rich(&pane.entries, &pane.options);
    match agora_tui::chat::ask(&line, &pane.options, prior.as_deref(), rich) {
        agora_tui::chat::Ask::Other => {}
        agora_tui::chat::Ask::Thinking => {
            pane.thoughts = !pane.thoughts;
            pane.note.clear();
            return;
        }
        agora_tui::chat::Ask::Output => {
            pane.output = !pane.output;
            pane.note.clear();
            return;
        }
        turn => {
            let (said, done) = over_console(say, c, session, Some(pane), rx, |session, ask| {
                turn_command(say, session, ask, (&node, &local), &turn)
            });
            match (&turn, done) {
                (
                    agora_tui::chat::Ask::Config(agora_tui::chat::ConfigAsk::Set {
                        config_id,
                        value,
                        ..
                    }),
                    TurnDone::Set,
                ) => agora_tui::chat::switched(&mut pane.options, config_id, value),
                (_, TurnDone::Confirm) => pane.confirming = Some(line),
                _ => {}
            }
            pane.note = said;
            return;
        }
    }
    let asked = chat_command(&line, pane.snapshot.as_ref(), prior.as_deref());
    pane.note = match asked {
        ChatCommand::Unknown { id, offered } => say.text(
            key!("tui-option-unknown"),
            &[("id", Arg::Str(id)), ("ids", Arg::Str(offered.join(", ")))],
        ),
        ChatCommand::Confirm { id } => {
            pane.confirming = Some(line);
            say.text(key!("tui-option-confirm"), &[("id", Arg::Str(id))])
        }
        ChatCommand::Switch { model, id } => {
            // The same per-agent grant the web client asks for: this one switch for this agent.
            let command = if model {
                "agent.set_model"
            } else {
                "agent.set_mode"
            };
            let tried = over_console(say, c, session, Some(pane), rx, |session, ask| {
                with_grant(say, session, ask, (&node, &scope, &[command]), |s| {
                    s.set_option(&node, &local, model, &id)
                })
            });
            match tried {
                Tried::Done(Ok(())) => {
                    if let Some(a) = pane.snapshot.as_mut() {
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
            }
        }
        ChatCommand::Prompt if line.is_empty() => String::new(),
        ChatCommand::Prompt => {
            let tried = over_console(say, c, session, Some(pane), rx, |session, ask| {
                with_grant(
                    say,
                    session,
                    ask,
                    (&node, &scope, Site::ChatPrompt.commands()),
                    |s| s.prompt(&node, &local, &line),
                )
            });
            match tried {
                Tried::Done(Ok(())) | Tried::Declined => String::new(),
                Tried::Done(Err(code)) => not_taken(say, &code, false).unwrap_or_else(|| {
                    if agora_tui::outcome_uncertain(&code) {
                        return say.text(key!("tui-prompt-uncertain"), &[]);
                    }
                    say.text(key!("tui-send-failed"), &[("code", Arg::Str(code))])
                }),
                Tried::Line(l) => l,
            }
        }
    };
}
