//! What agents without a terminal say (ADR-0038): a bounded transcript per agent that clients can read and follow.
//!
//! The adapter host reports chat items to the node; the node keeps the latest of them, plus the requests users sent, in a
//! ring per agent (like a terminal's screen). A subscriber gets the ring first and every entry after it. Nothing here touches the
//! hub's event store.
//!
//! ADR-0089, ADR-0104 C1: on a board that saves ([`ChatBoard::saving`]), each change marks its entry for the transcript writer
//! ([`crate::transcript`]), which takes the marked entries once a second off the chat path and appends them to the agent's file. A
//! node that takes an agent up from the holder, or resumes it, fills its ring from that file ([`ChatBoard::seed_from_disk`]) and
//! numbers on from the file's highest id, so the conversation and its ids survive a node restart. A start does it too for an agent it
//! finds interrupted whose file holds an open question or a queued prompt, or has nothing yet of a prompt kept for its last run
//! ([`ChatBoard::close_waiting`], F519170, t-18269): nothing can answer or send those now, and the seed says so.
//!
//! ADR-0090: a tool call and a plan are ONE entry the node changes in place (a later version carries the same `entry_id`, which a
//! client that knows the capability `chat.rich` replaces); the node measures a call's duration, enforces every size cap before an
//! entry exists, removes secrets from what a tool printed, and sends at most one update of an entry per 150 ms (the last one is
//! never lost: [`ChatBoard::flush_due`] sends what was held back). Everything in an entry is untrusted data from a model or a tool.
//! Entries of kind `CHAT_KIND_PERMISSION` are made by the node from its own approvals queue, never from an adapter's item.
//!
//! Cost of one entry: O(its size) once to cut it (a cap is applied with one pass over at most the cap's bytes after a length test),
//! one clone per follower per version, one binary search of the ring (at most 500) per update; no per-byte work on terminals.
//!
//! **Live redaction** (#1147, ADR-0089 Amendment A). Followers (`ChatSubscribe`, then the hub's relay and the window) never get a
//! value of a secret the node holds: everything they are sent is redacted as the transcript writer redacts its lines, by the same
//! functions (`transcript::redact_lines`, `redact_entry`) with the same values (`transcript::Secrets`, which the writer refreshes and
//! the chat path only reads, so no folder is read on an agent's path).
//! - **When.** An operation marks what it changed (`Transcript::add`, `modify`, `flush_due`, seeding); the board's lock sends it when
//!   it is let go (`Locked`), so the redaction sees what the operation recorded beside an entry (its cuts, a call's tool and
//!   arguments) and no operation can forget to send. With no value held, every entry goes as it is, as before.
//! - **Other entries.** A tool call (each version), plan, notice, permission entry, diff or prompt goes as the writer redacts its line:
//!   whole values, and fragments at its cuts, the bridge's marks, a notice parameter's ends and the end of a version not final.
//!   Its cuts include those an adapter that declared `chat.cuts` reported (ADR-0111, [`ChatBoard::push_item_cut`]), recorded as the
//!   node's own; in the agent's words they are edges of the stream too.
//! - **The agent's words** (text and thinking) are one stream, as in the file. A piece goes once the stream after it cannot end inside
//!   a value that started in it: while the stream ends in a part of a value of 4 bytes or more (what mechanism (b) would replace were
//!   the end an edge; `Transcript::releasable`), the pieces that hold that part wait in `Live::unsent`. Words that cannot end in such a
//!   part go at once. What goes is redacted over one run, as a writer's batch: the stream sent so far (the live carry, raw, at most
//!   the longest value less one byte, with its edges), the pieces sent now, and the pieces still held after them. A value whole in it
//!   is replaced in the pieces sent now; the rest of it, when it goes, is joined with the carry and replaced too.
//! - **Sent without what follows.** Any other new entry of the agent sends every word held first (so ids still increase on the
//!   stream: a client may drop a new id below one it has), as do the end of a turn, Start again, the ring's bound, and the node's tick
//!   once the oldest held piece waited [`LIVE_HOLD_MS`]. The end of what goes is then an edge: a part of a value there (4 bytes or
//!   more) is replaced, and the carry joins the rest when it comes. A value longer than 16 KiB (only one from the node's environment
//!   can be) has no automaton: the last bytes of the stream within its length wait too, and a forced send can show part of it.
//! - **Snapshot.** A new follower gets the words as they were sent (kept beside the ring where they differ, never redacted again
//!   with another stream), every other entry redacted as it is now, and none of the words still held: its stream brings them.
//! - **Latency** (ADR-0022): with no value held, nothing waits and nothing more is done. With one held, words wait only while the
//!   stream ends in a part of a value, at most [`LIVE_HOLD_MS`] plus one tick; the work per piece is one pass of each value's
//!   automaton over the piece's bytes (where each stands at the stream's end is kept, `Live::at_end`), and a release's run (carry,
//!   pieces, held pieces) as a batch's.
//! - **Not covered**: what the file does not cover; where a part of a value stands at an edge by chance, the live view and the file
//!   may differ (each masks it at its own edges); a value's first 3 bytes or fewer, sent before the next words show it goes on (the
//!   rest is replaced; the file, which holds back more, masks them); text sent before a value was added to the store stays as sent on
//!   streams already open (a later snapshot redacts the words again, as one stream, with the values held then: `shown_entries`), and
//!   a value added is replaced from the next read of the values (the writer's, or the node's tick in `flush_due`, at most a second);
//!   a value over 16 KiB can show in part when
//!   its words are sent without what follows.

