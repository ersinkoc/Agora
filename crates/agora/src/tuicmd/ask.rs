//! Asking the user inside the console or on a plain terminal: question boxes, requests in view, and answers.

use super::*;

/// Where a question is asked and its answer read: over the console as a dialog ([`Over`]), or over the whole screen in the earlier
/// split view ([`Plain`]).
pub(super) trait Asker {
    /// The keys the user types.
    fn rx(&self) -> &mpsc::Receiver<u8>;
    /// Shows a question, one string per line.
    fn show(&mut self, lines: &[String]);
    /// Writes a screen the question drew itself (the folder picker, the reader of a start request).
    fn frame(&mut self, bytes: &[u8]);
    /// Shows `lines` and waits up to `wait` for one key (arrows as `read_key` reads them).
    fn key(&mut self, lines: &[String], wait: Duration) -> Option<u8> {
        self.show(lines);
        read_key(self.rx(), wait)
    }
    /// [`Asker::key`] for a question with a line typed into: the arrows are no key there (never k, j, Backspace or Enter).
    fn text_key(&mut self, lines: &[String], wait: Duration) -> Option<u8> {
        self.show(lines);
        read_text_key(self.rx(), wait)
    }
    /// Sets aside every key typed so far.
    fn discard(&mut self) {
        while self.rx().try_recv().is_ok() {}
    }
    /// Shows `lines` once, sets aside what was typed until then, and waits up to `wait` for the answer to a question whose `y` signs
    /// something: one key or click, never a paste ([`one_answer`]).
    fn answer(&mut self, lines: &[String], wait: Duration) -> Option<u8> {
        self.show(lines);
        self.discard();
        read_answer(&mut Parser::default(), self.rx(), lines, wait)
    }
    /// Goes on waiting up to `wait` for the answer to the question [`Asker::answer`] put on the screen, which is still there as it
    /// was: nothing is drawn or set aside.
    fn answer_more(&mut self, lines: &[String], wait: Duration) -> Option<u8> {
        read_answer(&mut Parser::default(), self.rx(), lines, wait)
    }
}

/// The text of a question as lines.
/// How long a stop or remove question waits for its answer.
pub(super) const CONFIRM_WAIT: Duration = Duration::from_secs(30);

/// A question that only a `y` pressed after it is shown answers yes: any other key, a `y` typed before it, or no answer in `wait`
/// leaves things as they are (t-9747: stopping or removing an agent asks first, as the window does).
pub(super) fn confirmed(ask: &mut impl Asker, question: &str, wait: Duration) -> bool {
    ask.answer(&lines_of(question), wait) == Some(b'y')
}

pub(super) fn lines_of(text: &str) -> Vec<String> {
    text.split('\n').map(str::to_string).collect()
}

/// The earlier split view's questions: each takes the whole screen. Its parser reads both the keys set aside and the answer, so a
/// paste around the question keeps its framing there too.
pub(super) struct Plain<'a>(pub(super) &'a mpsc::Receiver<u8>, pub(super) Parser);

impl<'a> Plain<'a> {
    pub(super) fn new(rx: &'a mpsc::Receiver<u8>) -> Self {
        Self(rx, Parser::default())
    }

    /// With a parser that already saw the keys forwarded before (a paste that began there goes on as a paste).
    pub(super) fn with(rx: &'a mpsc::Receiver<u8>, parser: Parser) -> Self {
        Self(rx, parser)
    }
}

impl Asker for Plain<'_> {
    fn rx(&self) -> &mpsc::Receiver<u8> {
        self.0
    }

    fn discard(&mut self) {
        set_aside_keys(&mut self.1, self.0);
    }

    fn answer(&mut self, lines: &[String], wait: Duration) -> Option<u8> {
        self.show(lines);
        self.discard();
        read_answer(&mut self.1, self.0, lines, wait)
    }

    fn answer_more(&mut self, lines: &[String], wait: Duration) -> Option<u8> {
        read_answer(&mut self.1, self.0, lines, wait)
    }

    fn show(&mut self, lines: &[String]) {
        self.frame(format!("\x1b[H\x1b[2J{}", lines.join("\r\n")).as_bytes());
    }

    fn frame(&mut self, bytes: &[u8]) {
        let mut out = std::io::stdout();
        let _ = out.write_all(bytes);
        let _ = out.flush();
    }
}

