//! Answering what needs the user in the terminal client: approvals, device trust, pairing, grants and signed starts.

use super::*;

/// `a`: asks the person's other devices to approve this terminal (ADR-0061). Returns the line to show.
pub(super) fn ask_approval(say: &Say, session: &mut Session) -> String {
    let Some(device) = device() else {
        return say.text(
            key!("tui-answer-failed"),
            &[("code", Arg::Str("device".into()))],
        );
    };
    match session.ask_approval(&device) {
        Ok(()) => say.text(
            key!("tui-device-asked"),
            &[("fingerprint", Arg::Str(device.fingerprint()))],
        ),
        Err(code) if agora_tui::outcome_uncertain(&code) => {
            say.text(key!("tui-request-uncertain"), &[])
        }
        Err(code) => say.text(key!("tui-answer-failed"), &[("code", Arg::Str(code))]),
    }
}

/// `v`: the first device of the person that waits for approval, shown with its fingerprint and the machines that trust this terminal
/// (where the approval counts); `y` approves it with this terminal's key (ADR-0061). Returns the line to show.
pub(super) fn approve_device(
    say: &Say,
    session: &mut Session,
    snapshot: Option<&Snapshot>,
    ask: &mut dyn Asker,
) -> String {
    let fail = |code: String| say.text(key!("tui-answer-failed"), &[("code", Arg::Str(code))]);
    let Some(device) = device() else {
        return fail("device".into());
    };
    let list = match session.list_devices() {
        Ok(l) => l,
        Err(code) => return fail(code),
    };
    let Some(waiting) = list.into_iter().find(|d| {
        d.approval_asked_ms > 0
                && d.revoked_ms == 0
                && d.device_id != device.id
                // Only a device that registered itself with its own key: the hub cannot make up a request.
                && agora_node::device_trust::registration_verifies(d)
    }) else {
        return say.text(
            key!("tui-devices-none-waiting"),
            &[("fingerprint", Arg::Str(device.fingerprint()))],
        );
    };
    let machines = vouching_machines(snapshot, &device.id);
    if machines.is_empty() {
        return say.text(key!("tui-device-cannot-vouch"), &[]);
    }
    // The name and the fingerprint come from the hub: shown as plain text, never as terminal control sequences.
    let name = agora_node::device_trust::shown(&plain(&waiting.name), 40);
    let fingerprint = agora_tui::device::fingerprint(&waiting.public_key);
    let card = say.text(
        key!("tui-device-card"),
        &[
            ("name", Arg::Str(name.clone())),
            ("fingerprint", Arg::Str(fingerprint)),
            ("machines", Arg::Str(machines.join(", "))),
        ],
    );
    if ask.answer(&lines_of(&card), Duration::from_secs(120)) != Some(b'y') {
        return String::new();
    }
    match session.endorse_device(&device, &waiting) {
        Ok(()) => say.text(key!("tui-device-approved"), &[("name", Arg::Str(name))]),
        Err(code) => answer_error(say, code),
    }
}

/// How long the owner has to read a card and answer it before the box closes by itself (the request stays pending on the hub).
pub(super) const PAIR_ASK_FOR: Duration = Duration::from_secs(120);

pub(super) fn pair_asked_line(say: &Say, count: usize) -> String {
    if count > 1 {
        say.text(
            key!("tui-pair-asked-more"),
            &[("count", Arg::Num(count as i64))],
        )
    } else {
        say.text(key!("tui-pair-asked"), &[])
    }
}

pub(super) fn pair_result_line(say: &Say, name: &str, ended: agora_tui::pair::Ended) -> String {
    use agora_tui::pair::Ended;
    let id = match ended {
        Ended::Approved => key!("tui-pair-result-approved"),
        Ended::Denied => key!("tui-pair-result-denied"),
        Ended::Expired => key!("tui-pair-result-expired"),
        Ended::Closed => key!("tui-pair-result-closed"),
    };
    say.text(id, &[("name", Arg::Str(agora_tui::pair::field(name)))])
}

