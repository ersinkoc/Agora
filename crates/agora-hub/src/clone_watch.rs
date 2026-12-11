//! ADR-0171 (t-5890 step 2b): a clone's progress lines go to the window session that asked for the clone, and to no other.
//!
//! A session opens an inbox here when it starts ([`CloneWatch::open`]); when a node's `RepoCloneStarted` answer passes back to it, the
//! hub keeps that node's clone id for that session ([`CloneWatch::watch`]). A node's `REPO_CLONE_PROGRESS` frame (kind 9) is decoded,
//! bounded again here (the node is not trusted to have done it), and put in that session's inbox ([`CloneWatch::deliver`]); a line for
//! no kept clone is dropped. Memory only: never stored, never in the event log (ADR-0022). Bounded: at most [`MAX_WATCHED`] clones,
//! each kept at most [`KEEP`], at most one line per [`LINE_GAP`] from each, and a session's inbox holds [`INBOX`] lines (a full one
//! drops lines; `seq` shows the gap).

use std::collections::HashMap;
use std::sync::Mutex;
use std::time::{Duration, Instant};

use agora_protocol::v1;

/// Most clones the hub follows at once (the oldest is forgotten first).
pub const MAX_WATCHED: usize = 64;
/// How long a clone is followed: its node's 30-minute limit and a margin.
pub const KEEP: Duration = Duration::from_secs(35 * 60);
/// Least time between two lines of one clone passed on (the node sends at most two a second; a little slack for jitter).
pub const LINE_GAP: Duration = Duration::from_millis(400);
/// Lines one session's inbox holds before it drops.
pub const INBOX: usize = 16;
/// Longest line passed on, in bytes (cut on a character boundary).
pub const MAX_LINE: usize = 200;
const MAX_ID: usize = 64;

struct Watched {
    session: u64,
    since: Instant,
    last: Option<Instant>,
}

#[derive(Default)]
struct Inner {
    next_session: u64,
    sessions: HashMap<u64, tokio::sync::mpsc::Sender<v1::RepoCloneProgress>>,
    watched: HashMap<(String, String), Watched>,
}

/// The clones the hub follows, and the window sessions that asked for them.
#[derive(Default)]
pub struct CloneWatch {
    inner: Mutex<Inner>,
}

/// One session's inbox; dropping it forgets the session and the clones it asked for.
pub struct Inbox<'a> {
    watch: &'a CloneWatch,
    key: u64,
    rx: tokio::sync::mpsc::Receiver<v1::RepoCloneProgress>,
}

impl Inbox<'_> {
    /// This session's key, to name it in [`CloneWatch::watch`].
    pub fn key(&self) -> u64 {
        self.key
    }

    /// The next line waiting, without waiting.
    pub fn try_next(&mut self) -> Option<v1::RepoCloneProgress> {
        self.rx.try_recv().ok()
    }
}

impl Drop for Inbox<'_> {
    fn drop(&mut self) {
        let mut inner = self.watch.lock();
        inner.sessions.remove(&self.key);
        let key = self.key;
        inner.watched.retain(|_, w| w.session != key);
    }
}

