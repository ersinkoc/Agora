//! ADR-0086 step 4 (t-947 slice 4b): serving a standby machine's replication connection (docs/specs/protocol.md "Replication").
//!
//! The connection proved a machine's own node certificate; its `Hello` says `ROLE_STANDBY`. After the hub's `Welcome`, the standby says
//! what it holds (`ReplicaHello`) and the hub answers `ReplicaWelcome` (or `ReplicaRefused`), then sends a snapshot when the copy cannot
//! be continued, the events after its position, and every 4 s the tables whose digest changed and the audit trail's tails. The standby
//! acknowledges what it committed (`ReplicaAck`).
//!
//! Everything read comes from a producer thread with a read-only connection of its own to the hub's database (`crate::replica`), never
//! the hub's connection, and never on the runtime. It checks the machine's grant before every batch it hands over and at least every
//! second when idle, so a revocation, a withdrawal or a grant whose signer went ends the stream within one batch or a second. A standby
//! that acknowledges nothing for [`STANDBY_STALL`] while data waits is detached.

use std::collections::{BTreeMap, HashMap, VecDeque};
use std::io::{Read, Seek, SeekFrom};
use std::net::IpAddr;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Instant;

use super::*;
use crate::replica::{self as rep, Served};

/// How often the producer looks for new events (`PRAGMA data_version`, no table read).
const POLL: Duration = Duration::from_millis(50);
/// A standby that acknowledges nothing for this long while data waits for it is detached (ADR-0086 section 2).
pub const STANDBY_STALL: Duration = Duration::from_secs(60);

/// A replication conversation's deadlines and periods ([`Default`]: the hub's own; tests pass shorter ones).
#[derive(Debug, Clone, Copy)]
pub struct ReplicaTiming {
    /// How long the standby may say nothing during the handshake, and the longest a frame may take to send.
    pub silence: Duration,
    /// [`STANDBY_STALL`].
    pub stall: Duration,
    /// The table feed's period: 4 s, so a table change (which waits for the next round, then its transfer) reaches the standby within
    /// ADR-0086 Amendment B's 5 s (agent-113's decision after the drill measured 5.4 s at a 5 s period).
    pub feed: Duration,
    /// The longest the producer goes without checking the machine's grant (1 s).
    pub recheck: Duration,
}

impl Default for ReplicaTiming {
    fn default() -> Self {
        Self {
            silence: NODE_SILENCE,
            stall: STANDBY_STALL,
            feed: Duration::from_secs(4),
            recheck: Duration::from_secs(1),
        }
    }
}
/// Bytes of a snapshot per chunk.
const CHUNK: usize = 512 << 10;
/// Events read per page; a page goes out in as many frames as its bytes need.
const EVENT_PAGE: usize = 1000;
/// Bytes of encoded messages per frame (half the frame limit, so a large event or row still fits beside the others).
const FRAME_BUDGET: usize = DEFAULT_MAX_PAYLOAD / 2;
/// Rows of each audit tail per round.
const TAIL_ROWS: usize = 2000;
/// t-3446: the least time between two snapshots a machine is sent because a fed table holds a row no frame can carry. Each one exports
/// the whole database; in between, the machine's conversations end at that table.
pub(crate) const RESNAPSHOT_GAP: Duration = Duration::from_secs(10 * 60);

/// t-3558: how long after its start a hub tells no standby where the others are: they dial again within it.
const MEMBERS_WAIT: Duration = Duration::from_secs(60);

/// The most standbys a hub serves at once (agent-113's review: any enrolled machine can ask, and each conversation costs a thread and
/// a reader). One per machine.
pub const MAX_STANDBYS: usize = 4;

/// The machines each hub (by its database file) is serving now.
static ATTACHED: std::sync::Mutex<
    std::collections::BTreeMap<PathBuf, std::collections::BTreeSet<String>>,
> = std::sync::Mutex::new(std::collections::BTreeMap::new());

/// A machine's place among the standbys its hub serves, given back when the conversation ends.
struct Slot {
    db: PathBuf,
    node: String,
}

impl Slot {
    /// Its place, or the limit it would pass: one conversation per machine, [`MAX_STANDBYS`] in all.
    fn take(db: &Path, node: &str) -> Result<Self, usize> {
        let mut all = ATTACHED.lock().unwrap_or_else(|p| p.into_inner());
        let serving = all.entry(db.to_path_buf()).or_default();
        if serving.contains(node) {
            return Err(1);
        }
        if serving.len() >= MAX_STANDBYS {
            return Err(MAX_STANDBYS);
        }
        serving.insert(node.to_string());
        Ok(Self {
            db: db.to_path_buf(),
            node: node.to_string(),
        })
    }
}

impl Drop for Slot {
    fn drop(&mut self) {
        let mut all = ATTACHED.lock().unwrap_or_else(|p| p.into_inner());
        if let Some(serving) = all.get_mut(&self.db) {
            serving.remove(&self.node);
            if serving.is_empty() {
                all.remove(&self.db);
            }
        }
    }
}

/// When each machine's state was last recorded (by machine and state), and the last record at all (t-947 4d-4).
type Recorded = (HashMap<(String, i32), Instant>, Option<Instant>);

/// One attached standby: the position it acknowledged, and the last flush whose round it acknowledged ([`Replication::flush`]).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(crate) struct Held {
    pub pos: u64,
    pub flushed: u64,
}

/// How a wait for the standbys ended ([`Replication::wait`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Waited {
    /// No standby was attached (or the last one left while waiting): nothing waits, and the caller goes on unreplicated, as a hub
    /// without a standby does. Not a failure: 4d-3's audit row is for [`Waited::TimedOut`] only.
    NoStandby,
    /// A standby acknowledged what was asked.
    Replicated,
    /// None did in time.
    TimedOut,
}

/// ADR-0086 step 4 (t-947 4d): what the hub's attached standbys hold, published for what waits for them: a machine's
/// acknowledgements (only past what a standby holds) and a security change's completion (only once a standby holds it).
///
/// A standby is attached from the first time it acknowledged everything sent to it (one taking a snapshot or catching up does not
/// hold anything back) until its conversation ends or it is detached for a stall. [`Replication::flush`] asks every conversation for a
/// round at once: the events stored until then, then the tables that changed; a standby's `flushed` reaches the flush's generation once
/// it acknowledged that round.
#[derive(Debug)]
pub(crate) struct Replication {
    held: tokio::sync::watch::Sender<BTreeMap<String, Held>>,
    asked: std::sync::atomic::AtomicU64,
    /// Wakes the producers' idle wait when a flush is asked ([`Replication::idle`]). The mutex guards nothing but the wait itself: no
    /// producer holds it during a round.
    woken: (std::sync::Mutex<()>, std::sync::Condvar),
    /// t-947 4d-4: when each machine's state was last recorded (by machine and state) and the last record at all, for the bound on
    /// `StandbyFollowingChanged` ([`Replication::may_record`]).
    recorded: std::sync::Mutex<Recorded>,
    /// One snapshot at a time for the whole hub: a second standby waits here, in its producer, holding no read transaction, for as
    /// long as it stays connected ([`Producer::turn`]). Per hub, not per process (t-3355): another hub in the same process (a test
    /// suite's) never holds this one's snapshots up.
    snapshot_turn: std::sync::Mutex<()>,
    /// t-3446: by machine, whether a snapshot is owed to its next start (a fed table held a row no frame can carry) and when the last
    /// one so owed was given ([`Replication::owe_snapshot`]).
    resnapshots: std::sync::Mutex<HashMap<String, Resnapshot>>,
    /// ADR-0086 Amendment E (t-3558 S1): by machine, when its replication connection last sent a frame (an acknowledgement or a ping),
    /// for the lease the hub watches ([`crate::lease_watch`]). One entry per machine that ever replicated, so a handful.
    heard: std::sync::Mutex<HashMap<String, Instant>>,
    /// ADR-0086 Amendment E (t-3558 S3): by machine, whether its standby's last replication `Hello` stated `hub.auto_takeover.v1`.
    /// In memory only: after this hub starts, a takeover part listing a machine is refused until its standby has connected again.
    stated: std::sync::Mutex<HashMap<String, bool>>,
    /// t-3558: by machine, where its standby's last replication connection came from, for the other standbys (`v1::ReplicaMembers`). In
    /// memory only: each standby keeps the last list it was sent.
    from: std::sync::Mutex<BTreeMap<String, IpAddr>>,
    /// Before this no list is told: a hub that just started has not heard every standby again, and a short list would replace a whole one.
    members_from: std::sync::Mutex<Instant>,
}

