//! What a delivery target was not told is tried again (t-18934): one waiting list per target, in memory, worked by one thread of its
//! own while it holds anything. A notice waits only when it certainly did not arrive ([`Sent::NotTold`]), or when the server said a
//! failure of its own ([`Sent::Failed`], at most [`FAILED_SENDS`] times in all), and for at most [`FOR_MS`]. Before each try the hub is
//! asked whether it is still true ([`Look`]); what is not true now is passed by, not dropped: a machine that connects again has no
//! waiting request for a moment, and the router counts a notice said again as told. A hub that starts again knows no list: each
//! machine says its waiting requests again, and they are told then.

use std::sync::{Arc, Mutex, MutexGuard, PoisonError, Weak};
use std::time::Duration;

use agora_protocol::v1::AgentState;

use crate::deliver::{self, Sent, Target};
use crate::hub::Hub;
use crate::notify::{Priority, Trigger};
use crate::projection::View;

/// The waits after each try in a row that told nothing; the last one repeats. Shorter than any server's own limit of posts.
pub(crate) const WAITS: [Duration; 4] = [
    Duration::from_secs(15),
    Duration::from_secs(30),
    Duration::from_secs(60),
    Duration::from_secs(120),
];
/// How long a notice is tried: as long as a request waits for its answer (the node's default).
pub(crate) const FOR_MS: u64 = 10 * 60 * 1000;
/// How often one notice is sent in all to a server that took it and said a failure of its own each time: it may ring each time.
const FAILED_SENDS: u8 = 3;
/// The most notices one target's list holds.
const MOST: usize = 64;

/// What a notice is about. One target's list holds one notice of each.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum About {
    Event {
        trigger: Trigger,
        subject: String,
        /// A request's own end (its machine's wall clock), 0 for none and for every other notice.
        expires_at_ms: u64,
    },
    /// Requests to join.
    Join,
}

impl About {
    fn same(&self, other: &Self) -> bool {
        match (self, other) {
            (
                Self::Event {
                    trigger, subject, ..
                },
                Self::Event {
                    trigger: t,
                    subject: s,
                    ..
                },
            ) => trigger == t && subject == s,
            (Self::Join, Self::Join) => true,
            _ => false,
        }
    }

    /// Something waits for the owner's answer: it goes before the news.
    fn asks(&self) -> bool {
        matches!(
            self,
            Self::Join
                | Self::Event {
                    trigger: Trigger::ApprovalRequested,
                    ..
                }
        )
    }
}

/// One notice as it is sent.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct News {
    pub about: About,
    pub text: String,
    pub priority: Priority,
}

/// What the hub says of a waiting notice now.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Look {
    True,
    /// True, with a text made anew.
    Says(String),
    /// Not now; it may be again.
    NotNow,
    /// It never will be: the request was answered or its time is over.
    Over,
}

/// [`Look`] at a notice of an event, in the hub's view at `wall` (ms).
pub(crate) fn look(view: &View, trigger: Trigger, subject: &str, expires: u64, wall: u64) -> Look {
    let stands = |yes: bool| if yes { Look::True } else { Look::NotNow };
    let agent_is = |state: AgentState| {
        let agent = view.agents.get(subject);
        stands(agent.is_some_and(|a| a.running && a.state == state))
    };
    match trigger {
        Trigger::ApprovalRequested => {
            let decided = subject
                .split_once('/')
                .is_some_and(|(producer, id)| view.approval_decided(producer, id));
            if decided || (expires != 0 && wall >= expires) {
                Look::Over
            } else {
                stands(view.approvals.contains_key(subject))
            }
        }
        Trigger::AgentBlocked => agent_is(AgentState::Blocked),
        Trigger::AgentDone => agent_is(AgentState::Done),
        Trigger::NodeOffline => stands(view.nodes.get(subject).is_some_and(|n| !n.online)),
        // The notifier makes no other.
        _ => Look::Over,
    }
}

/// A moment: on a clock that never goes back, and on the wall. A computer that slept is late by the second alone.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Now {
    pub mono: u64,
    pub wall: u64,
}

impl Now {
    fn read() -> Self {
        Self {
            mono: crate::pairing_net::mono(),
            wall: crate::server::now_ms(),
        }
    }
}

#[derive(Debug)]
struct Entry {
    id: u64,
    news: News,
    since: Now,
    /// How often a server took it and said a failure.
    failed: u8,
}

/// One target's waiting notices: plain data, the time given in.
#[derive(Debug, Default)]
struct List {
    entries: Vec<Entry>,
    /// The first sends on their way, the newest of each notice: an older one that ends later says nothing any more.
    sending: Vec<(About, u64)>,
    next_id: u64,
    /// How many tries in a row told nothing.
    misses: usize,
}

impl List {
    /// A notice about `about` goes out now: an older one of it, waiting or on its way, is not sent again. Gives the send's id.
    fn sending(&mut self, about: &About) -> u64 {
        self.entries.retain(|e| !e.news.about.same(about));
        self.sending.retain(|(a, _)| !a.same(about));
        self.next_id += 1;
        self.sending.push((about.clone(), self.next_id));
        self.next_id
    }

