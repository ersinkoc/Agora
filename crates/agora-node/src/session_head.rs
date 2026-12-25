//! ADR-0154 Amendment A: the head of a session kept as one JSON document (WrongStack's ACP server writes
//! `<project>/acp-sessions/<id>.json`, one object without a final newline, its conversation in `history` after the few keys a list
//! needs). Only the object's own top-level string members are taken, in whatever order they come, from the bytes given (the caller
//! reads at most [`HEAD_BYTES`] from the start of the file); a key inside a nested object or array (`configOptions.cwd`) is never
//! taken for a top-level one, and the conversation itself is never read: the scan stops at the stop key.

/// The most bytes read from the start of one session document: a long list of models may stand before `createdAt`.
pub(crate) const HEAD_BYTES: u64 = 256 * 1024;

/// What the head of one document holds.
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub(crate) struct Head {
    /// The wanted keys found, each with its string value, in the order of `want`.
    pub found: Vec<Option<String>>,
    /// Wanted keys whose string value began in the head but did not end there (a very long first prompt).
    pub cut: Vec<bool>,
}

/// The top-level string members named in `want`, from `bytes` (the start of a JSON object). The scan stops at the first of: every
/// wanted key found, the member named `stop`, the end of the object, the end of `bytes`, or anything that is not JSON. A key taken
/// twice keeps its first value. A wanted key whose value is not a string is not found.
pub(crate) fn read(bytes: &[u8], want: &[&str], stop: &str) -> Head {
    let mut head = Head {
        found: vec![None; want.len()],
        cut: vec![false; want.len()],
    };
    let mut s = Scan { b: bytes, i: 0 };
    s.space();
    if !s.eat(b'{') {
        return head;
    }
    loop {
        s.space();
        let Some(key) = s.string() else {
            return head;
        };
        let Ok(key) = key else {
            return head;
        };
        if key == stop {
            return head;
        }
        s.space();
        if !s.eat(b':') {
            return head;
        }
        s.space();
        let slot = want
            .iter()
            .position(|w| *w == key)
            .filter(|n| head.found[*n].is_none() && !head.cut[*n]);
        if s.peek() == Some(b'"') {
            match s.string() {
                Some(Ok(value)) => {
                    if let Some(n) = slot {
                        head.found[n] = Some(value);
                    }
                }
                // The value runs past the head: what began is not taken.
                None => {
                    if let Some(n) = slot {
                        head.cut[n] = true;
                    }
                    return head;
                }
                Some(Err(())) => return head,
            }
        } else if !s.skip_value() {
            return head;
        }
        if head.found.iter().all(Option::is_some) {
            return head;
        }
        s.space();
        match s.next() {
            Some(b',') => {}
            _ => return head,
        }
    }
}

struct Scan<'a> {
    b: &'a [u8],
    i: usize,
}