/// A machine's snapshot owed for a row no frame can carry (t-3446).
#[derive(Debug, Default)]
struct Resnapshot {
    owed: bool,
    given: Option<Instant>,
}

impl Default for Replication {
    fn default() -> Self {
        Self {
            held: tokio::sync::watch::Sender::new(BTreeMap::new()),
            asked: std::sync::atomic::AtomicU64::new(0),
            woken: (std::sync::Mutex::new(()), std::sync::Condvar::new()),
            recorded: std::sync::Mutex::new((HashMap::new(), None)),
            snapshot_turn: std::sync::Mutex::new(()),
            resnapshots: std::sync::Mutex::new(HashMap::new()),
            heard: std::sync::Mutex::new(HashMap::new()),
            from: std::sync::Mutex::new(BTreeMap::new()),
            members_from: std::sync::Mutex::new(Instant::now() + MEMBERS_WAIT),
            stated: std::sync::Mutex::new(HashMap::new()),
        }
    }
}

impl Replication {
    /// What the attached standbys hold, as it changes.
    pub fn watch(&self) -> tokio::sync::watch::Receiver<BTreeMap<String, Held>> {
        self.held.subscribe()
    }

    /// ADR-0086 Amendment E (t-3558 S1): a frame came from `node`'s replication connection at `at`.
    pub(crate) fn heard_from(&self, node: &str, at: Instant) {
        let mut heard = self.heard.lock().unwrap_or_else(|p| p.into_inner());
        match heard.get_mut(node) {
            Some(last) => *last = (*last).max(at),
            None => {
                heard.insert(node.to_string(), at);
            }
        }
    }

    /// When each machine's replication connection last sent a frame.
    pub(crate) fn last_heard(&self) -> HashMap<String, Instant> {
        self.heard.lock().unwrap_or_else(|p| p.into_inner()).clone()
    }

    /// t-3558: `node`'s standby is served over a connection from `ip`. One no other machine could ask, or none known, forgets the last.
    pub(crate) fn connected_from(&self, node: &str, ip: Option<IpAddr>) {
        let ip = ip.map(|ip| ip.to_canonical());
        let mut from = self.from.lock().unwrap_or_else(|p| p.into_inner());
        match ip.filter(crate::standby_copy::askable) {
            Some(ip) => from.insert(node.to_string(), ip),
            None => from.remove(node),
        };
    }

    /// t-3558: whether the standbys have had time to come back since the hub's start ([`MEMBERS_WAIT`]).
    fn members_due(&self) -> bool {
        Instant::now() >= *self.members_from.lock().unwrap_or_else(|p| p.into_inner())
    }

    /// A test's hub that started long ago.
    #[cfg(test)]
    pub(crate) fn members_due_now(&self) {
        *self.members_from.lock().unwrap_or_else(|p| p.into_inner()) = Instant::now();
    }

    /// t-3558: where every machine but `node` was served from last, in the order of their ids.
    fn others(&self, node: &str) -> Vec<(String, IpAddr)> {
        let from = self.from.lock().unwrap_or_else(|p| p.into_inner());
        let others = from.iter().filter(|(n, _)| *n != node);
        others.map(|(n, ip)| (n.clone(), *ip)).collect()
    }

    /// ADR-0086 Amendment E (t-3558 S3): what `node`'s standby stated in its replication `Hello`, kept until its next one.
    pub(crate) fn hello_from(&self, node: &str, capabilities: &[String]) {
        let takes_part = capabilities
            .iter()
            .any(|c| c == agora_protocol::handshake::HUB_AUTO_TAKEOVER_V1);
        self.stated
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .insert(node.to_string(), takes_part);
    }

    /// Whether `node`'s standby stated `hub.auto_takeover.v1` in its last replication `Hello` since this hub started.
    pub(crate) fn stated_auto_takeover(&self, node: &str) -> bool {
        self.stated
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .get(node)
            .copied()
            .unwrap_or(false)
    }

    /// Whether a standby is attached now.
    pub fn attached(&self) -> bool {
        !self.held.borrow().is_empty()
    }

    /// Whether `node`'s standby is attached now (t-947 4d-4).
    pub(crate) fn holds(&self, node: &str) -> bool {
        self.held.borrow().contains_key(node)
    }

    /// The highest position an attached standby acknowledged; `None` without one.
    pub fn held_pos(&self) -> Option<u64> {
        self.held.borrow().values().map(|h| h.pos).max()
    }

    /// Asks every standby's conversation for a round now; returns the generation a standby's `flushed` reaches once it holds that
    /// round.
    pub fn flush(&self) -> u64 {
        let generation = self.asked.fetch_add(1, Ordering::SeqCst).saturating_add(1);
        // Taken after the count moved, so a producer between its look at the count and its wait is either still before the look (it
        // sees the new count) or already waiting (it is woken): never neither.
        drop(self.woken.0.lock().unwrap_or_else(|p| p.into_inner()));
        self.woken.1.notify_all();
        generation
    }

    /// Whether a machine's new state may be recorded now (agent-113's bound): at most one record per machine and state in
    /// [`FOLLOWING_PER_STATE`], and one in [`FOLLOWING_IN_ALL`] for the whole hub. Takes the place when it may.
    pub(crate) fn may_record(&self, node: &str, state: i32, now: Instant) -> bool {
        let mut g = self.recorded.lock().unwrap_or_else(|p| p.into_inner());
        if g.1
            .is_some_and(|t| now.duration_since(t) < FOLLOWING_IN_ALL)
        {
            return false;
        }
        let key = (node.to_string(), state);
        if g.0
            .get(&key)
            .is_some_and(|t| now.duration_since(*t) < FOLLOWING_PER_STATE)
        {
            return false;
        }
        g.0.insert(key, now);
        g.1 = Some(now);
        true
    }

    /// A producer's idle wait: returns after `at_most`, or as soon as a flush past `done` is asked.
    fn idle(&self, done: u64, at_most: Duration) {
        let guard = self.woken.0.lock().unwrap_or_else(|p| p.into_inner());
        let _ = self
            .woken
            .1
            .wait_timeout_while(guard, at_most, |()| self.asked() <= done)
            .map(drop);
    }

    fn asked(&self) -> u64 {
        self.asked.load(Ordering::SeqCst)
    }

    /// t-3446: owes `node` a snapshot at its next start, unless one so owed was given within [`RESNAPSHOT_GAP`]. Whether it is owed.
    fn owe_snapshot(&self, node: &str, now: Instant) -> bool {
        let mut g = self.resnapshots.lock().unwrap_or_else(|p| p.into_inner());
        let r = g.entry(node.to_string()).or_default();
        if !r.owed
            && r.given
                .is_some_and(|t| now.duration_since(t) < RESNAPSHOT_GAP)
        {
            return false;
        }
        r.owed = true;
        true
    }

    /// Whether a snapshot is owed to `node` ([`Self::owe_snapshot`]).
    fn snapshot_owed(&self, node: &str) -> bool {
        let g = self.resnapshots.lock().unwrap_or_else(|p| p.into_inner());
        g.get(node).is_some_and(|r| r.owed)
    }

    /// `node` was sent a whole snapshot: one owed is owed no more, and given now. One that did not reach its end stays owed.
    fn snapshot_sent(&self, node: &str, now: Instant) {
        let mut g = self.resnapshots.lock().unwrap_or_else(|p| p.into_inner());
        if let Some(r) = g.get_mut(node).filter(|r| r.owed) {
            r.owed = false;
            r.given = Some(now);
        }
    }

    fn set(&self, node: &str, held: Option<Held>) {
        self.held
            .send_if_modified(|all| match (held, all.get_mut(node)) {
                (Some(h), Some(was)) if *was == h => false,
                (Some(h), Some(was)) => {
                    *was = h;
                    true
                }
                (Some(h), None) => {
                    all.insert(node.to_string(), h);
                    true
                }
                (None, _) => all.remove(node).is_some(),
            });
    }

