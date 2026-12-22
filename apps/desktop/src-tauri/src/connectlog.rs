//! t-4542: the shell's record of how it came to connect to a hub. Twice on WHITE the app saved the hub `agora desktop` asked for with
//! nobody pressing Connect (docs/backlog/follow-ups.md), and by the code only `connect` writes `hub.json`. So each start of the app, each
//! `connect` with its cause (the form's submit, the saved hub's own start, or another caller), how it ended, and each write of `hub.json`
//! is one line in `connect.log` beside `hub.json`, with the process id: two app processes, or a connect nobody asked for, show there.
//!
//! A line is `<unix ms> pid=<pid> <event> key=value…`. The hub's address is the only value from outside: only its scheme, host, port and
//! path are written, as one line of printable text ([`clean`]); no certificate, token or page address is. The file is the user's only, as
//! `hub.json` is, and kept under [`MAX_BYTES`]: past it, the old lines move to `connect.log.1` (one generation).

use std::io::Write;
use std::path::Path;

/// The log's file name, beside `hub.json`.
pub const FILE: &str = "connect.log";
/// The size past which the log starts again (the old lines kept once, in `connect.log.1`).
pub const MAX_BYTES: u64 = 256 * 1024;
/// The longest address written; a longer one is cut.
const MAX_HUB: usize = 200;

/// Why `connect` was called, as the connect screen says: only these words are written, anything else is `other`.
pub fn cause(word: Option<&str>) -> &'static str {
    match word {
        Some("submit") => "submit",
        Some("saved") => "saved",
        Some("cancel") => "cancel",
        _ => "other",
    }
}

/// How a failed `connect` ended, as its stable code: only the connect screen's codes are written, anything else is `other`.
pub fn code(error: &str) -> &'static str {
    match error {
        "unreachable" => "unreachable",
        "kept-off" => "kept-off",
        "untrusted" => "untrusted",
        "failed" => "failed",
        _ => "other",
    }
}

/// A hub address as written: only its scheme, host, port and path. What a pasted link can carry besides (a `user:password@`, a
/// `?query`, a `#fragment`, where a join or pairing link keeps its token) is dropped, then control characters and spaces (so a line stays
/// one line with no forged fields); at most [`MAX_HUB`] characters, `-` when nothing is left.
pub fn clean(hub: &str) -> String {
    let hub = hub.trim();
    let hub = &hub[..hub.find(['?', '#']).unwrap_or(hub.len())];
    let (scheme, rest) = match hub.find("://") {
        Some(at) => hub.split_at(at + 3),
        None => ("", hub),
    };
    let authority_end = rest.find('/').unwrap_or(rest.len());
    let rest = match rest[..authority_end].rfind('@') {
        Some(at) => &rest[at + 1..],
        None => rest,
    };
    let kept: String = scheme
        .chars()
        .chain(rest.chars())
        .filter(|c| !c.is_control() && !c.is_whitespace())
        .take(MAX_HUB)
        .collect();
    if kept.is_empty() {
        "-".to_string()
    } else {
        kept
    }
}

/// One line: the time, this process and the event with its fields, in order.
pub fn line(unix_ms: u128, pid: u32, event: &str, fields: &[(&str, &str)]) -> String {
    let mut s = format!("{unix_ms} pid={pid} {event}");
    for (k, v) in fields {
        s.push(' ');
        s.push_str(k);
        s.push('=');
        s.push_str(v);
    }
    s.push('\n');
    s
}

/// Appends `text` to the log in `dir`, first moving a log past [`MAX_BYTES`] to `connect.log.1`. The log is opened as `hub.json` is
/// written, the user's only ([`agora_platform::open_append_private`]: `0o600` on Unix, an owner-only ACL on Windows, no link followed).
/// Errors are the caller's to ignore: a log that cannot be written never stops a connect.
pub fn append(dir: &Path, text: &str) -> std::io::Result<()> {
    let path = dir.join(FILE);
    if std::fs::metadata(&path).is_ok_and(|m| m.len() > MAX_BYTES) {
        let _ = std::fs::rename(&path, dir.join(format!("{FILE}.1")));
    }
    agora_platform::open_append_private(&path)?.write_all(text.as_bytes())
}

/// Writes one event to the log in `dir` (and to standard error, where a terminal that started the app sees it), now, for this process.
pub fn record(dir: Option<&Path>, event: &str, fields: &[(&str, &str)]) {
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis())
        .unwrap_or(0);
    let text = line(now, std::process::id(), event, fields);
    eprint!("connect log: {text}");
    if let Some(dir) = dir {
        let _ = append(dir, &text);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_the_known_causes_are_written() {
        assert_eq!(cause(Some("submit")), "submit");
        assert_eq!(cause(Some("saved")), "saved");
        assert_eq!(cause(Some("cancel")), "cancel");
        assert_eq!(cause(Some("Submit")), "other");
        assert_eq!(cause(Some("submit cause=saved")), "other");
        assert_eq!(cause(None), "other");
        assert_eq!(code("untrusted"), "untrusted");
        assert_eq!(code("Os { code: 5, kind: PermissionDenied }"), "other");
    }

    #[test]
    fn an_address_stays_one_line_of_its_own_fields() {
        assert_eq!(clean("localhost:17446"), "localhost:17446");
        assert_eq!(
            clean("hub:1\n123 pid=1 saved hub=x"),
            "hub:1123pid=1savedhub=x"
        );
        assert_eq!(clean(" \t\r\n"), "-");
        // A pasted link keeps only where it points: no user and password, query or fragment (a join link's token lives there).
        assert_eq!(
            clean("https://u:p@hub:7443/x?token=s#join=t"),
            "https://hub:7443/x"
        );
        assert_eq!(clean("u@hub:7443"), "hub:7443");
        assert_eq!(clean("hub:7443#pair=secret"), "hub:7443");
        assert_eq!(clean("hub:7443/a@b"), "hub:7443/a@b");
        assert_eq!(clean("?token=only"), "-");
        assert_eq!(clean(&"h".repeat(500)).len(), MAX_HUB);
    }

    #[test]
    fn a_line_names_the_time_the_process_and_the_event() {
        assert_eq!(
            line(
                1_796_000_000_000,
                4242,
                "connect",
                &[("cause", "saved"), ("hub", "h:1")]
            ),
            "1796000000000 pid=4242 connect cause=saved hub=h:1\n"
        );
        assert_eq!(line(5, 1, "start", &[]), "5 pid=1 start\n");
    }

    #[test]
    fn the_log_is_appended_to_and_starts_again_past_its_size() {
        let dir = std::env::temp_dir().join(format!("agora-connect-log-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        append(&dir, "a\n").unwrap();
        append(&dir, "b\n").unwrap();
        assert_eq!(std::fs::read_to_string(dir.join(FILE)).unwrap(), "a\nb\n");
        std::fs::write(dir.join(FILE), vec![b'x'; MAX_BYTES as usize + 1]).unwrap();
        append(&dir, "c\n").unwrap();
        assert_eq!(std::fs::read_to_string(dir.join(FILE)).unwrap(), "c\n");
        assert_eq!(
            std::fs::metadata(dir.join(format!("{FILE}.1")))
                .unwrap()
                .len(),
            MAX_BYTES + 1
        );
        let _ = std::fs::remove_dir_all(&dir);
    }
}
