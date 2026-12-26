//! The agent's stderr: kept, cut to a short tail, and stripped of anything that looks like a secret or a home folder.

use super::*;
use agora_platform::{PipeEnd, QuietPipe, Taken};

/// A notice's parameters: a reason's parameters with every value as a string.
pub(super) fn notice_params(params: &Value) -> Value {
    let mut out = serde_json::Map::new();
    if let Some(m) = params.as_object() {
        for (k, v) in m {
            let v = match v {
                Value::String(s) => s.clone(),
                other => other.to_string(),
            };
            out.insert(k.clone(), Value::String(v));
        }
    }
    Value::Object(out)
}

/// Replaces anything in `s` that looks like a secret: a long run of letters and digits (a key, a token, an id), and the word after
/// `key=`, `token:`, `Bearer ` and the like.
pub(super) fn redact(s: &str) -> String {
    redact_words(&redact_runs(&redact_userinfo(s)))
}

/// `scheme://user:password@host` → `scheme://[redacted]@host`.
pub(super) fn redact_userinfo(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut rest = s;
    while let Some(i) = rest.find("://") {
        let (head, tail) = rest.split_at(i + 3);
        out.push_str(head);
        let end = tail
            .find(|c: char| c == '/' || c == '?' || c == '#' || c.is_whitespace())
            .unwrap_or(tail.len());
        match tail[..end].rfind('@') {
            Some(at) => {
                out.push_str(REDACTED);
                out.push_str(&tail[at..end]);
            }
            None => out.push_str(&tail[..end]),
        }
        rest = &tail[end..];
    }
    out.push_str(rest);
    out
}

/// A token character: what base64, base64url, hex and most API keys are made of (and paths, which are kept).
pub(super) fn is_token_char(c: char) -> bool {
    c.is_ascii_alphanumeric() || matches!(c, '_' | '-' | '+' | '/' | '=' | '.')
}

/// Replaces every unbroken run of `LONG_RUN` or more token characters that is not a path, whatever letters it is made of: a
/// secret need not contain a digit. A path starts with `/`, `~` or `.`, or has `/` between parts all shorter than `LONG_RUN`
/// and no `+` or `=` (which base64 has and paths rarely do).
pub(super) fn redact_runs(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut rest = s;
    while let Some(c) = rest.chars().next() {
        if !is_token_char(c) {
            out.push(c);
            rest = &rest[c.len_utf8()..];
            continue;
        }
        let end = rest.find(|c: char| !is_token_char(c)).unwrap_or(rest.len());
        let run = &rest[..end];
        let path = run.starts_with(['/', '~', '.'])
            || (run.contains('/')
                && !run.contains(['+', '='])
                && run.split('/').all(|p| p.len() < LONG_RUN));
        out.push_str(if run.len() >= LONG_RUN && !path {
            REDACTED
        } else {
            run
        });
        rest = &rest[end..];
    }
    out
}

/// Long words with letters and digits, and the word after `key=`, `token:`, `Bearer ` and the like.
pub(super) fn redact_words(s: &str) -> String {
    let is_word = |c: char| c.is_alphanumeric() || matches!(c, '_' | '-' | '+');
    let mut out = String::with_capacity(s.len());
    let (mut keyword, mut armed) = (false, false);
    let mut rest = s;
    while let Some(c) = rest.chars().next() {
        if is_word(c) {
            let end = rest.find(|c: char| !is_word(c)).unwrap_or(rest.len());
            let word = &rest[..end];
            let long = word.chars().count() >= 20
                && word.chars().any(|c| c.is_ascii_digit())
                && word.chars().any(char::is_alphabetic);
            out.push_str(if armed || long { REDACTED } else { word });
            let lower = word.to_ascii_lowercase();
            keyword = SECRET_WORDS.iter().any(|w| lower.contains(w));
            armed = lower == "bearer" || lower == "basic";
            rest = &rest[end..];
        } else {
            out.push(c);
            match c {
                '=' | ':' => armed = armed || keyword,
                ' ' | '"' | '\'' => {}
                _ => (keyword, armed) = (false, false),
            }
            rest = &rest[c.len_utf8()..];
        }
    }
    out
}

/// The last lines of what the agent wrote to stderr, as a short report: control characters and escape sequences removed, the home
/// folder shown as `~`, secrets replaced, at most `STDERR_LINES` lines and `STDERR_TAIL` bytes (cut at the front).
pub fn stderr_tail(raw: &[u8], home: Option<&str>) -> String {
    stderr_tail_at(raw, home).0
}

