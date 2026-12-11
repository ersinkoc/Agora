//! ADR-0171 (t-5890 step 2b): a clone's progress lines go to the window sessions of the person who asked for the clone, and to no
//! other.
//!
//! A session opens an inbox here when it starts, with its person ([`CloneWatch::open`]); when a node's `RepoCloneStarted` answer
//! passes back to a session, the hub keeps that node's clone id with that session's person, the clone's asker ([`CloneWatch::watch`]),
//! for the clone's life: the asking session may end (a reload, a closed tab) and the asker's other sessions still follow it and may
//! stop it (t-6137). A node's `REPO_CLONE_PROGRESS` frame (kind 9) is decoded, bounded again here (the node is not trusted to have done
//! it), and put in the inbox of each open session of the asker, at most [`MAX_FANOUT`], newest first ([`CloneWatch::deliver`]); a line
//! for no kept clone is dropped. Memory only: never stored, never in the event log (ADR-0022). Bounded: at most [`MAX_WATCHED`]
//! clones, each kept at most [`KEEP`], at most one line per [`LINE_GAP`] from each, and a session's inbox holds [`INBOX`] lines (a
//! full one drops lines; `seq` shows the gap).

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
/// Most sessions of the asker one line goes to (t-6137).
pub const MAX_FANOUT: usize = 8;
const MAX_ID: usize = 64;

struct Watched {
    /// The person whose session asked for the clone.
    asker: String,
    since: Instant,
    last: Option<Instant>,
}

struct Session {
    user: String,
    tx: tokio::sync::mpsc::Sender<v1::RepoCloneProgress>,
}

#[derive(Default)]
struct Inner {
    next_session: u64,
    sessions: HashMap<u64, Session>,
    watched: HashMap<(String, String), Watched>,
}

/// The clones the hub follows, the people who asked for them, and the window sessions open.
#[derive(Default)]
pub struct CloneWatch {
    inner: Mutex<Inner>,
}

/// One session's inbox; dropping it forgets the session (not the clones it asked for: they are their asker's).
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
        self.watch.lock().sessions.remove(&self.key);
    }
}