/// `p`: the first machine that asks to join, as a card. `a` asks "do the two numbers match?" and only `y` after that approves; `d` denies;
/// `r` (when the name already belongs to a machine) chooses Replace; Esc or a pause leaves it pending. Returns the line to show.
pub(super) fn answer_pair(say: &Say, session: &mut Session, ask: &mut Over<'_>) -> String {
    use agora_tui::pair::{can_answer, card_lines, too_soon, Dialog, Outcome};
    let fail = |code: String| say.text(key!("tui-pair-failed"), &[("code", Arg::Str(code))]);
    let Some(mut card) = ask.c.pair.first().cloned() else {
        return say.text(key!("tui-pair-none"), &[]);
    };
    let mut dialog = Dialog::default();
    // False once a command failed because the link is gone: then no answer is offered.
    let mut link_up = true;
    // Keys typed before the card was on screen answer nothing.
    ask.discard();
    loop {
        let width = usize::from(window_area().width).saturating_sub(6).max(20);
        let lines = card_lines(
            &card,
            dialog.step,
            dialog.replace,
            now_ms(),
            link_up,
            width,
            &|id, args| say.text(id, args),
        );
        let shown = Instant::now();
        let key = match ask.key(&lines, PAIR_ASK_FOR) {
            // A key that was already on its way when the screen came up is not an answer to it: the card is shown again.
            Some(k) if too_soon(k, shown.elapsed()) => {
                ask.discard();
                continue;
            }
            // A pause leaves the request pending on the hub.
            None => return String::new(),
            Some(k) => k,
        };
        match dialog.key(key, card.taken, can_answer(&card, now_ms(), link_up)) {
            Outcome::Stay => {}
            Outcome::Leave => return String::new(),
            Outcome::Deny => {
                match session.command_info(
                    "",
                    WireCommand::PairDeny(agora_protocol::v1::PairDeny {
                        pair_id: card.pair_id.clone(),
                    }),
                    Duration::from_secs(5),
                ) {
                    Ok(_) => return say.text(key!("tui-pair-denied"), &[]),
                    Err(e) if e.code == "pair.unknown" => {
                        return say.text(key!("tui-pair-gone"), &[])
                    }
                    // The link is gone: the card says so and offers no answer; leaving still works.
                    Err(e) if e.code == "client.unreachable" => link_up = false,
                    Err(e) if agora_tui::not_relayed(&e) => {
                        return say.text(key!("tui-not-relayed"), &[])
                    }
                    Err(e) if agora_tui::outcome_uncertain(&e.code) => {
                        return say.text(key!("tui-answer-uncertain"), &[])
                    }
                    Err(e) => return fail(e.code),
                }
            }
            Outcome::Approve { replace } => {
                match session.command_info(
                    "",
                    WireCommand::PairApprove(agora_protocol::v1::PairApprove {
                        pair_id: card.pair_id.clone(),
                        replace,
                        endorsement: None,
                    }),
                    Duration::from_secs(5),
                ) {
                    Ok(_) => return say.text(key!("tui-pair-answer-sent"), &[]),
                    // The hub kept the request open and said the name belongs to a machine: the card now offers Replace, and
                    // approving takes both keys again.
                    Err(e)
                        if e.code == "pair.state"
                            && matches!(
                                e.params.get("state").and_then(|v| v.value.as_ref()),
                                Some(Value::Str(s)) if s == "name_in_use"
                            ) =>
                    {
                        card.taken = true;
                        ask.c.pair.mark_taken(&card.pair_id);
                        dialog.name_taken();
                    }
                    Err(e) if e.code == "pair.unknown" => {
                        return say.text(key!("tui-pair-gone"), &[])
                    }
                    Err(e) if e.code == "client.unreachable" => link_up = false,
                    Err(e) if agora_tui::not_relayed(&e) => {
                        return say.text(key!("tui-not-relayed"), &[])
                    }
                    Err(e) if agora_tui::outcome_uncertain(&e.code) => {
                        return say.text(key!("tui-answer-uncertain"), &[])
                    }
                    Err(e) => return fail(e.code),
                }
            }
        }
    }
}

/// Answers the first waiting approval. Returns the line to show.
pub(super) fn answer(
    say: &Say,
    session: &mut Session,
    snapshot: &Snapshot,
    selected: &str,
    answer: Answer,
) -> String {
    match agora_tui::client::answered_approval(snapshot, Some(selected)).cloned() {
        Some(a) => answer_request(say, session, snapshot, &a, answer),
        None => String::new(),
    }
}