/// [`stderr_tail`] and the places in it where text was removed (ADR-0111, reported on the notice that carries it): both sides of
/// the line break between two kept lines that stood apart, the start when earlier lines were left out, the end when later ones were,
/// and the place just after the `…` that stands for a cut front. Lines that are blank, and the blanks around a line, go without a
/// place, as the node's cleaning would treat them; the home folder written `~` is not a place either (T61).
pub(super) fn stderr_tail_at(raw: &[u8], home: Option<&str>) -> (String, Vec<usize>) {
    let text = String::from_utf8_lossy(raw);
    let mut plain = String::with_capacity(text.len());
    let mut chars = text.chars().peekable();
    while let Some(c) = chars.next() {
        match c {
            // ESC [ ... final byte (CSI); ESC ] (OSC), ESC P, ESC _ and ESC ^ with their whole payload, up to BEL or ESC \;
            // otherwise ESC and one more character unless a line or another escape starts.
            // The 8-bit forms (CSI U+009B, OSC U+009D) are read the same way.
            '\u{1b}' | '\u{9b}' | '\u{9d}' => {
                let kind = if c == '\u{1b}' {
                    chars.next_if(|&n| !matches!(n, '\n' | '\r' | '\u{1b}'))
                } else if c == '\u{9b}' {
                    Some('[')
                } else {
                    Some(']')
                };
                match kind {
                    Some('[') => {
                        while let Some(&c) = chars.peek() {
                            if matches!(c, '\n' | '\r' | '\u{1b}') {
                                break;
                            }
                            chars.next();
                            if ('@'..='~').contains(&c) {
                                break;
                            }
                        }
                    }
                    Some(']' | 'P' | '_' | '^') => {
                        while let Some(&c) = chars.peek() {
                            if matches!(c, '\n' | '\r') {
                                break;
                            }
                            chars.next();
                            if c == '\u{7}' || c == '\u{9c}' {
                                break;
                            }
                            if c == '\u{1b}' {
                                if chars.peek() == Some(&'\\') {
                                    chars.next();
                                }
                                break;
                            }
                        }
                    }
                    _ => {}
                }
            }
            '\n' => plain.push('\n'),
            '\t' => plain.push(' '),
            c if c.is_control() => {}
            c => plain.push(c),
        }
    }
    let home = home.filter(|h| h.len() > 1);
    let lines: Vec<String> = plain
        .lines()
        .map(str::trim)
        .filter(|l| !l.is_empty())
        .map(|l| {
            let l = match home {
                Some(h) => replace_home(l, h),
                None => l.to_string(),
            };
            // The bridge runs without `HOME` under a node (its environment is cleared), so any user's home folder is replaced too.
            redact(&replace_any_home(&l))
        })
        .collect();
    // An agent that logs at INFO as well (opencode with `--print-logs`) would bury its error under routine lines: when some lines name
    // a level of ERROR, FATAL or WARN or a failing HTTP status, those are the ones kept; otherwise the last lines are.
    let serious: Vec<(usize, &String)> = lines
        .iter()
        .enumerate()
        .filter(|(_, l)| names_a_problem(l))
        .collect();
    let kept: Vec<(usize, &String)> = if serious.is_empty() {
        lines.iter().enumerate().collect()
    } else {
        serious
    };
    let last = kept.iter().rev().take(STDERR_LINES).rev();
    let mut tail = String::new();
    let mut places = Vec::new();
    let mut before: Option<usize> = None;
    for &(i, l) in last {
        match before {
            Some(b) if i != b + 1 => {
                places.push(tail.len());
                tail.push('\n');
                places.push(tail.len());
            }
            Some(_) => tail.push('\n'),
            None if i > 0 => places.push(0),
            None => {}
        }
        tail.push_str(l);
        before = Some(i);
    }
    if before.is_some_and(|b| b + 1 < lines.len()) {
        places.push(tail.len());
    }
    if tail.len() <= STDERR_TAIL {
        return (tail, places);
    }
    let mut start = tail.len() - STDERR_TAIL;
    while !tail.is_char_boundary(start) {
        start += 1;
    }
    let mark = '…'.len_utf8();
    let mut moved = vec![mark];
    moved.extend(
        places
            .into_iter()
            .filter(|&p| p > start)
            .map(|p| p - start + mark),
    );
    (format!("…{}", &tail[start..]), moved)
}

/// Characters that end a user name in a path when no `/` or `\` follows it.
pub(super) const NAME_END: &[char] = &[
    '"', '\'', '<', '>', '|', ':', ';', ',', '(', ')', '[', ']', '`',
];

