//! ADR-0154: the start dialog's question of which conversation an agent starts with. "New conversation" (1 or Enter, the default)
//! starts as before; an earlier conversation of the kind in the chosen folder, as the machine listed it (`AgentSessions`), starts with
//! the tool's own resume. One an agent of the machine holds is listed with that agent but is not started again: picking it says which
//! agent has it. Pure: the list, the keys and the drawing are the caller's.

use agora_i18n::{key, Arg};
use agora_protocol::v1::{NativeSession, NativeSessionOpenState};

use crate::render::{plain, Text};

/// The capability a machine publishes when it lists a kind's conversations and starts a picked one (`AgentLaunch.resume_session_id`).
pub const CAPABILITY: &str = "agent.sessions.v1";
/// Most rows kept from one answer (the machine sends at most this many).
pub const MAX_ROWS: usize = 50;
/// Earlier conversations numbered on one page (2 to 9; 1 is always "New conversation").
pub const PAGE: usize = 8;
/// Longest title shown, in characters (the machine cuts it there too).
const TITLE_CHARS: usize = 80;

/// Whether an agent of the machine holds the conversation.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum State {
    /// No agent of the machine has it.
    None,
    /// An agent runs it: it cannot be started a second time.
    Running,
    /// An agent a restart stopped has it: that agent's own Resume brings it back.
    Interrupted,
    /// An agent the machine lost track of may still run it: refused like a running one.
    StillRunning,
    /// No agent of the machine has it, but it changed a moment ago: it may be open in another terminal.
    Recent,
}

impl State {
    /// Whether a new start may take it.
    pub fn startable(self) -> bool {
        matches!(self, State::None | State::Recent)
    }
}

/// One earlier conversation as the question lists it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Row {
    /// The tool's own id of the conversation.
    pub id: String,
    /// The person's first message, made plain and cut (empty: none).
    pub title: String,
    pub updated_at_ms: u64,
    pub state: State,
    /// The machine's agent that holds it (only for the states that have one).
    pub agent_id: String,
}

/// What the machine accepts as a conversation id (`argv_safe` there): a letter or digit, then letters, digits, `.`, `_`, `-`; at most
/// 128 bytes.
pub fn is_session_id(s: &str) -> bool {
    s.len() <= 128
        && s.chars().next().is_some_and(|c| c.is_ascii_alphanumeric())
        && s.chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | '-'))
}

/// The rows of an `AgentSessionsResult`: well-formed ids only, each once, at most [`MAX_ROWS`], in the machine's order (newest first);
/// titles made plain and cut; an agent named only for the states that have one.
pub fn rows(list: Vec<NativeSession>) -> Vec<Row> {
    let mut out: Vec<Row> = Vec::new();
    for s in list {
        if out.len() >= MAX_ROWS {
            break;
        }
        if !is_session_id(&s.session_id) || out.iter().any(|r| r.id == s.session_id) {
            continue;
        }
        let state = match NativeSessionOpenState::try_from(s.open_state) {
            Ok(NativeSessionOpenState::Running) => State::Running,
            Ok(NativeSessionOpenState::Interrupted) => State::Interrupted,
            Ok(NativeSessionOpenState::StillRunning) => State::StillRunning,
            Ok(NativeSessionOpenState::Recent) => State::Recent,
            _ => State::None,
        };
        let agent_id = if matches!(state, State::None | State::Recent) {
            String::new()
        } else {
            plain(&s.open_agent_id).chars().take(64).collect()
        };
        out.push(Row {
            id: s.session_id,
            title: cut(&plain(&s.title)),
            updated_at_ms: s.updated_at_ms,
            state,
            agent_id,
        });
    }
    out
}

fn cut(text: &str) -> String {
    let text = text.trim();
    if text.chars().count() <= TITLE_CHARS {
        return text.to_string();
    }
    let mut out: String = text.chars().take(TITLE_CHARS - 1).collect();
    out.push('…');
    out
}

