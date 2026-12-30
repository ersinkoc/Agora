//! A line of the agent's that is longer than [`MAX_LINE`] (t-17598): it is read to its end and dropped, and only what is needed to go on
//! without it is kept: its `id`, its `method` and its length. Nobody then waits for ever for an answer that came in such a line.

use super::*;

/// The longest key, id or method kept. The bridge's own ids are numbers.
const WORD_MAX: usize = 256;

/// What stays of a line that was too long.
#[derive(Debug, PartialEq)]
pub(super) struct Long {
    /// `Null` when it has none, or none that could be read.
    pub id: Value,
    pub method: Option<String>,
    pub bytes: u64,
}

/// Finds a JSON object's own `id` and `method`, wherever they stand in it, as its bytes pass by. Nothing else of it is kept.
#[derive(Default)]
struct Skim {
    depth: u64,
    string: bool,
    escape: bool,
    /// Behind the colon of one of the object's own keys.
    value: bool,
    /// The key or value being read, as written; one byte over [`WORD_MAX`] when it is longer.
    word: Vec<u8>,
    key: Option<String>,
    /// The object was closed.
    ended: bool,
    /// It is no JSON object after all.
    broken: bool,
    id: Value,
    method: Option<String>,
}

impl Skim {
    fn keep(&mut self, b: u8) {
        if self.depth == 1 && self.word.len() <= WORD_MAX {
            self.word.push(b);
        }
    }

    /// The word read, when it is a whole JSON value of an ordinary length.
    fn word(&mut self) -> Option<Value> {
        let word = std::mem::take(&mut self.word);
        (word.len() <= WORD_MAX)
            .then(|| serde_json::from_slice(&word).ok())
            .flatten()
    }

    fn end_value(&mut self) {
        let word = self.word();
        if !std::mem::take(&mut self.value) {
            return;
        }
        match self.key.take().as_deref() {
            Some("id") => self.id = word.unwrap_or_default(),
            Some("method") => self.method = word.and_then(|w| w.as_str().map(str::to_string)),
            _ => {}
        }
    }

    fn feed(&mut self, bytes: &[u8]) {
        for &b in bytes {
            if self.string {
                self.keep(b);
                match b {
                    _ if self.escape => self.escape = false,
                    b'\\' => self.escape = true,
                    b'"' => self.string = false,
                    _ => {}
                }
                continue;
            }
            if b.is_ascii_whitespace() {
                // Between two words it stays, so that `1 2` is not read as 12.
                if !matches!(self.word.last(), None | Some(b' ')) {
                    self.keep(b' ');
                }
                continue;
            }
            // Noise, or something behind the object's end.
            if self.broken || (self.depth == 0 && (self.ended || b != b'{')) {
                self.broken = true;
                return;
            }
            match b {
                b'"' => {
                    self.string = true;
                    self.keep(b);
                }
                b'{' | b'[' => {
                    self.keep(b);
                    self.depth += 1;
                }
                b'}' | b']' => {
                    if self.depth == 1 {
                        self.end_value();
                        self.ended = true;
                    }
                    self.depth -= 1;
                }
                b':' if self.depth == 1 && !self.value => {
                    self.key = self.word().and_then(|w| w.as_str().map(str::to_string));
                    self.value = true;
                }
                b',' if self.depth == 1 => self.end_value(),
                _ => self.keep(b),
            }
        }
    }

    fn done(self, bytes: u64) -> Long {
        let whole = self.ended && !self.broken;
        Long {
            id: if whole { self.id } else { Value::Null },
            method: self.method.filter(|_| whole),
            bytes,
        }
    }
}

/// Reads on to the end of the line that begins with `start`, keeping none of it. `true` when the input ended with it.
pub(super) fn skip<R: BufRead>(reader: &mut R, start: Vec<u8>) -> (Long, bool) {
    let mut skim = Skim::default();
    skim.feed(&start);
    let mut bytes = start.len() as u64;
    drop(start);
    loop {
        let chunk = match reader.fill_buf() {
            Err(e) if e.kind() == io::ErrorKind::Interrupted => continue,
            Ok(chunk) if !chunk.is_empty() => chunk,
            Ok(_) | Err(_) => return (skim.done(bytes), true),
        };
        let line = chunk.iter().position(|b| *b == b'\n');
        let part = &chunk[..line.unwrap_or(chunk.len())];
        skim.feed(part);
        bytes += part.len() as u64;
        let used = part.len() + usize::from(line.is_some());
        reader.consume(used);
        if line.is_some() {
            return (skim.done(bytes), false);
        }
    }
}