/// Borrowed until the answer returns. No session reads or terminal copies while the box is open.
pub(super) struct AnswerBackdrop<'a> {
    area: Area,
    active: Option<String>,
    selected: String,
    tiled: Option<agora_tui::app::Tiled>,
    preview: Option<&'a Preview>,
    tiles: Option<&'a agora_tui::layout::streams::Streams<Preview>>,
}

impl<'a> AnswerBackdrop<'a> {
    pub(super) fn new(
        c: &Console,
        area: Area,
        preview: Option<&'a Preview>,
        streams: &'a agora_tui::layout::streams::Streams<Preview>,
    ) -> Self {
        let active = c.app.active_agent();
        let live = |id: &str, p: &Preview| {
            p.agent == id
                && p.is_open()
                && p.painted()
                && c.snapshot.as_ref().is_some_and(|s| {
                    s.terminals.iter().any(|term| term.agent_id == id)
                        && agora_tui::split::machine_away(s, id).is_none()
                })
        };
        let preview = preview.filter(|p| active.is_some_and(|id| live(id, p)));
        let visible = c.app.tile_streams(area, |_| true);
        let tiles = (!streams.is_empty()
            && streams
                .iter()
                .all(|(id, p)| live(id, p) && visible.iter().any(|(a, _)| a == id)))
        .then_some(streams);
        Self {
            area,
            active: active.map(str::to_owned),
            selected: c.selected.clone(),
            tiled: c.app.tiled.clone(),
            preview,
            tiles,
        }
    }

    pub(super) fn matches(&self, c: &Console, area: Area) -> bool {
        self.area == area
            && self.active.as_deref() == c.app.active_agent()
            && self.selected == c.selected
            && self.tiled == c.app.tiled
    }
}

/// ADR-0063: a question asked in a box over the console, which stays in view around it (its tree, tabs and inspector as they were).
pub(super) struct Over<'a> {
    pub(super) say: &'a Say,
    pub(super) c: &'a mut Console,
    pub(super) chat: Option<&'a ChatPane>,
    pub(super) backdrop: Option<&'a AnswerBackdrop<'a>>,
    pub(super) rx: &'a mpsc::Receiver<u8>,
    /// A screen the question drew itself is on the terminal: the next box is drawn over a cleared one.
    pub(super) stale: bool,
    /// The terminal reports the mouse: while a box is open (when the console holds the mouse), never while a screen the question
    /// drew itself reads plain bytes.
    pub(super) mouse: bool,
    /// The window's area when the box was last drawn: a key is read against it, and a size that changed since drops the keys that
    /// came with the change until the box is drawn again.
    pub(super) drawn: Option<Area>,
}