use std::collections::{BTreeMap, BTreeSet, HashMap, VecDeque};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::mpsc::{sync_channel, Receiver, RecvTimeoutError, SyncSender};
use std::sync::{Arc, Mutex, Weak};
use std::time::Duration;

use agora_adapters::host::{ChatItem, CutField, PlanItem, ReportedCut, ToolItem};
use agora_core::AgentId;
use agora_protocol::v1::{
    ChatAttachment, ChatEntry, ChatKind, ChatRole, PermissionOutcome, PlanPriority, PlanStep,
    ToolKind, ToolLocation, ToolStatus,
};

use crate::kept_prompts::{Found, KeptPrompts, Prompt};
use crate::transcript::{
    redact_entry, redact_lines, redact_text, redact_words_again, AtEnd, Batch, Cuts, Line, Run,
    RunPart, Secrets, Seed, Side, Store, Wake, MIN_PART,
};
use agora_adapters::text::{balanced, cap_end, cap_middle, strip_core_at, Style};

mod activity;
mod board;
mod entries;
mod texts;

pub use entries::MAX_SEEDED_ID;
use entries::*;
use texts::*;
pub use texts::{describe, notice};
pub(crate) use texts::{plan_text, tool_text};

/// ADR-0167: the code of the node's notice that it told an agent to read its Inbox ([`ChatBoard::push_told_notice`]).
pub const INBOX_NOTICE: &str = "mesh.inbox_notice";
/// ADR-0060 Amendment A: the code of the node's notice that it told a resumed agent to check where it stopped, then carry on.
pub const CARRY_ON_NOTICE: &str = "agent.told_to_carry_on";
/// ADR-0090: the node's notice that prompts waiting behind a turn will not be sent ([`ChatBoard::drop_queued`]).
pub const QUEUE_DROPPED: &str = "adapter.queue_dropped";
/// t-17018: the node's notice that a prompt was being sent when the node before it ended: nobody knows whether the agent has it.
pub const PROMPT_UNSURE: &str = "adapter.prompt_unsure";