/// Answers exactly the request `a`: refused first when it does not offer that answer (ADR-0101), otherwise signed and sent. Returns
/// the line to show.
pub(super) fn answer_request(
    say: &Say,
    session: &mut Session,
    snapshot: &Snapshot,
    a: &agora_protocol::v1::ApprovalSnapshot,
    answer: Answer,
) -> String {
    // ADR-0101: an answer the request does not offer is never sent; the line says which one it offers.
    if let Some(id) = agora_tui::client::not_offered(a, answer) {
        return say.text(id, &[]);
    }
    let Some(device) = device() else {
        return say.text(
            key!("tui-answer-failed"),
            &[("code", Arg::Str("device".into()))],
        );
    };
    match session.resolve_request_info(a, &device, answer) {
        Ok(()) => say.text(
            match answer {
                Answer::Allow => key!("tui-allowed"),
                Answer::AllowAlways => {
                    agora_tui::client::always_text(key!("tui-allowed-always"), false)
                }
                Answer::Deny => key!("tui-denied"),
            },
            &[],
        ),
        Err(e) if e.code == "approval.signature_invalid" => {
            // The machine of the agent that asked.
            let node = a.agent_id.split_once('/').map_or("", |(n, _)| n);
            not_trusted(
                say,
                &device,
                node_binary(snapshot, node).as_deref(),
                node_os(snapshot, node),
            )
        }
        Err(e) => session
            .late_answer(&a.approval_id, &e)
            .map(|id| say.text(id, &[]))
            .or_else(|| not_taken(say, &e.code, true))
            .unwrap_or_else(|| {
                if agora_tui::not_relayed(&e) {
                    say.text(key!("tui-not-relayed"), &[])
                } else {
                    answer_error(say, e.code)
                }
            }),
    }
}

/// ADR-0110: a prompt (`answer` false) or an approval answer the agent did not take, in words with the next step: wait (it did not
/// answer in time: a prompt stays and may still be worked on, a request stays open to answer again), or start the agent again (it
/// stopped). `None` for any other code (the caller says its general sentence).
pub(super) fn not_taken(say: &Say, code: &str, answer: bool) -> Option<String> {
    match code {
        "adapter.no_answer" if answer => Some(say.text(key!("tui-answer-no-answer"), &[])),
        "adapter.no_answer" => Some(say.text(key!("tui-agent-no-answer"), &[])),
        "adapter.agent_exited" => Some(say.text(key!("tui-agent-exited"), &[])),
        _ => None,
    }
}

/// ADR-0059 decision 5: before y allows the start request `selected` points at whose helper would act without asking, a confirmation
/// answered with its own key, `s`: a held or repeated y (the key that opened it) never confirms but keeps asking, as does any other key
/// and no key at all; nothing is answered then. `true` when there is nothing to confirm or the user pressed s.
pub(super) fn confirm_skipping_start(
    say: &Say,
    s: &Snapshot,
    selected: &str,
    text: agora_tui::render::Text<'_>,
    ask: &mut dyn Asker,
) -> bool {
    let Some(a) = agora_tui::client::answered_approval(s, Some(selected)) else {
        return true;
    };
    confirm_skipping_request(say, a, text, ask)
}

/// [`confirm_skipping_start`] for exactly the request `a`.
pub(super) fn confirm_skipping_request(
    say: &Say,
    a: &agora_protocol::v1::ApprovalSnapshot,
    text: agora_tui::render::Text<'_>,
    ask: &mut dyn Asker,
) -> bool {
    let Some(names) = agora_tui::render::start_skipping_options(&a.action, &a.detail, text) else {
        return true;
    };
    let question = lines_of(&say.text(
        key!("tui-start-approval-confirm-skip"),
        &[("name", Arg::Str(names))],
    ));
    ask.answer(&question, Duration::from_secs(60)) == Some(b's')
}

/// The `agent.start` request y would answer when it does not fit the split view at the terminal's size now and was not read whole in
/// the reader (ADR-0057): y must not allow it yet.
pub(super) fn start_unread(
    s: &Snapshot,
    selected: &str,
    color: bool,
    drawn: &Drawn,
    text: agora_tui::render::Text<'_>,
    (cols, rows): (u16, u16),
) -> Option<agora_protocol::v1::ApprovalSnapshot> {
    let view = View {
        snapshot: s,
        selected,
        screen: None,
        notice: "",
        color,
        cols,
        rows,
        now_ms: now_ms(),
        viewer: false,
    };
    match start_card_fit(&view, text) {
        Some((a, false)) if !drawn.read(&a.approval_id) => Some(a.clone()),
        _ => None,
    }
}

