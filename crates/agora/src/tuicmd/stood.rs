//! Which requests the person has before them: an answer key counts only for a request that was drawn, and stood there long enough to be
//! read. The list of requests can change between the last picture and the key; the key then meant the request that was on the screen.

use super::*;

/// How long a request has to stand on the screen before a key answers it at once.
pub(super) const STAND_FOR: Duration = Duration::from_millis(600);

/// The requests of the last picture, by their ids.
#[derive(Default)]
pub(super) struct Drawn(Vec<DrawnRequest>);

struct DrawnRequest {
    id: String,
    /// All of it was in view, so a key may answer it without the request box.
    whole: bool,
    since: Instant,
    read: bool,
    covered: bool,
}

/// What the last picture showed of a request.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Seen {
    /// Nothing: the key was meant for another request, or for none.
    Not,
    /// It came on the screen a moment ago.
    JustNow {
        whole: bool,
    },
    Stood {
        whole: bool,
    },
}

impl Drawn {
    /// A picture with these requests came on the screen. One that stood in the picture before, in view as it is now, goes on standing.
    pub(super) fn show(&mut self, requests: Vec<(String, bool)>, now: Instant) {
        let before = std::mem::take(&mut self.0);
        for (id, whole) in requests {
            if let Some(known) = self.0.iter_mut().find(|r| r.id == id) {
                known.whole |= whole;
                continue;
            }
            self.0.push(DrawnRequest {
                id,
                whole,
                since: now,
                read: false,
                covered: false,
            });
        }
        for r in &mut self.0 {
            if let Some(b) = before.iter().find(|b| b.id == r.id) {
                r.read = b.read;
                if !b.covered && b.whole == r.whole {
                    r.since = b.since;
                }
            }
        }
    }

    /// A picture with the list of commands over it: a request that came under the list was not read, one that was there before was.
    pub(super) fn show_covered(&mut self, mut requests: Vec<(String, bool)>, now: Instant) {
        requests.retain(|(id, _)| self.0.iter().any(|r| r.id == *id));
        self.show(requests, now);
    }

    /// A dialog hides the requests. Keep the reading, but start the quiet interval anew when uncovered.
    pub(super) fn cover(&mut self) {
        for r in &mut self.0 {
            r.covered = true;
        }
    }

    /// A reading follows this request across a resize, never across its disappearance.
    pub(super) fn mark_read(&mut self, id: &str) {
        if let Some(r) = self.0.iter_mut().find(|r| r.id == id) {
            r.read = true;
        }
    }

    pub(super) fn read(&self, id: &str) -> bool {
        self.0.iter().any(|r| r.id == id && r.read)
    }

    /// Whether the last picture showed a request at all.
    pub(super) fn any(&self) -> bool {
        self.0.iter().any(|r| !r.covered)
    }

    /// A key meant to answer `id` was refused: its time starts again, so a key held down, or pressed in haste, answers it never. Only
    /// such a key does this, and only for that request.
    pub(super) fn refused(&mut self, id: &str, now: Instant) {
        for r in self.0.iter_mut().filter(|r| r.id == id) {
            r.since = now;
        }
    }

    pub(super) fn seen(&self, id: &str, now: Instant) -> Seen {
        match self.0.iter().find(|r| !r.covered && r.id == id) {
            None => Seen::Not,
            Some(r) if now.saturating_duration_since(r.since) < STAND_FOR => {
                Seen::JustNow { whole: r.whole }
            }
            Some(r) => Seen::Stood { whole: r.whole },
        }
    }
}

/// Asks for the answer to a request in its own box, drawn here. The box comes under the person's keys too: an answer counts once the box
/// stood [`STAND_FOR`], one before that starts the time again and the box says so. Every other key leaves at once.
pub(super) fn request_key(
    say: &Say,
    ask: &mut dyn Asker,
    lines: &[String],
    wait: Duration,
) -> Option<u8> {
    let start = Instant::now();
    ask.show(lines);
    ask.discard();
    let mut shown = lines.to_vec();
    let mut since = Instant::now();
    loop {
        let key = ask.answer_more(&shown, wait.saturating_sub(start.elapsed()));
        let early = since.elapsed() < STAND_FOR;
        if !early || agora_tui::client::box_answer(key).is_none() {
            return key;
        }
        let again = with_look_again(say, lines);
        if shown != again {
            shown = again;
            ask.show(&shown);
        }
        since = Instant::now();
    }
}