/// Most entries and most bytes of text a transcript keeps; older entries are dropped first.
pub const MAX_ENTRIES: usize = 500;
pub const MAX_BYTES: usize = 256 * 1024;
/// The most plans from a terminal agent's session file the ring keeps: the window shows the newest and folds the rest, so an older one
/// would only push the conversation out (t-12009, agent-249's M1).
pub const MAX_FILE_PLANS: usize = 8;
/// Longest text of one entry; more is cut.
pub const MAX_ENTRY_BYTES: usize = 16 * 1024;
/// ADR-0090: a tool call's `output` (head and tail kept, `output_truncated` set) and one thought entry's text.
pub const MAX_OUTPUT_BYTES: usize = 16 * 1024;
pub const MAX_THOUGHT_BYTES: usize = 8 * 1024;
/// ADR-0090: a plan's steps and the longest text of one; the files of one tool call; the longest path and call id.
pub const MAX_PLAN_STEPS: usize = 64;
pub const MAX_PLAN_STEP_BYTES: usize = 512;
pub const MAX_PATHS: usize = 64;
pub const MAX_PATH_BYTES: usize = 1024;
pub const MAX_CALL_ID: usize = 256;
/// ADR-0090: the longest label of a permission entry (the action the agent asked to take).
pub const MAX_PERMISSION_BYTES: usize = 512;
/// ADR-0090: the most often one entry's changes are sent: one version per this many milliseconds.
pub const COALESCE_MS: u64 = 150;
/// #1147: the longest the agent's words wait before they are sent to followers while the stream ends in a part of a secret value
/// (checked on the node's tick, every 100 ms): then they go with that part replaced, as at an edge.
pub const LIVE_HOLD_MS: u64 = 300;
/// The most entries a follower may have waiting. A follower that falls further behind (a client that stopped reading) is dropped, and
/// its stream ends: the client subscribes again and gets the ring. One slow client therefore never grows the node's memory.
pub const FOLLOWER_QUEUE: usize = 1024;
/// Work on a text is done on at most this many bytes of it (head and tail) before it is cleaned and cut to its cap, so an adapter
/// cannot make the node spend more than a bounded pass on one item.
const PRE_BOUND: usize = 64 * 1024;
/// Notice codes only the node makes. An adapter's item with one of them is dropped: it could otherwise forge the node's own words.
pub const NODE_NOTICES: &[&str] = &[
    "agent.session_mismatch",
    QUEUE_DROPPED,
    PROMPT_UNSURE,
    // ADR-0110: a prompt whose adapter did not confirm it within the node's wait.
    "adapter.no_answer",
    "adapter.output_dropped",
    // ADR-0101: the node refused an always-only request under its policy.
    "approval.always_only_forbidden",
    // ADR-0089: the agent's history could not be written to the node's disk.
    crate::transcript::NOT_SAVED,
    // P2-16: the node stopped an agent whose mode or config option in use skips permissions under a policy that refuses it.
    SKIP_REFUSED,
];
/// P2-16 (ADR-0090): the notice of an agent the node stopped because its mode or a config option in use makes it act without asking
/// and the node's `skip_permissions` policy refuses that (params `policy`, `setting`).
pub const SKIP_REFUSED: &str = "agent.skip_permissions_refused";
/// ADR-0058: a notice's code is at most this long and has this many parameters at most, each key at most `MAX_PARAM_KEY` bytes and
/// each value at most `MAX_PARAM_BYTES` (more is cut). An adapter is untrusted; a notice that does not fit the shape is dropped.
pub const MAX_CODE: usize = 64;
pub const MAX_PARAMS: usize = 8;
pub const MAX_PARAM_KEY: usize = 32;
pub const MAX_PARAM_BYTES: usize = 1024;

/// What the node knows of a tool call it has an entry for: its name and arguments (the entry's `text` is made of both, and an update
/// may carry only one).
struct Call {
    entry: u64,
    tool: String,
    args: String,
}

#[derive(Default)]
struct Transcript {
    conversation: Option<[u8; 16]>,
    entries: VecDeque<ChatEntry>,
    bytes: usize,
    next_id: u64,
    /// ADR-0168: the id the next entry added takes (a terminal agent's entry is numbered by its place in the agent's session file).
    /// Set and taken in one hold of the board's lock ([`Transcript::add`]); an id not above the last one is not taken.
    pin: Option<u64>,
    followers: Vec<(u64, SyncSender<ChatEntry>)>,
    /// Tool calls by the agent's id of the call; each points at an entry that is still in the ring.
    calls: HashMap<String, Call>,
    /// The entry of the plan, while it is in the ring: a new plan replaces it in place.
    plan: Option<u64>,
    /// ADR-0168: the plans from a terminal agent's session file in the ring, oldest first: each is an entry of its own, and only the
    /// newest [`MAX_FILE_PLANS`] are kept (t-12009).
    file_plans: VecDeque<u64>,
    /// When each entry that changes in place was last sent, and which ones hold a change not yet sent.
    sent_ms: HashMap<u64, u64>,
    dirty: BTreeSet<u64>,
    /// ADR-0089, ADR-0104 C1: what is not on disk yet, on a board that saves (`None` otherwise).
    save: Option<Save>,
    /// Review of #1103 (N1): where the node cut something out of an entry's texts, for the transcript writer (on a board that saves).
    cuts: HashMap<u64, Cuts>,
    /// Review of #1103, round 3: the agent's words (its text and thinking, whatever other entries lie between) as a stream. `carry`:
    /// the last bytes of it written to the file, as said (in memory only, at most the longest secret value less one byte), so a value
    /// that begins in written words and ends in new ones is found whole. `carry_open`: the stream was written by an earlier node
    /// (taken up or resumed), whose last words this node does not have: the start of the next words written is a place a value may
    /// have been cut. `working`: the agent is in a turn (its last reported state); `closed_upto`: words up to this id were said
    /// before it last left one.
    carry: String,
    carry_open: bool,
    /// Edges inside `carry` (where a session's or an earlier node's words begin or end), while the carry still reaches back to them.
    carry_edges: Vec<usize>,
    working: bool,
    closed_upto: u64,
    /// ADR-0161: the turns this agent left (and replays it was given), and the one in which the plan was last reported (`None`:
    /// seeded from the file); entries up to `replayed_upto` are a resumed session's replay. The activity line reads only the turn.
    turns: u64,
    plan_turn: Option<u64>,
    replayed_upto: u64,
    /// #1147: what followers are sent, and when.
    live: Live,
}