impl CloneWatch {
    fn lock(&self) -> std::sync::MutexGuard<'_, Inner> {
        self.inner.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// Opens the inbox of a session of `user` (the person the hub authenticated for it).
    pub fn open(&self, user: &str) -> Inbox<'_> {
        let (tx, rx) = tokio::sync::mpsc::channel(INBOX);
        let mut inner = self.lock();
        inner.next_session += 1;
        let key = inner.next_session;
        inner.sessions.insert(
            key,
            Session {
                user: user.to_string(),
                tx,
            },
        );
        Inbox {
            watch: self,
            key,
            rx,
        }
    }

    /// Follows `clone_id` on `node` for the person of `session`, which asked for it and was answered.
    pub fn watch(&self, node: &str, clone_id: &str, session: u64, now: Instant) {
        if clone_id.is_empty() || clone_id.len() > MAX_ID {
            return;
        }
        let mut inner = self.lock();
        let Some(asker) = inner
            .sessions
            .get(&session)
            .map(|s| s.user.clone())
            .filter(|u| !u.is_empty())
        else {
            return;
        };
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
                asker,
                since: now,
                last: None,
            },
        );
    }

    /// A line `node` sent: bounded, named as that node's, and put in the inboxes of the asker's open sessions (at most [`MAX_FANOUT`],
    /// newest first). Dropped when nobody asked for its clone, when it comes sooner than [`LINE_GAP`] after the last one, or for an
    /// inbox that is full; `true` when at least one session took it.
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
        let asker = w.asker.clone();
        line.clone_id = key.1;
        line.node_id = key.0;
        line.line = bounded(&line.line);
        line.percent = line.percent.min(100);
        let mut sessions: Vec<_> = inner
            .sessions
            .iter()
            .filter(|(_, s)| s.user == asker)
            .collect();
        sessions.sort_unstable_by_key(|(key, _)| std::cmp::Reverse(**key));
        let mut taken = false;
        for (_, s) in sessions.into_iter().take(MAX_FANOUT) {
            taken |= s.tx.try_send(line.clone()).is_ok();
        }
        taken
    }

    /// ADR-0171 decision 5 (t-5890 step 3, t-6137): who asked for `clone_id` on `node`, while it is followed. A window limited to
    /// projects stops only a clone its own person asked for, from any of their sessions (a machine stops a clone by its id alone).
    pub fn asker(&self, node: &str, clone_id: &str, now: Instant) -> Option<String> {
        self.lock()
            .watched
            .get(&(node.to_string(), clone_id.to_string()))
            .filter(|w| now.saturating_duration_since(w.since) < KEEP)
            .map(|w| w.asker.clone())
    }

    /// Did `user` ask for `clone_id` on `node`, and is it still followed? See [`CloneWatch::asker`].
    pub fn asked_by(&self, node: &str, clone_id: &str, user: &str, now: Instant) -> bool {
        !user.is_empty() && self.asker(node, clone_id, now).as_deref() == Some(user)
    }

    /// The clone ended (its `RepoCloneFinished`): no more lines of it pass.
    pub fn finished(&self, node: &str, clone_id: &str) {
        self.lock()
            .watched
            .remove(&(node.to_string(), clone_id.to_string()));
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
    fn a_line_goes_only_to_the_askers_sessions_and_is_bounded_again() {
        let w = CloneWatch::default();
        let mut asked = w.open("ann");
        let mut again = w.open("ann");
        let mut other = w.open("bob");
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
        assert_eq!(again.try_next().unwrap(), got, "the asker's other window");
        assert!(other.try_next().is_none(), "another person's window");
        // Another node's line with the same id, or an id nobody asked for, goes nowhere.
        assert!(!w.deliver("desk", line("cl-1-0", "x"), t + LINE_GAP));
        assert!(!w.deliver("laptop", line("cl-9-9", "x"), t + LINE_GAP));
    }

    /// t-6137: a line goes to at most [`MAX_FANOUT`] of the asker's sessions, the newest.
    #[test]
    fn a_line_goes_to_the_askers_newest_sessions_only() {
        let w = CloneWatch::default();
        let mut sessions: Vec<_> = (0..MAX_FANOUT + 2).map(|_| w.open("ann")).collect();
        let t = Instant::now();
        w.watch("laptop", "cl-1-0", sessions[0].key(), t);
        assert!(w.deliver("laptop", line("cl-1-0", "1"), t));
        let got: Vec<bool> = sessions
            .iter_mut()
            .map(|s| s.try_next().is_some())
            .collect();
        assert_eq!(got.iter().filter(|g| **g).count(), MAX_FANOUT);
        assert!(!got[0] && !got[1] && got[MAX_FANOUT + 1]);
    }

    /// t-5890 step 3, t-6137: the asker is the person, for the clone's life: any of their sessions counts, the asking one closed or not;
    /// another person never; nobody once the clone ended or after [`KEEP`].
    #[test]
    fn the_person_who_asked_is_the_clones_asker_for_its_life() {
        let w = CloneWatch::default();
        let asked = w.open("ann");
        let t = Instant::now();
        w.watch("laptop", "cl-1-0", asked.key(), t);
        assert!(w.asked_by("laptop", "cl-1-0", "ann", t));
        assert!(!w.asked_by("laptop", "cl-1-0", "bob", t));
        assert!(!w.asked_by("laptop", "cl-1-0", "", t));
        assert!(!w.asked_by("desk", "cl-1-0", "ann", t));
        assert!(!w.asked_by("laptop", "cl-9-9", "ann", t));
        assert!(!w.asked_by("laptop", "cl-1-0", "ann", t + KEEP));
        assert_eq!(w.asker("laptop", "cl-1-0", t).as_deref(), Some("ann"));
        // The asking window reloads: the clone stays its person's, and their new window follows it.
        drop(asked);
        assert!(w.asked_by("laptop", "cl-1-0", "ann", t));
        let mut reloaded = w.open("ann");
        assert!(w.deliver("laptop", line("cl-1-0", "2"), t));
        assert_eq!(reloaded.try_next().unwrap().line, "2");
        w.finished("laptop", "cl-1-0");
        assert!(!w.asked_by("laptop", "cl-1-0", "ann", t));
        assert_eq!(w.asker("laptop", "cl-1-0", t), None);
        // A session with no person follows nothing.
        let nobody = w.open("");
        w.watch("laptop", "cl-3-0", nobody.key(), t);
        assert_eq!(w.watched(), 0);
    }

    #[test]
    fn lines_are_paced_and_end_with_the_clone() {
        let w = CloneWatch::default();
        let mut asked = w.open("ann");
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
        assert_eq!(
            w.watched(),
            1,
            "a closed session's clones stay their asker's"
        );
        assert!(
            !w.deliver("laptop", line("cl-2-0", "5"), t),
            "no session open to take it"
        );
        assert!(
            !w.asked_by("laptop", "cl-2-0", "ann", t + KEEP),
            "until KEEP"
        );
    }

    #[test]
    fn the_watch_is_bounded_in_count_and_time() {
        let w = CloneWatch::default();
        let s = w.open("ann");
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
