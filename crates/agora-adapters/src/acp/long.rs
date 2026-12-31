//! A line of the agent's that is longer than [`MAX_LINE`] (t-17598): it is read to its end and dropped, and only what is needed to go on
//! without it is kept: its `id`, its `method` and its length. Nobody then waits for ever for an answer that came in such a line.

use super::*;

/// The longest key, id or method kept. The bridge's own ids are numbers.
const WORD_MAX: usize = 256;
/// Raw JSON bytes kept for `toolCallId`: enough for a 256-byte decoded string even when every byte is `\u00XX`-escaped, plus its two
/// quotes, so the limit matches `ask.rs`'s decoded 256-byte limit. (An id of 256 escapes plus a blank before the comma may stay unread.)
const CALL_WORD_MAX: usize = 256 * 6 + 2;
/// Raw JSON bytes kept for `sessionId`: matches [`fit::SESSION_ID_MAX`] decoded bytes even when every byte is `\u00XX`-escaped.
/// (A `sessionId` of [`fit::SESSION_ID_MAX`] escapes plus a blank before the comma may stay unread, ending nothing.)
const SESSION_WORD_MAX: usize = fit::SESSION_ID_MAX * 6 + 2;
/// Maximum JSON nesting tracked on the bracket stack; deeper lines still keep `id`/`method` but never end a tool step.
const DEPTH_MAX: usize = 1024;

/// What stays of a line that was too long.
#[derive(Debug, PartialEq)]
pub(super) struct Long {
    /// `Null` when it has none, or none that could be read.
    pub id: Value,
    pub method: Option<String>,
    /// `(session_id, tool_call_id)` when a dropped `session/update` line ended a tool step (`status`: `"completed"` or `"failed"`).
    /// `session_id` is `None` only when the `sessionId` key was absent from `params`; a present but unreadable `sessionId` leaves
    /// `ended_call` as `None`.
    pub ended_call: Option<(Option<String>, String)>,
    pub bytes: u64,
}

/// Finds a JSON object's own `id` and `method`, and the `toolCallId` (and `sessionId`) of a `params.update` that ended a tool step,
/// wherever they stand in it, as its bytes pass by. Nothing else of it is kept. When in doubt (repeated key, mismatched bracket,
/// unreadable session id, nesting over [`DEPTH_MAX`]), `ended_call` is `None`.
#[derive(Default)]
struct Skim {
    depth: u64,
    string: bool,
    escape: bool,
    /// Bracket stack (`b'{'` / `b'['`) up to [`DEPTH_MAX`] to verify matching delimiters for `ended_call`.
    stack: Vec<u8>,
    /// Set when anything makes `ended_call` uncertain (repeated key, mismatched bracket, or nesting over [`DEPTH_MAX`]).
    call_broken: bool,
    /// Behind the colon of one of the object's own keys.
    value: bool,
    /// Inside `params` (a JSON object at depth 2).
    in_params: bool,
    value2: bool,
    key2: Option<String>,
    /// Inside `params.update` (a JSON object at depth 3).
    in_update: bool,
    value3: bool,
    key3: Option<String>,
    /// The key or value being read, as written; one byte over [`Self::word_limit`] when it is longer.
    word: Vec<u8>,
    key: Option<String>,
    /// The object was closed.
    ended: bool,
    /// It is no JSON object after all.
    broken: bool,
    id: Value,
    method: Option<String>,
    seen_method: bool,
    seen_params: bool,
    seen_params_obj: bool,
    seen_update: bool,
    seen_update_obj: bool,
    seen_session_id: bool,
    /// `None` = absent; `Some(Some(s))` = surely read string; `Some(None)` = present but unreadable.
    session_id: Option<Option<String>>,
    seen_session_update: bool,
    seen_tool_call_id: bool,
    seen_tool_status: bool,
    session_update: Option<String>,
    tool_call_id: Option<String>,
    tool_status: Option<String>,
}