    /// Waits at most `within` for one attached standby holding position `pos` and flush `flushed`. On the caller's own task: never a
    /// lock or the store. Without a standby attached when it starts, nothing waits; one detached meanwhile ends the wait too.
    #[cfg(test)]
    pub async fn wait(&self, pos: u64, flushed: u64, within: Duration) -> Waited {
        self.waiter().wait(pos, flushed, within).await
    }

    /// [`Self::wait`] as a value a task of its own can hold (it needs nothing of the hub).
    pub(crate) fn waiter(&self) -> Waiter {
        Waiter(self.watch())
    }
}

/// A wait for the standbys ([`Replication::waiter`]).
pub(crate) struct Waiter(tokio::sync::watch::Receiver<BTreeMap<String, Held>>);

impl Waiter {
    pub(crate) async fn wait(mut self, pos: u64, flushed: u64, within: Duration) -> Waited {
        let covered = |all: &BTreeMap<String, Held>| {
            all.values().any(|h| h.pos >= pos && h.flushed >= flushed)
        };
        if self.0.borrow_and_update().is_empty() {
            return Waited::NoStandby;
        }
        let waited = tokio::time::timeout(within, async {
            loop {
                {
                    let all = self.0.borrow_and_update();
                    if covered(&all) {
                        return Waited::Replicated;
                    }
                    if all.is_empty() {
                        return Waited::NoStandby;
                    }
                }
                if self.0.changed().await.is_err() {
                    return Waited::NoStandby;
                }
            }
        })
        .await;
        waited.unwrap_or(Waited::TimedOut)
    }
}

/// What [`after_standby`] says to do with an answer.
pub(crate) enum Answer {
    /// Send it now (boxed: an answer is large, the other case small).
    Now(Box<v1::CommandResponse>),
    /// It comes on this, once a standby holds the change (or the wait ran out).
    Later(tokio::sync::oneshot::Receiver<v1::CommandResponse>),
}

/// t-947 4d-4: a standby that has acknowledged nothing sent for this long is said to be behind (well before its detach at
/// [`STANDBY_STALL`]).
pub(crate) const BEHIND_AFTER: Duration = Duration::from_secs(10);
/// At most one `StandbyFollowingChanged` per machine and state in this long.
pub(crate) const FOLLOWING_PER_STATE: Duration = Duration::from_secs(10);
/// At most one `StandbyFollowingChanged` for the whole hub in this long.
pub(crate) const FOLLOWING_IN_ALL: Duration = Duration::from_secs(1);

/// t-947 4d-4: one standby conversation's state as the window is told it (`StandbyFollowingChanged`): announced from its attach, moved
/// only on a change, and only as often as [`Replication::may_record`] allows (a change it refuses is tried again at the next look).
#[derive(Debug, Default)]
pub(crate) struct Following {
    /// The state last recorded for this conversation; `None` before its attach.
    published: Option<v1::StandbyFollowing>,
}

impl Following {
    /// What to record now: up to date while attached and acknowledging, behind once data waited unacknowledged [`BEHIND_AFTER`];
    /// nothing before the attach, nothing unchanged, nothing the bound refuses.
    pub(crate) fn look(
        &mut self,
        replication: &Replication,
        node: &str,
        attached: bool,
        waiting: Option<Duration>,
        now: Instant,
    ) -> Option<v1::StandbyFollowing> {
        if !attached {
            return None;
        }
        let state = if waiting.is_some_and(|w| w >= BEHIND_AFTER) {
            v1::StandbyFollowing::Behind
        } else {
            v1::StandbyFollowing::UpToDate
        };
        self.change(replication, node, state, now)
    }

    /// What to record when the conversation ends: detached for a stall, otherwise not connected; nothing for one never announced. Past
    /// the bound (agent-113's review: an end held back would leave the log saying "up to date" for good); it follows a state already
    /// recorded, and those are bounded.
    pub(crate) fn end(&mut self, detached: bool) -> Option<v1::StandbyFollowing> {
        self.published?;
        let state = if detached {
            v1::StandbyFollowing::Detached
        } else {
            v1::StandbyFollowing::NotConnected
        };
        if self.published == Some(state) {
            return None;
        }
        self.published = Some(state);
        Some(state)
    }

    fn change(
        &mut self,
        replication: &Replication,
        node: &str,
        state: v1::StandbyFollowing,
        now: Instant,
    ) -> Option<v1::StandbyFollowing> {
        if self.published == Some(state) || !replication.may_record(node, state as i32, now) {
            return None;
        }
        self.published = Some(state);
        Some(state)
    }
}

/// A conversation's [`Following`] with what it needs to record a change as the hub's own fact; its end is recorded when it is dropped,
/// whatever ends the conversation.
struct Announce {
    hub: Arc<Hub>,
    node: String,
    following: Following,
    /// The conversation ends with the standby detached for a stall.
    detached: bool,
}

impl Announce {
    fn look(&mut self, attached: bool, waiting: Option<Duration>) {
        let now = Instant::now();
        if let Some(state) =
            self.following
                .look(self.hub.replication(), &self.node, attached, waiting, now)
        {
            record_following(&self.hub, &self.node, state, now_ms());
        }
    }
}

impl Drop for Announce {
    fn drop(&mut self) {
        if let Some(state) = self.following.end(self.detached) {
            record_following(&self.hub, &self.node, state, now_ms());
        }
    }
}

/// Records `state` for `node` off the runtime, not waited for (the hub's lock and store are never taken on the conversation's task).
/// `at_ms` is when it was decided, so a late run of the blocking task never moves its time.
fn record_following(hub: &Arc<Hub>, node: &str, state: v1::StandbyFollowing, at_ms: u64) {
    let (hub, node) = (Arc::clone(hub), node.to_string());
    if let Ok(rt) = tokio::runtime::Handle::try_current() {
        drop(rt.spawn_blocking(move || {
            if let Err(e) = hub.record_standby_following(&node, state, at_ms) {
                crate::log_line!("standby {node}: its state not recorded: {}", e.0);
            }
        }));
    }
}

/// How long a security change's confirmation waits for a standby (ADR-0086 section 2: 2 s), then goes anyway, audited.
pub(crate) const COMPLETION_WAIT: Duration = Duration::from_secs(2);

/// ADR-0086 section 2 (t-947 4d-3): the answer to a security change (`action`), already committed and in effect, given once a standby
/// holds it. Only an `Ok` waits, and only while a standby is attached: it asks every conversation for a round at once (the feed runs
/// at once after a security change), takes the store's last position after that, and waits at most [`COMPLETION_WAIT`] on a task of its
/// own, never the client's loop, the hub's lock or the store's. Timed out, the answer goes anyway and the audit says
/// `standby.not_replicated[action=…]`, at most once an hour per action. [`Answer::Now`]: nothing to wait for.
pub(crate) fn after_standby(hub: &Hub, action: &'static str, resp: v1::CommandResponse) -> Answer {
    let ok = matches!(resp.result, Some(v1::command_response::Result::Ok(_)));
    let Some(wait) = ok.then(|| flush_and_wait(hub)).flatten() else {
        return Answer::Now(Box::new(resp));
    };
    let store = hub.shared_store();
    let (tx, rx) = tokio::sync::oneshot::channel();
    tokio::spawn(async move {
        let waited = wait.await;
        // The answer first (agent-113's review: an audit write waiting on a busy store must not make a committed change look failed),
        // then the audit row, off the runtime and not waited for.
        let _ = tx.send(resp);
        if waited == Waited::TimedOut {
            not_replicated(store, action);
        }
    });
    Answer::Later(rx)
}

/// The wait of [`after_standby`], for a change already committed: every standby conversation is asked for a round now, the store's
/// last position is read after that, and the returned future waits at most [`COMPLETION_WAIT`] for a standby holding both. It needs
/// nothing of the hub, so a task of its own holds it. `None`: no standby is attached, nothing to wait for. Also the hub CLI's direct
/// writers' flush (ADR-0086 Amendment C).
pub(crate) fn flush_and_wait(
    hub: &Hub,
) -> Option<impl std::future::Future<Output = Waited> + Send + 'static> {
    let replication = hub.replication();
    if !replication.attached() {
        return None;
    }
    // The change is committed; the flush's generation is taken after it, then the position (agent-113's order).
    let generation = replication.flush();
    // A position that cannot be read is waited for as if beyond everything: the answer times out and is audited, never early.
    let pos = hub
        .store()
        .lock()
        .ok()
        .and_then(|c| rep::last_pos(&c).ok())
        .unwrap_or(u64::MAX);
    let waiter = replication.waiter();
    Some(async move { waiter.wait(pos, generation, COMPLETION_WAIT).await })
}