/// The full-screen reader of a start request (ADR-0057). Returns whether its last line was in view before the reader was left.
pub(super) fn read_start(
    a: &agora_protocol::v1::ApprovalSnapshot,
    ask: &mut dyn Asker,
    text: agora_tui::render::Text<'_>,
    viewer: bool,
) -> bool {
    read_start_with_hint(
        a,
        ask,
        text,
        (!viewer).then_some(key!("tui-split-answer-read")),
    )
}

pub(super) fn read_start_with_hint(
    a: &agora_protocol::v1::ApprovalSnapshot,
    ask: &mut dyn Asker,
    text: agora_tui::render::Text<'_>,
    hint: Option<&str>,
) -> bool {
    read_request_rows(
        ask,
        text,
        |cols| {
            // The reader takes no answer, so its card names the way to one instead of the keys the side panel names.
            let width = usize::from(cols).saturating_sub(3);
            let mut lines = start_card_lines_for(a, width, text, true)?;
            if let Some(hint) = hint {
                lines.push(String::new());
                lines.push(text(hint, &[]));
            }
            Some(lines)
        },
        || agora_platform::terminal_size().unwrap_or((100, 30)),
    )
}

/// Reviews the request page by page. A size change starts the review over because the same row number can now mean different text.
pub(super) fn read_request_rows(
    ask: &mut dyn Asker,
    text: agora_tui::render::Text<'_>,
    lines_at: impl Fn(u16) -> Option<Vec<String>>,
    size: impl Fn() -> (u16, u16),
) -> bool {
    let mut top = 0usize;
    let mut seen_end = false;
    let mut last_size = None;
    let mut lines = Vec::new();
    loop {
        let (cols, rows) = size();
        if cols < 3 || rows < 3 {
            return false;
        }
        if last_size.replace((cols, rows)) != Some((cols, rows)) {
            top = 0;
            seen_end = false;
            let Some(contents) = lines_at(cols) else {
                return false;
            };
            lines = agora_tui::split::reader_rows(&contents, cols);
        }
        let room = usize::from(rows - 1);
        top = top.min(lines.len().saturating_sub(room));
        let (out, end) = reader_frame(&lines, top, cols, rows, text);
        seen_end |= end;
        ask.frame(out.as_bytes());
        // Arrow keys come as j / k (`read_key`); Esc as itself. A resized window draws the reader again for its size.
        let k = match key_or_resize(ask.rx(), Duration::from_secs(300)) {
            Some(Some(k)) => k,
            Some(None) => continue,
            None => return false,
        };
        if size() != (cols, rows) {
            continue;
        }
        match k {
            b'j' => top += 1,
            b'k' => top = top.saturating_sub(1),
            b' ' => top += room,
            b'q' => return seen_end,
            3 | 0x1b => return false,
            _ => {}
        }
    }
}

pub(super) const GRANT_TTL: Duration = Duration::from_secs(60 * 60);

/// Where the `agora` program of `node` is when it is not in that machine's `PATH`, as its folder and file (ADR-0069
/// `NodeSnapshot.binary`): the hub's owner receives the full path and is shown its last two parts; everyone else receives the file
/// name alone, which says nothing about where it is, so `None` then, as when it is in the `PATH` or the machine is older.
pub(super) fn node_binary(snapshot: &Snapshot, node: &str) -> Option<String> {
    let full = snapshot
        .nodes
        .iter()
        .find(|n| n.node_id == node)
        .map(|n| n.binary.as_str())
        .filter(|b| !b.is_empty())?;
    let sep = if full.contains('\\') { '\\' } else { '/' };
    let mut parts = full.rsplit(sep).filter(|p| !p.is_empty());
    let file = parts.next()?;
    let folder = parts.next()?;
    Some(format!("{folder}{sep}{file}"))
}

/// The system of `node` as its own record says (`NodeSnapshot.os`: `windows`, `macos`, `linux`), when it says one.
pub(super) fn node_os<'s>(snapshot: &'s Snapshot, node: &str) -> Option<&'s str> {
    snapshot
        .nodes
        .iter()
        .find(|n| n.node_id == node)
        .map(|n| n.os.as_str())
        .filter(|os| !os.is_empty())
}