impl Asker for Over<'_> {
    fn rx(&self) -> &mpsc::Receiver<u8> {
        self.rx
    }

    fn show(&mut self, lines: &[String]) {
        // A question is on the screen: the rest of the console's batch was typed before it (`Console::asked`).
        self.c.asked = true;
        if std::mem::take(&mut self.stale) {
            let _ = self.c.window.invalidate();
        }
        if self.c.app.mouse && !self.mouse {
            mouse_mode(true);
            self.mouse = true;
        }
        bracketed_paste(true);
        let text = |id: &str, args: &[(&str, Arg)]| self.say.text(id, args);
        let rows = self
            .c
            .snapshot
            .as_ref()
            .map(|s| app_rows_with_signs(s, now_ms(), &text, &self.c.signs, self.c.app.viewer))
            .unwrap_or_default();
        let area = window_area();
        // The loop is stopped here. Borrow only a painted screen belonging to this exact view.
        // Once invalidated, even a resize back to the original dimensions must not revive it.
        self.backdrop = self.backdrop.filter(|b| b.matches(self.c, area));
        draw_console(
            self.say,
            self.c,
            &rows,
            self.backdrop.and_then(|b| b.preview),
            self.chat,
            self.backdrop.and_then(|b| b.tiles),
            area,
            Some(lines),
            None,
        );
        self.drawn = Some(area);
    }

    fn frame(&mut self, bytes: &[u8]) {
        self.c.asked = true;
        if std::mem::take(&mut self.mouse) {
            mouse_mode(false);
        }
        // A screen a question draws itself reads plain bytes: no framing there.
        bracketed_paste(false);
        self.stale = true;
        Plain::new(self.rx).frame(bytes);
    }

    /// Sets aside every key typed so far through the console's parser, so a paste around the question keeps its framing.
    fn discard(&mut self) {
        set_aside_keys(&mut self.c.parser, self.rx);
    }

    /// Keys and clicks through the console's own reader: a click on a numbered line is its number, a click outside the box cancels
    /// (`dialog_key`). A window resized meanwhile gets the box drawn again for its size.
    fn key(&mut self, lines: &[String], wait: Duration) -> Option<u8> {
        self.show(lines);
        self.read(lines, wait, |events, area, lines| {
            events
                .iter()
                .find_map(|e| agora_tui::app::dialog_key(e, area, lines))
        })
    }

    /// One key or click ([`one_answer`]) through the console's parser: a paste never answers.
    fn answer(&mut self, lines: &[String], wait: Duration) -> Option<u8> {
        self.show(lines);
        self.discard();
        self.read(lines, wait, one_answer)
    }

    fn text_key(&mut self, lines: &[String], wait: Duration) -> Option<u8> {
        self.show(lines);
        self.read(lines, wait, |events, area, lines| {
            events
                .iter()
                .find_map(|e| agora_tui::app::text_dialog_key(e, area, lines))
        })
    }

    fn answer_more(&mut self, lines: &[String], wait: Duration) -> Option<u8> {
        self.read(lines, wait, one_answer)
    }
}

impl Over<'_> {
    pub(super) fn read<T>(
        &mut self,
        lines: &[String],
        wait: Duration,
        pick: fn(&[AppEvent], Area, &[String]) -> Option<T>,
    ) -> Option<T> {
        // `lines` is on the screen already, drawn at `self.drawn`.
        let start = Instant::now();
        loop {
            let left = wait.saturating_sub(start.elapsed());
            if left.is_zero() {
                return None;
            }
            let events = match wait_key(self.rx, left.min(Duration::from_millis(50))) {
                Ok(b) => {
                    let mut bytes = vec![b];
                    while let Ok(b) = self.rx.try_recv() {
                        bytes.push(b);
                    }
                    self.c.parser.push(&bytes)
                }
                Err(mpsc::RecvTimeoutError::Timeout) => self.c.parser.flush(),
                Err(mpsc::RecvTimeoutError::Disconnected) => return None,
            };
            let drawn = self.drawn.unwrap_or_else(window_area);
            match box_step(drawn, window_area(), &events, lines, pick) {
                BoxStep::Key(k) => return Some(k),
                BoxStep::Wait
                    if self.c.box_expiry != 0
                        && self.c.request_tick != u64::MAX
                        && now_ms() >= self.c.request_tick =>
                {
                    self.show(lines)
                }
                BoxStep::Wait => {}
                // The window changed size: what came with the change is dropped (it was aimed at the box as it was), and the box is
                // drawn again for the new size before any key counts.
                BoxStep::Redraw => {
                    let _ = self.c.window.resized();
                    self.show(lines);
                }
            }
        }
    }
}

/// One read of a box's keys: the window's size now against the size the box was drawn at.
#[derive(Debug, PartialEq, Eq)]
pub(super) enum BoxStep<T = u8> {
    Key(T),
    Wait,
    Redraw,
}