/// The audit row of a change no standby held in time, `standby.not_replicated[action=…]`, at most once an hour per action, off the
/// runtime and not waited for.
pub(crate) fn not_replicated(store: Arc<crate::store::SqliteStore>, action: &str) {
    let action = format!("standby.not_replicated[action={action}]");
    drop(tokio::task::spawn_blocking(move || {
        rep::audit_once(&store, "", &action, "standby.behind", now_ms())
    }));
}

#[cfg(test)]
impl Replication {
    /// Tests: a standby's entry as if it acknowledged `held` (`None`: gone), without a conversation.
    pub(crate) fn hold_for_test(&self, node: &str, held: Option<Held>) {
        self.set(node, held);
    }
}

/// A standby's entry in [`Replication`], removed when its conversation ends (whatever ends it).
struct Attachment<'a> {
    replication: &'a Replication,
    node: String,
}

impl Drop for Attachment<'_> {
    fn drop(&mut self) {
        self.replication.set(&self.node, None);
    }
}

/// What the standby holds once it applied a frame.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
struct Marks {
    pos: u64,
    feed_seq: u64,
    audit: u64,
    chain: u64,
}

impl Marks {
    fn covered_by(&self, ack: &v1::ReplicaAck) -> bool {
        ack.pos >= self.pos
            && ack.feed_seq >= self.feed_seq
            && ack.audit_id >= self.audit
            && ack.chain_seq >= self.chain
    }
}

/// What the producer hands the conversation.
enum Out {
    Frame {
        kind: u8,
        payload: Vec<u8>,
        marks: Marks,
        /// A table frame of a round whose last frame is still to come: a standby that acknowledged everything sent is not attached yet.
        mid_round: bool,
    },
    Refused(v1::ReplicaRefused),
    Failed(StoreError),
    /// A flush's round is out: once the standby acknowledges `marks`, it holds flush `generation`.
    Flushed {
        generation: u64,
        marks: Marks,
    },
}

/// Serves one standby's conversation once its certificate is known (`node_id`, `serial_hex`) and its first frame read.
/// `from`: where the connection comes from, when that says where the machine is. `timing`: [`ReplicaTiming::default`] (tests pass shorter
/// ones).
#[allow(clippy::too_many_arguments)]
pub async fn serve_replica<S>(
    mut conn: Conn<S>,
    first: Frame,
    hub: &Arc<Hub>,
    support: &Support,
    node_id: &str,
    serial_hex: &str,
    from: Option<IpAddr>,
    timing: ReplicaTiming,
) -> Result<(), ServeError>
where
    S: AsyncRead + AsyncWrite + Unpin,
{
    let result = converse(
        &mut conn, first, hub, support, node_id, serial_hex, from, timing,
    )
    .await;
    match &result {
        Err(ServeError::Protocol(e)) => {
            crate::log_line!(
                "standby refused: {node_id} {} {:?}",
                e.code.as_str(),
                e.params
            );
            conn.close_with(e.code.as_str()).await;
        }
        Err(ServeError::Silent) => {
            crate::log_line!("standby silent: {node_id}");
            let _ = tokio::time::timeout(Duration::from_secs(1), conn.close()).await;
        }
        Err(ServeError::Store(e)) => {
            crate::log_line!("standby link ended: {node_id} store: {}", e.0)
        }
        _ => {}
    }
    result
}

/// The refusal and the detach are audited, at most once per machine and action an hour ([`rep::audit_once`]), off the runtime (it
/// writes on the hub's connection); never each batch.
async fn audit(hub: &Arc<Hub>, node_id: &str, action: String, outcome: String) {
    let (hub, node) = (Arc::clone(hub), node_id.to_string());
    let written = tokio::task::spawn_blocking(move || {
        rep::audit_once(hub.store(), &node, &action, &outcome, now_ms())
    })
    .await;
    if let Ok(Err(e)) = written {
        crate::log_line!("standby {node_id}: audit row not written: {}", e.0);
    }
}

fn superseded(record: &v1::HubRecord) -> v1::ReplicaRefused {
    refusal(
        ErrorCode::HubSuperseded,
        &[(
            "epoch",
            v1::param_value::Value::Str(record.epoch.to_string()),
        )],
    )
}

fn refusal(code: ErrorCode, params: &[(&str, v1::param_value::Value)]) -> v1::ReplicaRefused {
    v1::ReplicaRefused {
        error: Some(v1::ErrorInfo {
            code: code.as_str().to_string(),
            params: params
                .iter()
                .map(|(k, v)| {
                    (
                        (*k).to_string(),
                        v1::ParamValue {
                            value: Some(v.clone()),
                        },
                    )
                })
                .collect(),
        }),
        withdrawal: None,
    }
}

#[allow(clippy::too_many_arguments)]
async fn converse<S>(
    conn: &mut Conn<S>,
    first: Frame,
    hub: &Arc<Hub>,
    support: &Support,
    node_id: &str,
    serial_hex: &str,
    from: Option<IpAddr>,
    timing: ReplicaTiming,
) -> Result<(), ServeError>
where
    S: AsyncRead + AsyncWrite + Unpin,
{
    if (first.stream_id, first.kind) != (STREAM_CONTROL, kinds::HELLO) {
        return Err(invalid("frame"));
    }
    let hello = v1::Hello::decode(first.payload.as_slice()).map_err(|_| invalid("hello"))?;
    if hello.role != v1::Role::Standby as i32 {
        return Err(invalid("role"));
    }
    hub.replication().hello_from(node_id, &hello.capabilities);
    if let Some(record) = hub.superseded() {
        return Err(ServeError::Protocol(
            Error::new(ErrorCode::HubSuperseded).with("epoch", record.epoch.to_string().as_str()),
        ));
    }
    let mut welcome = agora_protocol::handshake::negotiate(&hello, support, node_id, now_ms())
        .map_err(ServeError::Protocol)?;
    welcome.hub_epoch = hub.hub_epoch();
    // ADR-0086 Amendment D: only a conversation that agreed on the head checks the copy's last event and carries the head.
    let head = welcome
        .capabilities
        .iter()
        .any(|c| c == agora_protocol::handshake::HUB_REPLICA_HEAD_V1);
    let members = welcome
        .capabilities
        .iter()
        .any(|c| c == agora_protocol::handshake::HUB_REPLICA_MEMBERS_V1);
    conn.send(&frame(
        STREAM_CONTROL,
        kinds::WELCOME,
        welcome.encode_to_vec(),
    ))
    .await?;
    let asked = tokio::time::timeout(
        timing.silence,
        expect(conn, STREAM_EVENTS, kinds::REPLICA_HELLO),
    )
    .await
    .map_err(|_| ServeError::Silent)??;
    let asked =
        v1::ReplicaHello::decode(asked.payload.as_slice()).map_err(|_| invalid("replica_hello"))?;
    let db = hub.store().path().ok_or_else(|| {
        ServeError::Protocol(Error::new(ErrorCode::Internal).with("incident_id", "replica-no-file"))
    })?;
    let group = hub.group_id()?;
    let epoch = hub.hub_epoch();
    let schema = crate::store::REPLICA_SCHEMA;
    // A machine with no grant in force is refused before it can take a place (the producer checks again, on its reader, with the
    // connection's own certificate).
    let in_force = {
        let (hub, node) = (Arc::clone(hub), node_id.to_string());
        tokio::task::spawn_blocking(move || {
            let kept = hub.standby_kept(&node);
            (hub.standby_in_force(&node, now_ms()), kept)
        })
        .await
        .map_err(|e| ServeError::Store(StoreError(e.to_string())))?
    };
    if !in_force.0 {
        let mut refused = refusal(
            ErrorCode::HubStandbyNotAllowed,
            &[("node_id", v1::param_value::Value::Str(node_id.to_string()))],
        );
        refused.withdrawal = in_force.1.filter(|k| !k.grant.allowed).map(|k| k.grant);
        let _ = tokio::time::timeout(
            Duration::from_secs(1),
            conn.send(&frame(
                STREAM_EVENTS,
                kinds::REPLICA_REFUSED,
                refused.encode_to_vec(),
            )),
        )
        .await;
        let code = ErrorCode::HubStandbyNotAllowed.as_str();
        audit(
            hub,
            node_id,
            format!("standby.refused[code={code}]"),
            code.to_string(),
        )
        .await;
        conn.close_with(code).await;
        return Ok(());
    }
    let _slot = match Slot::take(&db, node_id) {
        Ok(slot) => slot,
        Err(limit) => {
            let refused = refusal(
                ErrorCode::RateLimited,
                &[(
                    "limit",
                    v1::param_value::Value::Int(i64::try_from(limit).unwrap_or(i64::MAX)),
                )],
            );
            let _ = tokio::time::timeout(
                Duration::from_secs(1),
                conn.send(&frame(
                    STREAM_EVENTS,
                    kinds::REPLICA_REFUSED,
                    refused.encode_to_vec(),
                )),
            )
            .await;
            let code = ErrorCode::RateLimited.as_str();
            audit(
                hub,
                node_id,
                format!("standby.refused[code={code}]"),
                code.to_string(),
            )
            .await;
            conn.close_with(code).await;
            return Ok(());
        }
    };

    hub.replication().connected_from(node_id, from);

    // One frame waits at most: the grant is checked before each is handed over, so little can leave after a cutoff.
    let (tx, mut rx) = tokio::sync::mpsc::channel::<Out>(1);
    let stop = Arc::new(AtomicBool::new(false));
    let producer = Producer {
        hub: Arc::clone(hub),
        db,
        node_id: node_id.to_string(),
        serial: serial_hex.to_string(),
        out: tx,
        stop: Arc::clone(&stop),
        feed_every: timing.feed,
        recheck: timing.recheck,
        rt: tokio::runtime::Handle::current(),
    };
    // The answer to `ReplicaHello` is the producer's first output: it decides with its own reader whether the machine is served and
    // whether a snapshot comes first.
    let start = Start {
        asked,
        group,
        epoch,
        schema,
        head,
        members,
    };
    let thread = std::thread::Builder::new()
        .name("agora-replica".into())
        .spawn(move || producer.run(start))
        .map_err(|e| ServeError::Store(StoreError(e.to_string())))?;
    let ended = pump(conn, &mut rx, hub, node_id, timing.silence, timing.stall).await;
    stop.store(true, Ordering::SeqCst);
    drop(rx);
    // The producer sees the channel closed (or `stop`) within one poll; joining it here keeps its reader from outliving the
    // conversation, off the runtime.
    let _ = tokio::task::spawn_blocking(move || thread.join()).await;
    ended
}

