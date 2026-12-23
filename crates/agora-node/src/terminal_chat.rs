//! ADR-0168: a terminal agent's conversation in its Chat view, read from the session file its tool writes. The usage reader binds the
//! file to the agent's run ([`crate::last_reply::ReplyFiles`], ADR-0042 point 2, ADR-0060); the kind's `[transcript]` names its format,
//! and [`agora_adapters::transcript`] turns each line into the person's message or an adapter's chat item. They go into the agent's
//! ring on the chat board ([`ChatBoard::push_piece`]), with every cap, cleaning and redaction of the chat path, and reach followers
//! on the stream `chat.subscribe` opened. The terminal stays the source of truth: nothing here touches it, its screen or detection.
//!
//! **Only while watched** (ADR-0168 decision 6). A file is read only while someone follows the agent's conversation: [`TerminalChats::open`]
//! (a subscription) takes a first look, and [`TerminalChats::tick`] (every 250 ms, on its own thread) reads the bytes appended since,
//! at most [`TICK_BYTES`] an agent a tick. With no follower an agent's file is not looked at; a follower who comes back after more
//! than [`STEP`] was written meanwhile gets a first look again, from the file's end.
//!
//! **First look.** The file is read back from its end [`STEP`] at a time, at most [`REACH`] back, until the ring's worth of pieces is
//! found or the file starts; a line longer than [`MAX_LINE`] is skipped. It runs on the subscription's own thread, never on the
//! connection's reader, so the keys behind it on the connection never wait for a file (ADR-0022, input outranks output).
//!
//! **Ids** are the pieces' places in the file ([`agora_adapters::transcript::position`]): the ordinal of the bound file (the run's
//! files in the order of their last change when first seen, then each new one after them) and the byte offset of the line. A piece
//! at or below the last id kept is not kept again, so a second look never shows a line twice. The first piece of the run's first
//! file is numbered from the file's start, `position(1, 0)`, when its line starts in the file's first [`STEP`] (ADR-0168 amendment
//! of 2026-12-11): a window then knows nothing comes before it. Every reader numbers it so, from [`first_piece`].
//!
//! **Older pages** (`chat.history`, [`TerminalChats::page`]) are read back from the place an entry id names, at most [`REACH`] a
//! page, on the page's own thread, and made into entries in a ring of their own with the node's redaction; the node keeps no copy.
//!
//! **Not available.** A file that is gone, cannot be read, or holds a line too long to read gives one notice in the conversation,
//! `agent.transcript_unavailable` with its `reason`; the terminal is unaffected. An agent whose run has no bound file yet (it has
//! just started) has an empty conversation until the usage reader binds one.

use std::cell::RefCell;
use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::io::{BufRead, Read, Seek, SeekFrom};
use std::path::PathBuf;
use std::sync::{Arc, Mutex, Weak};
use std::time::{Duration, Instant};

use agora_adapters::host::ChatItem;
use agora_adapters::manifest::ReplySpec;
use agora_adapters::transcript::{
    copied_from, copied_record, place, position, read_line, read_record, Format, Piece, Said, Tasks,
};
use agora_core::AgentId;
use agora_protocol::v1::ChatEntry;

use crate::chat::{ChatBoard, MAX_ENTRIES, MAX_FILE_PLANS};
use crate::last_reply::ReplyFiles;

/// How often the files of watched agents are looked at (ADR-0168 decision 6).
pub const TICK: Duration = Duration::from_millis(250);
/// How long the ticker rests while nobody watches a chat (t-13917); one that is opened ends the rest at once.
const REST: Duration = Duration::from_secs(5);
/// The most bytes of one agent's file read in a tick: 4 MiB a second.
pub const TICK_BYTES: u64 = 1024 * 1024;
/// One step of the first look back, and the gap after which a returning follower gets a first look instead of the bytes between.
pub const STEP: u64 = 8 * 1024 * 1024;
/// The furthest back from the end a first look reads.
pub const REACH: u64 = 64 * 1024 * 1024;
/// The longest line read; a longer one is skipped (with a notice).
pub const MAX_LINE: usize = 16 * 1024 * 1024;
/// How far before a first look's window its lines are read only for Claude Code's task list (t-12009), so the newest plan also
/// lists the tasks made a little before the window: only lines that name a task tool are parsed there, and nothing of them is kept.
pub const PRIME: u64 = 1024 * 1024;

/// The most places of read records kept for an agent ([`Follow::places`]).
const MAX_PLACES: usize = 8192;

/// The code of the notice shown in place of the conversation when the file cannot be read.
const UNAVAILABLE: &str = "agent.transcript_unavailable";

/// What a kind's manifest says about reading its terminal agents' conversations: the format `[transcript]` names, the `[reply]` rules
/// that tell the person's turns, and the `[usage.file]` glob the bound files matched (a file is read only below its fixed start).
#[derive(Clone, Debug)]
pub struct Source {
    pub format: Format,
    pub spec: ReplySpec,
    pub glob: String,
}

/// The terminal agents whose conversation is followed, and where each one's reading stands.
pub struct TerminalChats {
    board: Arc<ChatBoard>,
    files: Arc<ReplyFiles>,
    agents: Mutex<HashMap<AgentId, Arc<Mutex<Follow>>>>,
    /// Given when a chat is opened: ends the ticker's rest.
    opened: Arc<crate::nudge::Nudge>,
}

/// Where one agent's reading stands.
struct Follow {
    format: Format,
    spec: ReplySpec,
    /// The kind's `[usage.file]` glob: a bound file is read only when its folder is below the glob's fixed start.
    glob: String,
    /// The run's bound files, in ordinal order (ordinal = index + 1).
    known: Vec<PathBuf>,
    /// The file read now (an index into `known`), and the offset of the first byte not read yet.
    file: Option<usize>,
    offset: u64,
    /// The start of a line not ended yet (read up to the file's end), kept until its line break comes.
    carry: Vec<u8>,
    /// A line longer than [`MAX_LINE`] is being skipped up to its line break.
    skipping: bool,
    /// The highest id kept in the ring.
    last_id: u64,
    /// The files (indexes into `known`) the ring was given turns from.
    shown: BTreeSet<usize>,
    /// Where the records read so far stood: a line's [`position`] and its record's id, hashed ([`key`]). When such a file is deleted, a
    /// newer file's copies of its records get their ids from these ([`copies`]). At most [`MAX_PLACES`] ([`thin`]).
    places: BTreeMap<u64, u64>,
    /// The notice given for the file read now, so it is given once.
    noticed: bool,
    /// The id of the first piece of the run's first file, once [`first_piece`] found it (it is then numbered `position(1, 0)`).
    first: Option<u64>,
    /// When a subscription last opened it: a reading is not forgotten for [`FORGET_AFTER_MS`] after that, so a subscription between
    /// its first look and its follow (or an agent whose run binds its first file only later) keeps it.
    opened_ms: u64,
    /// Claude Code's task list as this reading saw it (t-12009): begun again by each first look, and carried on by the ticks.
    tasks: Tasks,
}

/// How long after a subscription opened it an agent's reading is kept while nobody follows it and its run binds no file.
const FORGET_AFTER_MS: u64 = 10_000;

impl TerminalChats {
    pub fn new(board: Arc<ChatBoard>, files: Arc<ReplyFiles>) -> Arc<Self> {
        Arc::new(Self {
            board,
            files,
            agents: Mutex::new(HashMap::new()),
            opened: Default::default(),
        })
    }

    /// Ticks on a thread of its own while the node holds these chats: every [`TICK`] while one is watched, else every [`REST`].
    pub fn spawn_ticker(this: &Arc<Self>) {
        let weak: Weak<Self> = Arc::downgrade(this);
        let opened = Arc::clone(&this.opened);
        let _ = std::thread::Builder::new()
            .name("agora-terminal-chat".into())
            .spawn(move || {
                let mut watched = false;
                opened.sleeps_here();
                loop {
                    let rest = Instant::now() + REST;
                    while !watched && !opened.take() && Instant::now() < rest {
                        std::thread::park_timeout(rest.saturating_duration_since(Instant::now()));
                    }
                    std::thread::sleep(TICK);
                    let Some(chats) = weak.upgrade() else {
                        return;
                    };
                    watched = chats.tick(crate::grants::now_ms());
                }
            });
    }

    /// A subscription to the agent's conversation is about to follow it: its transcript is kept off the node's disk and, the first time
    /// (or after more than [`STEP`] was written while nobody watched), filled by a first look at its file. Runs on the subscription's
    /// thread, before it follows.
    pub fn open(&self, agent: &AgentId, source: Source, now_ms: u64) {
        self.board.keep_off_disk(agent);
        let follow = Arc::clone(
            self.agents
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .entry(agent.clone())
                .or_insert_with(|| {
                    Arc::new(Mutex::new(Follow {
                        format: source.format,
                        spec: source.spec,
                        glob: source.glob,
                        known: Vec::new(),
                        file: None,
                        offset: 0,
                        carry: Vec::new(),
                        skipping: false,
                        last_id: 0,
                        shown: BTreeSet::new(),
                        places: BTreeMap::new(),
                        noticed: false,
                        first: None,
                        opened_ms: now_ms,
                        tasks: Tasks::default(),
                    }))
                }),
        );
        let mut f = follow.lock().unwrap_or_else(|e| e.into_inner());
        f.opened_ms = now_ms;
        self.opened.give();
        let watched = self.board.followed(agent);
        self.learn_files(agent, &mut f);
        let Some(i) = f.newest() else {
            return;
        };
        let behind = std::fs::metadata(&f.known[i])
            .map(|m| m.len().saturating_sub(f.offset))
            .unwrap_or(0);
        if f.file != Some(i) || (!watched && behind > STEP) {
            self.first_look(agent, &mut f, i, now_ms);
        }
    }

    /// Reads what was appended to each watched agent's file since the last tick, and forgets the agents that ended. Whether the next
    /// tick is due in [`TICK`]: a chat is followed, or was opened a moment ago and its follower is about to begin.
    pub fn tick(&self, now_ms: u64) -> bool {
        let mut watched = false;
        let agents: Vec<(AgentId, Arc<Mutex<Follow>>)> = {
            let mut g = self.agents.lock().unwrap_or_else(|e| e.into_inner());
            // An agent whose run binds no file any more ended (the supervision thread keeps the files of live agents only), and
            // nobody follows it: its reading goes, unless a subscription opened it a moment ago.
            g.retain(|a, f| {
                let opened = f.lock().unwrap_or_else(|e| e.into_inner()).opened_ms;
                let near =
                    self.board.followed(a) || now_ms.saturating_sub(opened) < FORGET_AFTER_MS;
                watched |= near;
                near || !self.files.of(a).is_empty()
            });
            g.iter().map(|(a, f)| (a.clone(), Arc::clone(f))).collect()
        };
        for (agent, follow) in agents {
            if !self.board.followed(&agent) {
                continue;
            }
            let mut f = follow.lock().unwrap_or_else(|e| e.into_inner());
            self.learn_files(&agent, &mut f);
            match (f.newest(), f.file) {
                // A newer file was bound (the tool began another session in the same run): it is read from its end.
                (Some(i), Some(cur)) if i != cur => self.first_look(&agent, &mut f, i, now_ms),
                (Some(i), None) => self.first_look(&agent, &mut f, i, now_ms),
                (Some(_), Some(_)) => self.read_on(&agent, &mut f, now_ms),
                (None, _) => {}
            }
        }
        watched
    }

    /// Adds the run's files not seen yet to `known`: those bound when the reading began in the order of their last change, then each
    /// new one after them, so a file's ordinal never changes and a newer file has a higher one.
    fn learn_files(&self, agent: &AgentId, f: &mut Follow) {
        let mut new: Vec<(Option<std::time::SystemTime>, PathBuf)> = self
            .files
            .of(agent)
            .into_iter()
            .filter(|p| !f.known.contains(p))
            .map(|p| (std::fs::metadata(&p).and_then(|m| m.modified()).ok(), p))
            .collect();
        new.sort();
        let room = usize::try_from(agora_adapters::transcript::MAX_ORDINAL).unwrap_or(usize::MAX);
        for (_, p) in new {
            if f.known.len() < room {
                f.known.push(p);
            }
        }
    }

    /// Reads the file `i` from its end back: the newest ring's worth of its pieces are kept, and reading goes on from its end.
    fn first_look(&self, agent: &AgentId, f: &mut Follow, i: usize, now_ms: u64) {
        f.file = Some(i);
        f.carry.clear();
        f.skipping = false;
        f.noticed = false;
        let ordinal = i as u64 + 1;
        let path = f.known[i].clone();
        let mut file = match open_bound(&path, &f.glob) {
            Ok(file) => file,
            Err(reason) => return self.unavailable(agent, f, reason, now_ms),
        };
        let len = match file.metadata() {
            Ok(m) => m.len(),
            Err(e) => return self.unavailable(agent, f, reason_of(&e), now_ms),
        };
        // The newest steps first; each holds its lines' pieces in order.
        let mut steps: Vec<Vec<Piece>> = Vec::new();
        let mut found = 0usize;
        let floor = len.saturating_sub(REACH);
        let mut end = len;
        // The start of the line that ends where the later step began (read by that step, before its first line break).
        let mut tail: Vec<u8> = Vec::new();
        let mut too_long = false;
        // The run's earlier file this one begins with copies of, if any (t-12392): the newest of them when the conversation moved twice.
        let mut moved_from: Option<usize> = None;
        let (known, shown) = (f.known.clone(), f.shown.clone());
        let glob = f.glob.clone();
        let run = Run::new(f.format, &known, &glob, &shown);
        // Where the file's complete lines end (after its last line break): a last line with no line break yet is read by the ticks.
        // A partial line can span multiple steps. Locate its start without saving any of its
        // bytes here. The live reader will pick it up at the usual rate.
        let mut complete_end: Option<u64> = None;
        let mut skip_last = false;
        while end > floor && found < MAX_ENTRIES {
            let start = end.saturating_sub(STEP).max(floor);
            let mut buf = Vec::new();
            if file.seek(SeekFrom::Start(start)).is_err()
                || file
                    .by_ref()
                    .take(end - start)
                    .read_to_end(&mut buf)
                    .is_err()
            {
                return self.unavailable(agent, f, "unreadable", now_ms);
            }
            if complete_end.is_none() {
                let after = buf.iter().rposition(|&b| b == b'\n').map_or(0, |n| n + 1);
                let boundary = start + after as u64;
                if len - boundary > MAX_LINE as u64 {
                    too_long = true;
                    skip_last = true;
                    complete_end = Some(len);
                } else if after > 0 || start == 0 {
                    complete_end = Some(boundary);
                }
                if after == 0 {
                    end = start;
                    continue;
                }
                buf.truncate(after);
            }
            buf.extend_from_slice(&tail);
            // The bytes before the first line break belong to a line that began before `start` (unless this is the file's start).
            let first = if start == 0 {
                0
            } else {
                match buf.iter().position(|&b| b == b'\n') {
                    Some(n) => n + 1,
                    None => buf.len(),
                }
            };
            let mut pieces = Vec::new();
            let mut copies = false;
            let mut at = first;
            while let Some(n) = buf[at..].iter().position(|&b| b == b'\n') {
                let line = &buf[at..at + n];
                if line.len() <= MAX_LINE {
                    match self.read(f, &run, ordinal, start + at as u64, line) {
                        Ok(own) => pieces.extend(own),
                        Err(k) => {
                            copies = true;
                            moved_from = moved_from.max(Some(k));
                        }
                    }
                } else {
                    too_long = true;
                }
                at += n + 1;
            }
            if copies && pieces.is_empty() {
                // Only copies: nothing of this file's own comes before them.
                end = 0;
                break;
            }
            found += pieces.len();
            steps.push(pieces);
            tail = buf[..first].to_vec();
            if tail.len() > MAX_LINE {
                too_long = true;
                tail.clear();
            }
            end = start;
        }
        let pieces: Vec<Piece> = steps.into_iter().rev().flatten().collect();
        // The task list begins again with each first look: first from the lines just before the window, then the window's own lines,
        // of which only those the ring keeps become plans.
        let primer = if end > 0 {
            prime(&mut file, end, &tail, |at, line| {
                self.read(f, &run, ordinal, at, line).unwrap_or_else(|k| {
                    moved_from = moved_from.max(Some(k));
                    Vec::new()
                })
            })
        } else {
            Vec::new()
        };
        let read = run.read.take();
        match moved_from.filter(|k| *k < i) {
            // The conversation goes on from the run's earlier file: that one is looked at first, so the ring holds its last turns (each
            // once) and the task list carries on from it. Its index is lower, so this ends.
            Some(k) => {
                self.first_look(agent, f, k, now_ms);
                f.file = Some(i);
                f.carry.clear();
                f.noticed = false;
            }
            None => f.tasks = Tasks::default(),
        }
        f.tasks.fold(primer, usize::MAX, 0);
        let build_from = pieces.len().saturating_sub(MAX_ENTRIES);
        let mut pieces = f.tasks.fold(pieces, build_from, MAX_FILE_PLANS);
        if ordinal == 1 {
            // Asked again on each first look: the file may have been replaced since the last.
            f.first = None;
            number_first(&mut pieces, &mut f.first, &path, &f.glob, f.format, &f.spec);
        }
        let keep_from = pieces.len().saturating_sub(MAX_ENTRIES);
        if let Some(oldest) = pieces.get(keep_from) {
            f.note(from_line_of(read, oldest.id));
        }
        for piece in pieces.iter().skip(keep_from) {
            self.keep(agent, f, piece, now_ms);
            f.shown.insert(i);
        }
        f.offset = complete_end.unwrap_or(len);
        f.skipping = skip_last;
        if too_long {
            self.unavailable(agent, f, "too_long", now_ms);
        }
    }