pub(super) fn box_step<T>(
    drawn: Area,
    now: Area,
    events: &[AppEvent],
    lines: &[String],
    pick: fn(&[AppEvent], Area, &[String]) -> Option<T>,
) -> BoxStep<T> {
    if now != drawn {
        return BoxStep::Redraw;
    }
    pick(events, drawn, lines).map_or(BoxStep::Wait, BoxStep::Key)
}

/// Asks over the console (`run` shows its questions with the [`Over`] it is given): the panel's terminal stays open meanwhile (its
/// frames wait in the session and are applied afterwards, so its scrollback and the modes it learned are kept, ADR-0063), the
/// mouse is reported only while a box is open, and the console is drawn again afterwards. Returns what `run` said.
#[allow(clippy::too_many_arguments)]
pub(super) fn over_console<T>(
    say: &Say,
    c: &mut Console,
    session: &mut Session,
    chat: Option<&ChatPane>,
    rx: &mpsc::Receiver<u8>,
    run: impl FnOnce(&mut Session, &mut Over<'_>) -> T,
) -> T {
    over_with_backdrop(say, c, session, chat, rx, None, run)
}

fn over_with_backdrop<T>(
    say: &Say,
    c: &mut Console,
    session: &mut Session,
    chat: Option<&ChatPane>,
    rx: &mpsc::Receiver<u8>,
    backdrop: Option<&AnswerBackdrop<'_>>,
    run: impl FnOnce(&mut Session, &mut Over<'_>) -> T,
) -> T {
    // The mouse stays as the console had it while a box is open; a screen the question draws itself switches it off.
    let mouse = c.app.mouse;
    let mut ask = Over {
        say,
        c,
        chat,
        backdrop,
        rx,
        stale: false,
        mouse,
        drawn: None,
    };
    let out = run(session, &mut ask);
    let stale = ask.stale;
    c.box_expiry = 0;
    mouse_mode(c.app.mouse);
    bracketed_paste(true);
    if stale {
        let _ = c.window.invalidate();
    }
    out
}

/// Which request a key answers: the tree's (`y`, `n`, the commands: the selected agent's request, else the first waiting, as the
/// inspector shows it), or exactly one agent tab's request (Alt+Y, Alt+N, Alt+A: never another one).
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) enum Target {
    Selected,
    Tab { agent: String, approval: String },
}

/// The request `target` names in `s`, and the agent whose details show it.
pub(super) fn target_request(
    s: &Snapshot,
    selected: &str,
    target: &Target,
) -> Option<(agora_protocol::v1::ApprovalSnapshot, String)> {
    match target {
        Target::Selected => agora_tui::client::answered_approval(s, Some(selected))
            .map(|a| (a.clone(), selected.to_string())),
        Target::Tab { agent, approval } => agora_tui::client::exact_approval(s, agent, approval)
            .map(|a| (a.clone(), agent.clone())),
    }
}

/// The request text shared by the answer box and the read-only review.
pub(super) fn request_text_lines(
    say: &Say,
    s: &Snapshot,
    a: &agora_protocol::v1::ApprovalSnapshot,
) -> Vec<String> {
    request_body(say, s, a, false)
}

pub(super) fn request_body(
    say: &Say,
    s: &Snapshot,
    a: &agora_protocol::v1::ApprovalSnapshot,
    deny_only: bool,
) -> Vec<String> {
    let text = |id: &str, args: &[(&str, Arg)]| say.text(id, args);
    let mut lines = vec![say.text(key!("tui-attention"), &[])];
    lines.extend(lines_of(&plain(&format!(
        "{}: {}",
        agora_tui::split::decision_label(s, &a.agent_id, false),
        a.action
    ))));
    if !a.detail.ends_with('…') {
        lines.extend(agora_tui::render::permission_lines(a, &text));
    }
    if !a.detail.is_empty() {
        lines.extend(lines_of(&plain(&a.detail)));
    }
    // K13: the machine cut the agent's words (it ends the cut with "…") and offers a single answer only: said plainly.
    if a.detail.ends_with('\u{2026}') || a.action.ends_with('\u{2026}') {
        lines.push(say.text(
            if deny_only {
                key!("tui-request-cut-deny")
            } else {
                key!("tui-request-cut")
            },
            &[],
        ));
    }
    if !deny_only {
        lines.extend(agora_tui::render::always_lines(a, &text));
    }
    lines
}

/// The request and the keys that answer it when the whole box fits.
pub(super) fn request_box_lines(
    say: &Say,
    s: &Snapshot,
    a: &agora_protocol::v1::ApprovalSnapshot,
) -> Vec<String> {
    let mut lines = request_text_lines(say, s, a);
    lines.push(String::new());
    lines.push(say.text(
        agora_tui::client::answer_hint(
            a,
            key!("tui-request-answer"),
            key!("tui-request-answer-always"),
            key!("tui-request-answer-always-only"),
        ),
        &[],
    ));
    lines
}

pub(super) fn review_request(
    say: &Say,
    s: &Snapshot,
    a: &agora_protocol::v1::ApprovalSnapshot,
    ask: &mut dyn Asker,
) -> bool {
    let text = |id: &str, args: &[(&str, Arg)]| say.text(id, args);
    let lines = request_text_lines(say, s, a);
    read_request_rows(
        ask,
        &text,
        |_| Some(lines.clone()),
        || agora_platform::terminal_size().unwrap_or((100, 30)),
    )
}

/// The separate confirmation for the answer that opened the review.
pub(super) fn request_confirm_lines(say: &Say, reply: Answer) -> Vec<String> {
    let deny = say.text(key!("tui-request-confirm-deny"), &[]);
    let choice = match reply {
        Answer::Allow => say.text(key!("tui-request-confirm-once"), &[]),
        Answer::AllowAlways => say.text(key!("tui-request-confirm-always"), &[]),
        Answer::Deny => return vec![deny],
    };
    vec![format!("{choice} · {deny}")]
}

pub(super) fn request_confirm_answer(key: Option<u8>, requested: Answer) -> Option<Answer> {
    agora_tui::client::box_answer(key)
        .filter(|&answer| answer == requested || answer == Answer::Deny)
}

/// The inspector's details as the console draws them: the selected agent's; beside the agent's own tab with the keyboard in it, only its
/// request, answered with Alt+Y / Alt+N.
pub(super) fn inspector_details(
    c: &Console,
    s: &Snapshot,
    area: Area,
    text: agora_tui::render::Text<'_>,
) -> agora_tui::split::Details {
    let inspector = c.app.areas(area).inspector;
    // ADR-0106: a viewer's inspector shows the request without the keys that answer it.
    agora_tui::split::details_with_signs(
        s,
        &c.selected,
        inspector.width,
        inspector.height,
        text,
        c.app.focus == agora_tui::app::Focus::Terminal,
        c.app.viewer,
        &c.signs,
    )
}

/// ADR-0057 with Codex's re-review of ADR-0101 part B: a start request counts as read from the inspector only when the inspector shows
/// that request's card (`displayed`) and showed it whole.
pub(super) fn start_read_in_inspector(
    displayed: bool,
    shown: Option<&(String, bool)>,
    id: &str,
) -> bool {
    displayed && matches!(shown, Some((d, true)) if d == id)
}

/// Whether the request box shows all of its lines in a window of `area` (ADR-0101: an "always" answer is taken only then).
pub(super) fn always_box_shown(lines: &[String], area: Area) -> bool {
    agora_tui::app::dialog_fits(area, lines)
}

/// The request the inspector shows, as it is drawn: beside a tab with the keyboard, only the selected agent's own request; in the tree,
/// the selected agent's request, else the first waiting (`app_details`).
pub(super) fn displayed_request<'a>(
    s: &'a Snapshot,
    selected: &str,
    terminal_focus: bool,
) -> Option<&'a agora_protocol::v1::ApprovalSnapshot> {
    if terminal_focus {
        waiting_for(s, selected)
    } else {
        agora_tui::client::answered_approval(s, Some(selected))
    }
}