/// #1147: what of one transcript followers are sent while the node holds a secret value (see the module doc, **Live redaction**).
#[derive(Default)]
struct Live {
    /// The agent's words not sent yet, by id, with when each came (its `at_ms`).
    unsent: BTreeMap<u64, u64>,
    /// What followers were sent of each of the agent's words in the ring, where that differs from the ring's entry.
    shown: HashMap<u64, ChatEntry>,
    /// The words sent, as one stream (like the writer's `carry`, `carry_edges` and `carry_open`): the last of them (raw, in memory,
    /// at most the longest value less one byte), the edges in it, and whether the next words start at one.
    carry: String,
    carry_edges: Vec<usize>,
    open: bool,
    /// Where each value's automaton stands at the end of the stream (the carry and the words held), moved on by each new piece; made
    /// again from the stream's end when the values change or the carry is replaced (seeding).
    at_end: AtEnd,
    /// The set of values every word shown so far was redacted with (`None`: none shown yet; `Some(0)`: several, or words shown with
    /// none held or seeded from the file). A snapshot taken with another set redacts the words again (`shown_entries`).
    words_gen: Option<u64>,
    /// What the operation under way changed, sent when it ends (each entry once, in the order it was first changed).
    outbox: Vec<(u64, Out)>,
    /// Send every word held when the operation ends, their end an edge (a turn ended, Start again, the hold's deadline).
    force: bool,
}

/// #1147: how an entry in the outbox changed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Out {
    /// A new entry.
    New,
    /// A new version of an entry that changes in place.
    Version,
    /// An entry seeded from the file (written redacted already).
    Seeded,
}

/// The most bytes of changed entries that left the ring before a batch took them, kept for that batch (a flood between two batches);
/// older ones beyond it are not written.
const EVICTED_MAX: usize = 1024 * 1024;

/// What of one transcript the writer has not taken yet. The chat path only marks ids here; the writer clones the entries when it takes
/// a batch, so an entry that changed many times is written once, as it is then.
struct Save {
    wake: Arc<Wake>,
    /// Entries in the ring that changed since the last batch.
    dirty: BTreeSet<u64>,
    /// Changed entries that left the ring before the batch took them, with what was kept beside them.
    evicted: VecDeque<(ChatEntry, Side)>,
    evicted_bytes: usize,
    /// Entries taken back out of the transcript (a prompt not sent, queued prompts dropped).
    removed: Vec<u64>,
    /// About how many bytes changed since the last batch; at [`crate::transcript::BATCH_BYTES`] the writer is woken.
    bytes: usize,
    woken: bool,
    /// `chat.history_not_saved` was said in this conversation.
    said: bool,
    /// A fresh start: the earlier session's file is moved aside (keeping this highest id) before the next batch is written.
    fresh: Vec<(u64, Option<[u8; 16]>)>,
}

impl Save {
    fn new(wake: Arc<Wake>) -> Self {
        Self {
            wake,
            dirty: BTreeSet::new(),
            evicted: VecDeque::new(),
            evicted_bytes: 0,
            removed: Vec::new(),
            bytes: 0,
            woken: false,
            said: false,
            fresh: Vec::new(),
        }
    }

    fn grew(&mut self, bytes: usize) {
        self.bytes += bytes;
        if self.bytes >= crate::transcript::BATCH_BYTES && !self.woken {
            self.woken = true;
            self.wake.notify();
        }
    }
}

/// An agent's transcript, made saving when the board saves.
fn slot<'a>(
    g: &'a mut HashMap<AgentId, Transcript>,
    agent: &AgentId,
    wake: Option<&Arc<Wake>>,
) -> &'a mut Transcript {
    g.entry(agent.clone()).or_insert_with(|| Transcript {
        conversation: wake.and_then(|_| new_conversation()),
        save: wake.map(|w| Save::new(Arc::clone(w))),
        ..Default::default()
    })
}

fn new_conversation() -> Option<[u8; 16]> {
    let mut id = [0; 16];
    getrandom::getrandom(&mut id).ok().map(|()| id)
}