impl Scan<'_> {
    fn peek(&self) -> Option<u8> {
        self.b.get(self.i).copied()
    }

    fn next(&mut self) -> Option<u8> {
        let c = self.peek()?;
        self.i += 1;
        Some(c)
    }

    fn eat(&mut self, c: u8) -> bool {
        if self.peek() == Some(c) {
            self.i += 1;
            true
        } else {
            false
        }
    }

    fn space(&mut self) {
        while matches!(self.peek(), Some(b' ' | b'\t' | b'\n' | b'\r')) {
            self.i += 1;
        }
    }

    /// The end of a string that starts here (just past its closing quote), or `None` when the bytes end first.
    fn string_end(&self) -> Option<usize> {
        let mut j = self.i + 1;
        loop {
            match self.b.get(j)? {
                b'\\' => j += 2,
                b'"' => return Some(j + 1),
                _ => j += 1,
            }
        }
    }

    /// A string starting here: `None` when the bytes end inside it, `Some(Err)` when it is not a JSON string.
    fn string(&mut self) -> Option<Result<String, ()>> {
        if self.peek() != Some(b'"') {
            return Some(Err(()));
        }
        let end = self.string_end()?;
        let text = serde_json::from_slice::<String>(&self.b[self.i..end]).map_err(|_| ());
        self.i = end;
        Some(text)
    }

    /// Steps over one value that is not a string (an object, an array, a number, `true`, `false`, `null`), strings inside it included.
    /// `false` when the bytes end inside it or it is not JSON.
    fn skip_value(&mut self) -> bool {
        match self.peek() {
            Some(b'{' | b'[') => {
                let mut depth = 0usize;
                loop {
                    match self.peek() {
                        None => return false,
                        Some(b'"') => match self.string_end() {
                            Some(end) => self.i = end,
                            None => return false,
                        },
                        Some(b'{' | b'[') => {
                            depth += 1;
                            self.i += 1;
                        }
                        Some(b'}' | b']') => {
                            depth -= 1;
                            self.i += 1;
                            if depth == 0 {
                                return true;
                            }
                        }
                        Some(_) => self.i += 1,
                    }
                }
            }
            Some(c) if c == b'-' || c.is_ascii_alphanumeric() => {
                while matches!(self.peek(), Some(c) if c == b'-' || c == b'+' || c == b'.' || c.is_ascii_alphanumeric())
                {
                    self.i += 1;
                }
                // A number or a word cut by the head's end is not known to be whole.
                self.peek().is_some()
            }
            _ => false,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const WANT: [&str; 4] = ["id", "cwd", "createdAt", "title"];

    fn got(h: &Head) -> Vec<Option<&str>> {
        h.found.iter().map(Option::as_deref).collect()
    }

    #[test]
    fn the_four_strings_come_in_any_order_and_the_conversation_is_not_read() {
        let doc = br#"{"title":"fix \"the\" build","modeId":"x","configOptions":{"cwd":"/elsewhere","list":["a","}"]},"cwd":"/w","createdAt":"2026-12-22T10:00:00Z","id":"sess_1","history":[{"role":"user"}]}"#;
        let h = read(doc, &WANT, "history");
        assert_eq!(
            got(&h),
            [
                Some("sess_1"),
                Some("/w"),
                Some("2026-12-22T10:00:00Z"),
                Some("fix \"the\" build")
            ]
        );
    }

    #[test]
    fn a_cwd_inside_a_nested_object_is_never_the_sessions_folder() {
        let doc =
            br#"{"id":"sess_1","configOptions":{"cwd":"/elsewhere"},"history":[],"cwd":"/w"}"#;
        let h = read(doc, &WANT, "history");
        assert_eq!(got(&h)[..2], [Some("sess_1"), None]);
    }

    #[test]
    fn the_scan_stops_at_history_and_at_the_end_of_the_head() {
        let doc = br#"{"id":"sess_1","history":[],"cwd":"/w"}"#;
        assert_eq!(read(doc, &WANT, "history").found[1], None);
        // Cut inside a nested value before the folder: nothing past it.
        let doc = br#"{"id":"sess_1","configOptions":{"models":["a","b"#;
        assert_eq!(
            got(&read(doc, &WANT, "history")),
            [Some("sess_1"), None, None, None]
        );
    }

    #[test]
    fn a_title_cut_by_the_head_is_marked_and_not_taken() {
        let doc = br#"{"id":"sess_1","cwd":"/w","createdAt":"2026-12-22T10:00:00Z","title":"a very long fir"#;
        let h = read(doc, &WANT, "history");
        assert_eq!(
            got(&h),
            [
                Some("sess_1"),
                Some("/w"),
                Some("2026-12-22T10:00:00Z"),
                None
            ]
        );
        assert_eq!(h.cut, [false, false, false, true]);
    }

    #[test]
    fn what_is_not_a_json_object_gives_nothing() {
        for doc in [&b""[..], b"[1]", b"{\"id\" 1}", b"{\"id\":\"a\"x", b"\xff"] {
            let h = read(doc, &WANT, "history");
            assert!(h.found.iter().all(Option::is_none) || h.found[0].as_deref() == Some("a"));
        }
        let h = read(br#"{"id":7,"cwd":"/w"}"#, &WANT, "history");
        assert_eq!(got(&h)[..2], [None, Some("/w")]);
    }

    #[test]
    fn the_first_of_a_key_given_twice_is_kept() {
        let h = read(br#"{"id":"a","id":"b","cwd":"/w"}"#, &WANT, "history");
        assert_eq!(h.found[0].as_deref(), Some("a"));
    }
}