/// Forwards the producer's frames, takes the standby's acknowledgements, and detaches a standby that stalls.
async fn pump<S>(
    conn: &mut Conn<S>,
    rx: &mut tokio::sync::mpsc::Receiver<Out>,
    hub: &Arc<Hub>,
    node_id: &str,
    silence: Duration,
    stall: Duration,
) -> Result<(), ServeError>
where
    S: AsyncRead + AsyncWrite + Unpin,
{
    let mut sent = Marks::default();
    let mut waiting_since: Option<Instant> = None;
    // ADR-0086 step 4 (t-947 4d): what this standby acknowledged, the flushes whose rounds it has yet to acknowledge, and its entry in
    // the hub's replication state once it acknowledged everything sent (removed when this ends, whatever ends it).
    let replication = hub.replication();
    let mut acked: Option<v1::ReplicaAck> = None;
    let mut flushes: VecDeque<(u64, Marks)> = VecDeque::new();
    let mut flushed = 0u64;
    let mut attachment: Option<Attachment<'_>> = None;
    // A round's frames are out but not its last one: not attached on an acknowledgement until it is (agent-113's review).
    let mut mid_round = false;
    // t-947 4d-4: how this standby follows, as the owner's window is told it.
    let mut announce = Announce {
        hub: Arc::clone(hub),
        node: node_id.to_string(),
        following: Following::default(),
        detached: false,
    };
    let mut tick = tokio::time::interval(Duration::from_millis(250).min(stall));
    tick.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
    loop {
        tokio::select! {
            out = rx.recv() => match out {
                Some(Out::Frame { kind, payload, marks, mid_round: open }) => {
                    tokio::time::timeout(silence, conn.send(&frame(STREAM_EVENTS, kind, payload)))
                        .await
                        .map_err(|_| ServeError::Silent)??;
                    mid_round = open;
                    if marks != sent {
                        sent = marks;
                        waiting_since.get_or_insert_with(Instant::now);
                    }
                }
                Some(Out::Refused(r)) => {
                    let code = r.error.as_ref().map(|e| e.code.clone()).unwrap_or_default();
                    let _ = tokio::time::timeout(
                        Duration::from_secs(1),
                        conn.send(&frame(STREAM_EVENTS, kinds::REPLICA_REFUSED, r.encode_to_vec())),
                    )
                    .await;
                    audit(hub, node_id, format!("standby.refused[code={code}]"), code.clone()).await;
                    conn.close_with(&code).await;
                    return Ok(());
                }
                Some(Out::Failed(e)) => return Err(ServeError::Store(e)),
                Some(Out::Flushed { generation, marks }) => {
                    if acked.as_ref().is_some_and(|a| marks.covered_by(a)) {
                        flushed = flushed.max(generation);
                        if let (Some(a), Some(_)) = (acked.as_ref(), attachment.as_ref()) {
                            replication.set(
                                node_id,
                                Some(Held {
                                    pos: a.pos.min(sent.pos),
                                    flushed,
                                }),
                            );
                        }
                    } else {
                        flushes.push_back((generation, marks));
                    }
                }
                None => return Ok(()),
            },
            f = conn.recv() => {
                let Some(f) = f? else { return Ok(()) };
                // ADR-0086 Amendment E (t-3558 S1): every frame of the conversation counts toward the lease the hub watches.
                replication.heard_from(node_id, Instant::now());
                match (f.stream_id, f.kind) {
                    (STREAM_EVENTS, kinds::REPLICA_ACK) => {
                        let ack = v1::ReplicaAck::decode(f.payload.as_slice()).map_err(|_| invalid("replica_ack"))?;
                        if sent.covered_by(&ack) {
                            waiting_since = None;
                            if !mid_round {
                                attachment.get_or_insert_with(|| Attachment {
                                    replication,
                                    node: node_id.to_string(),
                                });
                            }
                        } else if waiting_since.is_some()
                            && acked.as_ref().map_or(
                                ack.pos > 0
                                    || ack.feed_seq > 0
                                    || ack.audit_id > 0
                                    || ack.chain_seq > 0,
                                |prev| {
                                    ack.pos > prev.pos
                                        || ack.feed_seq > prev.feed_seq
                                        || ack.audit_id > prev.audit_id
                                        || ack.chain_seq > prev.chain_seq
                                },
                            )
                        {
                            // Progress: only an advancing acknowledgement restarts the stall clock.
                            waiting_since = Some(Instant::now());
                        }
                        while flushes.front().is_some_and(|(_, m)| m.covered_by(&ack)) {
                            if let Some((g, _)) = flushes.pop_front() {
                                flushed = flushed.max(g);
                            }
                        }
                        // What it holds is never more than what was sent to it (an acknowledgement past that says nothing more).
                        if attachment.is_some() {
                            replication.set(
                                node_id,
                                Some(Held {
                                    pos: ack.pos.min(sent.pos),
                                    flushed,
                                }),
                            );
                        }
                        acked = Some(ack);
                    }
                    (STREAM_CONTROL, kinds::PING) => {
                        tokio::time::timeout(
                            silence,
                            conn.send(&frame(STREAM_CONTROL, kinds::PONG, f.payload)),
                        )
                        .await
                        .map_err(|_| ServeError::Silent)??;
                    }
                    _ => return Err(invalid("frame")),
                }
            }
            _ = tick.tick() => {
                announce.look(attachment.is_some(), waiting_since.map(|t| t.elapsed()));
                if waiting_since.is_some_and(|t| t.elapsed() >= stall) {
                    announce.detached = true;
                    audit(hub, node_id, "standby.detached".into(), "standby.stalled".into()).await;
                    let _ = tokio::time::timeout(Duration::from_secs(1), conn.close()).await;
                    return Ok(());
                }
            }
        }
    }
}