/// The length of the user name at the start of `rest` (after `/Users/`, `/home/`, `C:\Users\` ...), or 0 when there is none. The
/// name runs to the next `/` or `\`; one with spaces (macOS and Windows allow them) only when that separator follows within 40 bytes and
/// 3 words; without a separator after it, the name ends at a space or punctuation.
pub(super) fn user_name_len(rest: &str, spaces: bool) -> usize {
    let stop = |c: char| c == '/' || c == '\\';
    if let Some(sep) = rest.find(stop) {
        let seg = &rest[..sep];
        let ok = !seg.is_empty()
            && !seg.contains(NAME_END)
            && (!seg.contains(' ')
                || (spaces
                    && seg.len() <= 40
                    && seg.split(' ').count() <= 3
                    && !seg.starts_with(' ')));
        if ok {
            return sep;
        }
    }
    rest.find(|c: char| c.is_whitespace() || stop(c) || NAME_END.contains(&c))
        .unwrap_or(rest.len())
}

/// Replaces any user's home folder with `~`, whatever the bridge's own `HOME` is: `/Users/<name>`, `/home/<name>`, `/root`,
/// `C:\Users\<name>`, `C:/Users/<name>` and `/c/Users/<name>` (drive and `Users` in any case).
pub fn replace_any_home(line: &str) -> String {
    let lower = line.to_ascii_lowercase();
    let b = lower.as_bytes();
    let mut out = String::with_capacity(line.len());
    let mut i = 0;
    let boundary = |at: usize| {
        at == 0 || !(b[at - 1].is_ascii_alphanumeric() || matches!(b[at - 1], b'_' | b'.' | b'-'))
    };
    while i < line.len() {
        if !line.is_char_boundary(i) {
            i += 1;
            continue;
        }
        let at = &lower[i..];
        // (prefix length, whether the name may hold spaces); a drive letter form first, so `C:/Users/` is not read as `/Users/`.
        let drive = b[i].is_ascii_alphabetic()
            && (at[1..].starts_with(":\\users\\") || at[1..].starts_with(":/users/"));
        let git_bash = at.starts_with('/')
            && b.get(i + 1).is_some_and(u8::is_ascii_alphabetic)
            && at[2..].starts_with("/users/");
        let prefix = if boundary(i) && (drive || git_bash) {
            Some((9, true))
        } else if at.starts_with("/users/") && boundary(i) {
            Some((7, true))
        } else if at.starts_with("/home/") && boundary(i) {
            Some((6, false))
        } else if at.starts_with("/root")
            && boundary(i)
            && !b
                .get(i + 5)
                .is_some_and(|c| c.is_ascii_alphanumeric() || matches!(c, b'_' | b'.' | b'-'))
        {
            out.push('~');
            i += 5;
            continue;
        } else {
            None
        };
        if let Some((len, spaces)) = prefix {
            let name = user_name_len(&line[i + len..], spaces);
            if name > 0 {
                out.push('~');
                i += len + name;
                continue;
            }
        }
        let c = line[i..].chars().next().unwrap_or(' ');
        out.push(c);
        i += c.len_utf8();
    }
    out
}

/// Whether a log line names a level that means something went wrong (`ERROR`, `FATAL`, `WARN`, `WARNING`) as a whole word in capitals.
pub(super) fn names_a_problem(line: &str) -> bool {
    line.split(|c: char| !c.is_ascii_alphanumeric())
        .any(|w| matches!(w, "WARN" | "WARNING"))
        || names_a_failure(line)
}

/// t-15575: [`names_a_problem`] without the warnings, which an agent that works well writes too.
pub(super) fn names_a_failure(line: &str) -> bool {
    line.split(|c: char| !c.is_ascii_alphanumeric())
        .any(|w| matches!(w, "ERROR" | "FATAL"))
        || has_failing_http_status(line)
}

/// `http.status=503` or `status=404` in a log line: opencode 2.x logs a failure as an INFO line carrying only such a status.
pub(super) fn has_failing_http_status(line: &str) -> bool {
    line.match_indices("status=").any(|(at, key)| {
        let digits: String = line[at + key.len()..]
            .chars()
            .take_while(char::is_ascii_digit)
            .collect();
        digits.len() == 3 && matches!(digits.as_bytes()[0], b'4' | b'5')
    })
}

