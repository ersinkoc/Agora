//! t-13602: which messages to an agent this machine has already taken, kept over its restart, so one sent again under its first
//! `idempotency_key` after a lost answer is not typed twice. The other commands' answers are kept in memory only (`IdempotencyCache`).
//!
//! `<data>/message-keys.log`, one line a step: `<ms> <s|a|r> <hash>`. `s` is written before anything is typed; `a` (accepted)
//! or `r` (refused, nothing typed) follows with the answer. The hash is of the key, the agent, the text and the images' ids, so another
//! message under an equal key (another person's, say) is its own, and no text is kept. Nothing is synced: a written line outlives this
//! process, and a crash of the computer, which may lose it, ends the agents too. A disk that takes no line stops no message: the machine
//! then knows it in memory only, as before.

use super::*;
use std::fmt::Write as _;

pub(super) const FILE: &str = "message-keys.log";
/// How long an accepted or refused message is known. The window asks again under its key for as long as its page is open.
const KEEP_MS: u64 = 24 * 60 * 60 * 1000;
/// How long a message whose end nobody knows (the machine stopped while it took it) is refused. Longer than the five minutes in which
/// the window sends an agent's first message again by itself; after it a person who looked can send the same words.
const UNKNOWN_MS: u64 = 10 * 60 * 1000;
/// A line dated later than this from now was written under a clock that was ahead: it is let go, not believed until then.
const AHEAD_MS: u64 = 60 * 1000;
const MAX_KEYS: usize = 1024;
/// Lines after which the file is written anew with what is still known.
const MAX_LINES: usize = 4 * MAX_KEYS;
/// More than [`MAX_LINES`] lines take: a longer file is not this one's.
const MAX_BYTES: u64 = 1024 * 1024;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Step {
    Started,
    Accepted,
    Refused,
}

impl Step {
    fn word(self) -> char {
        match self {
            Self::Started => 's',
            Self::Accepted => 'a',
            Self::Refused => 'r',
        }
    }
    fn of(word: &str) -> Option<Self> {
        match word {
            "s" => Some(Self::Started),
            "a" => Some(Self::Accepted),
            "r" => Some(Self::Refused),
            _ => None,
        }
    }
}

/// What is known of a message that came again.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(super) enum Known {
    /// It was taken: the answer is yes again.
    Accepted,
    /// The machine stopped while it took it: it may have arrived.
    Unknown,
}

pub(super) struct MessageKeys {
    path: PathBuf,
    /// Oldest first; a key's newest step only.
    keys: VecDeque<(String, u64, Step)>,
    lines: usize,
    /// Whether the last write failed, so a full disk is said once and not for each message.
    failing: bool,
}

/// The hash a message is known by.
pub(super) fn hash_of(key: &str, a: &v1::AgentPrompt) -> String {
    let mut d = ring::digest::Context::new(&ring::digest::SHA256);
    let parts = [key.as_bytes(), a.agent_id.as_bytes(), a.text.as_bytes()];
    for part in parts
        .into_iter()
        .chain(a.attachment_ids.iter().map(Vec::as_slice))
    {
        d.update(&(part.len() as u64).to_be_bytes());
        d.update(part);
    }
    crate::device_trust::hex(d.finish().as_ref())
}

/// Whether a message refused with `e` surely never reached its agent. Only the refusals named here: every other one (the adapter gave no
/// answer in time, a prompt typed but not entered, an error of the machine's own, a code added later) leaves it open.
fn surely_not_given(e: &v1::ErrorInfo) -> bool {
    let reason = match e.params.get("reason").and_then(|v| v.value.as_ref()) {
        Some(v1::param_value::Value::Str(s)) => s.as_str(),
        _ => "",
    };
    match ErrorCode::parse(&e.code) {
        // Its waits: the node types nothing while it starts, while a screen waits for the person or its box holds text.
        ErrorCode::AgentBlocked => {
            matches!(
                reason,
                "not_ready" | "box_not_empty" | "first_run" | "update"
            )
        }
        ErrorCode::AgentNotFound
        | ErrorCode::AgentQueueFull
        | ErrorCode::ProtocolInvalidMessage
        | ErrorCode::ProtocolCapabilityMissing
        | ErrorCode::AttachTooLarge
        | ErrorCode::AttachTooMany
        | ErrorCode::AttachTypeUnsupported
        | ErrorCode::AttachUnknown => true,
        _ => false,
    }
}

impl MessageKeys {
    pub(super) fn open(data: &Path, now_ms: u64) -> Self {
        let path = data.join(FILE);
        let mut me = Self {
            path,
            keys: VecDeque::new(),
            lines: 0,
            failing: false,
        };
        let mut text = Vec::new();
        let read =
            std::fs::File::open(&me.path).and_then(|f| f.take(MAX_BYTES).read_to_end(&mut text));
        match read {
            Ok(_) => {}
            Err(e) if e.kind() == io::ErrorKind::NotFound => return me,
            Err(e) => {
                crate::log_line!("messages: {} could not be read: {e}", me.path.display());
                return me;
            }
        }
        // A last line without its end was cut by a stop: what it says is not used.
        let whole = text.iter().rposition(|b| *b == b'\n').map_or(0, |i| i + 1);
        for line in String::from_utf8_lossy(&text[..whole]).lines() {
            let mut w = line.split(' ');
            let (Some(at), Some(step), Some(hash), None) = (
                w.next().and_then(|n| n.parse().ok()),
                w.next().and_then(Step::of),
                w.next().filter(|h| h.len() == 64),
                w.next(),
            ) else {
                continue;
            };
            me.set(hash, at, step);
        }
        me.rewrite(now_ms);
        me
    }