struct Start {
    asked: v1::ReplicaHello,
    group: String,
    epoch: u64,
    schema: u32,
    /// Both sides agreed on `hub.replica.head.v1` (ADR-0086 Amendment D).
    head: bool,
    /// The other machines of the group are told (`hub.replica.members.v1`).
    members: bool,
}

struct Producer {
    hub: Arc<Hub>,
    db: PathBuf,
    node_id: String,
    serial: String,
    out: tokio::sync::mpsc::Sender<Out>,
    stop: Arc<AtomicBool>,
    feed_every: Duration,
    recheck: Duration,
    /// The runtime the conversation runs on: the producer (a thread of its own) waits on it for room in the channel.
    rt: tokio::runtime::Handle,
}

/// Why the producer stopped early: the conversation went (nothing more to say), or the machine is not served any more.
enum Halt {
    Gone,
    Refused,
}

struct State {
    marks: Marks,
    digests: HashMap<String, Vec<u8>>,
    checked: Instant,
    fed: Instant,
    version: i64,
    /// The last flush ([`Replication::flush`]) whose round this conversation sent.
    flushed: u64,
    /// `data_version` when the last feed round looked: an unchanged database is not read again.
    fed_version: i64,
    /// Each events frame carries the hub's head (`ReplicaEvents.head_pos`, ADR-0086 Amendment D): agreed on in this conversation.
    head: bool,
    /// The other machines this conversation was told last (t-3558); `None` when it did not agree on them.
    members: Option<Vec<v1::ReplicaMember>>,
}

impl Producer {
    fn run(self, start: Start) {
        if let Err(e) = self.serve(start) {
            let _ = self.out.blocking_send(Out::Failed(e));
        }
    }

    /// Hands one frame over: it waits for room first, then checks the machine holding that room, and only then hands it over, so a
    /// frame waiting for a slow standby is never handed over after a cutoff that came while it waited. With a channel of one, at most the
    /// frame being sent and the one waiting leave after a cutoff.
    fn send(
        &self,
        reader: &Connection,
        kind: u8,
        payload: Vec<u8>,
        marks: Marks,
    ) -> Result<Result<(), Halt>, StoreError> {
        self.send_frame(reader, kind, payload, marks, false)
    }

    /// [`Self::send`], saying whether the frame is a round's table frame with more of the round to come.
    fn send_frame(
        &self,
        reader: &Connection,
        kind: u8,
        payload: Vec<u8>,
        marks: Marks,
        mid_round: bool,
    ) -> Result<Result<(), Halt>, StoreError> {
        if self.stop.load(Ordering::SeqCst) {
            return Ok(Err(Halt::Gone));
        }
        let Ok(room) = self.rt.block_on(self.out.reserve()) else {
            return Ok(Err(Halt::Gone));
        };
        if let Some(record) = self.hub.superseded() {
            drop(room);
            return Ok(Err(self.refuse(superseded(&record))));
        }
        if let Err(refused) = self.served(reader)? {
            drop(room);
            return Ok(Err(self.refuse(refused)));
        }
        room.send(Out::Frame {
            kind,
            payload,
            marks,
            mid_round,
        });
        Ok(Ok(()))
    }

    fn refuse(&self, refused: v1::ReplicaRefused) -> Halt {
        let _ = self.out.blocking_send(Out::Refused(refused));
        Halt::Refused
    }

    /// Whether the machine is served now: this hub has not stepped down (agent-113's review: a hub that steps down while a standby is
    /// connected stops serving it), and its certificate and grant hold ([`rep::served`]); otherwise the refusal is handed over.
    fn check(&self, reader: &Connection) -> Result<Result<(), Halt>, StoreError> {
        if let Some(record) = self.hub.superseded() {
            return Ok(Err(self.refuse(superseded(&record))));
        }
        Ok(self.served(reader)?.map_err(|refused| self.refuse(refused)))
    }

    /// The machine's certificate and grant, on the reader: `Err` with its refusal when they do not hold.
    fn served(&self, reader: &Connection) -> Result<Result<(), v1::ReplicaRefused>, StoreError> {
        let kept = self.hub.standby_kept(&self.node_id);
        Ok(
            match rep::served(reader, kept.as_ref(), &self.node_id, &self.serial, now_ms())? {
                Served::Yes => Ok(()),
                // The connection's own certificate is known revoked: said with its own code, on which the standby deletes its copy.
                Served::Revoked => Err(refusal(
                    ErrorCode::AuthDeviceRevoked,
                    &[(
                        "device_id",
                        v1::param_value::Value::Str(self.node_id.clone()),
                    )],
                )),
                Served::No { withdrawal } => {
                    let mut refused = refusal(
                        ErrorCode::HubStandbyNotAllowed,
                        &[("node_id", v1::param_value::Value::Str(self.node_id.clone()))],
                    );
                    refused.withdrawal = withdrawal;
                    Err(refused)
                }
            },
        )
    }

    fn serve(&self, start: Start) -> Result<(), StoreError> {
        let reader = crate::store::open_reader(&self.db)?;
        if self.check(&reader)?.is_err() {
            return Ok(());
        }
        let last_pos = rep::last_pos(&reader)?;
        let (audit_end, chain_end) = rep::tail_ends(&reader)?;
        let a = &start.asked;
        if a.schema_version != start.schema {
            self.refuse(refusal(
                ErrorCode::HubStandbySchema,
                &[
                    (
                        "hub_version",
                        v1::param_value::Value::Int(i64::from(start.schema)),
                    ),
                    (
                        "standby_version",
                        v1::param_value::Value::Int(i64::from(a.schema_version)),
                    ),
                ],
            ));
            return Ok(());
        }
        // A copy is continued only when it is of this group, under this epoch, and nothing of it is ahead of this hub.
        let mut snapshot = a.group_id != start.group
            || a.epoch != start.epoch
            || a.after_pos > last_pos
            || a.audit_after_id > audit_end
            || a.chain_after_seq > chain_end;
        // ADR-0086 Amendment D: and, when the head was agreed on, only when the copy's last event is this hub's own event at that
        // position (another event there, none, or one retention removed: the copy is no prefix of this log). An older standby sends no
        // hash and offers no capability: continued as before, it cannot be checked.
        if start.head && !snapshot && a.after_pos > 0 {
            let own = rep::last_event_hash(rep::event_at(&reader, a.after_pos)?);
            snapshot = own.is_empty() || own != a.last_event_hash;
        }
        // t-3446: and only when no snapshot is owed to it, for a table row the feed could not carry.
        snapshot = snapshot || self.hub.replication().snapshot_owed(&self.node_id);
        let welcome = v1::ReplicaWelcome {
            group_id: start.group.clone(),
            epoch: start.epoch,
            last_pos,
            snapshot,
            schema_version: start.schema,
        };
        let mut st = State {
            marks: if snapshot {
                Marks::default()
            } else {
                Marks {
                    pos: a.after_pos,
                    feed_seq: a.feed_seq,
                    audit: a.audit_after_id,
                    chain: a.chain_after_seq,
                }
            },
            digests: HashMap::new(),
            checked: Instant::now(),
            fed: Instant::now(),
            // Never a value `data_version` gives, so the first look reads: a continued copy catches up on what was committed before.
            version: i64::MIN,
            flushed: 0,
            fed_version: i64::MIN,
            head: start.head,
            members: start.members.then(Vec::new),
        };
        if self
            .send(
                &reader,
                kinds::REPLICA_WELCOME,
                welcome.encode_to_vec(),
                st.marks,
            )?
            .is_err()
        {
            return Ok(());
        }
        if snapshot {
            if self.snapshot(&reader, &mut st)?.is_err() {
                return Ok(());
            }
            self.hub
                .replication()
                .snapshot_sent(&self.node_id, Instant::now());
        }
        // The first feed round right away: a continued copy learns every table, a fresh snapshot only what changed since.
        if self.feed(&reader, &mut st)?.is_err() {
            return Ok(());
        }
        if self.members(&reader, &mut st)?.is_err() {
            return Ok(());
        }
        loop {
            // A flush asked before this look is in this round: the events stored until now, then the tables (t-947 4d).
            let asked = self.hub.replication().asked();
            if self.events(&reader, &mut st)?.is_err() {
                return Ok(());
            }
            let flush = asked > st.flushed;
            if (flush || st.fed.elapsed() >= self.feed_every)
                && self.feed(&reader, &mut st)?.is_err()
            {
                return Ok(());
            }
            if flush {
                let out = Out::Flushed {
                    generation: asked,
                    marks: st.marks,
                };
                if self.rt.block_on(self.out.send(out)).is_err() {
                    return Ok(());
                }
                st.flushed = asked;
            }
            if st.checked.elapsed() >= self.recheck {
                if self.check(&reader)?.is_err() || self.members(&reader, &mut st)?.is_err() {
                    return Ok(());
                }
                st.checked = Instant::now();
            }
            if self.stop.load(Ordering::SeqCst) || self.out.is_closed() {
                return Ok(());
            }
            // The look for new events every `POLL` stays; a flush asked meanwhile wakes it at once (t-947 4d-3: a security change's
            // answer waits for this round).
            self.hub
                .replication()
                .idle(st.flushed, POLL.min(self.recheck));
        }
    }