impl CloneWatch {
    fn lock(&self) -> std::sync::MutexGuard<'_, Inner> {
        self.inner.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// Opens a session's inbox.
    pub fn open(&self) -> Inbox<'_> {
        let (tx, rx) = tokio::sync::mpsc::channel(INBOX);
        let mut inner = self.lock();
        inner.next_session += 1;
        let key = inner.next_session;
        inner.sessions.insert(key, tx);
        Inbox {
            watch: self,
            key,
            rx,
        }
    }

    /// Follows `clone_id` on `node` for `session`, which asked for it and was answered.
    pub fn watch(&self, node: &str, clone_id: &str, session: u64, now: Instant) {
        if clone_id.is_empty() || clone_id.len() > MAX_ID {
            return;
        }
        let mut inner = self.lock();
        if !inner.sessions.contains_key(&session) {
            return;
        }
        inner
            .watched
            .retain(|_, w| now.saturating_duration_since(w.since) < KEEP);
        while inner.watched.len() >= MAX_WATCHED {
            let Some(oldest) = inner
                .watched
                .iter()
                .min_by_key(|(_, w)| w.since)
                .map(|(k, _)| k.clone())
            else {
                break;
            };
            inner.watched.remove(&oldest);
        }
        inner.watched.insert(
            (node.to_string(), clone_id.to_string()),
            Watched {
                session,
                since: now,
                last: None,
            },
        );
    }

    /// A line `node` sent: bounded, named as that node's, and put in the inbox of the session that asked for its clone. Dropped when
    /// no session asked, when it comes sooner than [`LINE_GAP`] after the last one, or when that inbox is full.
    pub fn deliver(&self, node: &str, mut line: v1::RepoCloneProgress, now: Instant) -> bool {
        let mut inner = self.lock();
        let key = (node.to_string(), std::mem::take(&mut line.clone_id));
        let Some(w) = inner.watched.get_mut(&key) else {
            return false;
        };
        if now.saturating_duration_since(w.since) >= KEEP {
            inner.watched.remove(&key);
            return false;
        }
        if w.last
            .is_some_and(|t| now.saturating_duration_since(t) < LINE_GAP)
        {
            return false;
        }
        w.last = Some(now);
        let session = w.session;
        let Some(tx) = inner.sessions.get(&session) else {
            return false;
        };
        line.clone_id = key.1;
        line.node_id = key.0;
        line.line = bounded(&line.line);
        line.percent = line.percent.min(100);
        tx.try_send(line).is_ok()
    }

    /// ADR-0171 decision 5 (t-5890 step 3): did `session` ask for `clone_id` on `node`, and is it still followed? Only then may a
    /// window limited to projects stop it (a machine stops a clone by its id alone). A session that ended forgot its clones.
    pub fn asked_in(&self, node: &str, clone_id: &str, session: u64, now: Instant) -> bool {
        self.lock()
            .watched
            .get(&(node.to_string(), clone_id.to_string()))
            .is_some_and(|w| w.session == session && now.saturating_duration_since(w.since) < KEEP)
    }

    /// The clone ended (its `RepoCloneFinished`): no more lines of it pass.
    pub fn finished(&self, node: &str, clone_id: &str) {
        self.lock()
            .watched
            .remove(&(node.to_string(), clone_id.to_string()));
    }

    /// The newest window session still open (tests: a served window's own key).
    #[cfg(test)]
    pub(crate) fn newest_session(&self) -> Option<u64> {
        self.lock().sessions.keys().max().copied()
    }

    /// How many clones are followed (metrics, tests).
    pub fn watched(&self) -> usize {
        self.lock().watched.len()
    }
}