/// Replaces the home folder with `~` in every spelling a tool may print: as given, with `/` instead of `\\`, as the Git Bash form
/// (`/c/Users/name`) of a drive path, and ignoring ASCII case (Windows paths do not care about it).
pub(super) fn replace_home(line: &str, home: &str) -> String {
    let mut spellings = vec![home.to_string(), home.replace('\\', "/")];
    let b = home.as_bytes();
    if b.len() > 2 && b[0].is_ascii_alphabetic() && b[1] == b':' {
        spellings.push(format!(
            "/{}{}",
            home[..1].to_ascii_lowercase(),
            home[2..].replace('\\', "/")
        ));
    }
    spellings.dedup();
    let mut out = line.to_string();
    for sp in spellings {
        out = replace_ignoring_ascii_case(&out, &sp, "~");
    }
    out
}

pub(super) fn replace_ignoring_ascii_case(text: &str, needle: &str, with: &str) -> String {
    if needle.is_empty() {
        return text.to_string();
    }
    let (t, n) = (text.as_bytes(), needle.as_bytes());
    let mut out = String::with_capacity(text.len());
    let mut i = 0;
    while i < t.len() {
        if i + n.len() <= t.len()
            && t[i..i + n.len()].eq_ignore_ascii_case(n)
            && text.is_char_boundary(i)
            && text.is_char_boundary(i + n.len())
        {
            out.push_str(with);
            i += n.len();
        } else {
            let step = text[i..].chars().next().map_or(1, char::len_utf8);
            out.push_str(&text[i..i + step]);
            i += step;
        }
    }
    out
}

/// The last bytes of the agent's stderr and how many it wrote in all (so a turn can take what was written during it).
#[derive(Default)]
pub(super) struct Kept {
    pub(super) buf: Vec<u8>,
    pub(super) total: u64,
    /// The agent's stderr itself, read only under the lock that guards this (t-12371), so no byte is ever between the pipe and `buf`:
    /// whoever holds the lock and takes what waits has everything the agent wrote until then. `None` once it ended (and in tests).
    pipe: Option<QuietPipe<Box<dyn PipeEnd + Send>>>,
}

impl Kept {
    /// A `Kept` that owns `r` with no thread reading it, for tests of what a turn takes by itself.
    #[cfg(test)]
    pub(super) fn with_pipe(r: impl PipeEnd + Send + 'static) -> io::Result<Self> {
        Ok(Self {
            pipe: Some(QuietPipe::new(Box::new(r) as Box<dyn PipeEnd + Send>)?),
            ..Self::default()
        })
    }

    /// What was written since `mark` (a `total` taken earlier), as far as it is still kept.
    pub(super) fn since(&self, mark: u64) -> &[u8] {
        let new = usize::try_from(self.total.saturating_sub(mark)).unwrap_or(usize::MAX);
        &self.buf[self.buf.len().saturating_sub(new)..]
    }

    /// Takes what already waits in the agent's stderr, at most `limit` bytes (so a flood holds the lock only that long), keeps its
    /// last bytes and adds all it took to `echo`, for the caller to copy to the bridge's own stderr once the lock is let go. Never
    /// waits for more. True once the stream ended (or failed).
    pub(super) fn take_waiting(&mut self, limit: usize, echo: &mut Vec<u8>) -> bool {
        let Some(pipe) = self.pipe.as_mut() else {
            return true;
        };
        let mut chunk = [0u8; 1024];
        let start = echo.len();
        while echo.len() - start < limit {
            let room = (limit - (echo.len() - start)).min(chunk.len());
            match pipe.take(&mut chunk[..room]) {
                Ok(Taken::Bytes(n)) => {
                    echo.extend_from_slice(&chunk[..n]);
                    self.buf.extend_from_slice(&chunk[..n]);
                    self.total = self.total.saturating_add(n as u64);
                    let over = self.buf.len().saturating_sub(STDERR_KEEP);
                    self.buf.drain(..over);
                }
                Ok(Taken::Nothing) => return false,
                Ok(Taken::Closed) | Err(_) => {
                    self.pipe = None;
                    return true;
                }
            }
        }
        false
    }
}