    /// The first send `id` of `news`, at `since`, came back with `sent`: it waits if it may be tried again.
    fn put(&mut self, id: u64, news: News, since: Now, sent: Sent) {
        let Some(at) = self.sending.iter().position(|(_, s)| *s == id) else {
            return;
        };
        self.sending.remove(at);
        if !matches!(sent, Sent::NotTold | Sent::Failed) {
            return;
        }
        if self.entries.len() >= MOST {
            let oldest = |asks: bool| {
                self.entries
                    .iter()
                    .position(|e| e.news.about.asks() == asks)
            };
            // News never takes the place of what asks.
            let at = match oldest(false) {
                None if news.about.asks() => oldest(true),
                at => at,
            };
            let Some(at) = at else {
                return;
            };
            self.entries.remove(at);
        }
        self.entries.push(Entry {
            id,
            news,
            since,
            failed: u8::from(sent == Sent::Failed),
        });
        self.entries.sort_by_key(|e| e.since.mono);
    }

    /// The next one to send: what asks for an answer first, then the oldest, of those true now. What is over leaves the list.
    fn next(&mut self, now: Now, look: impl Fn(&About) -> Look) -> Option<(u64, News)> {
        let late = |from: u64, to: u64| to.saturating_sub(from) >= FOR_MS;
        let mut found: Option<(bool, u64, News)> = None;
        self.entries.retain(|e| {
            if late(e.since.mono, now.mono) || late(e.since.wall, now.wall) {
                return false;
            }
            let text = match look(&e.news.about) {
                Look::Over => return false,
                Look::NotNow => return true,
                Look::True => e.news.text.clone(),
                Look::Says(text) => text,
            };
            let asks = e.news.about.asks();
            if found.as_ref().is_none_or(|(first, ..)| asks && !first) {
                let news = News {
                    text,
                    ..e.news.clone()
                };
                found = Some((asks, e.id, news));
            }
            true
        });
        found.map(|(_, id, news)| (id, news))
    }

    /// What became of the try of `id`. Whether the target answers, so the next one may go at once.
    fn answered(&mut self, id: u64, sent: Sent) -> bool {
        let at = self.entries.iter().position(|e| e.id == id);
        match sent {
            Sent::Told | Sent::Perhaps | Sent::Refused => {
                if let Some(at) = at {
                    self.entries.remove(at);
                }
                self.misses = 0;
                true
            }
            Sent::NotTold | Sent::Failed => {
                if let Some(at) = at.filter(|_| sent == Sent::Failed) {
                    self.entries[at].failed += 1;
                    if self.entries[at].failed >= FAILED_SENDS {
                        self.entries.remove(at);
                    }
                }
                self.misses += 1;
                false
            }
        }
    }

    fn wait(&self, waits: &[Duration]) -> Duration {
        let at = self.misses.min(waits.len().saturating_sub(1));
        waits.get(at).copied().unwrap_or(WAITS[0])
    }
}

/// One delivery target with its waiting list.
pub(crate) struct Line {
    target: Target,
    title: String,
    waits: Vec<Duration>,
    /// The text of a notice that so many requests to join wait.
    join_text: Box<dyn Fn(u32) -> String + Send + Sync>,
    hub: Weak<Hub>,
    /// The list, and whether its thread runs.
    list: Mutex<(List, bool)>,
}

impl Line {
    pub(crate) fn new(
        target: Target,
        title: String,
        waits: &[Duration],
        join_text: impl Fn(u32) -> String + Send + Sync + 'static,
        hub: &Arc<Hub>,
    ) -> Arc<Self> {
        Arc::new(Self {
            target,
            title,
            waits: waits.to_vec(),
            join_text: Box::new(join_text),
            hub: Arc::downgrade(hub),
            list: Mutex::default(),
        })
    }

    fn list(&self) -> MutexGuard<'_, (List, bool)> {
        self.list.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn post(&self, news: &News) -> Sent {
        let request = deliver::request(&self.target, &self.title, &news.text, news.priority);
        deliver::post(&self.target.url, &request)
    }

    /// Sends `news` at once, from a thread of its own, whatever waits; not told, it waits with the others.
    pub(crate) fn send(self: &Arc<Self>, news: News) {
        let (line, since) = (Arc::clone(self), Now::read());
        let id = line.list().0.sending(&news.about);
        std::thread::spawn(move || {
            let sent = line.post(&news);
            let start = {
                let mut list = line.list();
                list.0.put(id, news, since, sent);
                !list.0.entries.is_empty() && !std::mem::replace(&mut list.1, true)
            };
            if start {
                line.work();
            }
        });
    }

    /// The list's thread: until nothing waits or the hub is gone, which it does not keep alive while it sleeps.
    fn work(&self) {
        loop {
            let wait = {
                let mut list = self.list();
                if list.0.entries.is_empty() {
                    list.0.misses = 0;
                    list.1 = false;
                    return;
                }
                list.0.wait(&self.waits)
            };
            std::thread::sleep(wait);
            loop {
                let Some(hub) = self.hub.upgrade() else {
                    return;
                };
                let now = Now::read();
                let next = self.list().0.next(now, |about| match about {
                    About::Event {
                        trigger,
                        subject,
                        expires_at_ms,
                    } => hub.look_at_notice(*trigger, subject, *expires_at_ms, now.wall),
                    About::Join => match hub.pairing().with(|p| p.waiting(now.mono)) {
                        0 => Look::NotNow,
                        count => Look::Says((self.join_text)(count)),
                    },
                });
                drop(hub);
                let Some((id, news)) = next else { break };
                let sent = self.post(&news);
                if !self.list().0.answered(id, sent) {
                    break;
                }
            }
        }
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests;