/// This device is not trusted by `node`: how to trust it there, naming where its `agora` program is when the machine said so.
/// `os` is that machine's system (it may differ from the one this terminal runs on): it chooses how the command names the program;
/// unknown, the notice says both.
pub(super) fn not_trusted(
    say: &Say,
    device: &Device,
    binary: Option<&str>,
    os: Option<&str>,
) -> String {
    let mut args = vec![
        ("id", Arg::Str(device.id.clone())),
        ("key", Arg::Str(device.public_key_hex())),
        ("fingerprint", Arg::Str(device.fingerprint())),
    ];
    match binary {
        Some(b) => {
            // t-19128 N2: the program is not in that machine's `PATH`, so the command runs it from its folder, spelled as that
            // machine spells it, and `c` copies exactly this (`trust_command_in`).
            args.push(("binary", Arg::Str(plain(b))));
            let program = match os {
                Some("windows") => TRUST_PROGRAMS[0],
                Some(_) => TRUST_PROGRAMS[1],
                None => return say.text(key!("tui-not-trusted-at-any"), &args),
            };
            args.push(("command", Arg::Str(trust_command_with(program, device))));
            say.text(key!("tui-not-trusted-at"), &args)
        }
        None => say.text(key!("tui-not-trusted"), &args),
    }
}

/// A machine refused until its owner allows it (ADR-0041). Asks, and on `y` signs a grant with this device's key. `Ok(true)` means it
/// was given and the action can be repeated; `Ok(false)` that the user said no; `Err` is the line to show.
pub(super) fn ask_grant(
    say: &Say,
    session: &mut Session,
    ask: &mut dyn Asker,
    node: &str,
    scope: &str,
    commands: &[&str],
) -> Result<bool, String> {
    let question = lines_of(&grant_question(say, scope, commands));
    if fresh_key(ask, &question, Duration::from_secs(30)) != Some(b'y') {
        return Ok(false);
    }
    let fail = |code: String| say.text(key!("tui-answer-failed"), &[("code", Arg::Str(code))]);
    let device = device().ok_or_else(|| fail("device".into()))?;
    match session.grant(node, &device, scope, commands, GRANT_TTL) {
        Ok(()) => Ok(true),
        // No snapshot here: the general sentence.
        Err(code) if code == "approval.signature_invalid" => {
            Err(not_trusted(say, &device, None, None))
        }
        Err(code) => Err(answer_error(say, code)),
    }
}

/// The question for a grant of `commands` on `scope` (#810): it names the agent and what is allowed, and is the same set that gets
/// signed. A set this table does not know is asked in the general words, so nothing is ever signed that no sentence names.
pub(super) fn grant_question(say: &Say, scope: &str, commands: &[&str]) -> String {
    let agent = [(
        "agent",
        // Written to the screen as it is: no control character of an id reaches the terminal.
        Arg::Str(plain(scope.strip_prefix("agent:").unwrap_or(scope)).replace('\n', " ")),
    )];
    match commands {
        ["terminal.input"] => say.text(key!("tui-grant-ask-typing"), &agent),
        ["agent.prompt"] => say.text(key!("tui-grant-ask-prompt"), &agent),
        ["agent.stop"] => say.text(key!("tui-grant-ask-stop"), &agent),
        ["agent.set_mode"] => say.text(key!("tui-grant-ask-mode"), &agent),
        ["agent.set_model"] => say.text(key!("tui-grant-ask-model"), &agent),
        ["task.dispatch"] => say.text(key!("tui-grant-ask-give"), &agent),
        _ => say.text(key!("tui-grant-ask"), &[]),
    }
}

/// Asks `lines` once and waits up to `wait` for one key after it (ADR-0063): the question is drawn once, then every key typed until
/// it was on the screen (meant for an agent, a `y` among them, also one that came while it was drawn) is set aside, so only an answer
/// after it counts; the terminal frames pastes for as long as it is asked (whatever the console's mouse setting), and a paste never
/// answers.
pub(super) fn fresh_key(ask: &mut dyn Asker, lines: &[String], wait: Duration) -> Option<u8> {
    let framed = bracketed_paste(true);
    let answer = ask.answer(lines, wait);
    bracketed_paste(framed);
    answer
}

/// Lets `tracker` see keys that were forwarded to an agent, so it knows whether a bracketed paste is open at the end of them.
pub(super) fn track_forwarded(tracker: &mut Parser, bytes: &[u8]) {
    let _ = tracker.push(bytes);
}