impl Skim {
    fn word_limit(&self) -> usize {
        if self.depth == 2
            && self.in_params
            && self.value2
            && self.key2.as_deref() == Some("sessionId")
        {
            SESSION_WORD_MAX
        } else if self.depth == 3
            && self.in_update
            && self.value3
            && self.key3.as_deref() == Some("toolCallId")
        {
            CALL_WORD_MAX
        } else {
            WORD_MAX
        }
    }

    fn keep(&mut self, b: u8) {
        let wanted = self.depth == 1
            || (self.depth == 2 && self.in_params)
            || (self.depth == 3 && self.in_update);
        if wanted && self.word.len() <= self.word_limit() {
            self.word.push(b);
        }
    }

    /// The word read, when it is a whole JSON value of an ordinary length.
    fn word(&mut self, limit: usize) -> Option<Value> {
        let word = std::mem::take(&mut self.word);
        (word.len() <= limit)
            .then(|| serde_json::from_slice(&word).ok())
            .flatten()
    }

    fn end_value(&mut self) {
        let word = self.word(WORD_MAX);
        if !std::mem::take(&mut self.value) {
            return;
        }
        match self.key.take().as_deref() {
            Some("id") => self.id = word.unwrap_or_default(),
            Some("method") => {
                if self.seen_method {
                    self.call_broken = true;
                }
                self.seen_method = true;
                self.method = word.and_then(|w| w.as_str().map(str::to_string));
            }
            _ => {}
        }
    }

    fn end_params_value(&mut self) {
        let limit = if self.key2.as_deref() == Some("sessionId") {
            SESSION_WORD_MAX
        } else {
            WORD_MAX
        };
        let word = self.word(limit);
        if !std::mem::take(&mut self.value2) {
            return;
        }
        if self.key2.take().as_deref() == Some("sessionId") {
            if self.seen_session_id {
                self.call_broken = true;
            }
            self.seen_session_id = true;
            self.session_id = Some(word.and_then(|w| w.as_str().map(str::to_string)));
        }
    }