    /// t-3558: the other standbys of the group and where each was served from last, whole again when that changed: those the hub would
    /// serve now, at most [`crate::standby_copy::MEMBERS`]. Nothing in the first minute of the hub ([`MEMBERS_WAIT`]) or while it knows none.
    fn members(&self, reader: &Connection, st: &mut State) -> Result<Result<(), Halt>, StoreError> {
        let Some(said) = st.members.as_mut() else {
            return Ok(Ok(()));
        };
        if !self.hub.replication().members_due() {
            return Ok(Ok(()));
        }
        let now = now_ms();
        let others = self.hub.replication().others(&self.node_id);
        let members: Vec<_> = others
            .into_iter()
            .filter(|(node, _)| self.hub.standby_in_force(node, now))
            .take(crate::standby_copy::MEMBERS)
            .map(|(node_id, ip)| v1::ReplicaMember {
                node_id,
                addresses: vec![ip.to_string()],
            })
            .collect();
        if *said == members {
            return Ok(Ok(()));
        }
        said.clone_from(&members);
        let payload = v1::ReplicaMembers { members }.encode_to_vec();
        self.send(reader, kinds::REPLICA_MEMBERS, payload, st.marks)
    }

    /// The snapshot: made when this hub's turn comes (the reader holds no transaction meanwhile) and opened before the turn is given
    /// back, then sent in chunks, each handed over only after the machine is checked, then deleted (its `Drop`).
    fn snapshot(
        &self,
        reader: &Connection,
        st: &mut State,
    ) -> Result<Result<(), Halt>, StoreError> {
        let io = |e: std::io::Error| StoreError(e.to_string());
        if let Err(h) = self.check(reader)? {
            return Ok(Err(h));
        }
        // Inside the turn nothing waits on the standby (a refusal is handed over only after the turn is given back, agent-113's
        // review): a slow standby never holds every other standby's snapshot up.
        let made = {
            let Some(_turn) = self.turn() else {
                return Ok(Err(Halt::Gone));
            };
            match self.hub.superseded() {
                Some(record) => Err(superseded(&record)),
                None => match self.served(reader)? {
                    Err(refused) => Err(refused),
                    Ok(()) => {
                        let dir = rep::snapshot_dir(&self.db)?;
                        let snap = rep::make_snapshot(&self.db, &dir)?;
                        let file = std::fs::File::open(&snap.path).map_err(io)?;
                        Ok((snap, file))
                    }
                },
            }
        };
        // `file` is bound after `snap`, so it is dropped first on every way out of here: the file is closed before `Snapshot`'s `Drop`
        // removes it (on Windows an open file cannot be removed, and it would stay until the hub's next start).
        let (snap, mut file) = match made {
            Ok(made) => made,
            Err(refused) => return Ok(Err(self.refuse(refused))),
        };
        let mut offset = 0u64;
        let mut buf = vec![0u8; CHUNK];
        loop {
            file.seek(SeekFrom::Start(offset)).map_err(io)?;
            let mut n = 0;
            while n < CHUNK {
                let r = file.read(&mut buf[n..]).map_err(io)?;
                if r == 0 {
                    break;
                }
                n += r;
            }
            let last = offset + n as u64 >= snap.size;
            let chunk = v1::ReplicaSnapshotChunk {
                offset,
                bytes: buf[..n].to_vec(),
                size: snap.size,
                last,
                sha256: if last {
                    snap.sha256.clone()
                } else {
                    Vec::new()
                },
            };
            let marks = if last {
                Marks {
                    pos: snap.last_pos,
                    feed_seq: 0,
                    audit: snap.audit_last,
                    chain: snap.chain_last,
                }
            } else {
                st.marks
            };
            if let Err(h) = self.send(
                reader,
                kinds::REPLICA_SNAPSHOT_CHUNK,
                chunk.encode_to_vec(),
                marks,
            )? {
                return Ok(Err(h));
            }
            offset += n as u64;
            if last {
                st.marks = marks;
                st.digests = snap.digests.clone();
                st.checked = Instant::now();
                drop(file);
                drop(snap);
                return Ok(Ok(()));
            }
        }
    }