    /// Reads at most [`TICK_BYTES`] appended to the file read now.
    fn read_on(&self, agent: &AgentId, f: &mut Follow, now_ms: u64) {
        let Some(i) = f.file else {
            return;
        };
        let ordinal = i as u64 + 1;
        let path = f.known[i].clone();
        let mut file = match open_bound(&path, &f.glob) {
            Ok(file) => file,
            Err(reason) => return self.unavailable(agent, f, reason, now_ms),
        };
        let len = match file.metadata() {
            Ok(m) => m.len(),
            Err(e) => return self.unavailable(agent, f, reason_of(&e), now_ms),
        };
        let read_to = f.offset + f.carry.len() as u64;
        if len < read_to {
            // The tool cut its file short or replaced it: what was read is gone from it.
            return self.unavailable(agent, f, "gone", now_ms);
        }
        if len == read_to {
            return;
        }
        let want = (len - read_to).min(TICK_BYTES);
        let mut buf = std::mem::take(&mut f.carry);
        if file.seek(SeekFrom::Start(read_to)).is_err()
            || file.by_ref().take(want).read_to_end(&mut buf).is_err()
        {
            f.carry = buf;
            return self.unavailable(agent, f, "unreadable", now_ms);
        }
        let (known, shown) = (f.known.clone(), f.shown.clone());
        let glob = f.glob.clone();
        let run = Run::new(f.format, &known, &glob, &shown);
        let mut at = 0usize;
        while let Some(n) = buf[at..].iter().position(|&b| b == b'\n') {
            let line_start = f.offset;
            let line = &buf[at..at + n];
            f.offset += (n + 1) as u64;
            at += n + 1;
            if std::mem::take(&mut f.skipping) {
                continue;
            }
            // The last chunk may contain both the first excess byte and the newline.
            if line.len() > MAX_LINE {
                self.unavailable(agent, f, "too_long", now_ms);
                continue;
            }
            let pieces = self
                .read(f, &run, ordinal, line_start, line)
                .unwrap_or_default();
            let mut pieces = f.tasks.fold(pieces, 0, usize::MAX);
            if ordinal == 1 {
                number_first(&mut pieces, &mut f.first, &path, &f.glob, f.format, &f.spec);
            }
            for piece in pieces {
                self.keep(agent, f, &piece, now_ms);
                f.shown.insert(i);
            }
        }
        f.note(run.read.take());
        let rest = &buf[at..];
        if f.skipping || rest.len() > MAX_LINE {
            // A line too long to read: skipped up to its line break.
            f.offset += rest.len() as u64;
            if !f.skipping {
                f.skipping = true;
                self.unavailable(agent, f, "too_long", now_ms);
            }
        } else {
            f.carry = rest.to_vec();
        }
    }

    /// ADR-0168 (t-5520 S2c): an older page of a terminal agent's conversation, read from its session files back from `before` (an
    /// entry id, a place in a file; 0: from where reading stands now): at most `limit` entries ([`HISTORY_MAX_ENTRIES`]) and
    /// [`HISTORY_MAX_BYTES`], newest first, and whether older ones remain. A run's earlier file is read on from its end once a later
    /// one's start is reached. At most [`REACH`] is read for one page, on the caller's thread (never the connection's reader): a
    /// stretch that long with nothing to show ends the history there. An agent nobody opened yet has no pages, and a file the tool
    /// deleted ends them, unless a newer file of the run has copies of its turns ([`copies`]); a file the node cannot read gives `Err` with the notice's reason.
    ///
    /// [`HISTORY_MAX_ENTRIES`]: crate::transcript::HISTORY_MAX_ENTRIES
    /// [`HISTORY_MAX_BYTES`]: crate::transcript::HISTORY_MAX_BYTES
    pub fn page(
        &self,
        agent: &AgentId,
        before: u64,
        limit: u32,
        now_ms: u64,
    ) -> Result<(Vec<ChatEntry>, bool), &'static str> {
        self.page_within(agent, before, limit, now_ms, REACH)
    }

    /// [`Self::page`] that reads at most `reach`.
    fn page_within(
        &self,
        agent: &AgentId,
        before: u64,
        limit: u32,
        now_ms: u64,
        reach: u64,
    ) -> Result<(Vec<ChatEntry>, bool), &'static str> {
        use crate::transcript::{entry_json, HISTORY_MAX_BYTES, HISTORY_MAX_ENTRIES};
        let limit = match usize::try_from(limit).unwrap_or(HISTORY_MAX_ENTRIES) {
            0 => HISTORY_MAX_ENTRIES,
            n => n.min(HISTORY_MAX_ENTRIES),
        };
        let Some(follow) = self
            .agents
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .get(agent)
            .cloned()
        else {
            return Ok((Vec::new(), false));
        };
        // What the read needs, taken under the reading's lock and read without it, so a tick is never held up by a page.
        let (known, format, spec, glob, now_at, mut first, shown, places) = {
            let f = follow.lock().unwrap_or_else(|e| e.into_inner());
            (
                f.known.clone(),
                f.format,
                f.spec.clone(),
                f.glob.clone(),
                f.file.map(|i| (i as u64 + 1, f.offset)),
                f.first,
                f.shown.clone(),
                f.places.clone(),
            )
        };
        let (mut ordinal, mut end, below) = if before == 0 {
            match now_at {
                Some((ordinal, offset)) => match position(ordinal, offset) {
                    Some(below) => (ordinal, offset, below),
                    None => return Ok((Vec::new(), false)),
                },
                None => return Ok((Vec::new(), false)),
            }
        } else {
            let (ordinal, offset) = place(before);
            (ordinal, offset, before)
        };
        // Pieces become fewer entries (a result joins its call), so twice the page is looked for.
        let want = limit.saturating_mul(2);
        let run = Run::new(format, &known, &glob, &shown);
        let mut budget = reach;
        let mut refilled = false;
        let mut pieces: Vec<Piece> = Vec::new();
        let mut more;
        loop {
            let Some(path) = ordinal
                .checked_sub(1)
                .and_then(|i| usize::try_from(i).ok())
                .and_then(|i| known.get(i))
            else {
                more = false;
                break;
            };
            let found = older(
                path,
                ordinal,
                end,
                below,
                &mut budget,
                want - pieces.len(),
                &spec,
                &run,
            );
            let (mut got, at_start) = match found {
                Ok(x) => x,
                Err("gone") => {
                    // Its turns may still be in a newer file of the run, as copies.
                    let want = want - pieces.len();
                    let mut read = copies(&run, &places, ordinal, below, &mut budget, want, &spec);
                    if matches!(read, Copies::Cut) {
                        if !pieces.is_empty() {
                            // What is left of this page's reach was too little: the next page begins with all of it.
                            more = true;
                            break;
                        }
                        if budget < reach && !refilled {
                            // Nothing to give yet, and an empty page would be asked for again as it is: once with all of it.
                            refilled = true;
                            budget = reach;
                            read = copies(&run, &places, ordinal, below, &mut budget, want, &spec);
                        }
                    }
                    match read {
                        Copies::Read(pieces, at_start) => (pieces, at_start),
                        Copies::Cut | Copies::Unknown => {
                            more = false;
                            break;
                        }
                    }
                }
                Err(reason) => return Err(reason),
            };
            got.append(&mut pieces);
            pieces = got;
            if pieces.len() >= want || budget == 0 {
                more = !pieces.is_empty() && !(at_start && ordinal == 1);
                break;
            }
            if !at_start || ordinal <= 1 {
                more = false;
                break;
            }
            ordinal -= 1;
            end = u64::MAX;
        }
        // A page's own task list: its plans show the tasks the page saw (t-12009).
        let mut pieces = Tasks::default().fold(pieces, 0, MAX_FILE_PLANS);
        if let Some(path) = known.first() {
            number_first(&mut pieces, &mut first, path, &glob, format, &spec);
        }
        let entries = self.board.entries_of_pieces(&pieces, now_ms);
        let mut page = Vec::new();
        let mut bytes = 0;
        for e in entries.iter().rev() {
            if page.len() == limit {
                break;
            }
            let size = entry_json(e).to_string().len();
            if !page.is_empty() && bytes + size > HISTORY_MAX_BYTES {
                break;
            }
            bytes += size;
            page.push(e.clone());
        }
        // Older pieces than the page's oldest entry remain (left out by the page's caps or the ring's): the next page reads them.
        if let (Some(last), Some(first)) = (page.last(), pieces.first()) {
            more |= last.entry_id > first.id;
        }
        match page.last() {
            Some(oldest) => follow
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .note(from_line_of(run.read.take(), oldest.entry_id)),
            // The next page would be asked for from the same place.
            None => more = false,
        }
        Ok((page, more))
    }

    /// The pieces of one line that starts at `offset` in the file `ordinal`.
    /// `Err`: it is a copy of a record in that file of the run ([`line_pieces`]).
    fn read(
        &self,
        f: &Follow,
        run: &Run,
        ordinal: u64,
        offset: u64,
        line: &[u8],
    ) -> Result<Vec<Piece>, usize> {
        let (Some(id), Ok(text)) = (position(ordinal, offset), std::str::from_utf8(line)) else {
            return Ok(Vec::new());
        };
        line_pieces(text, id, &f.spec, run)
    }

    /// Keeps a piece in the agent's ring, unless an earlier look kept it.
    fn keep(&self, agent: &AgentId, f: &mut Follow, piece: &Piece, now_ms: u64) {
        if piece.id <= f.last_id {
            return;
        }
        f.last_id = piece.id;
        self.board.push_piece(agent, piece, now_ms);
    }

    /// The file read now cannot be read (`reason`: `gone`, `unreadable`, `too_long`): one notice, numbered after what was kept.
    fn unavailable(&self, agent: &AgentId, f: &mut Follow, reason: &str, now_ms: u64) {
        if f.noticed && reason != "too_long" {
            return;
        }
        f.noticed = true;
        let piece = Piece {
            id: f.last_id.saturating_add(1),
            at_ms: Some(now_ms),
            said: Said::Agent(ChatItem::Notice {
                code: UNAVAILABLE.into(),
                params: vec![("reason".into(), reason.into())],
            }),
        };
        self.keep(agent, f, &piece, now_ms);
    }
}

impl Follow {
    /// The newest of the run's bound files: the last one learned.
    fn newest(&self) -> Option<usize> {
        self.known.len().checked_sub(1)
    }

    /// Keeps the places of the records a read met.
    fn note(&mut self, read: Vec<(u64, u64)>) {
        self.places.extend(read);
        thin(&mut self.places, MAX_PLACES);
    }
}

fn reason_of(e: &std::io::Error) -> &'static str {
    if e.kind() == std::io::ErrorKind::NotFound {
        "gone"
    } else if agora_platform::link_loop(e) {
        "link"
    } else {
        "unreadable"
    }
}

/// The run's files, as the reader of one of them asks about a copied line (t-12392); made for each read, so what it found of a file is
/// true for that read only.
struct Run<'a> {
    format: Format,
    known: &'a [PathBuf],
    glob: &'a str,
    /// The files whose turns the ring already has.
    shown: &'a BTreeSet<usize>,
    /// Per (file read, earlier file): where the copies in the first of the second are to be shown from, once asked.
    from: RefCell<HashMap<(usize, usize), Option<usize>>>,
    /// The records this read met, for [`Follow::note`].
    read: RefCell<Vec<(u64, u64)>>,
}

/// The records of `read` from the line on that `id` is a piece of: what a reader was given.
fn from_line_of(mut read: Vec<(u64, u64)>, id: u64) -> Vec<(u64, u64)> {
    let line = read.iter().map(|r| r.0).filter(|r| *r <= id).max();
    read.retain(|r| Some(r.0) >= line);
    read
}

/// Holds `places` at `most`: the file with the most of them loses some from its middle. A page asks for what is before the oldest turn a
/// window has, which is at the low end for one that paged back and at the high end for one that has the ring alone; both stay.
fn thin(places: &mut BTreeMap<u64, u64>, most: usize) {
    while places.len() > most {
        let mut files: BTreeMap<u64, Vec<u64>> = BTreeMap::new();
        for id in places.keys() {
            files.entry(place(*id).0).or_default().push(*id);
        }
        let Some(ids) = files.into_values().max_by_key(Vec::len) else {
            return;
        };
        // Some more than needed, so this is not done for every record.
        let drop = (places.len() - most + most / 8).min(ids.len().div_ceil(2));
        let from = (ids.len() - drop) / 2;
        for id in &ids[from..from + drop] {
            places.remove(id);
        }
    }
}

/// A record's id as [`Follow::places`] keeps it.
fn key(record: &str) -> u64 {
    use std::hash::{DefaultHasher, Hash, Hasher};
    let mut h = DefaultHasher::new();
    record.hash(&mut h);
    h.finish()
}

impl<'a> Run<'a> {
    fn new(
        format: Format,
        known: &'a [PathBuf],
        glob: &'a str,
        shown: &'a BTreeSet<usize>,
    ) -> Self {
        Self {
            format,
            known,
            glob,
            shown,
            from: RefCell::default(),
            read: RefCell::default(),
        }
    }

    /// Whether the file `k` was deleted. Any other failure (no right to it, too many open files, a link) says nothing about its turns:
    /// they are still that file's.
    fn gone(&self, k: usize) -> bool {
        matches!(open_bound(&self.known[k], self.glob), Err("gone"))
    }

    /// The file that shows what `reading` copied from `k`; `None`: `reading` itself, since `k` was deleted (Claude Code cleans up old
    /// sessions) and those turns would be lost. Never when the ring has turns of `k`, or they would be there twice; and when a file
    /// between the two holds the same copies (a conversation moved twice), that one shows them.
    fn shown_from(&self, reading: usize, k: usize) -> Option<usize> {
        *self
            .from
            .borrow_mut()
            .entry((reading, k))
            .or_insert_with(|| {
                if self.shown.contains(&k) || !self.gone(k) {
                    return Some(k);
                }
                (k + 1..reading).find(|&between| self.copies_from(between, k))
            })
    }

    /// Whether the file `i` begins with copies from `k`, by its first [`STEP`].
    fn copies_from(&self, i: usize, k: usize) -> bool {
        let Ok(file) = open_bound(&self.known[i], self.glob) else {
            return false;
        };
        let lines = std::io::BufReader::new(file.take(STEP)).split(b'\n');
        lines.map_while(Result::ok).any(|line| {
            std::str::from_utf8(&line).is_ok_and(|text| {
                copied_from(self.format, text.trim_end_matches('\r'))
                    .is_some_and(|from| self.index_of(&from) == Some(k))
            })
        })
    }

