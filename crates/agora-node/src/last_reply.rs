//! ADR-0150: Copy last reply. The supervision thread keeps, for each live agent, the session files its usage reader bound to the run
//! ([`crate::usage_files::UsageWatcher::reply_files`]); a window's `AgentLastReply` reads the newest of them here, on the command's own
//! thread, never on the supervision thread: at most [`MAX_TAIL`] from the end, through no link.

use std::collections::HashMap;
use std::io::{Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};

use agora_adapters::manifest::ReplySpec;
use agora_adapters::reply::{last_reply, Reply, ReplyState};
use agora_core::AgentId;

/// The most read from the end of a session file for one answer.
pub const MAX_TAIL: u64 = 8 * 1024 * 1024;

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

/// The last `max` bytes of `path` as lines (a first line cut by the start of the read is left to the reader, which skips what is not
/// JSON), opened through no link.
fn tail_lines(path: &Path, max: u64) -> Option<String> {
    let mut f = agora_platform::open_read_no_follow(path).ok()?;
    let len = f.metadata().ok()?.len();
    let from = len.saturating_sub(max);
    f.seek(SeekFrom::Start(from)).ok()?;
    let mut bytes = Vec::with_capacity(usize::try_from(len - from).unwrap_or(0));
    f.take(max).read_to_end(&mut bytes).ok()?;
    Some(String::from_utf8_lossy(&bytes).into_owned())
}

/// The agent's last reply from the newest readable file (by modification time). A pending turn ends the search.
pub fn read(files: &[PathBuf], spec: &ReplySpec) -> Option<Reply> {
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
        let Some(text) = tail_lines(path, MAX_TAIL) else {
            continue;
        };
        match last_reply(text.lines(), spec) {
            ReplyState::Ready(reply) => return Some(reply),
            ReplyState::Pending => return None,
            ReplyState::Empty => {}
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
}