    fn set(&mut self, hash: &str, at: u64, step: Step) {
        self.keys.retain(|(h, _, _)| h != hash);
        self.keys.push_back((hash.to_string(), at, step));
        while self.keys.len() > MAX_KEYS {
            self.keys.pop_front();
        }
    }

    fn forget_old(&mut self, now_ms: u64) {
        self.keys.retain(|(_, at, step)| {
            if *at > now_ms.saturating_add(AHEAD_MS) {
                return false;
            }
            let keep = if *step == Step::Started {
                UNKNOWN_MS
            } else {
                KEEP_MS
            };
            now_ms.saturating_sub(*at) < keep
        });
    }

    /// Writes the file anew with what is still known.
    fn rewrite(&mut self, now_ms: u64) {
        self.forget_old(now_ms);
        let mut text = String::new();
        for (hash, at, step) in &self.keys {
            let _ = writeln!(text, "{at} {} {hash}", step.word());
        }
        let done = agora_platform::write_private_quick(&self.path, text.as_bytes());
        self.said(done);
        self.lines = self.keys.len();
    }

    fn append(&mut self, hash: &str, at: u64, step: Step) {
        self.set(hash, at, step);
        if self.lines >= MAX_LINES || self.failing {
            // After a failed write the file may end in half a line: it is written whole.
            self.rewrite(at);
            return;
        }
        self.lines += 1;
        let done = agora_platform::open_append_owner_created(&self.path)
            .and_then(|mut f| f.write_all(format!("{at} {} {hash}\n", step.word()).as_bytes()));
        self.said(done);
    }

    fn said(&mut self, done: io::Result<()>) {
        if let Err(e) = &done {
            if !self.failing {
                crate::log_line!(
                    "messages: {} could not be written, so a message sent again after a restart may arrive twice: {e}",
                    self.path.display()
                );
            }
        }
        self.failing = done.is_err();
    }

    /// Before the message is typed: what is known of it, or `None`, with its start written.
    pub(super) fn begin(&mut self, hash: &str, now_ms: u64) -> Option<Known> {
        self.forget_old(now_ms);
        match self.keys.iter().find(|(h, _, _)| h == hash) {
            Some((_, _, Step::Accepted)) => return Some(Known::Accepted),
            Some((_, _, Step::Started)) => return Some(Known::Unknown),
            Some((_, _, Step::Refused)) | None => {}
        }
        self.append(hash, now_ms, Step::Started);
        None
    }