/// How an answer is taken (ADR-0101 and Codex's reviews of #1012): "always" only ever from the request box, which shows the whole request,
/// the agent's own words and the duration warning, after one deliberate key there; a single Allow or a Deny at once when the request is
/// in view (its own card whole in the inspector, or whole in its chat tab), else in the box too.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Take {
    Box,
    Send(Answer),
}

pub(super) fn take_answer(reply: Answer, in_view: bool) -> Take {
    if reply == Answer::AllowAlways || !in_view {
        Take::Box
    } else {
        Take::Send(reply)
    }
}

/// Whether the request `a` is in view where the person looks: the inspector shows exactly that request (`displayed`) and all of its rows
/// (`fits`), or its chat tab showed it whole (`shown`, the id set when all of its block fitted the pane).
pub(super) fn request_in_view(
    a: &agora_protocol::v1::ApprovalSnapshot,
    displayed: Option<&agora_protocol::v1::ApprovalSnapshot>,
    fits: bool,
    shown: Option<&str>,
) -> bool {
    (fits && displayed.is_some_and(|d| d.approval_id == a.approval_id))
        || shown == Some(a.approval_id.as_str())
}

/// Keep the beginning of the question
/// when denying a long request, never the full box's Allow keys. Bound the work on long lines.
pub(super) fn compact_deny_lines(say: &Say, body: &[String], area: Area) -> Vec<String> {
    let deny = request_confirm_lines(say, Answer::Deny);
    for count in (2..=body.len().min(4)).rev() {
        let mut lines: Vec<_> = body[..count]
            .iter()
            .map(|line| agora_tui::board::one_line(line, 120))
            .collect();
        if count < body.len() {
            lines.push(say.text(
                key!("tui-app-card-more"),
                &[(
                    "count",
                    Arg::Num(i64::try_from(body.len() - count).unwrap_or(i64::MAX)),
                )],
            ));
        }
        lines.push(String::new());
        lines.extend_from_slice(&deny);
        if always_box_shown(&lines, area) {
            return lines;
        }
    }
    deny
}

