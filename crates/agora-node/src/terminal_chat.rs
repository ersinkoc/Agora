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
//! at or below the last id kept is not kept again, so a second look never shows a line twice.
//!
//! **Not available.** A file that is gone, cannot be read, or holds a line too long to read gives one notice in the conversation,
//! `agent.transcript_unavailable` with its `reason`; the terminal is unaffected. An agent whose run has no bound file yet (it has
//! just started) has an empty conversation until the usage reader binds one.

use std::collections::HashMap;
use std::io::{Read, Seek, SeekFrom};
use std::path::PathBuf;
use std::sync::{Arc, Mutex, Weak};
use std::time::Duration;

use agora_adapters::host::ChatItem;
use agora_adapters::manifest::ReplySpec;
use agora_adapters::transcript::{position, read_line, Format, Piece, Said};
use agora_core::AgentId;

use crate::chat::{ChatBoard, MAX_ENTRIES};
use crate::last_reply::ReplyFiles;

/// How often the files of watched agents are looked at (ADR-0168 decision 6).
pub const TICK: Duration = Duration::from_millis(250);
/// The most bytes of one agent's file read in a tick: 4 MiB a second.
pub const TICK_BYTES: u64 = 1024 * 1024;
/// One step of the first look back, and the gap after which a returning follower gets a first look instead of the bytes between.
pub const STEP: u64 = 8 * 1024 * 1024;
/// The furthest back from the end a first look reads.
pub const REACH: u64 = 64 * 1024 * 1024;
/// The longest line read; a longer one is skipped (with a notice).
pub const MAX_LINE: usize = 16 * 1024 * 1024;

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
    /// The notice given for the file read now, so it is given once.
    noticed: bool,
    /// When a subscription last opened it: a reading is not forgotten for [`FORGET_AFTER_MS`] after that, so a subscription between
    /// its first look and its follow (or an agent whose run binds its first file only later) keeps it.
    opened_ms: u64,
}

/// How long after a subscription opened it an agent's reading is kept while nobody follows it and its run binds no file.
const FORGET_AFTER_MS: u64 = 10_000;

impl TerminalChats {
    pub fn new(board: Arc<ChatBoard>, files: Arc<ReplyFiles>) -> Arc<Self> {
        Arc::new(Self {
            board,
            files,
            agents: Mutex::new(HashMap::new()),
        })
    }

    /// Ticks every [`TICK`] on a thread of its own while the node holds these chats.
    pub fn spawn_ticker(this: &Arc<Self>) {
        let weak: Weak<Self> = Arc::downgrade(this);
        let _ = std::thread::Builder::new()
            .name("agora-terminal-chat".into())
            .spawn(move || loop {
                std::thread::sleep(TICK);
                let Some(chats) = weak.upgrade() else {
                    return;
                };
                chats.tick(crate::grants::now_ms());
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
                        noticed: false,
                        opened_ms: now_ms,
                    }))
                }),
        );
        let mut f = follow.lock().unwrap_or_else(|e| e.into_inner());
        f.opened_ms = now_ms;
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

    /// Reads what was appended to each watched agent's file since the last tick, and forgets the agents that ended.
    pub fn tick(&self, now_ms: u64) {
        let agents: Vec<(AgentId, Arc<Mutex<Follow>>)> = {
            let mut g = self.agents.lock().unwrap_or_else(|e| e.into_inner());
            // An agent whose run binds no file any more ended (the supervision thread keeps the files of live agents only), and
            // nobody follows it: its reading goes, unless a subscription opened it a moment ago.
            g.retain(|a, f| {
                let opened = f.lock().unwrap_or_else(|e| e.into_inner()).opened_ms;
                !self.files.of(a).is_empty()
                    || self.board.followed(a)
                    || now_ms.saturating_sub(opened) < FORGET_AFTER_MS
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
        // Where the file's complete lines end (after its last line break): a last line with no line break yet is read by the ticks.
        // Found by the newest step.
        let mut complete_end: Option<u64> = None;
        // The file's last line is longer than a step and not ended yet: the ticks skip it up to its line break.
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
            buf.extend_from_slice(&tail);
            if complete_end.is_none() {
                complete_end = Some(match buf.iter().rposition(|&b| b == b'\n') {
                    Some(n) => start + n as u64 + 1,
                    // No line break in the newest step: the file is one line not ended yet (read by the ticks), or its last line is
                    // longer than a step (skipped).
                    None if start == 0 => 0,
                    None => {
                        too_long = true;
                        skip_last = true;
                        len
                    }
                });
            }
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
            let mut at = first;
            while let Some(n) = buf[at..].iter().position(|&b| b == b'\n') {
                let line = &buf[at..at + n];
                if line.len() <= MAX_LINE {
                    pieces.extend(self.read(f, ordinal, start + at as u64, line));
                } else {
                    too_long = true;
                }
                at += n + 1;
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
        let keep_from = found.saturating_sub(MAX_ENTRIES);
        let mut skipped = 0usize;
        for piece in steps.into_iter().rev().flatten() {
            if skipped < keep_from {
                skipped += 1;
                continue;
            }
            self.keep(agent, f, &piece, now_ms);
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
        let mut file = match open_bound(&f.known[i], &f.glob) {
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
        let mut at = 0usize;
        while let Some(n) = buf[at..].iter().position(|&b| b == b'\n') {
            let line_start = f.offset;
            let line = &buf[at..at + n];
            f.offset += (n + 1) as u64;
            at += n + 1;
            if std::mem::take(&mut f.skipping) {
                continue;
            }
            for piece in self.read(f, ordinal, line_start, line) {
                self.keep(agent, f, &piece, now_ms);
            }
        }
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

    /// The pieces of one line that starts at `offset` in the file `ordinal`.
    fn read(&self, f: &Follow, ordinal: u64, offset: u64, line: &[u8]) -> Vec<Piece> {
        let (Some(id), Ok(text)) = (position(ordinal, offset), std::str::from_utf8(line)) else {
            return Vec::new();
        };
        read_line(f.format, text.trim_end_matches('\r'), id, &f.spec)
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

    fn reasons(r: &Rig) -> Vec<String> {
        r.board
            .snapshot(&r.agent)
            .into_iter()
            .filter(|e| e.kind == ChatKind::Notice as i32)
            .filter_map(|e| e.params.get("reason").cloned())
            .collect()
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
    fn a_last_line_longer_than_a_step_is_skipped_up_to_its_line_break() {
        let r = rig("long");
        append(&r, &(person("one") + "\n"));
        append(&r, &"x".repeat(STEP as usize + 1024));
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
