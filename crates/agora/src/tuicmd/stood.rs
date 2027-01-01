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
            });
        }
        for r in &mut self.0 {
            if let Some(b) = before.iter().find(|b| b.id == r.id && b.whole == r.whole) {
                r.since = b.since;
            }
        }
    }

    /// A picture with the list of commands over it: a request that came under the list was not read, one that was there before was.
    pub(super) fn show_covered(&mut self, mut requests: Vec<(String, bool)>, now: Instant) {
        requests.retain(|(id, _)| self.0.iter().any(|r| r.id == *id));
        self.show(requests, now);
    }

    /// Whether the last picture showed a request at all.
    pub(super) fn any(&self) -> bool {
        !self.0.is_empty()
    }

    pub(super) fn seen(&self, id: &str, now: Instant) -> Seen {
        match self.0.iter().find(|r| r.id == id) {
            None => Seen::Not,
            Some(r) if now.saturating_duration_since(r.since) < STAND_FOR => {
                Seen::JustNow { whole: r.whole }
            }
            Some(r) => Seen::Stood { whole: r.whole },
        }
    }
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
/// none was drawn.
pub(super) fn split_may_answer(s: &Snapshot, selected: &str, drawn: &Drawn, now: Instant) -> bool {
    match agora_tui::client::answered_approval(s, Some(selected)) {
        Some(a) => matches!(drawn.seen(&a.approval_id, now), Seen::Stood { .. }),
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