pub(super) fn start_deny_lines(
    say: &Say,
    s: &Snapshot,
    a: &agora_protocol::v1::ApprovalSnapshot,
    window: Area,
) -> Vec<String> {
    let text = |id: &str, args: &[(&str, Arg)]| say.text(id, args);
    let width = usize::from(window.width).saturating_sub(8);
    let mut lines = match agora_tui::split::start_card_lines_for(a, width, &text, true) {
        Some(card) => {
            let mut lines = vec![say.text(key!("tui-attention"), &[])];
            lines.extend(card);
            lines
        }
        None => request_body(say, s, a, true),
    };
    lines.push(String::new());
    lines.extend(request_confirm_lines(say, Answer::Deny));
    if always_box_shown(&lines, window) {
        lines
    } else {
        compact_deny_lines(say, &lines[..lines.len() - 2], window)
    }
}

/// Allowing a start still goes through its reader. This box can only deny.
fn confirm_start_deny(
    say: &Say,
    s: &Snapshot,
    a: &agora_protocol::v1::ApprovalSnapshot,
    ask: &mut dyn Asker,
) -> bool {
    let lines = start_deny_lines(say, s, a, window_area());
    let key = request_key(say, ask, &lines, Duration::from_secs(120));
    request_confirm_answer(key, Answer::Deny).is_some()
}