/// What a key in the question did.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Choice {
    /// Draw the question again (`n` turned the page, or a key that means nothing here).
    Ask,
    /// A new conversation.
    New,
    /// This earlier conversation (its id).
    Earlier(String),
    /// A conversation an agent of the machine holds: no start; the line names that agent.
    Held(Row),
    /// Esc, `q` or Ctrl-C: no start.
    Cancelled,
}

/// The question, a page at a time.
#[derive(Clone, Debug)]
pub struct Pick {
    rows: Vec<Row>,
    /// The code of an answer that failed: said in the question, which still offers a new conversation.
    failed: Option<String>,
    page: usize,
}

impl Pick {
    /// The question for `rows`, or for a list that could not be read (`failed`, an error code). `None` when there is nothing to ask:
    /// no earlier conversation and no failure.
    pub fn new(rows: Vec<Row>, failed: Option<String>) -> Option<Self> {
        (!rows.is_empty() || failed.is_some()).then_some(Self {
            rows,
            failed,
            page: 0,
        })
    }

    fn pages(&self) -> usize {
        self.rows.len().div_ceil(PAGE).max(1)
    }

    fn shown(&self) -> &[Row] {
        let from = (self.page * PAGE).min(self.rows.len());
        &self.rows[from..(from + PAGE).min(self.rows.len())]
    }

    /// The lines to draw at `now_ms`.
    pub fn lines(&self, t: Text<'_>, now_ms: u64) -> Vec<String> {
        let mut out = vec![t(key!("tui-session-question"), &[]), String::new()];
        out.push(t(
            key!("tui-start-item"),
            &[
                ("n", Arg::Num(1)),
                ("name", Arg::Str(t(key!("tui-session-new"), &[]))),
            ],
        ));
        for (i, r) in self.shown().iter().enumerate() {
            let title = if r.title.is_empty() {
                t(key!("tui-session-untitled"), &[])
            } else {
                r.title.clone()
            };
            let mut name = format!("{title} · {}", ago(now_ms, r.updated_at_ms, t));
            let agent = [("agent", Arg::Str(r.agent_id.clone()))];
            let badge = match r.state {
                State::None => None,
                State::Running | State::StillRunning => Some(t(key!("tui-session-open"), &agent)),
                State::Interrupted => Some(t(key!("tui-session-interrupted"), &agent)),
                State::Recent => Some(t(key!("tui-session-recent"), &[])),
            };
            if let Some(b) = badge {
                name.push_str(" · ");
                name.push_str(&b);
            }
            out.push(t(
                key!("tui-start-item"),
                &[("n", Arg::Num(i as i64 + 2)), ("name", Arg::Str(name))],
            ));
        }
        if let Some(code) = &self.failed {
            out.push(String::new());
            out.push(t(
                key!("tui-session-failed"),
                &[("code", Arg::Str(plain(code)))],
            ));
        }
        if self.pages() > 1 {
            out.push(String::new());
            out.push(t(
                key!("tui-session-page"),
                &[
                    ("page", Arg::Num(self.page as i64 + 1)),
                    ("pages", Arg::Num(self.pages() as i64)),
                ],
            ));
        }
        out
    }

    /// What key `k` did.
    pub fn key(&mut self, k: u8) -> Choice {
        match k {
            b'\r' | b'\n' | b'1' => Choice::New,
            0x1b | b'q' | 3 => Choice::Cancelled,
            b'n' => {
                self.page = (self.page + 1) % self.pages();
                Choice::Ask
            }
            b'2'..=b'9' => match self.shown().get(usize::from(k - b'2')) {
                Some(r) if r.state.startable() => Choice::Earlier(r.id.clone()),
                Some(r) => Choice::Held(r.clone()),
                None => Choice::Ask,
            },
            _ => Choice::Ask,
        }
    }
}