    /// The run's file of the session `id`.
    fn index_of(&self, id: &str) -> Option<usize> {
        self.known
            .iter()
            .position(|p| p.file_stem().is_some_and(|s| s == id))
    }
}

/// The pieces of one line, or `Err` with the index of the run's own file that shows it (t-12392): Claude Code moves a running
/// conversation into a new file that begins with copies of the old file's records, and both files are the run's, so each turn is shown
/// once, from where it was first written, or from the earliest file that still has it ([`Run::shown_from`]). A copy of a session the
/// run does not read (a conversation it was resumed from) is shown as before. A line that is no copy costs one search for the mark.
fn line_pieces(text: &str, id: u64, spec: &ReplySpec, run: &Run) -> Result<Vec<Piece>, usize> {
    let text = text.trim_end_matches('\r');
    if let Some(k) = copied_from(run.format, text).and_then(|from| run.index_of(&from)) {
        let reading = usize::try_from(place(id).0).unwrap_or(0).saturating_sub(1);
        if let Some(shows) = run.shown_from(reading, k) {
            return Err(shows);
        }
    }
    let (pieces, record) = read_record(run.format, text, id, spec);
    if let Some(record) = record.filter(|_| !pieces.is_empty()) {
        run.read.borrow_mut().push((id, key(&record)));
    }
    Ok(pieces)
}

/// The fixed start of a `[usage.file]` glob (`{home}` put in): its folders before the first one with a `*`, as the file system
/// names it. `None` when the home is unknown or the folder is not there.
fn glob_root(glob: &str, home: Option<&std::path::Path>) -> Option<PathBuf> {
    let glob = match glob.strip_prefix("{home}") {
        Some(rest) => format!("{}{rest}", home?.to_string_lossy()),
        None => glob.to_string(),
    };
    let parts: Vec<&str> = glob.split('/').collect();
    let mut root = PathBuf::new();
    for (i, part) in parts.iter().enumerate() {
        if part.contains('*') || i + 1 == parts.len() {
            break;
        }
        root.push(if part.is_empty() && i == 0 { "/" } else { part });
    }
    std::fs::canonicalize(root).ok()
}

/// Opens a bound session file to read it (review of S2b): never through a link, only a regular file, and only one whose folder, as
/// the file system names it, is below the fixed start of the kind's glob. An agent runs with the owner's rights, so it could put a
/// link to another of the owner's files (a key, a token) where its session file was, or make a folder on the way a link to
/// elsewhere, and every viewer of its chat would be shown the lines of that file. The folder is checked again after the open, so
/// one swapped meanwhile is caught unless it is swapped back. A refusal is `link`.
fn open_bound(path: &std::path::Path, glob: &str) -> Result<std::fs::File, &'static str> {
    let root = glob_root(glob, crate::usage_files::home_dir().as_deref()).ok_or("unreadable")?;
    let below = || match path.parent().map(std::fs::canonicalize) {
        Some(Ok(dir)) if dir.starts_with(&root) => Ok(()),
        Some(Err(e)) if e.kind() == std::io::ErrorKind::NotFound => Err("gone"),
        _ => Err("link"),
    };
    below()?;
    let file = agora_platform::open_read_no_follow(path).map_err(|e| reason_of(&e))?;
    // A FIFO or a device opens without waiting (the open does not block) and is refused here, as a link is.
    if !file.metadata().is_ok_and(|m| m.is_file()) {
        return Err("link");
    }
    below()?;
    Ok(file)
}

/// ADR-0168 amendment (2026-12-11): the first piece of the run's first file takes the file's start, `position(1, 0)`, when its line
/// starts in the file's first [`STEP`], so a window knows nothing comes before it. `first` is what [`first_piece`] said (asked only
/// when one of `pieces` is in file 1 and starts there, then kept). The rule needs only the file's first bytes, so the first look, the
/// ticks and a page number a piece alike, before and after a restart.
fn number_first(
    pieces: &mut [Piece],
    first: &mut Option<u64>,
    path: &std::path::Path,
    glob: &str,
    format: Format,
    spec: &ReplySpec,
) {
    let near_start = |id: u64| matches!(place(id), (1, offset) if offset < STEP);
    if !pieces.iter().any(|p| near_start(p.id)) {
        return;
    }
    if first.is_none() {
        *first = first_piece(path, glob, format, spec);
    }
    if let (Some(id), Some(start)) = (*first, position(1, 0)) {
        for p in pieces.iter_mut().filter(|p| p.id == id) {
            p.id = start;
        }
    }
}

/// The id of the first piece in the run's first file (at `path`) whose line starts in its first [`STEP`], read from its start line by
/// line as the readers read them (a line longer than [`MAX_LINE`] or not ended yet gives none). `None` when there is none yet or the
/// file cannot be read.
fn first_piece(
    path: &std::path::Path,
    glob: &str,
    format: Format,
    spec: &ReplySpec,
) -> Option<u64> {
    let file = open_bound(path, glob).ok()?;
    let mut lines = std::io::BufReader::new(file.take(STEP + MAX_LINE as u64 + 1));
    let mut line = Vec::new();
    let mut offset = 0u64;
    while offset < STEP {
        line.clear();
        let n = lines.read_until(b'\n', &mut line).ok()?;
        if n == 0 || line.last() != Some(&b'\n') {
            return None;
        }
        let body = &line[..n - 1];
        if body.len() <= MAX_LINE {
            if let (Some(id), Ok(text)) = (position(1, offset), std::str::from_utf8(body)) {
                if let Some(p) = read_line(format, text.trim_end_matches('\r'), id, spec).first() {
                    return Some(p.id);
                }
            }
        }
        offset += n as u64;
    }
    None
}

/// The pieces of the lines in the [`PRIME`] bytes before `end` (and the line `tail` ends, which began before `end`) that name one of
/// Claude Code's task tools or WrongStack's `todo`, for the task list alone; the first line, cut by the start, is left out. A read
/// error gives none.
fn prime(
    file: &mut std::fs::File,
    end: u64,
    tail: &[u8],
    mut read: impl FnMut(u64, &[u8]) -> Vec<Piece>,
) -> Vec<Piece> {
    let start = end.saturating_sub(PRIME);
    let mut buf = Vec::new();
    if file.seek(SeekFrom::Start(start)).is_err()
        || file
            .by_ref()
            .take(end - start)
            .read_to_end(&mut buf)
            .is_err()
    {
        return Vec::new();
    }
    buf.extend_from_slice(tail);
    let mut at = if start == 0 {
        0
    } else {
        buf.iter()
            .position(|&b| b == b'\n')
            .map_or(buf.len(), |n| n + 1)
    };
    let mut pieces = Vec::new();
    while let Some(n) = buf[at..].iter().position(|&b| b == b'\n') {
        let line = &buf[at..at + n];
        if names_a_task_tool(line) {
            pieces.extend(read(start + at as u64, line));
        }
        at += n + 1;
    }
    pieces
}

/// Whether a line may hold a call of one of Claude Code's task tools (each one's name begins `"Task`) or a task tool's result (whose
/// line names only its call's id, and holds a `"task"` or a `"tasks"`), or a call of WrongStack's `todo` tool (t-12403).
fn names_a_task_tool(line: &[u8]) -> bool {
    let has = |n: &[u8]| line.windows(n.len()).any(|w| w == n);
    has(b"\"Task") || has(b"\"task\"") || has(b"\"tasks\"") || has(b"\"todo\"")
}

/// The pieces of the lines of the file `ordinal` (at `path`) that hold a place below `below`, read back from `end` (clamped to the
/// file's length) 8 MiB at a time until `want` are found, the file's start, or `budget` (counted down) is spent: oldest first, and
/// whether the file's start was reached. The line `end` falls inside of is read whole, so a page that begins after its first piece
/// still gets the ones before. A line longer than [`MAX_LINE`] is left out. The file is opened as the live view opens it
/// ([`open_bound`]); a refusal or a read that fails is the notice's reason.
/// `run`: the run's files. A step that holds only copies of their records ([`line_pieces`]) counts as the file's start: a moved file
/// begins with its copies, so nothing of its own comes before them, and the page goes on in the earlier file.
#[allow(clippy::too_many_arguments)]
fn older(
    path: &std::path::Path,
    ordinal: u64,
    end: u64,
    below: u64,
    budget: &mut u64,
    want: usize,
    spec: &ReplySpec,
    run: &Run,
) -> Result<(Vec<Piece>, bool), &'static str> {
    let mut file = open_bound(path, run.glob)?;
    let len = file.metadata().map_err(|e| reason_of(&e))?.len();
    let mut end = end.min(len);
    // The rest of the line `end` falls inside of, up to its line break (none: it is not ended yet, and is left out).
    let mut tail = Vec::new();
    file.seek(SeekFrom::Start(end)).map_err(|e| reason_of(&e))?;
    file.by_ref()
        .take(MAX_LINE as u64 + 1)
        .read_to_end(&mut tail)
        .map_err(|e| reason_of(&e))?;
    match tail.iter().position(|&b| b == b'\n') {
        Some(n) => tail.truncate(n + 1),
        None => tail.clear(),
    }
    let mut steps: Vec<Vec<Piece>> = Vec::new();
    let mut found = 0usize;
    while end > 0 && found < want && *budget > 0 {
        let start = end.saturating_sub(STEP.min(*budget));
        let mut buf = Vec::new();
        file.seek(SeekFrom::Start(start))
            .map_err(|e| reason_of(&e))?;
        file.by_ref()
            .take(end - start)
            .read_to_end(&mut buf)
            .map_err(|e| reason_of(&e))?;
        *budget = budget.saturating_sub(end - start);
        buf.extend_from_slice(&tail);
        let first = if start == 0 {
            0
        } else {
            buf.iter()
                .position(|&b| b == b'\n')
                .map_or(buf.len(), |n| n + 1)
        };
        let mut pieces = Vec::new();
        let mut copies = false;
        let mut at = first;
        while let Some(n) = buf[at..].iter().position(|&b| b == b'\n') {
            let line = &buf[at..at + n];
            if line.len() <= MAX_LINE {
                if let (Some(id), Ok(text)) = (
                    position(ordinal, start + at as u64),
                    std::str::from_utf8(line),
                ) {
                    match line_pieces(text, id, spec, run) {
                        Ok(own) => pieces.extend(own.into_iter().filter(|p| p.id < below)),
                        Err(_) => copies = true,
                    }
                }
            }
            at += n + 1;
        }
        if copies && pieces.is_empty() {
            end = 0;
            break;
        }
        found += pieces.len();
        steps.push(pieces);
        tail = buf[..first].to_vec();
        if tail.len() > MAX_LINE {
            tail.clear();
        }
        end = start;
    }
    Ok((steps.into_iter().rev().flatten().collect(), end == 0))
}

/// What [`copies`] found.
enum Copies {
    /// The pieces, oldest first, and whether the deleted file's start was reached.
    Read(Vec<Piece>, bool),
    /// The budget ended before the copies did, so where the asked ones are is not known.
    Cut,
    /// No file has copies, none of them was read before, or the file cannot be read.
    Unknown,
}

/// Reads one line up to and with its line break into `line`, which stays empty for one longer than [`MAX_LINE`]: how many bytes it
/// took, and whether the line break was there.
fn bounded_line(reader: &mut impl BufRead, line: &mut Vec<u8>) -> std::io::Result<(u64, bool)> {
    line.clear();
    let (mut taken, mut skipping) = (0u64, false);
    loop {
        let buf = reader.fill_buf()?;
        if buf.is_empty() {
            return Ok((taken, false));
        }
        let end = buf.iter().position(|&b| b == b'\n');
        let n = end.map_or(buf.len(), |e| e + 1);
        if !skipping {
            line.extend_from_slice(&buf[..n]);
        }
        reader.consume(n);
        taken += n as u64;
        if line.len() > MAX_LINE + 1 {
            skipping = true;
            *line = Vec::new();
        }
        if end.is_some() {
            return Ok((taken, true));
        }
    }
}

/// A piece of the file `ordinal` that was deleted after its turns were shown, read from the copies the run's next file that has them
/// begins with: what [`older`] gives for a file that is there. A record read before the deletion (`places`) keeps its id, and one
/// between two such records gets a place between theirs, in proportion to its place among the copies, so the ids stay in order, are
/// the same at every page, and a window sees no turn twice.
fn copies(
    run: &Run,
    places: &BTreeMap<u64, u64>,
    ordinal: u64,
    below: u64,
    budget: &mut u64,
    want: usize,
    spec: &ReplySpec,
) -> Copies {
    copies_read(run, places, ordinal, below, budget, want, spec).unwrap_or(Copies::Unknown)
}

fn copies_read(
    run: &Run,
    places: &BTreeMap<u64, u64>,
    ordinal: u64,
    below: u64,
    budget: &mut u64,
    want: usize,
    spec: &ReplySpec,
) -> Option<Copies> {
    let k = usize::try_from(ordinal.checked_sub(1)?).ok()?;
    // Turns no reader was given are the newer file's own ([`Run::shown_from`]).
    if !run.shown.contains(&k) {
        return None;
    }
    let holds = (k + 1..run.known.len()).find(|&i| run.copies_from(i, k))?;
    let mut file = open_bound(&run.known[holds], run.glob).ok()?;
    let size = file.metadata().ok()?.len();
    // The copies: where each line begins and how long it is, and the id it had when it was read before.
    let start = position(ordinal, 0)?;
    let known: HashMap<u64, u64> = places
        .range(start..position(ordinal + 1, 0)?)
        .map(|(id, record)| (*record, *id))
        .collect();
    if known.is_empty() {
        return None;
    }
    let mut lines: Vec<(u64, usize, Option<u64>)> = Vec::new();
    let limit = *budget;
    let mut reader = std::io::BufReader::new(file.by_ref().take(limit));
    let (mut line, mut at, mut last) = (Vec::new(), 0u64, 0u64);
    // A moved file begins with its copies: one step without any ends them.
    while at.saturating_sub(last) <= STEP {
        let (n, ended) = bounded_line(&mut reader, &mut line).ok()?;
        if !ended {
            if limit < size {
                *budget = 0;
                return Some(Copies::Cut);
            }
            break;
        }
        if let Some((session, record)) = std::str::from_utf8(&line)
            .ok()
            .and_then(|text| copied_record(run.format, text))
        {
            last = at;
            if run.index_of(&session) == Some(k) {
                lines.push((at, line.len() - 1, known.get(&key(&record)).copied()));
            }
        }
        at += n;
    }
    *budget = budget.saturating_sub(at);
    let ids = numbered(start, &lines)?;
    let mut steps: Vec<Vec<Piece>> = Vec::new();
    let mut found = 0usize;
    let mut left = lines.len();
    while left > 0 && found < want {
        left -= 1;
        let ((offset, len, _), id) = (lines[left], ids[left]);
        if id >= below {
            continue;
        }
        let mut line = vec![0; len];
        file.seek(SeekFrom::Start(offset)).ok()?;
        file.read_exact(&mut line).ok()?;
        let Ok(text) = std::str::from_utf8(&line) else {
            continue;
        };
        let pieces: Vec<Piece> = read_line(run.format, text.trim_end_matches('\r'), id, spec)
            .into_iter()
            .filter(|p| p.id < below)
            .collect();
        found += pieces.len();
        steps.push(pieces);
    }
    let pieces = steps.into_iter().rev().flatten().collect();
    Some(Copies::Read(pieces, left == 0))
}