/// Answers the request of an agent's tab (Alt+Y, Alt+N, Alt+A). A chat tab shows its agent's request in place of the input line: it is in
/// view there only when all of it, the always lines included, fits the pane as drawn; otherwise the box shows it and takes the answer.
#[allow(clippy::too_many_arguments)]
pub(super) fn answer_in_tab(
    say: &Say,
    session: &mut Session,
    rx: &mpsc::Receiver<u8>,
    c: &mut Console,
    area: Area,
    chat: Option<&ChatPane>,
    target: &Target,
    reply: Answer,
    backdrop: Option<&AnswerBackdrop<'_>>,
) -> bool {
    if let Target::Tab { agent, approval } = target {
        let asked = c
            .snapshot
            .as_ref()
            .and_then(|s| agora_tui::client::exact_approval(s, agent, approval));
        if let (Some(p), Some(a)) = (chat.filter(|p| p.agent == *agent), asked) {
            let pane = c.app.areas(area).terminal;
            c.shown_request = chat_shows_whole(say, p, a, pane).then(|| approval.clone());
        }
    }
    answer_command(say, session, rx, c, area, target, reply, backdrop)
}

pub(super) fn start_reader_notice(say: &Say, in_tab: bool, read: bool) -> String {
    let id = match (in_tab, read) {
        (false, false) => key!("tui-app-start-read-first"),
        (true, false) => key!("tui-tab-answer-read-first"),
        (false, true) => key!("tui-app-start-read"),
        (true, true) => key!("tui-tab-answer"),
    };
    say.text(id, &[])
}

