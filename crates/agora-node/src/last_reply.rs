//! ADR-0150: Copy last reply. The supervision thread keeps, for each live agent, the session files its usage reader bound to the run
//! ([`crate::usage_files::UsageWatcher::reply_files`]); a window's `AgentLastReply` reads the newest of them here, on the command's own
//! thread, never on the supervision thread, through no link. The reply is read from the start of the person's last turn: found within
//! the last [`MAX_TAIL`] at once, or by looking further back a step of that size at a time, at most [`MAX_SCAN`] from the end (a long
//! autonomous turn of a tool that keeps large tool output in its file can be tens of MiB).

use std::collections::HashMap;
use std::io::{BufRead, BufReader, Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};

use agora_adapters::manifest::ReplySpec;
use agora_adapters::reply::{last_reply_in_tail, starts_turn, Reply, ReplyState};
use agora_core::AgentId;

/// One step of the look back for the person's last turn, and all a file shorter than this is read at once.
pub const MAX_TAIL: u64 = 8 * 1024 * 1024;

/// The furthest from the end a session file is searched for the person's last turn. A turn that began further back has no reply to
/// copy (`agent.no_reply`), never the agent's text without its start.
pub const MAX_SCAN: u64 = 64 * 1024 * 1024;

/// The longest line the look back keeps while it is cut by a step: a longer one ends the search with no reply, so memory stays
/// bounded by two steps and this.
const MAX_SCAN_LINE: usize = 16 * 1024 * 1024;

/// Each live agent's own session files, as the supervision thread last saw them.
#[derive(Default)]
pub struct ReplyFiles(std::sync::Mutex<HashMap<AgentId, Vec<PathBuf>>>);

impl ReplyFiles {
    /// Replaces what is known (called by the supervision thread after each usage step, only when it changed).
    pub fn set(&self, files: HashMap<AgentId, Vec<PathBuf>>) {
        *self.0.lock().unwrap_or_else(|e| e.into_inner()) = files;
    }

    pub fn of(&self, agent: &AgentId) -> Vec<PathBuf> {
        self.0
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .get(agent)
            .cloned()
            .unwrap_or_default()
    }
}

/// Where the reply in a file of `len` bytes is read from.
#[derive(Debug, PartialEq, Eq)]
enum Start {
    /// From this offset, the start of a line: the person's last turn, or the file's start when no turn is in it.
    At(u64),
    /// The person's last turn began more than the scan's reach back (or on a line too long to judge): no reply.
    TooFar,
}

/// The offset of the last line in `f` (of `len` bytes) that starts a person's turn, looking back `step` bytes at a time and at most
/// `reach` from the end. A line cut by a step is kept until the step before it completes it; the file's own first line is whole.
fn turn_start(
    f: &mut std::fs::File,
    len: u64,
    spec: &ReplySpec,
    step: u64,
    reach: u64,
) -> Option<Start> {
    if len <= step {
        return Some(Start::At(0));
    }
    let floor = len.saturating_sub(reach);
    let mut end = len;
    // The bytes from `end` up to the first line break after it: a line that began before `end`.
    let mut carry: Vec<u8> = Vec::new();
    while end > floor {
        let start = end.saturating_sub(step).max(floor);
        f.seek(SeekFrom::Start(start)).ok()?;
        let mut buf = Vec::with_capacity(usize::try_from(end - start).ok()? + carry.len());
        f.by_ref().take(end - start).read_to_end(&mut buf).ok()?;
        if u64::try_from(buf.len()).ok()? != end - start {
            return None;
        }
        buf.extend_from_slice(&carry);
        // Lines after the first line break are whole; so is the first when this step reaches the file's start.
        let first_whole = if start == 0 {
            0
        } else {
            match buf.iter().position(|&b| b == b'\n') {
                Some(i) => i + 1,
                None => buf.len(),
            }
        };
        let whole = &buf[first_whole..];
        let mut line_end = whole.len();
        for i in (0..=whole.len()).rev() {
            if i == 0 || whole[i - 1] == b'\n' {
                let line = &whole[i..line_end];
                if !line.is_empty() && starts_turn(&String::from_utf8_lossy(line), spec) {
                    return Some(Start::At(start + u64::try_from(first_whole + i).ok()?));
                }
                if i > 0 {
                    line_end = i - 1;
                }
            }
        }
        if start == 0 {
            return Some(Start::At(0));
        }
        carry = buf[..first_whole].to_vec();
        if carry.len() > MAX_SCAN_LINE {
            return Some(Start::TooFar);
        }
        end = start;
    }
    Some(Start::TooFar)
}