    fn end_update_value(&mut self) {
        let limit = if self.key3.as_deref() == Some("toolCallId") {
            CALL_WORD_MAX
        } else {
            WORD_MAX
        };
        let word = self.word(limit);
        if !std::mem::take(&mut self.value3) {
            return;
        }
        match self.key3.take().as_deref() {
            Some("sessionUpdate") => {
                if self.seen_session_update {
                    self.call_broken = true;
                }
                self.seen_session_update = true;
                self.session_update = word.and_then(|w| w.as_str().map(str::to_string));
            }
            Some("toolCallId") => {
                if self.seen_tool_call_id {
                    self.call_broken = true;
                }
                self.seen_tool_call_id = true;
                self.tool_call_id = word.and_then(|w| w.as_str().map(str::to_string));
            }
            Some("status") => {
                if self.seen_tool_status {
                    self.call_broken = true;
                }
                self.seen_tool_status = true;
                self.tool_status = word.and_then(|w| w.as_str().map(str::to_string));
            }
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
                    if self.stack.len() < DEPTH_MAX {
                        self.stack.push(b);
                    } else {
                        self.call_broken = true;
                    }
                    let enters_params = b == b'{'
                        && self.depth == 1
                        && self.value
                        && self.key.as_deref() == Some("params");
                    let enters_update = b == b'{'
                        && self.depth == 2
                        && self.in_params
                        && self.value2
                        && self.key2.as_deref() == Some("update");
                    if enters_params {
                        if self.seen_params_obj {
                            self.call_broken = true;
                        }
                        self.seen_params_obj = true;
                        self.in_params = true;
                        self.word.clear();
                    } else if enters_update {
                        if self.seen_update_obj {
                            self.call_broken = true;
                        }
                        self.seen_update_obj = true;
                        self.in_update = true;
                        self.word.clear();
                    } else {
                        self.keep(b);
                    }
                    self.depth += 1;
                }
                b'}' | b']' => {
                    let want = if b == b'}' { b'{' } else { b'[' };
                    if self.stack.pop() != Some(want) {
                        self.call_broken = true;
                    }
                    if self.depth == 1 {
                        self.end_value();
                        self.ended = true;
                    } else if self.depth == 2 && self.in_params {
                        self.end_params_value();
                        self.in_params = false;
                    } else if self.depth == 3 && self.in_update {
                        self.end_update_value();
                        self.in_update = false;
                    }
                    self.depth -= 1;
                }
                b':' if self.depth == 1 && !self.value => {
                    self.key = self
                        .word(WORD_MAX)
                        .and_then(|w| w.as_str().map(str::to_string));
                    if self.key.as_deref() == Some("params") {
                        if self.seen_params {
                            self.call_broken = true;
                        }
                        self.seen_params = true;
                    }
                    self.value = true;
                }
                b':' if self.depth == 2 && self.in_params && !self.value2 => {
                    self.key2 = self
                        .word(WORD_MAX)
                        .and_then(|w| w.as_str().map(str::to_string));
                    if self.key2.as_deref() == Some("update") {
                        if self.seen_update {
                            self.call_broken = true;
                        }
                        self.seen_update = true;
                    }
                    self.value2 = true;
                }
                b':' if self.depth == 3 && self.in_update && !self.value3 => {
                    self.key3 = self
                        .word(WORD_MAX)
                        .and_then(|w| w.as_str().map(str::to_string));
                    self.value3 = true;
                }
                b',' if self.depth == 1 => self.end_value(),
                b',' if self.depth == 2 && self.in_params => self.end_params_value(),
                b',' if self.depth == 3 && self.in_update => self.end_update_value(),
                _ => self.keep(b),
            }
        }
    }

    fn done(self, bytes: u64) -> Long {
        let whole = self.ended && !self.broken;
        let session_id = match self.session_id {
            None => Some(None),
            Some(Some(s)) => Some(Some(s)),
            Some(None) => None,
        };
        let ended_call = (whole
            && !self.call_broken
            && self.stack.is_empty()
            && self.method.as_deref() == Some("session/update")
            && matches!(
                self.session_update.as_deref(),
                Some("tool_call" | "tool_call_update")
            )
            && matches!(self.tool_status.as_deref(), Some("completed" | "failed")))
        .then(|| {
            let sid = session_id?;
            let id = self.tool_call_id?;
            (!id.is_empty() && id.len() <= 256).then_some((sid, id))
        })
        .flatten();
        Long {
            id: if whole { self.id } else { Value::Null },
            method: self.method.filter(|_| whole),
            ended_call,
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
            // It said something, though nobody can read it: the turn was not an empty one. If it was a tool step's end for this
            // bridge's own session and its id was read surely, end that step here so silence can still be told later in the same
            // turn (t-17598). Foreign sessions and history replays end nothing, and the dropped content stays dropped.
            Some("session/update") => {
                self.said = true;
                if let Some((session_id, id)) = long.ended_call.as_ref() {
                    if session_id
                        .as_deref()
                        .is_none_or(|s| self.session.as_deref() == Some(s))
                    {
                        self.calls.end(id);
                    }
                }
            }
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

    /// t-18292 (t-17598 follow-up): a dropped `session/update` line that ended a tool step (`completed` / `failed`) still ends that
    /// exact step (also when the huge field stands before `status` or `toolCallId`, and for ids at `ask.rs`'s 256-byte decoded limit),
    /// while a non-end line, a truncated object, a wrong method, a repeated key, a mismatched bracket, an unreadable `sessionId`, or a
    /// too-long id ends nothing.
    #[test]
    fn a_too_long_tool_end_keeps_only_the_exact_ended_call_id() {
        let filler = "x".repeat(700);
        let id_255 = "a".repeat(255);
        let id_43_escaped = r"\u0061".repeat(43);
        let id_43_decoded = "a".repeat(43);
        let sid_257_escaped = r"\u0061".repeat(257);
        let sid_257_decoded = "a".repeat(257);
        let id_257 = "a".repeat(257);
        for (line, expected) in [
            (
                format!(
                    r#"{{"jsonrpc":"2.0","method":"session/update","params":{{"sessionId":"s1","update":{{"sessionUpdate":"tool_call_update","toolCallId":"t1","status":"completed","rawOutput":"{filler}"}}}}}}"#
                ),
                Some((Some("s1"), "t1")),
            ),
            (
                format!(
                    r#"{{"jsonrpc":"2.0","params":{{"update":{{"rawOutput":"{filler}","status":"failed","toolCallId":"t1","sessionUpdate":"tool_call_update"}}}},"method":"session/update"}}"#
                ),
                Some((None, "t1")),
            ),
            // Decoded id of 255 letters (raw JSON 257 bytes with quotes).
            (
                format!(
                    r#"{{"jsonrpc":"2.0","method":"session/update","params":{{"sessionId":"s1","update":{{"sessionUpdate":"tool_call_update","toolCallId":"{id_255}","status":"completed","rawOutput":"{filler}"}}}}}}"#
                ),
                Some((Some("s1"), id_255.as_str())),
            ),
            // 43 `\u0061` escapes (raw JSON > 256 bytes, decoded 43 bytes).
            (
                format!(
                    r#"{{"jsonrpc":"2.0","method":"session/update","params":{{"sessionId":"s1","update":{{"sessionUpdate":"tool_call_update","toolCallId":"{id_43_escaped}","status":"completed","rawOutput":"{filler}"}}}}}}"#
                ),
                Some((Some("s1"), id_43_decoded.as_str())),
            ),
            // `sessionId` of 257 `\u0061` escapes (over `CALL_WORD_MAX`, under `SESSION_WORD_MAX`) is read cleanly.
            (
                format!(
                    r#"{{"jsonrpc":"2.0","method":"session/update","params":{{"sessionId":"{sid_257_escaped}","update":{{"sessionUpdate":"tool_call_update","toolCallId":"t1","status":"completed","rawOutput":"{filler}"}}}}}}"#
                ),
                Some((Some(sid_257_decoded.as_str()), "t1")),
            ),
            // Decoded id of 257 bytes is over `ask.rs`'s limit: ends nothing.
            (
                format!(
                    r#"{{"jsonrpc":"2.0","method":"session/update","params":{{"sessionId":"s1","update":{{"sessionUpdate":"tool_call_update","toolCallId":"{id_257}","status":"completed"}}}}}}"#
                ),
                None,
            ),
            // Repeated `params` with `null` alone (no repeated `update` covering for it): ends nothing.
            (
                format!(
                    r#"{{"jsonrpc":"2.0","method":"session/update","params":{{"sessionId":"s1","update":{{"sessionUpdate":"tool_call_update","toolCallId":"t1","status":"completed"}}}},"params":null,"x":"{filler}"}}"#
                ),
                None,
            ),
            // Repeated `update` with `null` or `[]`, or repeated `params` with `null`: ends nothing.
            (
                format!(
                    r#"{{"jsonrpc":"2.0","method":"session/update","params":{{"sessionId":"s1","update":{{"sessionUpdate":"tool_call_update","toolCallId":"t1","status":"completed"}},"update":null,"rawOutput":"{filler}"}}}}"#
                ),
                None,
            ),
            (
                format!(
                    r#"{{"jsonrpc":"2.0","method":"session/update","params":{{"sessionId":"s1","update":{{"sessionUpdate":"tool_call_update","toolCallId":"t1","status":"completed"}},"update":[]}},"params":null,"x":"{filler}"}}"#
                ),
                None,
            ),
            // Repeated `update` object: ends nothing (must not leak status from first into second).
            (
                format!(
                    r#"{{"jsonrpc":"2.0","method":"session/update","params":{{"sessionId":"s1","update":{{"sessionUpdate":"tool_call_update","toolCallId":"t1","status":"completed"}},"update":{{"sessionUpdate":"tool_call_update","toolCallId":"t2","rawOutput":"{filler}"}}}}}}"#
                ),
                None,
            ),
            // Mismatched bracket (`]` closing `{`): ends nothing.
            (
                format!(
                    r#"{{"jsonrpc":"2.0","method":"session/update","params":{{"sessionId":"s1","update":{{"sessionUpdate":"tool_call_update","toolCallId":"t1","status":"completed","rawOutput":"{filler}"]}}}}"#
                ),
                None,
            ),
            // Present but unreadable `sessionId`: ends nothing (distinct from absent).
            (
                format!(
                    r#"{{"jsonrpc":"2.0","method":"session/update","params":{{"sessionId":123,"update":{{"sessionUpdate":"tool_call_update","toolCallId":"t1","status":"completed","rawOutput":"{filler}"}}}}}}"#
                ),
                None,
            ),
            // Not an end (`in_progress`).
            (
                format!(
                    r#"{{"jsonrpc":"2.0","method":"session/update","params":{{"update":{{"sessionUpdate":"tool_call_update","toolCallId":"t1","status":"in_progress","rawOutput":"{filler}"}}}}}}"#
                ),
                None,
            ),
            // Not a tool update.
            (
                format!(
                    r#"{{"jsonrpc":"2.0","method":"session/update","params":{{"update":{{"sessionUpdate":"agent_message_chunk","toolCallId":"t1","status":"completed","content":"{filler}"}}}}}}"#
                ),
                None,
            ),
            // Wrong method.
            (
                format!(
                    r#"{{"jsonrpc":"2.0","method":"other/update","params":{{"update":{{"sessionUpdate":"tool_call_update","toolCallId":"t1","status":"completed","rawOutput":"{filler}"}}}}}}"#
                ),
                None,
            ),
            // Nested decoy inside `rawInput` must not be read.
            (
                format!(
                    r#"{{"jsonrpc":"2.0","method":"session/update","params":{{"update":{{"sessionUpdate":"tool_call_update","toolCallId":"t1","rawInput":{{"sessionUpdate":"tool_call_update","toolCallId":"t10","status":"completed"}},"rawOutput":"{filler}"}}}}}}"#
                ),
                None,
            ),
            // Too-long id ends nothing.
            (
                format!(
                    r#"{{"jsonrpc":"2.0","method":"session/update","params":{{"update":{{"sessionUpdate":"tool_call_update","toolCallId":"{filler}","status":"completed"}}}}}}"#
                ),
                None,
            ),
            // Truncated object ends nothing.
            (
                format!(
                    r#"{{"jsonrpc":"2.0","method":"session/update","params":{{"update":{{"sessionUpdate":"tool_call_update","toolCallId":"t1","status":"completed","rawOutput":"{filler}"#
                ),
                None,
            ),
        ] {
            for chunk in [1, 13, 4096] {
                let long = read(&format!("{line}\nnext"), chunk);
                let got = long
                    .ended_call
                    .as_ref()
                    .map(|(sid, id)| (sid.as_deref(), id.as_str()));
                assert_eq!(got, expected, "{line}");
            }
        }
    }

    /// t-18292 (t-17598 follow-up): through the real `read_lines` reader at the real `MAX_LINE` limit, a tool step whose end line is
    /// too long still frees `b.calls` so silence is told in the same turn; a foreign session (`s2`), a non-end line, and a like id
    /// (`t10`) leave the open step alone.
    #[test]
    fn a_silent_agent_is_still_told_after_a_tool_step_whose_end_was_too_long() -> io::Result<()> {
        let setup = |id: &str| -> io::Result<(Bridge<Vec<u8>>, std::io::PipeWriter)> {
            let (r, w) = std::io::pipe()?;
            let mut b = crate::acp::tests::bridge_with_buffered_chat()?;
            b.session = Some("s1".into());
            b.stderr = Arc::new(Mutex::new(Kept::with_pipe(r)?));
            b.waiting.insert(
                1,
                Waiting::Prompt {
                    cancelling: false,
                    superseded: false,
                },
            );
            b.calls.note(&json!({
                "sessionUpdate": "tool_call",
                "toolCallId": id,
                "title": "build",
                "status": "in_progress",
            }));
            Ok((b, w))
        };
        let through_reader = |line: &str| {
            let (tx, rx) = std::sync::mpsc::sync_channel(8);
            let input = format!("{line}\n").into_bytes();
            lines(std::io::Cursor::new(input), Ev::Agent, true, tx);
            let mut got = Vec::new();
            while let Ok(item) = rx.recv() {
                if let Ev::Agent(inp) = item {
                    got.push(inp);
                }
            }
            got
        };
        let filler = "x".repeat(MAX_LINE + 64);

        // Non-end long line ends nothing.
        let (mut b_open, _w_open) = setup("t1")?;
        let not_end = format!(
            r#"{{"jsonrpc":"2.0","method":"session/update","params":{{"sessionId":"s1","update":{{"sessionUpdate":"tool_call_update","toolCallId":"t1","status":"in_progress","rawOutput":"{filler}"}}}}}}"#
        );
        let items = through_reader(&not_end);
        let Some(Input::Dropped(long)) = items.into_iter().find(|i| matches!(i, Input::Dropped(_)))
        else {
            panic!("expected Input::Dropped");
        };
        b_open.too_long(long)?;
        assert!(b_open.calls.any(), "non-end long line must not end t1");

        // Foreign session (`s2`) must not end `s1`'s `t1`.
        let (mut b_foreign, _w_foreign) = setup("t1")?;
        let foreign = format!(
            r#"{{"jsonrpc":"2.0","method":"session/update","params":{{"sessionId":"s2","update":{{"sessionUpdate":"tool_call_update","toolCallId":"t1","status":"completed","rawOutput":"{filler}"}}}}}}"#
        );
        let items = through_reader(&foreign);
        let Some(Input::Dropped(long)) = items.into_iter().find(|i| matches!(i, Input::Dropped(_)))
        else {
            panic!("expected Input::Dropped");
        };
        b_foreign.too_long(long)?;
        assert!(
            b_foreign.calls.any(),
            "foreign session must not end s1's t1"
        );

        // End of `t1` in `s1` leaves a like id (`t10`) open.
        let end_t1 = format!(
            r#"{{"jsonrpc":"2.0","method":"session/update","params":{{"sessionId":"s1","update":{{"sessionUpdate":"tool_call_update","toolCallId":"t1","status":"completed","rawOutput":"{filler}"}}}}}}"#
        );
        let (mut b_like, _w_like) = setup("t10")?;
        let items = through_reader(&end_t1);
        let Some(Input::Dropped(long)) = items.into_iter().find(|i| matches!(i, Input::Dropped(_)))
        else {
            panic!("expected Input::Dropped");
        };
        b_like.too_long(long)?;
        assert!(b_like.calls.any(), "ending t1 must not end t10");

        // End of `t1` in `s1` through the real reader frees `b.calls` so silence can be told in the same turn.
        let (mut b, mut w) = setup("t1")?;
        let start = Instant::now();
        b.silence = Silence::new(start);
        let items = through_reader(&end_t1);
        let Some(Input::Dropped(long)) = items.into_iter().find(|i| matches!(i, Input::Dropped(_)))
        else {
            panic!("expected Input::Dropped");
        };
        b.too_long(long)?;
        assert!(!b.calls.any(), "ended tool step must not stay open");
        b.look_at_silence(start + Duration::from_secs(1))?;
        w.write_all(
            "level=ERROR no way to example.invalid\n"
                .repeat(3)
                .as_bytes(),
        )?;
        for s in 2..=60 {
            b.look_at_silence(start + Duration::from_secs(s))?;
        }
        let text = String::from_utf8_lossy(&b.out);
        assert!(
            text.contains("adapter.agent_silent"),
            "silence must be told once the tool step ended: {text}"
        );
        drop(w);
        Ok(())
    }
}