/// The transcripts of every chat agent on this node.
#[derive(Default)]
pub struct ChatBoard {
    agents: Arc<Mutex<HashMap<AgentId, Transcript>>>,
    next_follower_id: AtomicU64,
    /// ADR-0089, ADR-0104 C1: where the transcripts are saved, and what wakes their writer; `None` on a board that keeps memory only.
    store: Option<Arc<Store>>,
    /// t-17018: the prompts that wait behind the agents' turns, kept for the node after this one.
    kept: Option<Arc<KeptPrompts>>,
    wake: Option<Arc<Wake>>,
    /// ADR-0108: the agents whose files are to be removed, each with where to say it was done (`true`) or failed, in the order forgotten.
    forgets: Mutex<Vec<(AgentId, SyncSender<bool>)>>,
    /// t-13780: one ended agent's file is read at a time, however many windows ask at once ([`ChatBoard::follow_ended`]).
    reading_ended: Mutex<()>,
    /// ADR-0108: the transcript writer runs ([`crate::transcript::spawn_writer`]); when it does not, a forget removes the files itself.
    writer: AtomicBool,
    /// ADR-0199 Amendment C: what becomes of the pictures of the prompts under way.
    pictures: Mutex<Pictures>,
}

/// ADR-0199 Amendment C: the pictures of prompts that wait, and what the writer is to do with those that do not any more: the files are
/// never touched under the board's lock or on the supervision tick.
#[derive(Default)]
struct Pictures {
    /// By the prompt's entry: a long turn's entries may push the entry itself out of the ring.
    waiting: HashMap<(AgentId, u64), Vec<[u8; 16]>>,
    /// `true`: its prompt was given, the picture stays. `false`: it goes.
    settled: Vec<(AgentId, [u8; 16], bool)>,
}

/// #1147: the board's lock. When it is let go, what the operation changed is sent to followers (`Transcript::deliver`), still under
/// the lock and in order, once the operation has also recorded what goes beside its entries (their cuts, a call's tool and
/// arguments), which the redaction needs. No operation can forget to send.
struct Locked<'a> {
    g: std::sync::MutexGuard<'a, HashMap<AgentId, Transcript>>,
    store: Option<&'a Store>,
}

impl std::ops::Deref for Locked<'_> {
    type Target = HashMap<AgentId, Transcript>;
    fn deref(&self) -> &Self::Target {
        &self.g
    }
}

impl std::ops::DerefMut for Locked<'_> {
    fn deref_mut(&mut self) -> &mut Self::Target {
        &mut self.g
    }
}

impl Drop for Locked<'_> {
    fn drop(&mut self) {
        if std::thread::panicking() {
            return;
        }
        let mut sec: Option<Arc<Secrets>> = None;
        for t in self.g.values_mut() {
            if t.live.outbox.is_empty() && !t.live.force {
                continue;
            }
            if sec.is_none() {
                sec = self.store.map(Store::current);
            }
            t.deliver(sec.as_deref());
        }
    }
}

/// A live chat subscription. Dropping it unregisters its follower even if the transcript stays quiet.
pub struct ChatSubscription {
    rx: Receiver<ChatEntry>,
    agents: Weak<Mutex<HashMap<AgentId, Transcript>>>,
    agent: AgentId,
    follower_id: u64,
    /// t-13780: of an agent that ended before this node started: its ring, empty until a resume fills it, goes with the last window.
    ended: bool,
}

impl ChatSubscription {
    pub fn recv_timeout(&self, timeout: Duration) -> Result<ChatEntry, RecvTimeoutError> {
        self.rx.recv_timeout(timeout)
    }

    #[cfg(test)]
    fn try_recv(&self) -> Result<ChatEntry, std::sync::mpsc::TryRecvError> {
        self.rx.try_recv()
    }

    #[cfg(test)]
    fn try_iter(&self) -> std::sync::mpsc::TryIter<'_, ChatEntry> {
        self.rx.try_iter()
    }
}

impl Drop for ChatSubscription {
    fn drop(&mut self) {
        let Some(agents) = self.agents.upgrade() else {
            return;
        };
        let mut agents = agents.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(transcript) = agents.get_mut(&self.agent) {
            transcript
                .followers
                .retain(|(id, _)| *id != self.follower_id);
            // A resume gave it ids, or marked it as going on from an earlier process, even before its first words.
            let untouched = transcript.next_id == 0 && !transcript.carry_open;
            if self.ended && untouched && transcript.followers.is_empty() {
                agents.remove(&self.agent);
            }
        }
    }
}

#[cfg(test)]
mod tests;