impl<W: Write> Bridge<W> {
    /// The agent sent a line too long to read. The conversation says so at that place and goes on; whoever waits for its answer, here or
    /// in the agent, gets one: a question of the agent's is refused, and an answer counts as failed.
    pub(super) fn too_long(&mut self, long: Long) -> io::Result<()> {
        let method = long.method.as_deref();
        let answers = method.is_none()
            && long
                .id
                .as_u64()
                .is_some_and(|n| self.waiting.contains_key(&n));
        let known = match method {
            Some(m @ ("session/update" | "session/request_permission")) => m,
            _ if answers => "",
            _ => "other",
        };
        let params = json!({"method": known, "bytes": long.bytes.to_string()});
        if known != "other" {
            self.flush_text()?;
            // While a conversation is read back, the message is one of its own.
            let read_back = self.waiting.values().find_map(|request| match request {
                Waiting::NewSession { resume_id, .. } => resume_id.clone(),
                _ => None,
            });
            let sid = read_back.or_else(|| self.session.clone());
            let notice = json!({"code": "adapter.line_too_long", "params": notice_params(&params)});
            self.note(
                "chat/append",
                json!({"sessionId": sid.unwrap_or_default(), "notice": notice}),
            )?;
        }
        self.log_reason("WARN", "adapter.line_too_long", &params)?;
        match method {
            // It said something, though nobody can read it: the turn was not an empty one. If it was a tool's last word, that call stays
            // open here until the turn ends: a later question may still name it, and what it asked is then shown.
            Some("session/update") => self.said = true,
            Some("session/request_permission") if !long.id.is_null() => {
                self.cancel_permission(long.id);
            }
            Some(_) if !long.id.is_null() => {
                self.send_agent(&json!({"jsonrpc": "2.0", "id": long.id,
                    "error": {"code": -32600, "message": "message too long"}}));
            }
            None if answers => self.handle_agent(&json!({"jsonrpc": "2.0", "id": long.id,
                "error": {"code": -32603, "message": "line_too_long"}}))?,
            _ => {}
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn read(line: &str, chunk: usize) -> Long {
        let mut reader = BufReader::with_capacity(chunk, line.as_bytes());
        let (long, end) = skip(&mut reader, Vec::new());
        assert!(!end || !line.contains('\n'));
        long
    }

    #[test]
    fn the_id_and_the_method_count_at_the_top_level_only_also_behind_the_long_part() {
        let filler = "x".repeat(700);
        let nested = r#"{"id":99,"method":"no","a":["}","\\\"",{"id":98}]}"#;
        for (line, id, method) in [
            (
                format!(r#"{{"jsonrpc":"2.0","id":7,"result":{nested}}}"#),
                json!(7),
                None,
            ),
            (
                format!(r#"{{"result":{nested}, "t":"{filler}" , "id" : 7 }}"#),
                json!(7),
                None,
            ),
            (
                format!(r#"{{"params":{nested},"method":"session/update"}}"#),
                Value::Null,
                Some("session/update"),
            ),
            (
                format!(r#"{{"id":"a\"b","params":"\"id\":5,{filler}","method":"m"}}"#),
                json!("a\"b"),
                Some("m"),
            ),
            // No id that a request can have, one too long to keep, none at all.
            (
                format!(r#"{{"id":{nested},"result":1}}"#),
                Value::Null,
                None,
            ),
            (
                format!(r#"{{"id":"{filler}","result":1}}"#),
                Value::Null,
                None,
            ),
            (format!(r#"{{"result":{nested}}}"#), Value::Null, None),
            // Two words where one belongs, and spaces around one.
            (
                format!(r#"{{"id": 1 2,"result":"{filler}"}}"#),
                Value::Null,
                None,
            ),
            (
                format!("{{\"id\" \t: {} 7 \r,\"result\":1}}", " ".repeat(600)),
                json!(7),
                None,
            ),
            // Not one whole object: nothing in it is believed.
            (format!(r#"{{"id":7,"result":"{filler}"#), Value::Null, None),
            (format!(r#"{{"id":7}} {filler}"#), Value::Null, None),
            (format!(r#"[{{"id":7}}]{filler}"#), Value::Null, None),
            (format!(r#"loading "id":7 {filler}"#), Value::Null, None),
        ] {
            for chunk in [1, 7, 4096] {
                let long = read(&format!("{line}\nnext"), chunk);
                assert_eq!((&long.id, long.method.as_deref()), (&id, method), "{line}");
                assert_eq!(long.bytes, line.len() as u64);
            }
        }
    }

    #[test]
    fn the_next_line_is_read_whole_and_an_end_without_a_newline_is_seen() {
        let mut reader = BufReader::with_capacity(5, &b"tail\nnext\n"[..]);
        assert!(!skip(&mut reader, b"start ".to_vec()).1);
        let mut next = String::new();
        assert_eq!(reader.read_line(&mut next).ok(), Some(5));
        assert_eq!(next, "next\n");
        assert!(skip(&mut reader, b"start".to_vec()).1);
    }

    #[test]
    fn a_line_of_64_mib_is_read_to_its_end_and_its_id_found_with_only_a_word_kept() {
        const SIZE: u64 = 64 * 1024 * 1024;
        let mut skim = Skim::default();
        skim.feed(br#"{"result":""#);
        let part = [b'x'; 64 * 1024];
        for _ in 0..SIZE / part.len() as u64 {
            skim.feed(&part);
            assert!(skim.word.capacity() <= 2 * (WORD_MAX + 1));
        }
        skim.feed(br#"","id":7}"#);
        assert_eq!(skim.done(SIZE).id, json!(7));

        // The same through the reader, which has a small buffer and hands on nothing of the line.
        let line = (&br#"{"result":""#[..])
            .chain(io::repeat(b'x').take(SIZE))
            .chain(&b"\",\"id\":7}\nnext"[..]);
        let mut reader = BufReader::with_capacity(4096, line);
        let (long, end) = skip(&mut reader, Vec::new());
        assert_eq!((long.id, end), (json!(7), false));
        assert_eq!(long.bytes, SIZE + 11 + 9);
    }

    #[test]
    fn a_line_cut_in_the_middle_of_a_string_escape_is_read_on_as_one_string() {
        // The part already read ends behind the backslash: the quote that follows does not end the string.
        let line = br#"{"a":"x\", \"id\": 5, \\","id":7}"#;
        for at in 0..line.len() {
            let (start, rest) = line.split_at(at);
            let (long, _) = skip(&mut BufReader::new(rest), start.to_vec());
            assert_eq!(long.id, json!(7), "cut at {at}");
        }
        // Ended there for good: not a whole object.
        let (long, end) = skip(
            &mut BufReader::new(&b""[..]),
            br#"{"id":7,"a":"x\"#.to_vec(),
        );
        assert_eq!((long.id, end), (Value::Null, true));
    }
}