/// Control characters dropped, at most [`MAX_LINE`] bytes cut on a character boundary.
fn bounded(text: &str) -> String {
    let mut out: String = text
        .chars()
        .filter(|c| *c == '\t' || !c.is_control())
        .collect();
    if out.len() > MAX_LINE {
        let mut end = MAX_LINE;
        while !out.is_char_boundary(end) {
            end -= 1;
        }
        out.truncate(end);
    }
    out
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests {
    use super::*;

    fn line(id: &str, text: &str) -> v1::RepoCloneProgress {
        v1::RepoCloneProgress {
            clone_id: id.into(),
            node_id: "spoofed".into(),
            seq: 1,
            line: text.into(),
            percent: 250,
        }
    }

    #[test]
    fn a_line_goes_only_to_the_session_that_asked_and_is_bounded_again() {
        let w = CloneWatch::default();
        let mut asked = w.open();
        let mut other = w.open();
        let t = Instant::now();
        w.watch("laptop", "cl-1-0", asked.key(), t);
        assert!(w.deliver(
            "laptop",
            line("cl-1-0", &format!("a\u{1b}b{}", "é".repeat(200))),
            t
        ));
        let got = asked.try_next().unwrap();
        assert_eq!(
            (got.node_id.as_str(), got.clone_id.as_str(), got.percent),
            ("laptop", "cl-1-0", 100)
        );
        assert!(got.line.starts_with("ab") && got.line.len() <= MAX_LINE);
        assert!(other.try_next().is_none());
        // Another node's line with the same id, or an id nobody asked for, goes nowhere.
        assert!(!w.deliver("desk", line("cl-1-0", "x"), t + LINE_GAP));
        assert!(!w.deliver("laptop", line("cl-9-9", "x"), t + LINE_GAP));
    }

    /// t-5890 step 3: only the session that asked for a clone may stop it from a window limited to projects, while it is followed.
    #[test]
    fn only_the_asking_session_counts_as_the_clones_asker() {
        let w = CloneWatch::default();
        let asked = w.open();
        let other = w.open();
        let t = Instant::now();
        w.watch("laptop", "cl-1-0", asked.key(), t);
        assert!(w.asked_in("laptop", "cl-1-0", asked.key(), t));
        assert!(!w.asked_in("laptop", "cl-1-0", other.key(), t));
        assert!(!w.asked_in("desk", "cl-1-0", asked.key(), t));
        assert!(!w.asked_in("laptop", "cl-9-9", asked.key(), t));
        assert!(!w.asked_in("laptop", "cl-1-0", asked.key(), t + KEEP));
        w.finished("laptop", "cl-1-0");
        assert!(!w.asked_in("laptop", "cl-1-0", asked.key(), t));
        w.watch("laptop", "cl-2-0", asked.key(), t);
        let key = asked.key();
        drop(asked);
        assert!(
            !w.asked_in("laptop", "cl-2-0", key, t),
            "a closed session asks for nothing"
        );
    }

    #[test]
    fn lines_are_paced_and_end_with_the_clone_or_its_session() {
        let w = CloneWatch::default();
        let mut asked = w.open();
        let t = Instant::now();
        w.watch("laptop", "cl-1-0", asked.key(), t);
        assert!(w.deliver("laptop", line("cl-1-0", "1"), t));
        assert!(!w.deliver(
            "laptop",
            line("cl-1-0", "2"),
            t + Duration::from_millis(100)
        ));
        assert!(w.deliver("laptop", line("cl-1-0", "3"), t + LINE_GAP));
        assert_eq!(asked.try_next().unwrap().line, "1");
        assert_eq!(asked.try_next().unwrap().line, "3");
        w.finished("laptop", "cl-1-0");
        assert!(!w.deliver("laptop", line("cl-1-0", "4"), t + LINE_GAP * 3));
        w.watch("laptop", "cl-2-0", asked.key(), t);
        assert_eq!(w.watched(), 1);
        drop(asked);
        assert_eq!(w.watched(), 0, "a closed session's clones are forgotten");
        assert!(!w.deliver("laptop", line("cl-2-0", "5"), t));
    }

    #[test]
    fn the_watch_is_bounded_in_count_and_time() {
        let w = CloneWatch::default();
        let s = w.open();
        let t = Instant::now();
        for i in 0..(MAX_WATCHED + 10) {
            w.watch(
                "laptop",
                &format!("cl-{i}-0"),
                s.key(),
                t + Duration::from_millis(i as u64),
            );
        }
        assert_eq!(w.watched(), MAX_WATCHED);
        assert!(
            !w.deliver("laptop", line("cl-0-0", "x"), t + Duration::from_secs(1)),
            "the oldest went first"
        );
        assert!(!w.deliver(
            "laptop",
            line(&format!("cl-{}-0", MAX_WATCHED + 9), "x"),
            t + KEEP + Duration::from_secs(1)
        ));
        // A session that is not open, or an id too long, is not followed.
        w.watch("laptop", "cl-x", 999, t);
        w.watch("laptop", &"c".repeat(65), s.key(), t);
        assert!(w.watched() < MAX_WATCHED);
    }
}