/// The reply in one file: read from the person's last turn (or the start of a file with none) up to the length the file had when the
/// read began, a line at a time.
fn reply_in(path: &Path, spec: &ReplySpec, step: u64, reach: u64) -> Option<ReplyState> {
    let mut f = agora_platform::open_read_no_follow(path).ok()?;
    let len = f.metadata().ok()?.len();
    let from = match turn_start(&mut f, len, spec, step, reach)? {
        Start::At(from) => from,
        Start::TooFar => return Some(ReplyState::Pending),
    };
    f.seek(SeekFrom::Start(from)).ok()?;
    let lines = BufReader::new(f.take(len - from))
        .split(b'\n')
        .map_while(Result::ok)
        .map(|l| String::from_utf8_lossy(&l).into_owned());
    Some(last_reply_in_tail(lines, spec, false))
}

/// The agent's last reply from the newest readable file (by modification time). A pending turn, or one that began too far back, ends
/// the search.
pub fn read(files: &[PathBuf], spec: &ReplySpec) -> Option<Reply> {
    read_with(files, spec, MAX_TAIL, MAX_SCAN)
}

fn read_with(files: &[PathBuf], spec: &ReplySpec, step: u64, reach: u64) -> Option<Reply> {
    let mut by_time: Vec<(Option<std::time::SystemTime>, &PathBuf)> = files
        .iter()
        .map(|p| {
            (
                std::fs::symlink_metadata(p).and_then(|m| m.modified()).ok(),
                p,
            )
        })
        .collect();
    by_time.sort_by_key(|x| std::cmp::Reverse(x.0));
    for (_, path) in by_time {
        match reply_in(path, spec, step, reach) {
            Some(ReplyState::Ready(reply)) => return Some(reply),
            Some(ReplyState::Pending) => return None,
            Some(ReplyState::Empty) | None => {}
        }
    }
    None
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests {
    use super::*;

    fn spec() -> ReplySpec {
        let m = agora_adapters::Manifest::parse(include_str!(
            "../../../manifests/agents/wrongstack.toml"
        ))
        .unwrap();
        m.reply.expect("WrongStack has [reply]")
    }

    /// A WrongStack session file (the shape of `message_appended`): the newest file is read, its last reply found, and only the end of a
    /// long file is read.
    #[test]
    fn the_newest_files_last_reply_is_read_from_its_end() {
        let dir = std::env::temp_dir().join(format!("agora-last-reply-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let line = |role: &str, text: &str| {
            format!(
                r#"{{"type":"message_appended","ts":"2026-12-03T10:00:00.000Z","message":{{"role":"{role}","content":[{{"type":"text","text":"{text}"}}]}}}}"#
            )
        };
        let old = dir.join("old.jsonl");
        std::fs::write(
            &old,
            format!(
                "{}\n{}\n",
                line("user", "a"),
                line("assistant", "old reply")
            ),
        )
        .unwrap();
        std::thread::sleep(std::time::Duration::from_millis(20));
        let new = dir.join("new.jsonl");
        let padding = format!("{}\n", line("assistant", &"x".repeat(1000))).repeat(9 * 1024);
        std::fs::write(
            &new,
            format!(
                "{padding}{}\n{}\n",
                line("user", "fix it"),
                line("assistant", "fixed")
            ),
        )
        .unwrap();
        assert!(std::fs::metadata(&new).unwrap().len() > MAX_TAIL);
        let r = read(&[old.clone(), new.clone()], &spec()).unwrap();
        assert_eq!(r.text, "fixed");
        assert!(r.at_ms.is_some());
        assert_eq!(read(&[old], &spec()).unwrap().text, "old reply");
        assert_eq!(read(&[], &spec()), None);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn only_a_newer_file_without_a_turn_falls_back_to_an_older_reply() {
        let dir =
            std::env::temp_dir().join(format!("agora-last-reply-fallback-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let older = dir.join("earlier.jsonl");
        let newer = dir.join("latest.jsonl");
        std::fs::write(
            &older,
            "{\"type\":\"message_appended\",\"message\":{\"role\":\"user\",\"content\":\"First synthetic question\"}}\n\
             {\"type\":\"message_appended\",\"message\":{\"role\":\"assistant\",\"content\":\"Earlier synthetic answer\"}}\n",
        )
        .unwrap();
        std::fs::OpenOptions::new()
            .write(true)
            .open(&older)
            .unwrap()
            .set_modified(std::time::UNIX_EPOCH + std::time::Duration::from_secs(60))
            .unwrap();
        std::fs::write(&newer, "{\"type\":\"session_started\"}\n").unwrap();
        let files = [older, newer.clone()];
        assert_eq!(
            read(&files, &spec()).unwrap().text,
            "Earlier synthetic answer"
        );
        std::fs::write(
            &newer,
            "{\"type\":\"message_appended\",\"message\":{\"role\":\"user\",\"content\":\"New synthetic question\"}}\n",
        )
        .unwrap();
        let pending = read(&files, &spec());
        std::fs::remove_dir_all(dir).unwrap();
        assert_eq!(pending, None);
    }

    fn check_reply_tail_boundary(kind: &str, manifest: &str, session: &str, notice: &str) {
        let spec = agora_adapters::Manifest::parse(manifest)
            .unwrap()
            .reply
            .unwrap();
        let mut lines = session.lines();
        let person = lines.next().unwrap();
        let assistant = lines.next().unwrap();
        let dir =
            std::env::temp_dir().join(format!("agora-reply-tail-{kind}-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let older = dir.join("earlier.jsonl");
        let newer = dir.join("latest.jsonl");
        let older_answer = assistant.replace("Earlier synthetic answer", "Reply from older file");
        std::fs::write(&older, format!("{person}\n{older_answer}\n")).unwrap();
        std::fs::File::options()
            .write(true)
            .open(&older)
            .unwrap()
            .set_modified(std::time::UNIX_EPOCH + std::time::Duration::from_secs(60))
            .unwrap();
        let files = [older, newer.clone()];

        let tail = |extra| {
            let records = format!("{person}\n{{}}\n{notice}\n{assistant}\n");
            let padding = " ".repeat(MAX_TAIL as usize - records.len() + extra);
            format!("{{}}\n{person}\n{{{padding}}}\n{notice}\n{assistant}\n")
        };
        // The last 8 MiB start exactly at the person's record, then one byte into it, then past it: each time the turn is found (by
        // looking further back when needed) and its whole reply read.
        std::fs::write(&newer, tail(0)).unwrap();
        let complete = read(&files, &spec);
        std::fs::write(&newer, tail(1)).unwrap();
        let partial = read(&files, &spec);
        std::fs::write(&newer, tail(person.len() + 1)).unwrap();
        let omitted = read(&files, &spec);
        // A turn with no reply yet, however far back it began, is pending: the older file is not read.
        let tool_only_tail = format!(
            "{person}\n{{{}}}\n{notice}\n",
            " ".repeat(MAX_TAIL as usize)
        );
        std::fs::write(&newer, tool_only_tail).unwrap();
        let unanchored = read(&files, &spec);
        std::fs::remove_dir_all(dir).unwrap();

        for (at, found) in [("at", complete), ("into", partial), ("past", omitted)] {
            assert_eq!(
                found.map(|r| r.text).as_deref(),
                Some("Earlier synthetic answer"),
                "{kind}: the 8 MiB began {at} the person's record"
            );
        }
        assert_eq!(unanchored, None, "{kind} fell back to an older reply");
    }

    #[test]
    fn codex_reply_requires_a_person_turn_inside_a_truncated_tail() {
        check_reply_tail_boundary(
            "codex",
            include_str!("../../../manifests/agents/codex.toml"),
            include_str!("../../../manifests/agents/fixtures/codex/reply.jsonl"),
            r#"{"type":"response_item","payload":{"type":"message","role":"user","content":[{"type":"output_text","text":"Synthetic non-input text"}]}}"#,
        );
    }

    #[test]
    fn claude_code_reply_requires_a_person_turn_inside_a_truncated_tail() {
        check_reply_tail_boundary(
            "claude-code",
            include_str!("../../../manifests/agents/claude-code.toml"),
            include_str!("../../../manifests/agents/fixtures/claude-code/reply.jsonl"),
            r#"{"type":"user","userType":"external","origin":{"kind":"task-notification"},"message":{"role":"user","content":"Synthetic task ended"}}"#,
        );
    }

    fn wrongstack_line(role: &str, text: &str) -> String {
        format!(
            r#"{{"type":"message_appended","ts":"2026-12-03T10:00:00.000Z","message":{{"role":"{role}","content":[{{"type":"text","text":"{text}"}}]}}}}"#
        )
    }

    /// A file holding an earlier turn, then the person's last question followed by `agent_bytes` of the agent's work (lines of about
    /// 4 KiB of text, as tool output makes them) and its final words.
    fn long_turn(dir: &Path, name: &str, agent_bytes: usize) -> PathBuf {
        use std::io::Write;
        let path = dir.join(name);
        let mut f = std::io::BufWriter::new(std::fs::File::create(&path).unwrap());
        writeln!(f, "{}", wrongstack_line("user", "first question")).unwrap();
        writeln!(f, "{}", wrongstack_line("assistant", "old answer")).unwrap();
        writeln!(f, "{}", wrongstack_line("user", "the long task")).unwrap();
        let work = wrongstack_line("assistant", &"w".repeat(4000));
        for _ in 0..agent_bytes / (work.len() + 1) {
            writeln!(f, "{work}").unwrap();
        }
        writeln!(f, "{}", wrongstack_line("assistant", "All done.")).unwrap();
        f.flush().unwrap();
        path
    }

    /// The person's last turn 9 MiB and 40 MiB back is found and its reply read from its start; one more than 64 MiB back gives no
    /// reply (never the agent's words without the turn's start, never an older file's reply).
    #[test]
    fn a_turn_that_began_far_back_is_read_from_its_start_up_to_64_mib() {
        let dir = std::env::temp_dir().join(format!("agora-last-reply-far-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let mib = 1024 * 1024;
        for (name, back) in [("nine.jsonl", 9 * mib), ("forty.jsonl", 40 * mib)] {
            let path = long_turn(&dir, name, back);
            let r = read(std::slice::from_ref(&path), &spec()).unwrap();
            assert!(r.text.starts_with(&"w".repeat(4000)), "{name}");
            assert!(!r.text.contains("old answer"), "{name}");
            assert!(r.cut, "{name}: a reply this long is cut at 256 KiB");
            std::fs::remove_file(path).unwrap();
        }
        let older = dir.join("older.jsonl");
        std::fs::write(
            &older,
            format!(
                "{}\n{}\n",
                wrongstack_line("user", "q"),
                wrongstack_line("assistant", "older reply")
            ),
        )
        .unwrap();
        std::fs::File::options()
            .write(true)
            .open(&older)
            .unwrap()
            .set_modified(std::time::UNIX_EPOCH + std::time::Duration::from_secs(60))
            .unwrap();
        let beyond = long_turn(&dir, "beyond.jsonl", 65 * mib);
        let r = read(&[older, beyond], &spec());
        std::fs::remove_dir_all(&dir).unwrap();
        assert_eq!(r, None, "a turn that began over 64 MiB back has no reply");
    }

    /// The look back in small steps: a turn's line cut by every step boundary is still found, whole; a line longer than a step is
    /// put together across steps; the first line of the file counts; and a reach that ends inside the turn gives no reply.
    #[test]
    fn the_look_back_finds_a_turn_whose_line_is_cut_by_a_step() {
        let dir =
            std::env::temp_dir().join(format!("agora-last-reply-steps-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("s.jsonl");
        let person = wrongstack_line("user", &format!("the question {}", "q".repeat(300)));
        let body = format!(
            "{}\n{}\n{person}\n{}\n{}\n",
            wrongstack_line("user", "first"),
            wrongstack_line("assistant", "old"),
            wrongstack_line("assistant", &"a".repeat(500)),
            wrongstack_line("assistant", "end"),
        );
        std::fs::write(&path, &body).unwrap();
        let want = format!("{}\n\nend", "a".repeat(500));
        // Every step size from one far shorter than the person's line to one past the whole file, so a boundary falls at every byte
        // of that line, at its line break and around it.
        for step in (7..=body.len() as u64 + 1).step_by(13) {
            let r = read_with(std::slice::from_ref(&path), &spec(), step, u64::MAX).unwrap();
            assert_eq!(r.text, want, "step {step}");
        }
        // The first line of the file is a turn too.
        std::fs::write(
            &path,
            format!("{person}\n{}\n", wrongstack_line("assistant", "only")),
        )
        .unwrap();
        assert_eq!(
            read_with(std::slice::from_ref(&path), &spec(), 50, u64::MAX)
                .unwrap()
                .text,
            "only"
        );
        // A reach that stops inside the turn's agent text: no reply, not the text without its start.
        std::fs::write(&path, &body).unwrap();
        assert_eq!(
            read_with(std::slice::from_ref(&path), &spec(), 64, 600),
            None
        );
        // The turn's offset is the start of its line.
        let mut f = std::fs::File::open(&path).unwrap();
        let len = f.metadata().unwrap().len();
        let at = u64::try_from(body.find(&person).unwrap()).unwrap();
        assert_eq!(
            turn_start(&mut f, len, &spec(), 64, u64::MAX),
            Some(Start::At(at))
        );
        // A line longer than the most kept while cut (16 MiB) ends the search with no reply rather than being held whole.
        let huge = wrongstack_line("assistant", &"h".repeat(MAX_SCAN_LINE + MAX_TAIL as usize));
        std::fs::write(&path, format!("{person}\n{huge}\n")).unwrap();
        assert_eq!(
            read_with(std::slice::from_ref(&path), &spec(), MAX_TAIL, MAX_SCAN),
            None
        );
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