    /// The answer the message got. One queued behind a running turn is lost with the machine, so it stays open: neither yes nor no.
    pub(super) fn end(&mut self, hash: &str, resp: &v1::CommandResponse, now_ms: u64) {
        let step = match &resp.result {
            Some(Res::Ok(v1::CommandOk {
                result: Some(v1::command_ok::Result::AgentPrompt(p)),
            })) if p.queued => return,
            Some(Res::Ok(_)) => Step::Accepted,
            Some(Res::Err(e)) if surely_not_given(e) => Step::Refused,
            _ => return,
        };
        self.append(hash, now_ms, step);
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    const T: u64 = 1_800_000_000_000;
    const MIN: u64 = 60 * 1000;

    fn folder(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("agora-mk-{}-{name}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    fn msg(agent: &str, text: &str) -> v1::AgentPrompt {
        v1::AgentPrompt {
            agent_id: agent.into(),
            text: text.into(),
            ..Default::default()
        }
    }

    fn answer(r: Result<v1::CommandOk, Error>) -> v1::CommandResponse {
        response("r", r)
    }

    #[test]
    fn what_became_of_a_message_is_known_after_a_restart() {
        let d = folder("known");
        let h = |n: &str| hash_of(n, &msg("a", "hello"));
        let mut k = MessageKeys::open(&d, T);
        for n in ["yes", "no", "typed", "queued", "cut", "silent", "new"] {
            assert_eq!(k.begin(&h(n), T), None, "{n}");
        }
        k.end(&h("yes"), &answer(Ok(ok_empty())), T);
        let not_ready = Error::new(ErrorCode::AgentBlocked).with("reason", "not_ready");
        k.end(&h("no"), &answer(Err(not_ready)), T);
        let typed = Error::new(ErrorCode::AgentBlocked).with("reason", "typed");
        k.end(&h("typed"), &answer(Err(typed)), T);
        let silent = Error::new(ErrorCode::AdapterNoAnswer).with("call", "prompt");
        k.end(&h("silent"), &answer(Err(silent)), T);
        // A code this version does not know leaves it open.
        k.end(
            &h("new"),
            &answer(Err(Error::new(ErrorCode::parse("agent.some_new_code")))),
            T,
        );
        k.end(&h("queued"), &answer(Ok(prompt_result(true, 1))), T);
        drop(k);
        let mut k = MessageKeys::open(&d, T + MIN);
        assert_eq!(k.begin(&h("yes"), T + MIN), Some(Known::Accepted));
        assert_eq!(k.begin(&h("no"), T + MIN), None, "nothing was typed");
        for n in ["typed", "queued", "cut", "silent", "new"] {
            assert_eq!(k.begin(&h(n), T + MIN), Some(Known::Unknown), "{n}");
        }
        for n in ["typed", "queued", "cut", "silent", "new"] {
            assert_eq!(k.begin(&h(n), T + 11 * MIN), None, "{n}: not for ever");
        }
        assert_eq!(k.begin(&h("yes"), T + 25 * 60 * MIN), None);
        let _ = std::fs::remove_dir_all(d);
    }

    #[test]
    fn another_agent_other_words_or_images_are_another_message() {
        let a = hash_of("k", &msg("a", "hello"));
        assert_eq!(a, hash_of("k", &msg("a", "hello")));
        assert_ne!(a, hash_of("k", &msg("b", "hello")));
        assert_ne!(a, hash_of("k", &msg("a", "hello!")));
        assert_ne!(a, hash_of("k2", &msg("a", "hello")));
        assert_ne!(hash_of("ka", &msg("b", "c")), hash_of("k", &msg("ab", "c")));
        let image = v1::AgentPrompt {
            attachment_ids: vec![vec![1; 16]],
            ..msg("a", "hello")
        };
        assert_ne!(a, hash_of("k", &image));
    }

    #[test]
    fn a_line_cut_by_a_stop_is_ignored_and_the_file_stays_small_and_private() {
        let d = folder("cut");
        let h = |n: usize| hash_of(&n.to_string(), &msg("a", "x"));
        let mut k = MessageKeys::open(&d, T);
        assert_eq!(k.begin(&h(0), T), None);
        k.end(&h(0), &answer(Ok(ok_empty())), T);
        let mut f = std::fs::OpenOptions::new()
            .append(true)
            .open(d.join(FILE))
            .unwrap();
        f.write_all(format!("{T} a {}", &h(1)[..64]).as_bytes())
            .unwrap();
        drop(f);
        let mut k = MessageKeys::open(&d, T);
        assert_eq!(k.begin(&h(0), T), Some(Known::Accepted));
        assert_eq!(k.begin(&h(1), T), None);
        drop(k);
        // More than is kept: the newest stay, here and in the file.
        let many: String = (10..10 + 3 * MAX_KEYS)
            .map(|n| format!("{T} a {}\n", h(n)))
            .collect();
        std::fs::write(d.join(FILE), many).unwrap();
        let mut k = MessageKeys::open(&d, T);
        assert_eq!(k.begin(&h(9 + 3 * MAX_KEYS), T), Some(Known::Accepted));
        assert_eq!(k.begin(&h(10), T), None);
        let kept = std::fs::read_to_string(d.join(FILE)).unwrap();
        assert!(kept.lines().count() <= MAX_KEYS + 1);
        assert!(!kept.contains('x'), "no word of a message is kept");
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mode = std::fs::metadata(d.join(FILE))
                .unwrap()
                .permissions()
                .mode();
            assert_eq!(mode & 0o777, 0o600);
        }
        let _ = std::fs::remove_dir_all(d);
    }

    #[test]
    fn a_line_from_a_clock_that_was_ahead_is_let_go() {
        let d = folder("ahead");
        let (near, far) = (
            hash_of("near", &msg("a", "x")),
            hash_of("far", &msg("a", "x")),
        );
        let lines = format!("{} s {far}\n{} s {near}\n", T + 60 * MIN, T + MIN / 2);
        std::fs::write(d.join(FILE), lines).unwrap();
        let mut k = MessageKeys::open(&d, T);
        assert_eq!(k.begin(&far, T), None, "not unknown for an hour");
        assert_eq!(k.begin(&near, T), Some(Known::Unknown));
        let _ = std::fs::remove_dir_all(d);
    }

    #[test]
    fn a_disk_that_takes_no_line_stops_no_message_and_is_used_again_later() {
        let d = folder("full");
        let gone = d.join("gone");
        let h = hash_of("k", &msg("a", "x"));
        let mut k = MessageKeys::open(&gone, T);
        assert_eq!(k.begin(&h, T), None);
        k.end(&h, &answer(Ok(ok_empty())), T);
        assert!(k.failing);
        assert_eq!(k.begin(&h, T), Some(Known::Accepted), "known in memory");
        std::fs::create_dir_all(&gone).unwrap();
        assert_eq!(k.begin(&hash_of("k2", &msg("a", "x")), T), None);
        assert!(!k.failing);
        let mut k = MessageKeys::open(&gone, T);
        assert_eq!(k.begin(&h, T), Some(Known::Accepted), "written whole");
        let _ = std::fs::remove_dir_all(d);
    }
}