/// Sets aside every key typed so far by reading it through `parser` and dropping what it makes: a bracketed paste that began
/// before, or begins among them, keeps its framing (its text stays a paste, and the parser leaves paste mode at its end marker).
pub(super) fn set_aside_keys(parser: &mut Parser, rx: &mpsc::Receiver<u8>) {
    let mut bytes = Vec::new();
    while let Ok(b) = rx.try_recv() {
        bytes.push(b);
    }
    let _ = parser.push(&bytes);
}

/// The answer in one read of the keyboard: only when it is exactly one key or click, never a paste nor several keys at once.
pub(super) fn one_answer(events: &[AppEvent], area: Area, lines: &[String]) -> Option<u8> {
    // Pointer motion with no button is the terminal's report, not the user's answer: it neither answers nor spoils one that came
    // in the same read.
    let deliberate: Vec<&AppEvent> = events
        .iter()
        .filter(|e| {
            !matches!(
                e,
                AppEvent::Mouse(agora_tui::app::Mouse {
                    kind: agora_tui::app::MouseKind::Move,
                    ..
                })
            )
        })
        .collect();
    match deliberate.as_slice() {
        [e] if !matches!(e, AppEvent::Paste(_)) => agora_tui::app::dialog_key(e, area, lines),
        _ => None,
    }
}

/// Reads the keyboard through `parser` (a paste keeps its framing) until [`one_answer`] gives an answer or `wait` is over.
pub(super) fn read_answer(
    parser: &mut Parser,
    rx: &mpsc::Receiver<u8>,
    lines: &[String],
    wait: Duration,
) -> Option<u8> {
    let start = Instant::now();
    loop {
        let left = wait.saturating_sub(start.elapsed());
        if left.is_zero() {
            return None;
        }
        let events = match wait_key(rx, left.min(Duration::from_millis(50))) {
            Ok(b) => {
                let mut bytes = vec![b];
                while let Ok(b) = rx.try_recv() {
                    bytes.push(b);
                }
                parser.push(&bytes)
            }
            Err(mpsc::RecvTimeoutError::Timeout) => parser.flush(),
            Err(mpsc::RecvTimeoutError::Disconnected) => return None,
        };
        if let Some(k) = one_answer(&events, window_area(), lines) {
            return Some(k);
        }
    }
}

/// What `action` came to once a refusal for a missing grant was handled.
pub(super) enum Tried<T> {
    Done(Result<T, String>),
    /// The user did not allow it.
    Declined,
    /// Asking failed; the line to show.
    Line(String),
}

/// Runs `action`; when the machine wants a grant first, asks the user and, if given, runs it once more.
pub(super) fn with_grant<T>(
    say: &Say,
    session: &mut Session,
    ask: &mut dyn Asker,
    (node, scope, commands): (&str, &str, &[&str]),
    mut action: impl FnMut(&mut Session) -> Result<T, String>,
) -> Tried<T> {
    let first = action(session);
    if !first
        .as_ref()
        .is_err_and(|c| c == "approval.grant_required")
    {
        return Tried::Done(first);
    }
    match ask_grant(say, session, ask, node, scope, commands) {
        Ok(true) => Tried::Done(action(session)),
        Ok(false) => Tried::Declined,
        Err(line) => Tried::Line(line),
    }
}

// What a grant asks for is the least the refused action needs, never more (#810, what the web client asks for too): one command each.
/// Keys typed into an agent's terminal (`attach`, and the grant key Ctrl-] then g, whose notice names typing).
pub(super) const TYPING_INPUT: [&str; 1] = ["terminal.input"];
/// A message sent to an agent in a chat pane.
pub(super) const PROMPT: [&str; 1] = ["agent.prompt"];
/// Stopping an agent.
pub(super) const STOP: [&str; 1] = ["agent.stop"];
/// ADR-0095: giving a board task to an agent (a grant for that agent, as the web window asks).
pub(super) const GIVE: [&str; 1] = ["task.dispatch"];

/// Names of the machines trusting `device_id` that a device-approval card lists (using the owner's `display_name` when set).
pub(super) fn vouching_machines(snapshot: Option<&Snapshot>, device_id: &str) -> Vec<String> {
    snapshot
        .map(|s| {
            s.nodes
                .iter()
                .filter(|n| n.trusted_device_ids.iter().any(|id| id == device_id))
                .map(|n| plain(agora_tui::split::machine_name(n)))
                .collect()
        })
        .unwrap_or_default()
}