/// The lines of a request's box that also say to look again: in the empty line above its keys, or in place of the keys where the box has
/// no such line. It takes no more room, since whether the box shows all of the request is judged from its lines.
pub(super) fn with_look_again(say: &Say, lines: &[String]) -> Vec<String> {
    let words = say.text(key!("tui-look-again"), &[]);
    let mut lines = lines.to_vec();
    match lines.iter().rposition(String::is_empty) {
        Some(i) if i + 2 == lines.len() => lines[i] = words,
        _ => {
            lines.pop();
            lines.push(words);
        }
    }
    lines
}

/// Whether the inspector shows all of `lines`.
pub(super) fn lines_fit(lines: &[String], inspector: Area) -> bool {
    inspector.width > 0
        && lines.len() <= usize::from(inspector.height)
        && lines.iter().all(|line| {
            !line.contains('\n') && agora_tui::app::text_width(line) <= usize::from(inspector.width)
        })
}

/// Whether the inspector shows all of `a`, the request it displays. The card of a request to start an agent is cut to the room there is
/// and says itself whether it is whole (`start`).
pub(super) fn inspector_shows(
    a: &agora_protocol::v1::ApprovalSnapshot,
    lines: &[String],
    start: Option<&(String, bool)>,
    inspector: Area,
) -> bool {
    let uncut = a.action != "agent.start" || start_read_in_inspector(true, start, &a.approval_id);
    uncut && lines_fit(lines, inspector)
}

/// The requests a picture of the console shows whose inspector holds `details`: the inspector's own, and the one of the agent in front,
/// whose tab answers it (`chat_whole`: its conversation shows all of it). One that is only marked in the list counts as shown, not whole:
/// its key opens the request box.
pub(super) fn console_requests(
    c: &Console,
    details: &[String],
    start: Option<&(String, bool)>,
    area: Area,
    chat_whole: Option<&str>,
) -> Vec<(String, bool)> {
    let Some(s) = c.snapshot.as_ref() else {
        return Vec::new();
    };
    let tab = c.app.focus == agora_tui::app::Focus::Terminal;
    let mut shown = Vec::new();
    if let Some(a) = displayed_request(s, &c.selected, tab) {
        let whole = inspector_shows(a, details, start, c.app.areas(area).inspector);
        shown.push((a.approval_id.clone(), whole));
    }
    if let Some(a) = c.app.active_agent().and_then(|agent| waiting_for(s, agent)) {
        let whole = chat_whole == Some(a.approval_id.as_str());
        shown.push((a.approval_id.clone(), whole));
    }
    // The one a command names with the keyboard in a tab: it opens the request box, or goes nowhere.
    if let Some(a) = agora_tui::client::answered_approval(s, Some(&c.selected)) {
        shown.push((a.approval_id.clone(), false));
    }
    shown
}

/// Whether y / n may answer in the earlier split view: the request they name stood in the last picture, or there is none to answer and
/// none was drawn. A key it refuses starts that request's time again.
pub(super) fn split_may_answer(
    s: &Snapshot,
    selected: &str,
    drawn: &mut Drawn,
    now: Instant,
) -> bool {
    match agora_tui::client::answered_approval(s, Some(selected)) {
        Some(a) if matches!(drawn.seen(&a.approval_id, now), Seen::Stood { .. }) => true,
        Some(a) => {
            drawn.refused(&a.approval_id, now);
            false
        }
        None => !drawn.any(),
    }
}

/// The request a picture of the earlier split view answers.
pub(super) fn split_requests(s: &Snapshot, selected: &str) -> Vec<(String, bool)> {
    agora_tui::client::answered_approval(s, Some(selected))
        .map(|a| (a.approval_id.clone(), true))
        .into_iter()
        .collect()
}