/// How long ago `then_ms` was, at `now_ms`, in words (as the panels say it).
fn ago(now_ms: u64, then_ms: u64, t: Text<'_>) -> String {
    let s = now_ms.saturating_sub(then_ms) / 1000;
    let (unit, n) = match s {
        0..=59 => ("s", s),
        60..=3599 => ("min", s / 60),
        3600..=86_399 => ("h", s / 3600),
        _ => ("d", s / 86_400),
    };
    t(
        key!("tui-ago"),
        &[
            ("unit", Arg::Str(unit.into())),
            ("n", Arg::Num(i64::try_from(n).unwrap_or(i64::MAX))),
        ],
    )
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::expect_used)]
    use super::*;

    fn wire(id: &str, title: &str, state: NativeSessionOpenState, agent: &str) -> NativeSession {
        NativeSession {
            session_id: id.into(),
            started_at_ms: 1,
            updated_at_ms: 1_000,
            size_bytes: 10,
            title: title.into(),
            open_state: state as i32,
            open_agent_id: agent.into(),
        }
    }

    fn text(id: &str, args: &[(&str, Arg)]) -> String {
        let args: Vec<String> = args
            .iter()
            .map(|(k, v)| match v {
                Arg::Str(s) => format!("{k}={s}"),
                Arg::Num(n) => format!("{k}={n}"),
            })
            .collect();
        format!("{id}({})", args.join(","))
    }

    #[test]
    fn only_well_formed_ids_are_kept_once_with_plain_cut_titles_and_agents_only_where_held() {
        use NativeSessionOpenState as S;
        let mut list = vec![
            wire("a1", "fix the \u{202e}build\u{1b}[31m", S::None, "agent-9"),
            wire("a1", "again", S::None, ""),
            wire("-rf", "flag", S::None, ""),
            wire("a b", "space", S::None, ""),
            wire("", "empty", S::None, ""),
            wire("b2", &"x".repeat(200), S::Running, "agent-3"),
            wire("c3", "", S::Interrupted, "agent-4"),
            wire("d4", "", S::StillRunning, "agent-5"),
            wire("e5", "", S::Recent, "agent-6"),
            wire(&"f".repeat(129), "", S::None, ""),
        ];
        list.extend((0..60).map(|i| wire(&format!("z{i}"), "", S::None, "")));
        let r = rows(list);
        assert_eq!(r.len(), MAX_ROWS);
        let ids: Vec<&str> = r.iter().take(5).map(|r| r.id.as_str()).collect();
        assert_eq!(ids, ["a1", "b2", "c3", "d4", "e5"]);
        assert!(
            !r[0].title.contains('\u{202e}') && !r[0].title.contains('\u{1b}'),
            "{:?}",
            r[0].title
        );
        assert_eq!((r[0].state, r[0].agent_id.as_str()), (State::None, ""));
        assert_eq!(r[1].title.chars().count(), 80);
        assert!(r[1].title.ends_with('…'));
        assert_eq!(
            (r[1].state, r[1].agent_id.as_str()),
            (State::Running, "agent-3")
        );
        assert_eq!(
            (r[2].state, r[2].agent_id.as_str()),
            (State::Interrupted, "agent-4")
        );
        assert_eq!(
            (r[3].state, r[3].agent_id.as_str()),
            (State::StillRunning, "agent-5")
        );
        assert_eq!((r[4].state, r[4].agent_id.as_str()), (State::Recent, ""));
    }

    #[test]
    fn enter_starts_new_a_number_picks_a_free_one_and_a_held_one_names_its_agent() {
        use NativeSessionOpenState as S;
        assert!(Pick::new(Vec::new(), None).is_none());
        let list = rows(vec![
            wire("a1", "first", S::None, ""),
            wire("b2", "", S::Running, "agent-3"),
            wire("c3", "", S::Interrupted, "agent-4"),
            wire("d4", "", S::Recent, ""),
        ]);
        let mut p = Pick::new(list, None).unwrap();
        let lines = p.lines(&text, 61_000);
        assert_eq!(lines[0], "tui-session-question()");
        assert_eq!(lines[2], "tui-start-item(n=1,name=tui-session-new())");
        assert_eq!(
            lines[3],
            "tui-start-item(n=2,name=first · tui-ago(unit=min,n=1))"
        );
        assert!(
            lines[4].contains("tui-session-open(agent=agent-3)"),
            "{}",
            lines[4]
        );
        assert!(
            lines[5].contains("tui-session-interrupted(agent=agent-4)"),
            "{}",
            lines[5]
        );
        assert!(
            lines[6].contains("tui-session-untitled()")
                && lines[6].contains("tui-session-recent()"),
            "{}",
            lines[6]
        );
        assert_eq!(lines.len(), 7, "one page, no page line");
        assert_eq!(p.key(b'\r'), Choice::New);
        assert_eq!(p.key(b'1'), Choice::New);
        assert_eq!(p.key(b'2'), Choice::Earlier("a1".into()));
        assert_eq!(p.key(b'5'), Choice::Earlier("d4".into()));
        assert!(matches!(p.key(b'3'), Choice::Held(r) if r.agent_id == "agent-3"));
        assert!(matches!(p.key(b'4'), Choice::Held(r) if r.agent_id == "agent-4"));
        assert_eq!(p.key(b'6'), Choice::Ask);
        assert_eq!(p.key(b'x'), Choice::Ask);
        assert_eq!(p.key(0x1b), Choice::Cancelled);
        assert_eq!(p.key(b'q'), Choice::Cancelled);
    }

    #[test]
    fn pages_of_eight_turn_with_n_and_a_failed_list_still_offers_a_new_one() {
        let list = rows(
            (0..19)
                .map(|i| wire(&format!("s{i}"), "", NativeSessionOpenState::None, ""))
                .collect(),
        );
        let mut p = Pick::new(list, None).unwrap();
        assert!(p.lines(&text, 0).last().unwrap().contains("page=1,pages=3"));
        assert_eq!(p.key(b'9'), Choice::Earlier("s7".into()));
        assert_eq!(p.key(b'n'), Choice::Ask);
        assert_eq!(p.key(b'2'), Choice::Earlier("s8".into()));
        p.key(b'n');
        assert_eq!(p.key(b'4'), Choice::Earlier("s18".into()));
        assert_eq!(p.key(b'5'), Choice::Ask);
        p.key(b'n');
        assert_eq!(p.key(b'2'), Choice::Earlier("s0".into()), "the pages wrap");

        let mut failed = Pick::new(Vec::new(), Some("node.timeout".into())).unwrap();
        let lines = failed.lines(&text, 0);
        assert_eq!(
            lines.last().unwrap(),
            "tui-session-failed(code=node.timeout)"
        );
        assert_eq!(failed.key(b'\r'), Choice::New);
        assert_eq!(failed.key(b'2'), Choice::Ask);
    }

    #[test]
    fn only_distinct_rows_consume_slots_and_the_first_copy_wins() {
        use NativeSessionOpenState as S;
        let id = format!("2._-{}", "x".repeat(124));
        let mut input = vec![
            wire(&id, "newest", S::None, ""),
            wire(&id, "older", S::Running, "agent-2"),
            wire(&format!("{id}x"), "too long", S::None, ""),
        ];
        input.extend((1..=50).map(|i| wire(&format!("s{i}"), "", S::None, "")));
        let kept = rows(input);
        assert_eq!(kept.len(), 50);
        assert_eq!(kept[0].id, id);
        assert_eq!(kept[0].title, "newest");
        assert_eq!(kept[0].state, State::None);
        for (i, row) in kept.iter().enumerate().skip(1) {
            assert_eq!(row.id, format!("s{i}"));
        }
        let mut p = Pick::new(kept, None).unwrap();
        for _ in 0..6 {
            assert_eq!(p.key(b'n'), Choice::Ask);
        }
        assert_eq!(p.key(b'3'), Choice::Earlier("s49".into()));
        assert_eq!(p.key(b'4'), Choice::Ask);
        assert_eq!(p.key(b'n'), Choice::Ask);
        assert_eq!(p.key(b'2'), Choice::Earlier(id));
    }

    #[test]
    fn trim_precedes_the_character_limit_and_the_ellipsis_uses_one_slot() {
        let exact = "界".repeat(80);
        let list = rows(vec![
            wire(
                "a",
                &format!("  {exact}  "),
                NativeSessionOpenState::None,
                "",
            ),
            wire("b", &format!("{exact}!"), NativeSessionOpenState::None, ""),
            wire("c", "  kısa başlık  ", NativeSessionOpenState::None, ""),
        ]);
        assert_eq!(list[0].title, exact);
        assert_eq!(list[1].title, format!("{}…", "界".repeat(79)));
        assert_eq!(list[2].title, "kısa başlık");
    }

    #[test]
    fn a_still_running_conversation_names_the_same_agent_on_screen_and_on_selection() {
        let agent = "ü".repeat(64);
        let mut item = wire(
            "a",
            "  ",
            NativeSessionOpenState::StillRunning,
            &format!("{agent}z"),
        );
        item.updated_at_ms = 20_000;
        let mut p = Pick::new(rows(vec![item]), None).unwrap();
        let badge = format!("tui-session-open(agent={agent})");
        let name = format!("tui-session-untitled() · tui-ago(unit=s,n=5) · {badge}");
        assert_eq!(
            p.lines(&text, 25_000)[3],
            format!("tui-start-item(n=2,name={name})")
        );
        assert_eq!(
            p.key(b'2'),
            Choice::Held(Row {
                id: "a".into(),
                title: String::new(),
                updated_at_ms: 20_000,
                state: State::StillRunning,
                agent_id: agent
            })
        );
    }

    #[test]
    fn full_pages_have_no_empty_tail_and_every_displayed_number_selects_its_row() {
        for count in [8, 9, 16, 17] {
            let list = rows(
                (0..count)
                    .map(|i| {
                        let id = format!("s{i}");
                        wire(&id, &id, NativeSessionOpenState::None, "")
                    })
                    .collect(),
            );
            let mut p = Pick::new(list, None).unwrap();
            let pages = match count {
                8 => 1,
                9 | 16 => 2,
                _ => 3,
            };
            for page in 0..pages {
                let lines = p.lines(&text, 1_000);
                let visible = (count - page * 8).min(8);
                assert_eq!(lines.len(), 3 + visible + if pages > 1 { 2 } else { 0 });
                if pages > 1 {
                    assert_eq!(
                        lines.last().unwrap(),
                        &format!("tui-session-page(page={},pages={pages})", page + 1)
                    );
                }
                for i in 0..visible {
                    let id = format!("s{}", page * 8 + i);
                    let number = i + 2;
                    assert_eq!(
                        lines[3 + i],
                        format!("tui-start-item(n={number},name={id} · tui-ago(unit=s,n=0))")
                    );
                    assert_eq!(p.key(b'2' + i as u8), Choice::Earlier(id));
                }
                assert_eq!(p.key(b'n'), Choice::Ask);
            }
            assert_eq!(p.key(b'2'), Choice::Earlier("s0".into()));
        }
    }

    #[test]
    fn a_failed_listing_has_no_pages_to_turn_and_keeps_new_and_cancel_available() {
        let mut p = Pick::new(Vec::new(), Some("node.\u{1b}timeout".into())).unwrap();
        let lines = p.lines(&text, 0);
        assert_eq!(
            lines.last().unwrap(),
            "tui-session-failed(code=node.timeout)"
        );
        for &k in b"n290" {
            assert_eq!(p.key(k), Choice::Ask);
            assert_eq!(p.lines(&text, 0), lines);
        }
        for &k in b"\r\n1" {
            assert_eq!(p.key(k), Choice::New);
        }
        for k in [3, 0x1b, b'q'] {
            assert_eq!(p.key(k), Choice::Cancelled);
        }
    }

    #[test]
    fn elapsed_time_changes_units_at_the_exact_millisecond() {
        for (elapsed, unit, n) in [
            (0, "s", 0),
            (999, "s", 0),
            (1_000, "s", 1),
            (59_999, "s", 59),
            (60_000, "min", 1),
            (3_599_999, "min", 59),
            (3_600_000, "h", 1),
            (7_199_999, "h", 1),
            (86_399_999, "h", 23),
            (86_400_000, "d", 1),
            (172_799_999, "d", 1),
            (172_800_000, "d", 2),
        ] {
            assert_eq!(
                ago(100 + elapsed, 100, &text),
                format!("tui-ago(unit={unit},n={n})"),
                "{elapsed}"
            );
        }
        assert_eq!(ago(99, 100, &text), "tui-ago(unit=s,n=0)");
    }
}