/// The ids of a deleted file's lines (`start`: the file's own), from their offsets among the copies and the ids known for some: each
/// higher than the one before. A known id that leaves no room for that is not believed. `None` when none is known.
fn numbered(start: u64, lines: &[(u64, usize, Option<u64>)]) -> Option<Vec<u64>> {
    lines.iter().find_map(|l| l.2)?;
    let mut ids: Vec<u64> = Vec::with_capacity(lines.len());
    // Where the numbering stands: an offset among the copies and its id.
    let mut from = (lines.first()?.0, start);
    while ids.len() < lines.len() {
        let i = ids.len();
        let lowest = ids.last().map_or(start, |id| id + 1);
        let next = lines[i..].iter().enumerate().find_map(|(ahead, l)| {
            Some((ahead, l.0, l.2.filter(|id| *id >= lowest + ahead as u64)?))
        });
        let Some((ahead, offset, id)) = next else {
            // After the last known one: as far behind it as among the copies.
            for l in &lines[i..] {
                let lowest = ids.last().map_or(start, |id| id + 1);
                ids.push((from.1 + (l.0 - from.0)).max(lowest));
            }
            break;
        };
        let (room, span) = (id - from.1, (offset - from.0).max(1));
        for (n, l) in lines[i..i + ahead].iter().enumerate() {
            let part = u128::from(l.0 - from.0) * u128::from(room) / u128::from(span);
            let lowest = ids.last().map_or(start, |id| id + 1);
            let highest = id - (ahead - n) as u64;
            ids.push((from.1 + u64::try_from(part).unwrap_or(room)).clamp(lowest, highest));
        }
        ids.push(id);
        from = (offset, id);
    }
    // Past what an id can say of a place.
    let end = start | agora_adapters::transcript::MAX_OFFSET;
    ids.last().is_some_and(|id| *id <= end).then_some(ids)
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests {
    use super::*;
    use agora_protocol::v1::{ChatKind, ChatRole, ToolStatus};
    use std::io::Write;

    use crate::credentials::{Secret, SecretStore};
    use crate::transcript::{Limits, Store};

    const SECRET: &str = "sk-ant-api03-AbCdEfGhIjKlMnOpQrStUvWxYz0123456789";

    struct Rig {
        dir: PathBuf,
        file: PathBuf,
        agent: AgentId,
        files: Arc<ReplyFiles>,
        board: Arc<ChatBoard>,
        store: Arc<Store>,
        chats: Arc<TerminalChats>,
    }

    impl Drop for Rig {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.dir);
        }
    }

    /// A node's board that saves (so its secret values are known), the session file of one terminal agent bound to its run.
    fn rig(tag: &str) -> Rig {
        let dir =
            std::env::temp_dir().join(format!("agora-terminal-chat-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        SecretStore::in_data(&dir)
            .set("TOKEN", &Secret::new(SECRET).unwrap())
            .unwrap();
        let store = Arc::new(Store::new(
            &dir,
            Limits::default(),
            Some(SecretStore::in_data(&dir)),
        ));
        let board = Arc::new(ChatBoard::saving(Arc::clone(&store)));
        let files = Arc::new(ReplyFiles::default());
        let agent = AgentId::new("agent-7");
        let file = dir.join("session.jsonl");
        std::fs::write(&file, "").unwrap();
        files.set(HashMap::from([(agent.clone(), vec![file.clone()])]));
        let chats = TerminalChats::new(Arc::clone(&board), Arc::clone(&files));
        Rig {
            dir,
            file,
            agent,
            files,
            board,
            store,
            chats,
        }
    }

    fn spec() -> ReplySpec {
        agora_adapters::manifest::Manifest::parse(include_str!(
            "../../../manifests/agents/claude-code.toml"
        ))
        .unwrap()
        .reply
        .unwrap()
    }

    fn person(text: &str) -> String {
        format!(
            r#"{{"type":"user","userType":"external","timestamp":"2026-12-10T10:00:00.000Z","origin":{{"kind":"human"}},"message":{{"role":"user","content":"{text}"}}}}"#
        )
    }

    fn agent_text(text: &str) -> String {
        format!(
            r#"{{"type":"assistant","userType":"external","timestamp":"2026-12-10T10:00:01.000Z","message":{{"role":"assistant","content":[{{"type":"text","text":"{text}"}}]}}}}"#
        )
    }

    fn call(id: &str) -> String {
        format!(
            r#"{{"type":"assistant","userType":"external","message":{{"role":"assistant","content":[{{"type":"tool_use","id":"{id}","name":"Bash","input":{{"command":"ls"}}}}]}}}}"#
        )
    }

    fn result(id: &str, output: &str) -> String {
        format!(
            r#"{{"type":"user","userType":"external","message":{{"role":"user","content":[{{"type":"tool_result","tool_use_id":"{id}","content":"{output}"}}]}}}}"#
        )
    }

    /// t-12009: a call of one of Claude Code's task tools, its result, and a `TaskUpdate` (synthetic, in the published SDK shapes).
    fn task_call(id: &str, name: &str, input: &str) -> String {
        format!(
            r#"{{"type":"assistant","userType":"external","message":{{"role":"assistant","content":[{{"type":"tool_use","id":"{id}","name":"{name}","input":{input}}}]}}}}"#
        )
    }

    fn task_result(id: &str, out: &str) -> String {
        format!(
            r#"{{"type":"user","userType":"external","message":{{"role":"user","content":[{{"type":"tool_result","tool_use_id":"{id}","content":"ok"}}]}},"toolUseResult":{out}}}"#
        )
    }

    fn task_update(id: &str, task: &str, rest: &str) -> String {
        task_call(id, "TaskUpdate", &format!(r#"{{"taskId":"{task}"{rest}}}"#))
    }

    /// A task made by `TaskCreate` (its call and its result).
    fn task_made(n: usize, subject: &str) -> [String; 2] {
        [
            task_call(
                &format!("c{n}"),
                "TaskCreate",
                &format!(r#"{{"subject":"{subject}","description":"d"}}"#),
            ),
            task_result(
                &format!("c{n}"),
                &format!(r#"{{"task":{{"id":"{n}","subject":"{subject}"}}}}"#),
            ),
        ]
    }

    /// t-12392: `line` as Claude Code copies it into the file it moves a conversation to, from the session `from`.
    fn copy_of(line: &str, from: &str) -> String {
        let mut v: serde_json::Value = serde_json::from_str(line).unwrap();
        v["forkedFrom"] = serde_json::json!({"sessionId": from, "messageUuid": "u"});
        v.to_string()
    }

    /// The plans in the ring, oldest first, as (text, status) lists.
    fn plans_of(r: &Rig) -> Vec<Vec<(String, i32)>> {
        r.board
            .snapshot(&r.agent)
            .into_iter()
            .filter(|e| e.kind == ChatKind::Plan as i32)
            .map(|e| {
                e.plan_steps
                    .iter()
                    .map(|s| (s.text.clone(), s.status))
                    .collect()
            })
            .collect()
    }

    fn append(r: &Rig, s: &str) {
        std::fs::OpenOptions::new()
            .append(true)
            .open(&r.file)
            .unwrap()
            .write_all(s.as_bytes())
            .unwrap();
    }

    fn source(r: &Rig) -> Source {
        Source {
            format: Format::ClaudeCodeJsonlV1,
            spec: spec(),
            glob: format!("{}/*.jsonl", r.dir.to_string_lossy()),
        }
    }

    fn open(r: &Rig) {
        r.chats.open(&r.agent, source(r), 1);
    }

    /// t-13917: the ticker rests while nobody watches a chat. One that is opened is read within a second, not at the rest's end, and
    /// for as long as it is followed; after that the ticker rests again.
    #[test]
    fn the_ticker_rests_until_a_chat_is_opened() {
        let r = rig("rest");
        assert!(!r.chats.tick(1), "no chat was opened");
        TerminalChats::spawn_ticker(&r.chats);
        // It is in its rest by then.
        std::thread::sleep(Duration::from_millis(600));
        r.chats.open(&r.agent, source(&r), crate::grants::now_ms());
        let (_, follower) = r.board.follow(&r.agent);
        let from = Instant::now();
        append(&r, &(agent_text("hello there") + "\n"));
        while r.board.snapshot(&r.agent).is_empty() {
            assert!(from.elapsed() < Duration::from_secs(3), "not read");
            std::thread::sleep(Duration::from_millis(20));
        }
        let late = crate::grants::now_ms() + FORGET_AFTER_MS;
        assert!(r.chats.tick(late), "followed");
        drop(follower);
        assert!(!r.chats.tick(late), "nobody follows it any more");
    }

    fn reasons(r: &Rig) -> Vec<String> {
        r.board
            .snapshot(&r.agent)
            .into_iter()
            .filter(|e| e.kind == ChatKind::Notice as i32)
            .filter_map(|e| e.params.get("reason").cloned())
            .collect()
    }

    /// M1.5 audit, T132 (no finding; kept as a regression test): hostile session files through the real reader (the first look and the live ticks). Whatever the file holds, the
    /// reader finishes in bounded time, the ring keeps at most its entries and bytes, no entry is larger than the chat path's cap, and
    /// nothing panics. The cases are fixed (no seed needed): deep nesting, one line with 100,000 content blocks, an 8 MiB text value, bytes
    /// that are not UTF-8 or hold NULs, a long run of tool calls with distinct ids, and 100,000 results naming no call.
    #[test]
    fn hostile_session_files_cost_a_bounded_time_and_ring() {
        use crate::chat::{MAX_BYTES, MAX_ENTRY_BYTES};
        let blocks = |n: usize| {
            let one = r#"{"type":"text","text":"x"}"#;
            format!(
                r#"{{"type":"assistant","userType":"external","message":{{"role":"assistant","content":[{}]}}}}"#,
                vec![one; n].join(",")
            )
        };
        let mut cases: Vec<(String, Vec<u8>)> = Vec::new();
        cases.push((
            "deep nesting".to_string(),
            format!("{}1{}\n", "[".repeat(200_000), "]".repeat(200_000)).into_bytes(),
        ));
        cases.push((
            "100000 blocks in one line".to_string(),
            format!("{}\n", blocks(100_000)).into_bytes(),
        ));
        cases.push((
            "8 MiB text value".to_string(),
            (agent_text(&"y".repeat(8 * 1024 * 1024)) + "\n").into_bytes(),
        ));
        for kib in [8usize, 16, 17, 100, 1024] {
            cases.push((
                format!("one assistant text of {kib} KiB"),
                (agent_text(&"y".repeat(kib * 1024)) + "\n").into_bytes(),
            ));
        }
        let mut junk = Vec::new();
        for i in 0..2000u32 {
            junk.extend_from_slice(&[0xff, 0xfe, 0x00, b'{', 0x00, b'\n']);
            junk.extend_from_slice(person(&format!("ok {i}")).as_bytes());
            junk.push(b'\n');
            junk.extend_from_slice(b"\x00\x00\r\n\xe2\x80");
            junk.push(b'\n');
        }
        cases.push(("not UTF-8, NULs, CRLF".to_string(), junk));
        let mut calls = String::new();
        for i in 0..150_000 {
            calls.push_str(&call(&format!("id-{i}")));
            calls.push('\n');
        }
        cases.push((
            "150000 tool calls with distinct ids".to_string(),
            calls.into_bytes(),
        ));
        let mut orphans = String::new();
        for i in 0..100_000 {
            orphans.push_str(&result(&format!("none-{i}"), "out"));
            orphans.push('\n');
        }
        cases.push((
            "100000 results naming no call".to_string(),
            orphans.into_bytes(),
        ));
        // t-12009: Claude Code's task tools, folded across lines: 64 tasks changed 10000 times, and 100000 calls never answered.
        let mut updates = String::new();
        for i in 0..10_064 {
            let rest = if i < 64 {
                format!(r#","subject":"Task {i:02} {}""#, "s".repeat(1016))
            } else {
                format!(
                    r#","status":"{}""#,
                    ["pending", "in_progress", "completed"][i % 3]
                )
            };
            updates.push_str(&task_update(
                &format!("u{i}"),
                &format!("t{}", i % 64),
                &rest,
            ));
            updates.push('\n');
        }
        cases.push((
            "10000 task updates of 64 tasks".to_string(),
            updates.into_bytes(),
        ));
        let mut creates = String::new();
        for i in 0..100_000 {
            creates.push_str(&task_call(
                &format!("c{i}"),
                "TaskCreate",
                r#"{"subject":"s","description":"d"}"#,
            ));
            creates.push('\n');
        }
        cases.push((
            "100000 task calls never answered".to_string(),
            creates.into_bytes(),
        ));
        for (name, bytes) in cases {
            let r = rig("hostile");
            std::fs::write(&r.file, &bytes).unwrap();
            let started = std::time::Instant::now();
            open(&r);
            r.chats.tick(2);
            r.chats.tick(3);
            let took = started.elapsed();
            let entries = r.board.snapshot(&r.agent);
            let total: usize = entries.iter().map(|e| e.text.len()).sum();
            let biggest = entries.iter().map(|e| e.text.len()).max().unwrap_or(0);
            println!(
                "{name}: {} bytes in, {} entries, {total} text bytes, biggest {biggest}, {took:?}",
                bytes.len(),
                entries.len()
            );
            assert!(took < Duration::from_secs(20), "{name}: took {took:?}");
            assert!(
                entries.len() <= MAX_ENTRIES + 8,
                "{name}: {} entries",
                entries.len()
            );
            assert!(
                biggest <= MAX_ENTRY_BYTES,
                "{name}: an entry of {biggest} bytes"
            );
            assert!(
                total <= MAX_BYTES * 2,
                "{name}: {total} text bytes in the ring"
            );
        }
    }

    #[test]
    fn a_session_file_that_is_a_link_is_never_read() {
        let r = rig("link");
        // Another of the owner's files, whose lines would read as the person's messages.
        let other = r.dir.join("other.txt");
        std::fs::write(&other, person("the owner's secret line") + "\n").unwrap();
        std::fs::remove_file(&r.file).unwrap();
        if agora_platform::symlink(&other, &r.file).is_err() {
            return; // no links on this system
        }
        open(&r);
        assert_eq!(reasons(&r), ["link"]);
        assert!(texts(&r).iter().all(|t| !t.2.contains("secret")));
        // Read first, then swapped for a link: the next tick refuses it.
        let r = rig("link-later");
        append(&r, &(person("mine") + "\n"));
        open(&r);
        let (_s, sub) = r.board.follow(&r.agent);
        std::fs::remove_file(&r.file).unwrap();
        std::fs::write(
            other_of(&r),
            person("the owner's secret line") + "\n" + &person("more") + "\n",
        )
        .unwrap();
        agora_platform::symlink(&other_of(&r), &r.file).unwrap();
        r.chats.tick(2);
        assert_eq!(reasons(&r), ["link"]);
        assert!(texts(&r).iter().all(|t| !t.2.contains("secret")));
        // An older page is refused the same way.
        assert_eq!(r.chats.page(&r.agent, 0, 200, 9), Err("link"));
        drop(sub);
    }

    fn other_of(r: &Rig) -> PathBuf {
        r.dir.join("other.txt")
    }

    #[test]
    fn a_session_file_outside_the_kinds_folder_is_never_read() {
        let r = rig("outside");
        let outside =
            std::env::temp_dir().join(format!("agora-tchat-elsewhere-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&outside);
        std::fs::create_dir_all(&outside).unwrap();
        std::fs::write(outside.join("s.jsonl"), person("from elsewhere") + "\n").unwrap();
        // Bound outside the glob's folder, or below it through a folder that is a link to elsewhere.
        r.files.set(HashMap::from([(
            r.agent.clone(),
            vec![outside.join("s.jsonl")],
        )]));
        open(&r);
        assert_eq!(reasons(&r), ["link"]);
        let r2 = rig("outside-link");
        let via = r2.dir.join("via");
        if agora_platform::symlink(&outside, &via).is_ok() {
            r2.files.set(HashMap::from([(
                r2.agent.clone(),
                vec![via.join("s.jsonl")],
            )]));
            open(&r2);
            assert_eq!(reasons(&r2), ["link"]);
            assert!(texts(&r2).iter().all(|t| t.2 != "from elsewhere"));
        }
        let _ = std::fs::remove_dir_all(&outside);
    }

    fn texts(r: &Rig) -> Vec<(i32, i32, String)> {
        r.board
            .snapshot(&r.agent)
            .into_iter()
            .map(|e| {
                (
                    e.role,
                    e.kind,
                    if e.kind == ChatKind::Notice as i32 {
                        e.code
                    } else {
                        e.text
                    },
                )
            })
            .collect()
    }

    #[test]
    fn a_first_look_fills_the_ring_from_the_file_with_ids_that_are_places() {
        let r = rig("first");
        let lines = [
            person("Fix the parser"),
            agent_text("On it."),
            "{not json".to_string(),
        ];
        append(&r, &(lines.join("\n") + "\n"));
        open(&r);
        let shown = r.board.snapshot(&r.agent);
        assert_eq!(
            texts(&r),
            [
                (
                    ChatRole::User as i32,
                    ChatKind::Text as i32,
                    "Fix the parser".to_string()
                ),
                (
                    ChatRole::Agent as i32,
                    ChatKind::Text as i32,
                    "On it.".to_string()
                ),
            ]
        );
        let second = lines[0].len() as u64 + 1;
        assert_eq!(
            shown.iter().map(|e| e.entry_id).collect::<Vec<_>>(),
            [position(1, 0).unwrap(), position(1, second).unwrap()]
        );
        // A second subscription reads nothing again.
        open(&r);
        assert_eq!(r.board.snapshot(&r.agent).len(), 2);
    }

    /// t-12000: Claude Code's todo list is the agent's plan, numbered by its place in the file after its line's parts (not the next
    /// free id), with each step's status as the window shows it and its text cleaned as an ACP plan's is. A later list is a plan of
    /// its own at its place (the window folds the earlier one), so every read of the file gives the same entries wherever it began;
    /// the call itself is a step its result ends.
    #[test]
    fn a_todo_list_in_the_file_is_the_plan_at_its_place() {
        let r = rig("todo");
        let todo = |id: &str, second: &str, third: &str| {
            format!(
                r#"{{"type":"assistant","userType":"external","message":{{"role":"assistant","content":[{{"type":"text","text":"Planning."}},{{"type":"tool_use","id":"{id}","name":"TodoWrite","input":{{"todos":[{{"content":"Read the parser","status":"completed","activeForm":"Reading"}},{{"content":"Fix it","status":"{second}","activeForm":"Fixing"}},{{"content":"Ship\u001b[31m it\u0007\u0000","status":"{third}","activeForm":"Shipping"}}]}}}}]}}}}"#
            )
        };
        let lines = [
            person("Fix the parser"),
            todo("toolu_1", "in_progress", "blocked"),
            result("toolu_1", "Todos have been modified"),
            agent_text("Fixing."),
        ];
        append(&r, &(lines.join("\n") + "\n"));
        open(&r);
        let at = |n: usize| lines[..n].iter().map(|l| l.len() as u64 + 1).sum::<u64>();
        let shown = r.board.snapshot(&r.agent);
        let plan = shown
            .iter()
            .find(|e| e.kind == ChatKind::Plan as i32)
            .expect("a plan");
        // The line's text is its part 0 and the call its part 1; the plan comes after both parts, at 2 + 1.
        assert_eq!(
            plan.entry_id,
            position(1, at(1)).unwrap() + 3,
            "after its line's parts"
        );
        let steps = |e: &ChatEntry| {
            e.plan_steps
                .iter()
                .map(|s| (s.text.clone(), s.status))
                .collect::<Vec<_>>()
        };
        // A status Claude Code does not name is no status; the escape and control characters are gone, as from an ACP plan.
        assert_eq!(
            steps(plan),
            [
                ("Read the parser".to_string(), ToolStatus::Completed as i32),
                ("Fix it".to_string(), ToolStatus::InProgress as i32),
                ("Ship it".to_string(), ToolStatus::Unspecified as i32),
            ]
        );
        let step = shown
            .iter()
            .find(|e| e.kind == ChatKind::ToolCall as i32)
            .expect("its step");
        assert_eq!(step.entry_id, position(1, at(1)).unwrap() + 1);
        assert_eq!(step.status, ToolStatus::Completed as i32);
        let ids: Vec<u64> = shown.iter().map(|e| e.entry_id).collect();
        assert!(ids.windows(2).all(|w| w[0] < w[1]), "{ids:?}");
        // A later list is a plan of its own at its place, and the earlier one stays as it was.
        let (_snapshot, sub) = r.board.follow(&r.agent);
        let next = todo("toolu_2", "completed", "pending");
        append(&r, &(next + "\n"));
        r.chats.tick(2);
        let shown = r.board.snapshot(&r.agent);
        let plans: Vec<&ChatEntry> = shown
            .iter()
            .filter(|e| e.kind == ChatKind::Plan as i32)
            .collect();
        assert_eq!(plans.len(), 2, "{plans:?}");
        assert_eq!(plans[0].entry_id, plan.entry_id);
        assert_eq!(plans[0].plan_steps[1].status, ToolStatus::InProgress as i32);
        assert_eq!(plans[1].entry_id, position(1, at(4)).unwrap() + 3);
        assert_eq!(plans[1].plan_steps[1].status, ToolStatus::Completed as i32);
        assert_eq!(plans[1].plan_steps[2].status, ToolStatus::Pending as i32);
        drop(sub);
        // Read again from the file alone, the same plans have the same ids.
        let again = rig("todo-again");
        std::fs::copy(&r.file, &again.file).unwrap();
        open(&again);
        let ids = |r: &Rig| {
            r.board
                .snapshot(&r.agent)
                .into_iter()
                .filter(|e| e.kind == ChatKind::Plan as i32)
                .map(|e| e.entry_id)
                .collect::<Vec<_>>()
        };
        assert_eq!(ids(&again), ids(&r));
    }

    /// t-12000, agent-249's measure: a Claude Code that writes its whole todo list after nearly every step leaves one plan entry per
    /// list. With 150 lists of 8 steps of about 60 bytes between 150 turns of text, the ring still holds the last 50 turns' text, and
    /// what the plans take is printed (the numbers are in the commit).
    #[test]
    fn many_todo_lists_leave_the_recent_conversation_in_the_ring() {
        use crate::chat::MAX_BYTES;
        let r = rig("todo-many");
        let todo = |i: usize| {
            let steps: Vec<String> = (0..8)
                .map(|k| {
                    let status = match k.cmp(&(i % 8)) {
                        std::cmp::Ordering::Less => "completed",
                        std::cmp::Ordering::Equal => "in_progress",
                        std::cmp::Ordering::Greater => "pending",
                    };
                    format!(
                        r#"{{"content":"Step {k} of list {i:03}: update the parser's error positions here","status":"{status}","activeForm":"Updating step {k}"}}"#
                    )
                })
                .collect();
            format!(
                r#"{{"type":"assistant","userType":"external","message":{{"role":"assistant","content":[{{"type":"tool_use","id":"toolu_{i}","name":"TodoWrite","input":{{"todos":[{}]}}}}]}}}}"#,
                steps.join(",")
            )
        };
        let mut all = String::new();
        for i in 0..150 {
            for line in [
                todo(i),
                result(&format!("toolu_{i}"), "Todos have been modified"),
                agent_text(&format!(
                    "Turn {i:03}: the parser's error positions now count from one."
                )),
            ] {
                all.push_str(&line);
                all.push('\n');
            }
        }
        append(&r, &all);
        open(&r);
        let shown = r.board.snapshot(&r.agent);
        let size = |e: &ChatEntry| {
            e.text.len()
                + e.call_id.len()
                + e.output.len()
                + e.plan_steps.iter().map(|s| s.text.len()).sum::<usize>()
        };
        let of = |kind: ChatKind| {
            let e: Vec<&ChatEntry> = shown.iter().filter(|e| e.kind == kind as i32).collect();
            (e.len(), e.iter().map(|e| size(e)).sum::<usize>())
        };
        let (plans, plan_bytes) = of(ChatKind::Plan);
        let (calls, call_bytes) = of(ChatKind::ToolCall);
        let (texts, text_bytes) = of(ChatKind::Text);
        println!(
            "{} entries: {plans} plans {plan_bytes} B, {calls} calls {call_bytes} B, {texts} texts {text_bytes} B (ring {MAX_BYTES} B)",
            shown.len()
        );
        let kept: Vec<&str> = shown
            .iter()
            .filter(|e| e.kind == ChatKind::Text as i32)
            .map(|e| e.text.as_str())
            .collect();
        for i in 100..150 {
            let turn = format!("Turn {i:03}:");
            assert!(
                kept.iter().any(|t| t.starts_with(&turn)),
                "{turn} left the ring"
            );
        }
        // The newest plan is the last list, whole.
        let newest = shown
            .iter()
            .rev()
            .find(|e| e.kind == ChatKind::Plan as i32)
            .unwrap();
        assert_eq!(newest.plan_steps.len(), 8);
        assert!(newest.plan_steps[0].text.contains("list 149"));
    }

    /// t-12009: Claude Code's task tools make the agent's plan as the file is read: each change that alters the list is the whole
    /// list at the change's place, its text cleaned as an ACP plan's is, and the ticks carry the list on.
    #[test]
    fn the_task_tools_make_the_plan_as_the_file_is_read() {
        let r = rig("tasks");
        let mut lines: Vec<String> = Vec::new();
        lines.extend(task_made(1, "Read the parser"));
        lines.extend(task_made(2, r"Ship\u001b[31m it\u0007"));
        lines.push(task_update("u1", "1", r#","status":"in_progress""#));
        append(&r, &(lines.join("\n") + "\n"));
        open(&r);
        assert_eq!(
            plans_of(&r),
            [
                vec![("Read the parser".to_string(), ToolStatus::Pending as i32)],
                vec![
                    ("Read the parser".to_string(), ToolStatus::Pending as i32),
                    ("Ship it".to_string(), ToolStatus::Pending as i32)
                ],
                vec![
                    ("Read the parser".to_string(), ToolStatus::InProgress as i32),
                    ("Ship it".to_string(), ToolStatus::Pending as i32)
                ],
            ]
        );
        // The ticks carry the list on.
        let (_snapshot, sub) = r.board.follow(&r.agent);
        append(
            &r,
            &(task_update("u2", "1", r#","status":"completed""#) + "\n"),
        );
        r.chats.tick(2);
        assert_eq!(
            plans_of(&r).last().unwrap()[0],
            ("Read the parser".to_string(), ToolStatus::Completed as i32)
        );
        drop(sub);
        // A page read back over the same lines makes the same plans at the same ids.
        let ring = r.board.snapshot(&r.agent);
        let (page, _) = r
            .chats
            .page(&r.agent, ring.last().unwrap().entry_id + 1, 200, 9)
            .unwrap();
        let ids = |e: &[ChatEntry]| {
            e.iter()
                .filter(|e| e.kind == ChatKind::Plan as i32)
                .map(|e| (e.entry_id, e.plan_steps.len()))
                .collect::<Vec<_>>()
        };
        let mut page_ids = ids(&page);
        page_ids.reverse();
        assert_eq!(page_ids, ids(&ring));
    }

    /// t-12009 (agent-249's M1): a first look that does not reach a task's making still lists it when it was made at most [`PRIME`]
    /// before the window, read for the list alone; one made further back shows only once something names it (never guessed).
    #[test]
    fn a_first_look_finds_tasks_made_shortly_before_its_window() {
        for (gap, listed) in [(0usize, true), (2 * PRIME as usize, false)] {
            let r = rig(&format!("prime-{gap}"));
            let mut all = String::new();
            for line in task_made(1, "Made early") {
                all.push_str(&line);
                all.push('\n');
            }
            // Lines the window does not reach: `gap` bytes of them.
            let filler = "f".repeat(16 * 1024);
            let mut skipped = 0;
            while skipped < gap {
                all.push_str(&agent_text(&filler));
                all.push('\n');
                skipped += filler.len();
            }
            // Then more than the ring's worth of pieces in the last step, so the first look reads one step.
            let small = "w".repeat(14 * 1024);
            let mut window = String::new();
            while window.len() < STEP as usize + 256 * 1024 {
                window.push_str(&agent_text(&small));
                window.push('\n');
            }
            all.push_str(&window);
            all.push_str(&task_update("u1", "1", r#","status":"in_progress""#));
            all.push('\n');
            append(&r, &all);
            open(&r);
            let shown = r.board.snapshot(&r.agent);
            assert!(
                shown
                    .iter()
                    .all(|e| e.kind != ChatKind::ToolCall as i32 || e.text.contains("TaskUpdate")),
                "the making is outside the ring"
            );
            let plans = plans_of(&r);
            if listed {
                assert_eq!(
                    plans,
                    [vec![(
                        "Made early".to_string(),
                        ToolStatus::InProgress as i32
                    )]],
                    "gap {gap}"
                );
            } else {
                assert!(plans.is_empty(), "gap {gap}: {plans:?}");
            }
        }
    }

    /// A WrongStack line with one `todo` call, and one of the agent's text (synthetic, in WrongStack 1.8.19's shape).
    fn wrongstack_todo(call: &str, rows: &str) -> String {
        format!(
            r#"{{"type":"message_appended","ts":"2026-12-21T10:00:00.000Z","message":{{"role":"assistant","content":[{{"type":"tool_use","id":"{call}","name":"todo","input":{{"todos":[{rows}]}}}}]}}}}"#
        )
    }

    fn wrongstack_text(text: &str) -> String {
        format!(
            r#"{{"type":"message_appended","ts":"2026-12-21T10:00:01.000Z","message":{{"role":"assistant","content":[{{"type":"text","text":"{text}"}}]}}}}"#
        )
    }

    fn open_wrongstack(r: &Rig) {
        let spec = agora_adapters::manifest::Manifest::parse(include_str!(
            "../../../manifests/agents/wrongstack.toml"
        ))
        .unwrap()
        .reply
        .unwrap();
        let source = Source {
            format: Format::WrongstackJsonlV1,
            spec,
            glob: format!("{}/*.jsonl", r.dir.to_string_lossy()),
        };
        r.chats.open(&r.agent, source, 1);
    }

    /// t-12403: WrongStack's `todo` calls reach the board as the agent's plan, at the first look and through the ticks, with the open
    /// rows a call leaves out.
    #[test]
    fn a_wrongstack_todo_list_reaches_the_board_as_the_plan() {
        let r = rig("wrongstack-todo");
        let row = |id: &str, text: &str, status: &str| {
            format!(r#"{{"id":"{id}","content":"{text}","status":"{status}"}}"#)
        };
        let first = [
            row("a", "Read it", "in_progress"),
            row("b", "Fix it", "pending"),
        ]
        .join(",");
        append(&r, &(wrongstack_todo("t1", &first) + "\n"));
        open_wrongstack(&r);
        assert_eq!(
            plans_of(&r),
            [vec![
                ("Read it".to_string(), ToolStatus::InProgress as i32),
                ("Fix it".to_string(), ToolStatus::Pending as i32),
            ]]
        );
        let (_snapshot, sub) = r.board.follow(&r.agent);
        append(
            &r,
            &(wrongstack_todo("t2", &row("a", "Read it", "completed")) + "\n"),
        );
        r.chats.tick(2);
        assert_eq!(
            plans_of(&r).last().unwrap(),
            &[
                ("Read it".to_string(), ToolStatus::Completed as i32),
                ("Fix it".to_string(), ToolStatus::Pending as i32),
            ]
        );
        drop(sub);
    }

    /// t-12403: what the lines before a first look's window cost when every one of them holds the word the primer looks for, against the
    /// same lines with another word of its length, which the primer passes over as it did before.
    #[test]
    #[ignore = "measurement: cargo test --release -p agora-node --lib todo_primer_budget -- --ignored --nocapture"]
    fn todo_primer_budget() {
        let r = rig("primer-budget");
        let spec = spec();
        for bytes in [200usize, 2_000] {
            for word in ["tada", "todo"] {
                let line = wrongstack_text(&"x".repeat(bytes)).replacen(
                    r#"{"type""#,
                    &format!(r#"{{"name":"{word}","type""#),
                    1,
                ) + "\n";
                let all = line.repeat(PRIME as usize / line.len() + 1);
                std::fs::write(&r.file, &all).unwrap();
                let mut best = Duration::MAX;
                let mut read = 0;
                for _ in 0..20 {
                    let mut file = std::fs::File::open(&r.file).unwrap();
                    read = 0;
                    let started = std::time::Instant::now();
                    let pieces = prime(&mut file, all.len() as u64, &[], |at, l| {
                        read += 1;
                        let text = std::str::from_utf8(l).unwrap();
                        read_line(Format::WrongstackJsonlV1, text, at, &spec)
                    });
                    best = best.min(started.elapsed());
                    std::hint::black_box(pieces);
                }
                println!("{word}: lines of about {bytes} bytes, {read} read, best of 20 {best:?}");
            }
        }
    }

    /// t-12403: the lines before a first look's window are read for WrongStack's `todo` calls too, and only for the list.
    #[test]
    fn a_first_look_reads_a_todo_call_shortly_before_its_window() {
        let r = rig("prime-todo");
        let todo = r#"{"type":"message_appended","seq":1,"message":{"role":"assistant","content":[{"type":"tool_use","id":"t1","name":"todo","input":{"todos":[{"id":"a","content":"Read it","status":"pending"}]}}]}}"#;
        // Text that quotes the word holds it as `\"todo\"`, so its line is passed over.
        let text = r#"{"type":"message_appended","seq":2,"message":{"role":"assistant","content":[{"type":"text","text":"The \"todo\" tool"}]}}"#;
        let lines = format!("{todo}\n{text}\n");
        std::fs::write(&r.file, &lines).unwrap();
        let mut asked = Vec::new();
        prime(
            &mut std::fs::File::open(&r.file).unwrap(),
            lines.len() as u64,
            &[],
            |_, line| {
                asked.push(String::from_utf8_lossy(line).into_owned());
                Vec::new()
            },
        );
        assert_eq!(asked, [todo]);
    }

    /// t-12009 (agent-249's M1/M2 measure): a Claude Code that changes its task list between turns of text, read in one first look
    /// and through the ticks: the ring keeps at most [`MAX_FILE_PLANS`] plans, the newest whole, and at least 70% of the turns with
    /// the newest; what each part takes is printed (the numbers are in the commit).
    #[test]
    fn many_task_changes_leave_the_recent_conversation_in_the_ring() {
        use crate::chat::MAX_BYTES;
        for (count, changes) in [(10usize, 150usize), (30, 150), (64, 300)] {
            for live in [false, true] {
                let r = rig(&format!("tasks-many-{count}-{changes}-{live}"));
                let mut made = String::new();
                for n in 0..count {
                    for line in task_made(
                        n,
                        &format!("Task {n:02}: update the parser's error positions in this module"),
                    ) {
                        made.push_str(&line);
                        made.push('\n');
                    }
                }
                let turns: Vec<String> = (0..changes)
                    .map(|i| {
                        let status = ["in_progress", "completed"][i % 2];
                        let task = ((i / 2) % count).to_string();
                        format!(
                            "{}\n{}\n",
                            task_update(
                                &format!("u{i}"),
                                &task,
                                &format!(r#","status":"{status}""#)
                            ),
                            agent_text(&format!(
                                "Turn {i:03}: the parser's error positions now count from one."
                            ))
                        )
                    })
                    .collect();
                let sub = if live {
                    append(&r, &made);
                    open(&r);
                    let (_snapshot, sub) = r.board.follow(&r.agent);
                    for (k, chunk) in turns.chunks(10).enumerate() {
                        append(&r, &chunk.concat());
                        r.chats.tick(2 + k as u64);
                    }
                    Some(sub)
                } else {
                    append(&r, &(made + &turns.concat()));
                    open(&r);
                    None
                };
                let shown = r.board.snapshot(&r.agent);
                let size = |e: &ChatEntry| {
                    e.text.len()
                        + e.call_id.len()
                        + e.output.len()
                        + e.plan_steps.iter().map(|s| s.text.len()).sum::<usize>()
                };
                let of = |kind: ChatKind| {
                    let e: Vec<&ChatEntry> =
                        shown.iter().filter(|e| e.kind == kind as i32).collect();
                    (e.len(), e.iter().map(|e| size(e)).sum::<usize>())
                };
                let (plans, plan_bytes) = of(ChatKind::Plan);
                let (calls, call_bytes) = of(ChatKind::ToolCall);
                let (texts, text_bytes) = of(ChatKind::Text);
                let kept: Vec<&str> = shown
                    .iter()
                    .filter(|e| e.kind == ChatKind::Text as i32)
                    .map(|e| e.text.as_str())
                    .collect();
                let turns_kept = (0..changes)
                    .filter(|i| {
                        let turn = format!("Turn {i:03}:");
                        kept.iter().any(|t| t.starts_with(&turn))
                    })
                    .count();
                println!(
                    "{count} tasks x {changes} changes ({}): {} entries: {plans} plans {plan_bytes} B, {calls} calls {call_bytes} B, {texts} texts {text_bytes} B (ring {MAX_BYTES} B); {turns_kept} of {changes} turns",
                    if live { "ticks" } else { "first look" },
                    shown.len()
                );
                assert!(plans <= MAX_FILE_PLANS, "{plans} plans");
                assert!(
                    turns_kept * 10 >= changes * 7,
                    "{turns_kept} of {changes} turns"
                );
                let newest = format!("Turn {:03}:", changes - 1);
                assert!(kept.iter().any(|t| t.starts_with(&newest)));
                assert_eq!(plans_of(&r).last().unwrap().len(), count);
                drop(sub);
            }
        }
    }

    #[test]
    fn appended_lines_are_read_only_while_someone_follows() {
        let r = rig("follow");
        append(&r, &(person("one") + "\n"));
        open(&r);
        append(&r, &(agent_text("two") + "\n"));
        // Nobody follows: the tick does not read the file.
        r.chats.tick(2);
        assert_eq!(r.board.snapshot(&r.agent).len(), 1);
        let (_snapshot, sub) = r.board.follow(&r.agent);
        r.chats.tick(3);
        assert_eq!(texts(&r).last().unwrap().2, "two");
        // A line not ended yet waits for its line break.
        let line = agent_text("three");
        append(&r, &line[..20]);
        r.chats.tick(4);
        assert_eq!(r.board.snapshot(&r.agent).len(), 2);
        append(&r, &format!("{}\n", &line[20..]));
        r.chats.tick(5);
        assert_eq!(texts(&r).last().unwrap().2, "three");
        drop(sub);
    }

    #[test]
    fn a_tool_result_changes_its_call_in_place_and_secrets_are_replaced() {
        let r = rig("tool");
        append(&r, &(call("toolu_1") + "\n"));
        open(&r);
        let (_s, sub) = r.board.follow(&r.agent);
        append(
            &r,
            &(result("toolu_1", &format!("token {SECRET} ok")) + "\n"),
        );
        r.chats.tick(2);
        let shown = r.board.snapshot(&r.agent);
        assert_eq!(shown.len(), 1, "one entry for the call");
        assert_eq!(shown[0].status, ToolStatus::Completed as i32);
        assert_eq!(shown[0].entry_id, position(1, 0).unwrap());
        assert!(!shown[0].output.contains(SECRET), "{}", shown[0].output);
        assert!(shown[0].output.contains("token") && shown[0].output.contains("ok"));
        // The node keeps no copy of a terminal agent's conversation on its own disk.
        for batch in r.board.take_unsaved() {
            r.store.write(&batch).unwrap();
        }
        assert!(r.store.path(r.agent.as_str()).is_none_or(|p| !p.exists()));
        drop(sub);
    }

    #[test]
    fn a_file_that_goes_or_holds_a_line_too_long_gives_one_notice() {
        let r = rig("gone");
        append(&r, &(person("one") + "\n"));
        open(&r);
        let (_s, sub) = r.board.follow(&r.agent);
        std::fs::remove_file(&r.file).unwrap();
        r.chats.tick(2);
        r.chats.tick(3);
        let notices: Vec<_> = r
            .board
            .snapshot(&r.agent)
            .into_iter()
            .filter(|e| e.kind == ChatKind::Notice as i32)
            .collect();
        assert_eq!(notices.len(), 1);
        assert_eq!(notices[0].code, UNAVAILABLE);
        assert_eq!(
            notices[0].params.get("reason").map(String::as_str),
            Some("gone")
        );
        drop(sub);
    }

    #[test]
    fn a_newer_file_of_the_run_is_read_with_a_higher_ordinal_and_an_ended_agent_is_forgotten() {
        let r = rig("newer");
        append(&r, &(person("first session") + "\n"));
        open(&r);
        let (_s, sub) = r.board.follow(&r.agent);
        let next = r.dir.join("next.jsonl");
        std::fs::write(&next, person("second session") + "\n").unwrap();
        r.files.set(HashMap::from([(
            r.agent.clone(),
            vec![r.file.clone(), next],
        )]));
        r.chats.tick(2);
        let shown = r.board.snapshot(&r.agent);
        assert_eq!(shown.last().unwrap().text, "second session");
        assert_eq!(shown.last().unwrap().entry_id, position(2, 0).unwrap());
        drop(sub);
        r.files.set(HashMap::new());
        // Kept a moment after its subscription opened it, then forgotten.
        r.chats.tick(3);
        assert_eq!(r.chats.agents.lock().unwrap().len(), 1);
        r.chats.tick(1 + FORGET_AFTER_MS);
        assert!(r.chats.agents.lock().unwrap().is_empty());
    }

    #[test]
    fn returning_and_reopening_with_restored_bindings_preserve_history_and_isolation() {
        let mut r = rig("restore");
        append(&r, &(person("önce") + "\n"));
        open(&r);
        let (_, sub) = r.board.follow(&r.agent);
        drop(sub);

        // A new session starts while nobody follows. Another agent writes in the same folder.
        let next = r.dir.join("next.jsonl");
        let other = r.dir.join("other.jsonl");
        std::fs::write(&next, person("devam") + "\n").unwrap();
        std::fs::write(&other, person("unrelated") + "\n").unwrap();
        // Keep the first session older even on filesystems with coarse timestamps.
        std::fs::File::options()
            .write(true)
            .open(&r.file)
            .unwrap()
            .set_modified(std::time::UNIX_EPOCH + std::time::Duration::from_secs(1_600_000_000))
            .unwrap();
        let bindings = HashMap::from([
            (r.agent.clone(), vec![next.clone(), r.file.clone()]),
            (AgentId::new("agent-8"), vec![other]),
        ]);
        r.files.set(bindings.clone());
        r.chats.tick(2);
        assert_eq!(r.board.snapshot(&r.agent).len(), 1);
        r.chats.open(&r.agent, source(&r), 3);
        let (_, sub) = r.board.follow(&r.agent);
        writeln!(
            std::fs::OpenOptions::new().append(true).open(next).unwrap(),
            "{}",
            agent_text("yanıt 🌱")
        )
        .unwrap();
        r.chats.tick(4);
        drop(sub);
        let live = r.board.snapshot(&r.agent);
        assert_eq!(
            live.iter().map(|e| e.text.as_str()).collect::<Vec<_>>(),
            ["önce", "devam", "yanıt 🌱"]
        );
        assert_eq!(ids(&all_pages(&r, 0)), ids(&live));

        // Recreate the reader and its board with only the restored bindings, in reverse order.
        r.files = Arc::new(ReplyFiles::default());
        r.files.set(bindings);
        r.board = Arc::new(ChatBoard::saving(Arc::clone(&r.store)));
        r.chats = TerminalChats::new(Arc::clone(&r.board), Arc::clone(&r.files));
        open(&r);
        let newest = r.board.snapshot(&r.agent);
        assert_eq!(ids(&newest), ids(&live[1..]));
        assert_eq!(ids(&all_pages(&r, newest[0].entry_id)), ids(&live[..1]));
        assert_eq!(ids(&all_pages(&r, 0)), ids(&live));
    }

    /// ADR-0168 decision 6. Exercise a full read budget, including every step boundary.
    #[test]
    #[ignore = "measurement: cargo test -p agora-node --lib terminal_chat_read_budget -- --ignored --nocapture"]
    fn terminal_chat_read_budget() {
        let r = rig("budget");
        let line = agent_text("sample");
        let record = format!(
            "{line}{}\n",
            " ".repeat(TICK_BYTES as usize - line.len() - 1)
        );
        for _ in 0..REACH / TICK_BYTES {
            append(&r, &record);
        }
        let start = std::time::Instant::now();
        open(&r);
        let elapsed = start.elapsed();
        assert_eq!(texts(&r).len() as u64, REACH / TICK_BYTES);
        eprintln!("first look: {REACH} bytes in {elapsed:?}");
    }

    /// t-13531: one page read from 60 MiB of copies of a deleted file, each time from the first of them.
    #[test]
    #[ignore = "measurement: cargo test --release -p agora-node --lib terminal_chat_copies_budget -- --ignored --nocapture"]
    fn terminal_chat_copies_budget() {
        let r = rig("copies-budget");
        let n = 60 * 1024 * 1024 / 4096;
        let held = moved_and_deleted_with(&r, n, 0, |_| "x".repeat(3700));
        let size = std::fs::metadata(r.dir.join("z-moved.jsonl"))
            .unwrap()
            .len();
        let before = held.last().unwrap().entry_id;
        for _ in 0..5 {
            let start = std::time::Instant::now();
            let (page, more) = r.chats.page(&r.agent, before, 200, 9).unwrap();
            eprintln!(
                "a page of {} from {size} bytes of copies in {:?}",
                page.len(),
                start.elapsed()
            );
            assert!(more && !page.is_empty());
        }
    }

    #[test]
    fn line_limit_partial_result_across_steps_matches_history() {
        let r = rig("partial-result");
        append(&r, &(call("large") + "\n"));
        let padding = MAX_LINE - result("large", "başson 🧪").len();
        let payload = format!("baş{}son 🧪", "x".repeat(padding));
        let line = result("large", &payload);
        // The last line has no newline on first look. Its beginning is in the preceding step.
        append(&r, &line);
        open(&r);
        let (_snapshot, _sub) = r.board.follow(&r.agent);
        append(&r, &format!("\n{}\n", agent_text("after")));
        for tick in 1..=line.len() as u64 / TICK_BYTES + 2 {
            r.chats.tick(tick);
        }
        let shown = r.board.snapshot(&r.agent);
        assert!(reasons(&r).is_empty());
        assert_eq!(shown.len(), 2);
        assert_eq!(shown[0].status, ToolStatus::Completed as i32);
        assert!(shown[0].output.starts_with("baş") && shown[0].output.ends_with("son 🧪"));
        assert_eq!(shown[1].text, "after");
        let (page, more) = r.chats.page(&r.agent, shown[1].entry_id, 10, 100).unwrap();
        assert!(!more);
        assert_eq!(page.len(), 1);
        assert_eq!(page[0].entry_id, shown[0].entry_id);
        assert_eq!(page[0].output, shown[0].output);
    }

    #[test]
    fn line_limit_live_applies_even_when_the_extra_byte_arrives_with_newline() {
        let r = rig("live-limit");
        open(&r);
        let (_snapshot, _sub) = r.board.follow(&r.agent);
        let mut line = agent_text("over the limit");
        line.push_str(&" ".repeat(MAX_LINE + 1 - line.len()));
        append(&r, &format!("{line}\n{}\n", agent_text("after")));
        for tick in 1..=MAX_LINE as u64 / TICK_BYTES + 2 {
            r.chats.tick(tick);
        }
        assert_eq!(reasons(&r), ["too_long"]);
        assert_eq!(texts(&r).len(), 2);
        assert_eq!(texts(&r)[1].2, "after");
    }

    #[test]
    fn a_last_line_over_the_limit_is_skipped_up_to_its_line_break() {
        let r = rig("long");
        append(&r, &(person("one") + "\n"));
        append(&r, &"x".repeat(MAX_LINE + 1024));
        open(&r);
        assert_eq!(
            texts(&r),
            [
                (
                    ChatRole::User as i32,
                    ChatKind::Text as i32,
                    "one".to_string()
                ),
                (
                    ChatRole::Agent as i32,
                    ChatKind::Notice as i32,
                    UNAVAILABLE.to_string()
                ),
            ]
        );
        let (_s, sub) = r.board.follow(&r.agent);
        append(
            &r,
            &format!("{}\n{}\n", "x".repeat(10), agent_text("after")),
        );
        r.chats.tick(2);
        assert_eq!(texts(&r).len(), 3);
        assert_eq!(texts(&r)[2].2, "after");
        drop(sub);
    }

    /// ADR-0168 amendment (2026-12-11): a session file whose first lines give no piece (a line that is not JSON, a record the reader
    /// passes over), then a conversation. Its first piece is numbered from the file's start, the others by their places.
    fn headed() -> (String, Vec<String>) {
        let head = format!(
            "{}\n{}\n",
            "x".repeat(10),
            r#"{"type":"file-history-snapshot","messageId":"m"}"#
        );
        let body = vec![
            person("one"),
            agent_text("two"),
            call("c1"),
            result("c1", "out"),
            person("three"),
        ];
        (head, body)
    }

    /// Each entry's text (a call's id for a call) and id.
    fn ids(entries: &[ChatEntry]) -> Vec<(String, u64)> {
        let mut v: Vec<(String, u64)> = entries
            .iter()
            .map(|e| {
                let what = if e.call_id.is_empty() {
                    e.text.clone()
                } else {
                    e.call_id.clone()
                };
                (what, e.entry_id)
            })
            .collect();
        v.sort_by_key(|(_, id)| *id);
        v
    }

    #[test]
    fn the_first_piece_of_the_first_file_takes_its_start_alike_from_every_reader() {
        let (head, body) = headed();
        let lines = |from: usize, to: usize| {
            body[from..to]
                .iter()
                .map(|l| format!("{l}\n"))
                .collect::<String>()
        };
        let start = position(1, 0).unwrap();
        let one_at = head.len() as u64;
        let two_at = one_at + body[0].len() as u64 + 1;

        // A first look at the whole file.
        let whole = rig("first-whole");
        append(&whole, &(head.clone() + &lines(0, body.len())));
        open(&whole);
        let expected = ids(&whole.board.snapshot(&whole.agent));
        assert_eq!(
            expected,
            [
                ("one".to_owned(), start),
                ("two".to_owned(), position(1, two_at).unwrap()),
                (
                    "c1".to_owned(),
                    position(1, two_at + body[1].len() as u64 + 1).unwrap()
                ),
                (
                    "three".to_owned(),
                    position(
                        1,
                        one_at + body[..4].iter().map(|l| l.len() as u64 + 1).sum::<u64>()
                    )
                    .unwrap()
                ),
            ]
        );
        assert!(
            position(1, one_at).unwrap() > start,
            "the first piece is not at the file's start"
        );

        // A first look before any piece, then the ticks.
        let ticks = rig("first-ticks");
        append(&ticks, &head);
        open(&ticks);
        assert!(ticks.board.snapshot(&ticks.agent).is_empty());
        let (_s, sub) = ticks.board.follow(&ticks.agent);
        append(&ticks, &lines(0, 2));
        ticks.chats.tick(2);
        append(&ticks, &lines(2, body.len()));
        ticks.chats.tick(3);
        assert_eq!(ids(&ticks.board.snapshot(&ticks.agent)), expected);
        drop(sub);

        // A node that restarts in the middle of the file: a first look at its first half, then the ticks.
        let half = rig("first-half");
        append(&half, &(head.clone() + &lines(0, 3)));
        open(&half);
        let (_s, sub) = half.board.follow(&half.agent);
        append(&half, &lines(3, body.len()));
        half.chats.tick(2);
        assert_eq!(ids(&half.board.snapshot(&half.agent)), expected);
        drop(sub);

        // A page: the ring holds only later pieces, and the page reads back to the file's start.
        let paged = rig("first-page");
        let mut later = String::new();
        for i in 0..MAX_ENTRIES {
            later.push_str(&person(&format!("q{i}")));
            later.push('\n');
        }
        append(&paged, &(head.clone() + &lines(0, body.len()) + &later));
        open(&paged);
        let ring = paged.board.snapshot(&paged.agent);
        assert_eq!(ring[0].text, "q0");
        assert_eq!(ids(&all_pages(&paged, ring[0].entry_id)), expected);
        // Read whole from where reading stands, and by a page that begins inside the conversation.
        let all = ids(&all_pages(&paged, 0));
        assert_eq!(all[..expected.len()], expected[..]);
        assert_eq!(ids(&all_pages(&paged, expected[2].1)), expected[..2]);
        // A window that asks for what is before the start gets nothing.
        assert_eq!(
            paged.chats.page(&paged.agent, start, 200, 9).unwrap(),
            (Vec::new(), false)
        );
    }

    /// The rule reads only the file's first [`STEP`]: a first piece whose line starts after it keeps its place, from every reader.
    #[test]
    fn a_first_piece_that_starts_after_the_first_step_keeps_its_place() {
        let r = rig("first-far");
        let pad = format!("{}\n", "x".repeat(STEP as usize));
        append(&r, &(pad.clone() + &person("one") + "\n"));
        open(&r);
        let at = position(1, pad.len() as u64).unwrap();
        assert_eq!(ids(&r.board.snapshot(&r.agent)), [("one".to_owned(), at)]);
        let (page, more) = r.chats.page(&r.agent, 0, 200, 9).unwrap();
        assert_eq!((ids(&page), more), (vec![("one".to_owned(), at)], false));
    }

    /// Every older page from `before` until none remain, newest first.
    fn all_pages(r: &Rig, before: u64) -> Vec<ChatEntry> {
        all_pages_within(r, before, REACH)
    }

    fn all_pages_within(r: &Rig, mut before: u64, reach: u64) -> Vec<ChatEntry> {
        let mut all = Vec::new();
        loop {
            let (page, more) = r
                .chats
                .page_within(&r.agent, before, 200, 9, reach)
                .unwrap();
            assert!(page.len() <= 200);
            assert!(!more || !page.is_empty(), "asked for again for ever");
            assert!(page.iter().all(|e| before == 0 || e.entry_id < before));
            assert!(
                page.windows(2).all(|w| w[0].entry_id > w[1].entry_id),
                "newest first"
            );
            if let Some(last) = page.last() {
                before = last.entry_id;
            }
            let done = !more || page.is_empty();
            all.extend(page);
            if done {
                return all;
            }
        }
    }

    #[test]
    fn older_pages_are_read_back_from_the_file_until_its_start() {
        let r = rig("pages");
        let mut all = String::new();
        for i in 0..(MAX_ENTRIES + 450) {
            all.push_str(&person(&format!("q{i}")));
            all.push('\n');
        }
        append(&r, &all);
        open(&r);
        let ring = r.board.snapshot(&r.agent);
        assert_eq!(ring.len(), MAX_ENTRIES);
        let older = all_pages(&r, ring[0].entry_id);
        assert_eq!(older.len(), 450);
        assert_eq!(older[0].text, "q449");
        assert_eq!(older[449].text, "q0");
        assert_eq!(older[449].entry_id, position(1, 0).unwrap());
        // From 0: from where reading stands, the whole file.
        assert_eq!(all_pages(&r, 0).len(), MAX_ENTRIES + 450);
    }

    /// A window can send any `before`: one past the end of a file reads up to its end, and one naming no file of the run (an ordinal
    /// past them, ordinal 0, the highest id) is an empty page that says nothing more; never a panic or a read past the end.
    #[test]
    fn a_before_past_a_files_end_or_naming_no_file_gives_a_clamped_or_empty_page() {
        use agora_adapters::transcript::{MAX_OFFSET, MAX_ORDINAL};
        let r = rig("page-edges");
        append(&r, &(person("one") + "\n" + &person("two") + "\n"));
        open(&r);
        let len = std::fs::metadata(&r.file).unwrap().len();
        let texts = |before: u64| {
            let (page, more) = r.chats.page(&r.agent, before, 200, 9).unwrap();
            (
                page.iter().map(|e| e.text.clone()).collect::<Vec<_>>(),
                more,
            )
        };
        let whole = (vec!["two".to_owned(), "one".to_owned()], false);
        for before in [
            position(1, len).unwrap(),
            position(1, len + 5).unwrap(),
            position(1, MAX_OFFSET).unwrap(),
        ] {
            assert_eq!(texts(before), whole, "{before:#x}");
        }
        for before in [
            position(2, 0).unwrap(),
            position(MAX_ORDINAL, MAX_OFFSET).unwrap(),
            1,
            u64::MAX,
        ] {
            assert_eq!(texts(before), (Vec::new(), false), "{before:#x}");
        }
    }

    #[test]
    fn a_page_holds_the_earlier_pieces_of_the_line_it_begins_in_and_reads_on_into_an_earlier_file()
    {
        let r = rig("inline");
        append(&r, &(person("first file") + "\n"));
        let next = r.dir.join("next.jsonl");
        let two = r#"{"type":"assistant","userType":"external","message":{"role":"assistant","content":[{"type":"text","text":"a"},{"type":"text","text":"b"}]}}"#;
        std::fs::write(&next, format!("{}\n{two}\n", person("second file"))).unwrap();
        // The tool begins its second file while followed: it is read from its end, after the first.
        open(&r);
        let (_s, sub) = r.board.follow(&r.agent);
        r.files.set(HashMap::from([(
            r.agent.clone(),
            vec![r.file.clone(), next],
        )]));
        r.chats.tick(2);
        drop(sub);
        let ring = r.board.snapshot(&r.agent);
        assert_eq!(
            ring.iter().map(|e| e.text.as_str()).collect::<Vec<_>>(),
            ["first file", "second file", "a", "b"]
        );
        // Before "b" (the line's second piece): "a" of the same line, then the earlier line, then the earlier file.
        let older = all_pages(&r, ring[3].entry_id);
        assert_eq!(
            older.iter().map(|e| e.text.as_str()).collect::<Vec<_>>(),
            ["a", "second file", "first file"]
        );
        assert_eq!(older[2].entry_id, position(1, 0).unwrap());
    }

    /// t-12392: Claude Code 2.1.352 moves a running conversation into a new file at a login change: the new file begins with copies
    /// of the earlier file's lines (each marked `forkedFrom`), then the turns after the move. Both files are the run's, so a copy is
    /// never a piece: the Chat view shows the turns after the move, and its older pages each earlier turn once, from the first file.
    #[test]
    fn a_conversation_moved_into_a_new_file_shows_each_turn_once() {
        let r = rig("moved");
        append(
            &r,
            &(person("before the move") + "\n" + &agent_text("old answer") + "\n"),
        );
        let moved = r.dir.join("moved.jsonl");
        let launch = r.file.file_stem().unwrap().to_string_lossy().into_owned();
        std::fs::write(
            &moved,
            format!(
                "{}\n{}\n{}\n{}\n",
                copy_of(&person("before the move"), &launch),
                copy_of(&agent_text("old answer"), &launch),
                person("after the move"),
                agent_text("new answer")
            ),
        )
        .unwrap();
        open(&r);
        let (_s, sub) = r.board.follow(&r.agent);
        r.files.set(HashMap::from([(
            r.agent.clone(),
            vec![r.file.clone(), moved],
        )]));
        r.chats.tick(2);
        drop(sub);
        let ring = r.board.snapshot(&r.agent);
        assert_eq!(
            ring.iter().map(|e| e.text.as_str()).collect::<Vec<_>>(),
            [
                "before the move",
                "old answer",
                "after the move",
                "new answer"
            ]
        );
        let older = all_pages(&r, ring[3].entry_id);
        assert_eq!(
            older.iter().map(|e| e.text.as_str()).collect::<Vec<_>>(),
            ["after the move", "old answer", "before the move"]
        );
        // A copy of a session the run does not read (a conversation it was resumed from) is still shown.
        let r2 = rig("moved-other");
        append(
            &r2,
            &(copy_of(&person("from elsewhere"), "another-session")
                + "\n"
                + &person("mine")
                + "\n"),
        );
        open(&r2);
        assert_eq!(
            r2.board
                .snapshot(&r2.agent)
                .iter()
                .map(|e| e.text.as_str())
                .collect::<Vec<_>>(),
            ["from elsewhere", "mine"]
        );
    }

    /// t-12392: Claude Code cleans up the earlier session file; the turns copied into the moved file still show, as its own.
    #[test]
    fn a_moved_conversation_shows_its_copies_when_the_earlier_file_is_gone() {
        let r = rig("moved-gone");
        let launch = r.file.file_stem().unwrap().to_string_lossy().into_owned();
        append(
            &r,
            &(person("before the move") + "\n" + &agent_text("old answer") + "\n"),
        );
        let moved = r.dir.join("z-moved.jsonl");
        std::fs::write(
            &moved,
            format!(
                "{}\n{}\n{}\n{}\n",
                copy_of(&person("before the move"), &launch),
                copy_of(&agent_text("old answer"), &launch),
                person("after the move"),
                agent_text("new answer")
            ),
        )
        .unwrap();
        // The earlier file is gone, but the run's bound files still name it.
        std::fs::remove_file(&r.file).unwrap();
        r.files.set(HashMap::from([(
            r.agent.clone(),
            vec![r.file.clone(), moved],
        )]));
        open(&r);
        let ring = r.board.snapshot(&r.agent);
        let shown: Vec<&str> = ring
            .iter()
            .filter(|e| e.kind != ChatKind::Notice as i32)
            .map(|e| e.text.as_str())
            .collect();
        assert_eq!(
            shown,
            [
                "before the move",
                "old answer",
                "after the move",
                "new answer"
            ]
        );
        let all = all_pages(&r, 0);
        let pages: Vec<&str> = all
            .iter()
            .filter(|e| e.kind != ChatKind::Notice as i32)
            .map(|e| e.text.as_str())
            .rev()
            .collect();
        assert_eq!(
            pages,
            [
                "before the move",
                "old answer",
                "after the move",
                "new answer"
            ]
        );
    }

    /// t-12392: a view opened only after the move shows the earlier file's turns and its plan once each, and the task list goes on from
    /// the earlier file: a change after the move still finds the tasks made before it.
    #[test]
    fn a_view_opened_after_the_move_keeps_the_plan() {
        let r = rig("moved-plan");
        let launch = r.file.file_stem().unwrap().to_string_lossy().into_owned();
        let mut before = vec![person("before the move")];
        before.extend(task_made(1, "Read the parser"));
        before.extend(task_made(2, "Ship it"));
        append(&r, &(before.join("\n") + "\n"));
        let mut after: Vec<String> = before.iter().map(|l| copy_of(l, &launch)).collect();
        after.push(task_update("u1", "1", r#","status":"completed""#));
        // Its name sorts after the first file's, for a disk that gives both the same time.
        let moved = r.dir.join("z-moved.jsonl");
        std::fs::write(&moved, after.join("\n") + "\n").unwrap();
        r.files.set(HashMap::from([(
            r.agent.clone(),
            vec![r.file.clone(), moved],
        )]));
        open(&r);
        let step = |t: &str, s: ToolStatus| (t.to_string(), s as i32);
        assert_eq!(
            plans_of(&r),
            [
                vec![step("Read the parser", ToolStatus::Pending)],
                vec![
                    step("Read the parser", ToolStatus::Pending),
                    step("Ship it", ToolStatus::Pending)
                ],
                vec![
                    step("Read the parser", ToolStatus::Completed),
                    step("Ship it", ToolStatus::Pending)
                ],
            ]
        );
        let said = |e: &ChatEntry| e.text == "before the move";
        assert_eq!(
            r.board
                .snapshot(&r.agent)
                .iter()
                .filter(|e| said(e))
                .count(),
            1
        );
    }

    /// t-12392: a conversation moved twice: the third file begins with copies from both earlier ones, and each turn is still shown once.
    #[test]
    fn a_conversation_moved_twice_shows_each_turn_once() {
        let r = rig("moved-twice");
        let launch = r.file.file_stem().unwrap().to_string_lossy().into_owned();
        let one = person("one");
        let two = person("two");
        append(&r, &format!("{one}\n"));
        // Names in the order of the moves, for a disk that gives the files the same time.
        let second = r.dir.join("y-moved.jsonl");
        let third = r.dir.join("z-moved.jsonl");
        std::fs::write(&second, format!("{}\n{two}\n", copy_of(&one, &launch))).unwrap();
        std::fs::write(
            &third,
            format!(
                "{}\n{}\n{}\n",
                copy_of(&one, &launch),
                copy_of(&two, "y-moved"),
                person("three")
            ),
        )
        .unwrap();
        r.files.set(HashMap::from([(
            r.agent.clone(),
            vec![r.file.clone(), second, third],
        )]));
        open(&r);
        let ring = r.board.snapshot(&r.agent);
        let texts = |e: &[ChatEntry]| e.iter().map(|e| e.text.clone()).collect::<Vec<_>>();
        assert_eq!(texts(&ring), ["one", "two", "three"]);
        assert_eq!(texts(&all_pages(&r, 0)), ["three", "two", "one"]);
    }

    /// t-13531: moved twice, and the first file deleted: its turns are in both later files, and shown once, from the earlier of the two.
    #[test]
    fn a_conversation_moved_twice_shows_each_turn_once_when_its_first_file_is_gone() {
        let r = rig("moved-twice-gone");
        let launch = r.file.file_stem().unwrap().to_string_lossy().into_owned();
        let (one, two) = (person("one"), person("two"));
        let second = r.dir.join("y-moved.jsonl");
        let third = r.dir.join("z-moved.jsonl");
        std::fs::write(&second, format!("{}\n{two}\n", copy_of(&one, &launch))).unwrap();
        std::fs::write(
            &third,
            format!(
                "{}\n{}\n{}\n",
                copy_of(&one, &launch),
                copy_of(&two, "y-moved"),
                person("three")
            ),
        )
        .unwrap();
        r.files.set(HashMap::from([(
            r.agent.clone(),
            vec![r.file.clone(), second, third],
        )]));
        std::fs::remove_file(&r.file).unwrap();
        open(&r);
        let texts = |e: &[ChatEntry]| {
            e.iter()
                .filter(|e| e.kind != ChatKind::Notice as i32)
                .map(|e| e.text.clone())
                .collect::<Vec<_>>()
        };
        assert_eq!(texts(&r.board.snapshot(&r.agent)), ["one", "two", "three"]);
        assert_eq!(texts(&all_pages(&r, 0)), ["three", "two", "one"]);
    }

    /// t-13531: the first file's turns were shown, then it was deleted, then the conversation moved: the copies are not shown again.
    #[test]
    fn a_file_deleted_after_its_turns_were_shown_does_not_show_them_twice() {
        let r = rig("moved-shown-gone");
        let launch = r.file.file_stem().unwrap().to_string_lossy().into_owned();
        append(&r, &(person("one") + "\n"));
        open(&r);
        let _follow = r.board.follow(&r.agent);
        r.chats.tick(10);
        let moved = r.dir.join("z-moved.jsonl");
        std::fs::write(
            &moved,
            format!("{}\n{}\n", copy_of(&person("one"), &launch), person("two")),
        )
        .unwrap();
        std::fs::remove_file(&r.file).unwrap();
        r.files.set(HashMap::from([(
            r.agent.clone(),
            vec![r.file.clone(), moved],
        )]));
        r.chats.tick(20);
        r.chats.tick(30);
        let shown: Vec<String> = r
            .board
            .snapshot(&r.agent)
            .iter()
            .filter(|e| e.kind != ChatKind::Notice as i32)
            .map(|e| e.text.clone())
            .collect();
        assert_eq!(shown, ["one", "two"]);
    }

    /// `line` with a record id of its own, as Claude Code writes them.
    fn with_uuid(line: &str, n: usize) -> String {
        let mut v: serde_json::Value = serde_json::from_str(line).unwrap();
        v["uuid"] = serde_json::json!(format!("uuid-{n}"));
        v.to_string()
    }

    /// A conversation of `n` messages whose ring was filled, which then moved into a new file that begins with copies, while the first
    /// file was deleted. `paged`: how many pages were read before that. Gives what a window holds (the ring, then those pages).
    fn moved_and_deleted(r: &Rig, n: usize, paged: usize) -> Vec<ChatEntry> {
        moved_and_deleted_with(r, n, paged, |i| "x".repeat(i * 7 % 90))
    }

    /// [`moved_and_deleted`] with the rest of each message's text from `rest`.
    fn moved_and_deleted_with(
        r: &Rig,
        n: usize,
        paged: usize,
        rest: impl Fn(usize) -> String,
    ) -> Vec<ChatEntry> {
        let launch = r.file.file_stem().unwrap().to_string_lossy().into_owned();
        let lines: Vec<String> = (0..n)
            .map(|i| {
                let text = format!("m{i} {}", rest(i));
                with_uuid(&person(&text), i)
            })
            .collect();
        append(r, &(lines.join("\n") + "\n"));
        open(r);
        std::mem::forget(r.board.follow(&r.agent));
        r.chats.tick(10);
        let mut held = r.board.snapshot(&r.agent);
        held.reverse();
        for _ in 0..paged {
            let before = held.last().unwrap().entry_id;
            held.extend(r.chats.page(&r.agent, before, 40, 9).unwrap().0);
        }
        let moved = r.dir.join("z-moved.jsonl");
        let copies: Vec<String> = lines
            .iter()
            .enumerate()
            .map(|(i, l)| {
                let mut v: serde_json::Value = serde_json::from_str(l).unwrap();
                v["forkedFrom"] =
                    serde_json::json!({"sessionId": launch, "messageUuid": format!("uuid-{i}")});
                v["uuid"] = serde_json::json!(format!("copy-{i}"));
                v.to_string()
            })
            .collect();
        std::fs::write(
            &moved,
            copies.join("\n") + "\n" + &person("after the move") + "\n",
        )
        .unwrap();
        std::fs::remove_file(&r.file).unwrap();
        r.files.set(HashMap::from([(
            r.agent.clone(),
            vec![r.file.clone(), moved],
        )]));
        r.chats.tick(20);
        r.chats.tick(30);
        held
    }

    /// A page that spent part of its reach on the newer file before it came to the copies leaves none out: the next page goes on. Copies
    /// longer than a whole page's reach end the history where the window stands, with no gap.
    #[test]
    fn copies_longer_than_a_pages_reach_leave_no_gap() {
        let r = rig("moved-reach");
        let n = MAX_ENTRIES + 500;
        let held = moved_and_deleted(&r, n, 0);
        let size = std::fs::metadata(r.dir.join("z-moved.jsonl"))
            .unwrap()
            .len();
        let before = held.last().unwrap().entry_id;
        for reach in [size + 1, size + size / 3, 2 * size - 1, 2 * size] {
            let all = all_pages_within(&r, 0, reach);
            assert_eq!(numbers(&all), (0..n).rev().collect::<Vec<_>>(), "{reach}");
        }
        let (page, more) = r.chats.page_within(&r.agent, 0, 200, 9, size + 1).unwrap();
        assert_eq!(
            (page.len(), more),
            (1, true),
            "the newer file's own turn first"
        );
        for reach in [size / 2, size - 1] {
            let page = r.chats.page_within(&r.agent, before, 200, 9, reach);
            assert_eq!(page.unwrap(), (Vec::new(), false), "{reach}");
        }
    }

    /// A line of the file is held only up to the longest line read.
    #[test]
    fn a_copys_line_over_the_limit_is_not_held() {
        let mut file = vec![b'x'; MAX_LINE + 2];
        file.extend_from_slice(b"\nnext\nopen");
        let mut reader = std::io::BufReader::new(file.as_slice());
        let mut line = Vec::new();
        let long = bounded_line(&mut reader, &mut line).unwrap();
        assert_eq!(long, (MAX_LINE as u64 + 3, true));
        assert_eq!((line.len(), line.capacity()), (0, 0));
        assert_eq!(bounded_line(&mut reader, &mut line).unwrap(), (5, true));
        assert_eq!(line, b"next\n");
        assert_eq!(bounded_line(&mut reader, &mut line).unwrap(), (4, false));
    }

    /// Past the limit the places in the middle of the longest file go; both ends, where windows ask from, and the other file stay.
    #[test]
    fn places_are_thinned_in_the_middle() {
        let at = |ordinal, i: u64| position(ordinal, i * 100).unwrap();
        let mut places: BTreeMap<u64, u64> = (0..100).map(|i| (at(1, i), i)).collect();
        places.extend((0..5).map(|i| (at(2, i), i)));
        thin(&mut places, 64);
        assert!(places.len() <= 64);
        for i in (0..20).chain(80..100) {
            assert!(places.contains_key(&at(1, i)), "{i}");
        }
        assert_eq!(places.range(at(2, 0)..).count(), 5);
        let read = vec![(10, 1), (20, 2), (30, 3)];
        assert_eq!(from_line_of(read, 22), [(20, 2), (30, 3)]);
    }

    /// The ids of a deleted file's lines: a known one keeps its own, the others get places between, in order; one that would go
    /// backwards is not believed; with none known there are no ids.
    #[test]
    fn copies_are_numbered_between_the_records_that_were_read() {
        let line = |at: u64, id: Option<u64>| (at, 10, id);
        assert_eq!(numbered(1000, &[]), None);
        assert_eq!(numbered(1000, &[line(0, None), line(50, None)]), None);
        assert_eq!(
            numbered(
                1000,
                &[
                    line(0, None),
                    line(100, None),
                    line(200, Some(1100)),
                    line(300, Some(900)),
                    line(400, Some(1300)),
                    line(450, None),
                ]
            ),
            Some(vec![1000, 1050, 1100, 1200, 1300, 1350])
        );
        // One record met twice, and more lines than places between two known ones: still no id twice.
        assert_eq!(
            numbered(
                0,
                &[
                    line(0, Some(0)),
                    line(10, Some(0)),
                    line(20, None),
                    line(30, Some(3))
                ]
            ),
            Some(vec![0, 1, 2, 3])
        );
    }

    /// The numbers of the messages of [`moved_and_deleted`].
    fn numbers(e: &[ChatEntry]) -> Vec<usize> {
        e.iter()
            .filter_map(|e| e.text.strip_prefix('m')?.split(' ').next()?.parse().ok())
            .collect()
    }

    /// t-13531: the ring had the first file's last turns when that file was deleted: the turns before them are read from the newer
    /// file's copies, each once, in order and below the ids a window has, also when it had read some pages already.
    #[test]
    fn older_pages_go_on_in_the_copies_when_the_earlier_file_is_gone() {
        for paged in [0, 1, 3] {
            let r = rig(&format!("moved-paged-gone-{paged}"));
            let n = MAX_ENTRIES + 500;
            let mut held = moved_and_deleted(&r, n, paged);
            assert_eq!(held.len(), MAX_ENTRIES + paged * 40);
            held.extend(all_pages(&r, held.last().unwrap().entry_id));
            assert!(held.windows(2).all(|w| w[0].entry_id > w[1].entry_id));
            assert_eq!(numbers(&held), (0..n).rev().collect::<Vec<_>>(), "{paged}");
        }
    }

    /// The same for a window that reads from where reading stands now: every turn once, and those it had keep their ids.
    #[test]
    fn a_page_from_the_newer_file_gives_the_copies_the_ids_they_had() {
        let r = rig("moved-page-ids");
        let n = MAX_ENTRIES + 100;
        let held = moved_and_deleted(&r, n, 0);
        let all = all_pages(&r, 0);
        assert_eq!(numbers(&all), (0..n).rev().collect::<Vec<_>>());
        for e in &held {
            let again = all.iter().find(|a| a.text == e.text).unwrap();
            assert_eq!(again.entry_id, e.entry_id, "{}", e.text);
        }
    }

    /// t-13531: only a deleted file gives its turns away. One that cannot be read for another reason (here a link in its place) keeps
    /// them: it may be readable again at the next look.
    #[test]
    #[cfg(unix)]
    fn a_file_that_only_cannot_be_read_now_keeps_its_turns() {
        let r = rig("moved-unreadable");
        let launch = r.file.file_stem().unwrap().to_string_lossy().into_owned();
        let moved = r.dir.join("z-moved.jsonl");
        std::fs::write(
            &moved,
            format!("{}\n{}\n", copy_of(&person("one"), &launch), person("two")),
        )
        .unwrap();
        std::fs::remove_file(&r.file).unwrap();
        std::os::unix::fs::symlink(&moved, &r.file).unwrap();
        r.files.set(HashMap::from([(
            r.agent.clone(),
            vec![r.file.clone(), moved],
        )]));
        open(&r);
        let shown: Vec<String> = r
            .board
            .snapshot(&r.agent)
            .iter()
            .filter(|e| e.kind != ChatKind::Notice as i32)
            .map(|e| e.text.clone())
            .collect();
        assert_eq!(shown, ["two"]);
    }

    /// t-12392: more copies than one page may read ([`REACH`]) do not look like the start of the conversation: the page goes on in the
    /// earlier file, whose turns are still reached.
    #[test]
    fn a_long_run_of_copies_does_not_end_the_history() {
        let r = rig("moved-long");
        let launch = r.file.file_stem().unwrap().to_string_lossy().into_owned();
        append(&r, &(person("the very first") + "\n"));
        // Its name sorts after the first file's, for a disk that gives both the same time.
        let moved = r.dir.join("z-moved.jsonl");
        let line = copy_of(&agent_text(&"c".repeat(1024 * 1024)), &launch) + "\n";
        let mut out = std::io::BufWriter::new(std::fs::File::create(&moved).unwrap());
        for _ in 0..=(REACH / line.len() as u64) {
            out.write_all(line.as_bytes()).unwrap();
        }
        out.write_all((person("after the move") + "\n").as_bytes())
            .unwrap();
        out.into_inner().unwrap();
        assert!(std::fs::metadata(&moved).unwrap().len() > REACH);
        r.files.set(HashMap::from([(
            r.agent.clone(),
            vec![r.file.clone(), moved],
        )]));
        open(&r);
        assert_eq!(
            all_pages(&r, 0)
                .iter()
                .map(|e| e.text.as_str())
                .collect::<Vec<_>>(),
            ["after the move", "the very first"]
        );
    }

    #[test]
    fn a_page_joins_a_result_to_its_call_redacts_and_ends_where_the_file_went() {
        let r = rig("page-tool");
        let mut all = String::new();
        all.push_str(&(call("toolu_9") + "\n"));
        all.push_str(&(result("toolu_9", &format!("key {SECRET}")) + "\n"));
        for i in 0..MAX_ENTRIES {
            all.push_str(&(person(&format!("q{i}")) + "\n"));
        }
        append(&r, &all);
        open(&r);
        let ring = r.board.snapshot(&r.agent);
        let (page, more) = r.chats.page(&r.agent, ring[0].entry_id, 200, 9).unwrap();
        assert!(!more);
        assert_eq!(page.len(), 1, "{page:?}");
        assert_eq!(page[0].status, ToolStatus::Completed as i32);
        assert!(!page[0].output.contains(SECRET), "{}", page[0].output);
        std::fs::remove_file(&r.file).unwrap();
        assert_eq!(
            r.chats.page(&r.agent, ring[0].entry_id, 200, 9).unwrap(),
            (Vec::new(), false)
        );
        // An agent nobody opened has no pages.
        assert_eq!(
            r.chats
                .page(&AgentId::new("agent-other"), 0, 200, 9)
                .unwrap(),
            (Vec::new(), false)
        );
    }

    #[test]
    fn a_first_look_reads_back_in_steps_and_keeps_the_newest_ring() {
        let r = rig("steps");
        // More lines than the ring keeps, over more than one step back.
        let filler = "x".repeat(64 * 1024);
        let mut all = String::new();
        for i in 0..(MAX_ENTRIES + 50) {
            all.push_str(&agent_text(&format!("{i} {filler}")));
            all.push('\n');
        }
        append(&r, &all);
        assert!(all.len() as u64 > STEP);
        open(&r);
        let shown = r.board.snapshot(&r.agent);
        let last = format!("{} ", MAX_ENTRIES + 49);
        assert!(shown.last().unwrap().text.starts_with(&last));
        // The ids increase.
        assert!(shown.windows(2).all(|w| w[0].entry_id < w[1].entry_id));
    }
}