/// Answers the request `target` names with `reply`. Returns whether the hub's state will change.
#[allow(clippy::too_many_arguments)]
pub(super) fn answer_command(
    say: &Say,
    session: &mut Session,
    rx: &mpsc::Receiver<u8>,
    c: &mut Console,
    area: Area,
    target: &Target,
    reply: Answer,
    backdrop: Option<&AnswerBackdrop<'_>>,
) -> bool {
    // ADR-0106: a viewer answers nothing (y / n from the list, Alt+Y / Alt+N in a tab): the hub would refuse it and write it down.
    if c.app.viewer {
        c.notice = say.text(key!("tui-viewer-watching"), &[]);
        return false;
    }
    let text = |id: &str, args: &[(&str, Arg)]| say.text(id, args);
    let Some(s) = c.snapshot.clone() else {
        return false;
    };
    let selected = c.selected.clone();
    let Some((a, _owner)) = target_request(&s, &selected, target) else {
        // A request that is no longer waiting: nothing is answered, and never another request instead.
        c.shown_request = None;
        if c.drawn_requests.any() {
            c.notice = say.text(key!("tui-look-again"), &[]);
        }
        return false;
    };
    let shown = c.shown_request.take();
    // ADR-0101: "always" on a request that does not offer it is refused at once; nothing is shown or sent.
    if let Some(id) = agora_tui::client::not_offered(&a, reply) {
        c.notice = say.text(id, &[]);
        return false;
    }
    // The key answers the request that was on the screen when it was pressed, never one that took its place since. One that came a moment
    // ago is not answered at once either, and its time starts again (a key held down repeats). The request box may open for it: it shows
    // all of it and has to stand as long itself before it takes an answer.
    let seen = c.drawn_requests.seen(&a.approval_id, Instant::now());
    let whole = match seen {
        Seen::Not => false,
        Seen::JustNow { whole } | Seen::Stood { whole } => whole,
    };
    // Read in its reader before, a start request is allowed without another box.
    let read = a.action == "agent.start"
        && reply == Answer::Allow
        && c.drawn_requests.read(&a.approval_id);
    if seen == Seen::Not || matches!(seen, Seen::JustNow { whole } if whole || read) {
        c.drawn_requests.refused(&a.approval_id, Instant::now());
        c.notice = say.text(key!("tui-look-again"), &[]);
        return false;
    }
    let inspector = c.app.areas(area).inspector;
    // What the inspector shows, exactly as it is drawn (the tree's selected agent; beside a tab with the keyboard, only its own request).
    let details = inspector_details(c, &s, area, &text);
    let displayed = displayed_request(
        &s,
        &selected,
        c.app.focus == agora_tui::app::Focus::Terminal,
    );
    let fits = inspector_shows(&a, &details.lines, details.start.as_ref(), inspector);
    let in_view = whole && request_in_view(&a, displayed, fits, shown.as_deref());
    // ADR-0057: a start request is allowed only once all of it was in view: its own card whole in the inspector, or the reader, which
    // y opens.
    if a.action == "agent.start" {
        let id = a.approval_id.clone();
        let own_card = displayed.is_some_and(|d| d.approval_id == id);
        if start_read_in_inspector(own_card, details.start.as_ref(), &id) {
            c.drawn_requests.mark_read(&id);
        }
        if reply == Answer::Allow && !c.drawn_requests.read(&id) {
            let in_tab = c.app.focus == agora_tui::app::Focus::Terminal;
            let read = over_with_backdrop(say, c, session, None, rx, backdrop, |_, ask| {
                read_start_with_hint(
                    &a,
                    ask,
                    &text,
                    Some(if in_tab {
                        key!("tui-tab-answer-reader")
                    } else {
                        key!("tui-split-answer-read")
                    }),
                )
            });
            if read {
                c.drawn_requests.mark_read(&id);
            }
            c.notice = start_reader_notice(say, in_tab, read);
            return false;
        }
        if reply == Answer::Allow
            && !over_with_backdrop(say, c, session, None, rx, backdrop, |_, ask| {
                confirm_skipping_request(say, &a, &text, ask)
            })
        {
            c.notice = String::new();
            return false;
        }
        // A Deny goes at once only when the whole card is in view; otherwise a box shows it first.
        if reply == Answer::Deny
            && !in_view
            && !over_with_backdrop(say, c, session, None, rx, backdrop, |_, ask| {
                ask.c.box_expiry = a.expires_at_ms;
                confirm_start_deny(say, &s, &a, ask)
            })
        {
            c.notice = String::new();
            return false;
        }
        c.notice = answer_request(say, session, &s, &a, reply);
        return true;
    }
    let reply = match take_answer(reply, in_view) {
        Take::Send(r) => r,
        Take::Box => {
            let full = request_box_lines(say, &s, &a);
            // One deliberate key or click, never a paste, a key typed before the box was shown, or one that came with a resize
            // before the box was drawn again (`Over::read`); the box's size is the one it was last drawn at.
            let response = over_with_backdrop(say, c, session, None, rx, backdrop, |_, ask| {
                let area = window_area();
                let compact = !always_box_shown(&full, area);
                if compact && reply != Answer::Deny && !review_request(say, &s, &a, ask) {
                    return Err(None);
                }
                let lines = if compact && reply == Answer::Deny {
                    compact_deny_lines(say, &request_body(say, &s, &a, true), area)
                } else if compact {
                    request_confirm_lines(say, reply)
                } else {
                    full
                };
                ask.c.box_expiry = a.expires_at_ms;
                let key = request_key(say, ask, &lines, Duration::from_secs(120));
                let answer = if compact {
                    request_confirm_answer(key, reply)
                } else {
                    agora_tui::client::box_answer(key)
                };
                box_reply(answer, &lines, ask.drawn)
            });
            match response {
                Ok(r) => r,
                Err(Some(id)) => {
                    c.notice = say.text(id, &[]);
                    return false;
                }
                Err(None) => {
                    c.notice = String::new();
                    return false;
                }
            }
        }
    };
    c.notice = answer_request(say, session, &s, &a, reply);
    true
}

/// Check the answer against the box as it was last drawn. An Allow needs a whole box, which holds either the full request or the
/// confirmation after review. `Err(None)` means no answer.
pub(super) fn box_reply(
    key: Option<Answer>,
    lines: &[String],
    drawn: Option<Area>,
) -> Result<Answer, Option<&'static str>> {
    match key {
        Some(Answer::AllowAlways) if !drawn.is_some_and(|area| always_box_shown(lines, area)) => {
            Err(Some(key!("tui-always-too-small")))
        }
        Some(Answer::Allow) if !drawn.is_some_and(|area| always_box_shown(lines, area)) => {
            Err(Some(key!("tui-request-review-needed")))
        }
        Some(r) => Ok(r),
        None => Err(None),
    }
}