/// Copies the agent's stderr to the bridge's own (diagnostics for whoever runs the node, as before) and keeps its last bytes in
/// `kept`, which then owns the stream. The thread waits for bytes on a watcher of its own, outside the lock, and takes them under it.
/// The receiver hears when the stream ended.
///
/// Each taker copies what it took to the bridge's own stderr after letting the lock go, so two chunks (this thread's and a turn's) may
/// reach it in either order: that copy is for whoever reads the node's log; the kept bytes are always in order.
pub(super) fn keep_stderr(r: ChildStderr, kept: Arc<Mutex<Kept>>) -> io::Result<Receiver<()>> {
    let pipe = QuietPipe::new(Box::new(r) as Box<dyn PipeEnd + Send>)?;
    let watch = pipe.watch()?;
    kept.lock().unwrap_or_else(|e| e.into_inner()).pipe = Some(pipe);
    let (tx, rx) = channel();
    std::thread::spawn(move || {
        let mut echo = Vec::new();
        loop {
            let ended = watch.wait().is_err() || {
                let mut k = kept.lock().unwrap_or_else(|e| e.into_inner());
                k.take_waiting(STDERR_ROUND, &mut echo)
            };
            let _ = io::stderr().write_all(&echo);
            echo.clear();
            if ended {
                break;
            }
        }
        kept.lock().unwrap_or_else(|e| e.into_inner()).pipe = None;
        let _ = tx.send(());
    });
    Ok(rx)
}

/// Takes everything that waits in the agent's stderr, in rounds of at most `round` bytes with the lock let go between them, at most
/// [`STDERR_ROUNDS`] rounds (so the newest lines of a flood larger than one round are not left in the pipe), then gives `then` the
/// `Kept` under the same lock as the last round: nothing the agent wrote before it is outside it. A flood past all the rounds reports
/// what was taken by then.
pub(super) fn take_all<T>(kept: &Mutex<Kept>, round: usize, then: impl FnOnce(&Kept) -> T) -> T {
    let mut echo = Vec::new();
    let mut rounds = 1;
    loop {
        let mut k = kept.lock().unwrap_or_else(|e| e.into_inner());
        let ended = k.take_waiting(round, &mut echo);
        if ended || echo.len() < round || rounds >= STDERR_ROUNDS {
            let out = then(&k);
            drop(k);
            let _ = io::stderr().write_all(&echo);
            return out;
        }
        drop(k);
        let _ = io::stderr().write_all(&echo);
        echo.clear();
        rounds += 1;
    }
}

/// Waits a little for an agent whose output ended to exit, then kills it. Its exit code when it exited on its own with one.
pub(super) fn wait_briefly(child: &mut Child) -> Option<i32> {
    let end = Instant::now() + EXIT_WAIT;
    loop {
        match child.try_wait() {
            Ok(Some(status)) => return status.code(),
            Ok(None) if Instant::now() < end => std::thread::sleep(Duration::from_millis(20)),
            _ => {
                let _ = child.kill();
                let _ = child.wait();
                return None;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// t-12371: a flood larger than one round is taken in rounds, so the newest bytes are kept, not left in the pipe.
    #[test]
    fn a_take_of_all_that_waits_goes_round_after_round() -> io::Result<()> {
        let (r, mut w) = std::io::pipe()?;
        let kept = Mutex::new(Kept::with_pipe(r)?);
        w.write_all(b"0123456789abcdefghijklmnopqrstuvwxy")?;
        let (total, kept_bytes) = take_all(&kept, 10, |k| (k.total, k.since(0).to_vec()));
        assert_eq!(total, 35);
        assert_eq!(kept_bytes, b"0123456789abcdefghijklmnopqrstuvwxy");
        drop(w);
        Ok(())
    }

    #[test]
    fn lone_escape_keeps_the_next_line_and_escape() {
        assert_eq!(stderr_tail(b"one\x1b\ntwo", None), "one\ntwo");
        assert_eq!(stderr_tail(b"\x1b\x1b[31mred", None), "red");
    }

    #[test]
    fn stderr_tail_keeps_lines_after_unterminated_escapes_f517136() {
        assert_eq!(
            stderr_tail(b"\x1b]0;ok\x07\nERROR: boom", None),
            "ERROR: boom"
        );
        assert_eq!(
            stderr_tail(b"\x1b[31;1m\nFATAL: disk full", None),
            "FATAL: disk full"
        );
        let osc = stderr_tail(b"\x1b]0;unclosed\nERROR: boom", None);
        let csi = stderr_tail(b"\x1b[31;1\nFATAL: disk full", None);
        assert_eq!(osc, "ERROR: boom", "unterminated OSC swallowed line");
        assert_eq!(csi, "FATAL: disk full", "unterminated CSI swallowed line");
        // A carriage return ends an unterminated OSC too, and an escape inside a CSI starts the next sequence.
        assert_eq!(stderr_tail(b"\x1b]0;t\rERROR", None), "ERROR");
        assert_eq!(stderr_tail(b"\x1b[1\x1b[31mERROR", None), "ERROR");
    }
}