    /// The hub's one snapshot turn, waited for while the standby is there: `None` once it is gone (t-3355), so a standby that left
    /// while queued behind other snapshots gives its place back at once and has no snapshot made that nobody reads.
    fn turn(&self) -> Option<std::sync::MutexGuard<'_, ()>> {
        let turn = &self.hub.replication().snapshot_turn;
        loop {
            if self.stop.load(Ordering::SeqCst) || self.out.is_closed() {
                return None;
            }
            match turn.try_lock() {
                Ok(turn) => return Some(turn),
                Err(std::sync::TryLockError::Poisoned(p)) => return Some(p.into_inner()),
                Err(std::sync::TryLockError::WouldBlock) => std::thread::sleep(POLL),
            }
        }
    }

    /// The events after the standby's position, when another connection committed since the last look.
    fn events(&self, reader: &Connection, st: &mut State) -> Result<Result<(), Halt>, StoreError> {
        let version = rep::data_version(reader)?;
        if version == st.version {
            return Ok(Ok(()));
        }
        loop {
            let page = events_after(reader, st.marks.pos, EVENT_PAGE)?;
            if page.is_empty() {
                break;
            }
            let full = page.len() == EVENT_PAGE;
            // The hub's head when it read this page, never below the page's last position (ADR-0086 Amendment D item 2): one indexed
            // MAX per page, only in a conversation that agreed on it.
            let head_pos = if st.head {
                let last = page.last().map_or(0, |e| e.pos);
                rep::last_pos(reader)?.max(last)
            } else {
                0
            };
            let mut batch = v1::ReplicaEvents {
                head_pos,
                ..Default::default()
            };
            let mut bytes = 0usize;
            for e in page {
                let positioned = positioned(e);
                let len = positioned.encoded_len();
                if !batch.events.is_empty() && bytes + len > FRAME_BUDGET {
                    if let Err(h) = self.events_out(reader, st, &mut batch)? {
                        return Ok(Err(h));
                    }
                    bytes = 0;
                }
                bytes += len;
                batch.events.push(positioned);
            }
            if let Err(h) = self.events_out(reader, st, &mut batch)? {
                return Ok(Err(h));
            }
            if !full {
                break;
            }
        }
        st.version = version;
        Ok(Ok(()))
    }

    fn events_out(
        &self,
        reader: &Connection,
        st: &mut State,
        batch: &mut v1::ReplicaEvents,
    ) -> Result<Result<(), Halt>, StoreError> {
        let Some(last) = batch.events.last().map(|e| e.pos) else {
            return Ok(Ok(()));
        };
        let marks = Marks {
            pos: last,
            ..st.marks
        };
        // The next frame of the same page carries the same head.
        let head_pos = batch.head_pos;
        let payload = std::mem::take(batch).encode_to_vec();
        batch.head_pos = head_pos;
        if let Err(h) = self.send(reader, kinds::REPLICA_EVENTS, payload, marks)? {
            return Ok(Err(h));
        }
        st.checked = Instant::now();
        st.marks = marks;
        Ok(Ok(()))
    }

    /// One feed round: every table whose digest changed since the standby last had it (the digest computed streaming, the rows read
    /// only for a table that changed), whole; then the audit trail's tails. Each part is handed over only after the machine is checked.
    fn feed(&self, reader: &Connection, st: &mut State) -> Result<Result<(), Halt>, StoreError> {
        st.fed = Instant::now();
        // Nothing committed since the last round looked (read before the tables, so a commit during the round is looked at next time):
        // no table is read (agent-113's review: a round then costs one pragma).
        let version = rep::data_version(reader)?;
        if version == st.fed_version {
            return Ok(Ok(()));
        }
        st.fed_version = version;
        let schema = crate::store::REPLICA_SCHEMA;
        let before = st.marks.feed_seq;
        let round = before.saturating_add(1);
        let mut any = false;
        // Each frame waits for the next before it leaves, so the round's last one goes with `round_last` (agent-113's review: the
        // standby counts a round as applied only once it committed that frame, and only that frame's marks carry the round).
        let mut held: Option<(v1::ReplicaTable, Marks)> = None;
        for name in rep::fed_tables() {
            if st.digests.get(name) == Some(&rep::table_digest(reader, name)?) {
                continue;
            }
            // Read once more, whole: the digest sent is the one of exactly the rows sent.
            let t = rep::read_table(reader, name)?;
            any = true;
            let parts = split_rows(t.rows);
            let count = parts.len();
            for (i, rows) in parts.into_iter().enumerate() {
                let last = i + 1 == count;
                let table = v1::ReplicaTable {
                    schema_version: schema,
                    feed_seq: round,
                    name: t.name.clone(),
                    digest: if last { t.digest.clone() } else { Vec::new() },
                    columns: t.columns.clone(),
                    rows,
                    append: false,
                    last,
                    round_last: false,
                };
                // Two bytes more once `round_last` is set on the round's last frame.
                if table.encoded_len() + 2 > DEFAULT_MAX_PAYLOAD {
                    return Ok(Err(self.too_large(name)?));
                }
                let marks = Marks {
                    feed_seq: round,
                    ..st.marks
                };
                if let Err(h) = self.put(reader, &mut held, (table, marks), before)? {
                    return Ok(Err(h));
                }
            }
            st.checked = Instant::now();
            st.digests.insert(name.to_string(), t.digest);
        }
        loop {
            let rep::Tails {
                audit,
                chain,
                audit_last,
                chain_last,
            } = rep::tails(reader, st.marks.audit, st.marks.chain, TAIL_ROWS)?;
            if audit.rows.is_empty() && chain.rows.is_empty() {
                break;
            }
            any = true;
            let more = audit.rows.len() == TAIL_ROWS || chain.rows.len() == TAIL_ROWS;
            for (t, is_audit) in [(audit, true), (chain, false)] {
                let parts = split_rows(t.rows);
                let count = parts.len();
                for (i, rows) in parts.into_iter().enumerate() {
                    let last = i + 1 == count;
                    let table = v1::ReplicaTable {
                        schema_version: schema,
                        feed_seq: round,
                        name: t.name.clone(),
                        digest: Vec::new(),
                        columns: t.columns.clone(),
                        rows,
                        append: true,
                        last,
                        round_last: false,
                    };
                    let marks = Marks {
                        feed_seq: round,
                        audit: if is_audit && last {
                            audit_last
                        } else {
                            st.marks.audit
                        },
                        chain: if !is_audit && last {
                            chain_last
                        } else {
                            st.marks.chain
                        },
                        ..st.marks
                    };
                    st.marks.audit = marks.audit;
                    st.marks.chain = marks.chain;
                    if let Err(h) = self.put(reader, &mut held, (table, marks), before)? {
                        return Ok(Err(h));
                    }
                }
            }
            st.checked = Instant::now();
            if !more {
                break;
            }
        }
        if let Some((mut table, marks)) = held.take() {
            table.round_last = true;
            if let Err(h) = self.send(reader, kinds::REPLICA_TABLE, table.encode_to_vec(), marks)? {
                return Ok(Err(h));
            }
        }
        if any {
            st.marks.feed_seq = round;
        }
        Ok(Ok(()))
    }

    /// t-3446 (t-2319 E1): the table `name` holds a row no frame can carry (a shared board record in `settings` past the frame limit), and
    /// a table is replaced only whole. Sending on would end every round there: the conversation ends instead, audited at most once an
    /// hour, and the machine's next start is answered with a snapshot, whose chunks carry any row (at most one in [`RESNAPSHOT_GAP`]).
    fn too_large(&self, name: &str) -> Result<Halt, StoreError> {
        let owed = self
            .hub
            .replication()
            .owe_snapshot(&self.node_id, Instant::now());
        let action = format!("standby.table_too_large[table={name}]");
        let outcome = if owed { "snapshot" } else { "snapshot_later" };
        rep::audit_once(self.hub.store(), &self.node_id, &action, outcome, now_ms())?;
        // Logged once per snapshot owed, never per conversation in the gap (the standby dials again every second or two at first).
        if owed {
            crate::log_line!(
                "standby {}: table {name} holds a row no frame carries; a snapshot at its next start",
                self.node_id
            );
        }
        Ok(Halt::Gone)
    }

    /// Sends the frame held back, as one that is not the round's last (its marks still at the round `before`), and holds `next`.
    fn put(
        &self,
        reader: &Connection,
        held: &mut Option<(v1::ReplicaTable, Marks)>,
        next: (v1::ReplicaTable, Marks),
        before: u64,
    ) -> Result<Result<(), Halt>, StoreError> {
        match held.replace(next) {
            Some((table, marks)) => self.send_frame(
                reader,
                kinds::REPLICA_TABLE,
                table.encode_to_vec(),
                Marks {
                    feed_seq: before,
                    ..marks
                },
                true,
            ),
            None => Ok(Ok(())),
        }
    }
}

/// The rows of a table split into parts that each fit a frame (an empty table is one empty part).
fn split_rows(rows: Vec<v1::ReplicaRow>) -> Vec<Vec<v1::ReplicaRow>> {
    let mut parts = vec![Vec::new()];
    let mut bytes = 0usize;
    for r in rows {
        let len = r.encoded_len();
        if bytes + len > FRAME_BUDGET && parts.last().is_some_and(|p| !p.is_empty()) {
            parts.push(Vec::new());
            bytes = 0;
        }
        bytes += len;
        if let Some(p) = parts.last_mut() {
            p.push(r);
        }
    }
    parts
}

/// The stored events after `after`, on the reader (one short read).
fn events_after(
    reader: &Connection,
    after: u64,
    limit: usize,
) -> Result<Vec<crate::store::StoredEvent>, StoreError> {
    let mut st = reader.prepare_cached(
        "SELECT pos, producer, seq, at_ms, payload FROM events WHERE pos > ?1 ORDER BY pos LIMIT ?2",
    )?;
    let after = i64::try_from(after).map_err(|_| StoreError(format!("{after} out of range")))?;
    let limit = i64::try_from(limit).unwrap_or(i64::MAX);
    let rows = st.query_map(rusqlite::params![after, limit], |r| {
        let u = |v: i64| u64::try_from(v).unwrap_or(0);
        Ok(crate::store::StoredEvent {
            pos: u(r.get(0)?),
            producer: r.get(1)?,
            seq: u(r.get(2)?),
            at_ms: u(r.get(3)?),
            payload: r.get(4)?,
        })
    })?;
    Ok(rows.collect::<Result<Vec<_>, _>>()?)
}

/// A stored event as the standby gets it: the stored payload with `producer_id`, `seq` and `at_ms` as the log's columns hold them (a
/// payload that does not decode is carried as those alone, so the standby's log has no hole).
fn positioned(e: crate::store::StoredEvent) -> v1::PositionedEvent {
    v1::PositionedEvent {
        pos: e.pos,
        event: Some(rep::stream_event(e)),
    }
}

use rusqlite::Connection;

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests;
