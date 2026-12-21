//! ADR-0190 Amendment C decision 2 (agent-249's M2 and S2): the line bounds of a version 3 host's prompt, through a real connection to
//! an agent's mesh socket. A prompt line (an `approval_request` or `input_request` with `params.request`) of a run that speaks version 3
//! is taken up to 128 KiB with its newline; one byte more is refused as an oversized report is; every other line, and every line of a
//! run that does not speak version 3, keeps the 4 KiB report limit and is refused unread by its length.
#![allow(clippy::unwrap_used, clippy::expect_used)]

use super::*;

/// A taker that takes every report, says whether the run speaks version 3, and records what reached the card's side.
struct Taker {
    v3: AtomicBool,
    /// How often the taker was asked whether the run speaks version 3.
    asked: AtomicUsize,
    /// The prompts that reached the card's side: their event and the length of their request's `input.command`.
    prompts: Mutex<Vec<(String, usize)>>,
}

impl StateReports for Taker {
    fn report(
        &self,
        _agent: &AgentId,
        _peer: Option<u32>,
        _token: &str,
        _state: &str,
        _seq: u64,
        _session: Option<&str>,
    ) -> Result<(), &'static str> {
        Ok(())
    }

    fn host_answers(&self, _agent: &AgentId) -> bool {
        self.asked.fetch_add(1, Ordering::SeqCst);
        self.v3.load(Ordering::SeqCst)
    }

    fn host_prompt(
        &self,
        _agent: &AgentId,
        event: &str,
        request: &Value,
    ) -> Option<crate::host_ask::Held> {
        let command = request["input"]["command"].as_str().map_or(0, str::len);
        self.prompts
            .lock()
            .unwrap()
            .push((event.to_string(), command));
        // No card: the connection closes after the acknowledgement.
        None
    }
}

/// A report line of `event` with a `request` (padded in its `input.command`) or else a `pad` param, exactly `len` bytes with its
/// newline.
fn line(event: &str, request: bool, len: usize) -> String {
    let make = |pad: &str| {
        let extra = if request {
            format!(
                r#""request":{{"id":"r-1","kind":"approval","tool":"Bash","input":{{"command":"{pad}"}}}}"#
            )
        } else {
            format!(r#""pad":"{pad}""#)
        };
        format!(
            r#"{{"jsonrpc":"2.0","id":1,"method":"agora/report_state","params":{{"token":"t","state":"blocked","seq":1,"event":"{event}",{extra}}}}}"#
        )
    };
    let bare = make("").len() + 1;
    assert!(len >= bare, "{len} < {bare}");
    let text = make(&"x".repeat(len - bare));
    assert_eq!(text.len() + 1, len);
    text
}

/// Sends `text` and its newline on a new connection to `sock` and reads the one answer, then whether the node closed the connection.
fn send(sock: &Path, text: &str) -> (Value, bool) {
    let mut w = agora_platform::local_connect(sock).unwrap();
    let r = w.try_clone().unwrap();
    r.set_read_timeout(Some(Duration::from_secs(10))).unwrap();
    w.write_all(format!("{text}\n").as_bytes()).unwrap();
    w.flush().unwrap();
    let mut r = BufReader::new(r);
    let mut answer = String::new();
    r.read_line(&mut answer).unwrap();
    let mut rest = String::new();
    let closed = matches!(r.read_line(&mut rest), Ok(0) | Err(_));
    (serde_json::from_str(&answer).unwrap(), closed)
}

fn refused_as_too_long(answer: &Value) -> bool {
    answer["id"] == Value::Null
        && answer["error"]["data"] == json!({"code": "agent.report_refused", "reason": "state"})
}

#[test]
fn a_v3_prompt_line_is_taken_up_to_128_kib_and_every_other_line_keeps_4_kib() {
    if !agora_platform::LOCAL_SOCKETS_SUPPORTED {
        return;
    }
    let dir = std::env::temp_dir().join(format!("agora-hp-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let server = MeshServer::new(&dir, Limits::default()).unwrap();
    let taker = Arc::new(Taker {
        v3: AtomicBool::new(true),
        asked: AtomicUsize::new(0),
        prompts: Mutex::new(Vec::new()),
    });
    server.set_state_reports(Arc::clone(&taker) as Arc<dyn StateReports>);
    let id = AgentId::new("a1");
    let sock = server
        .register(AgentInfo {
            id: id.clone(),
            kind: "fixture".into(),
            node: "n".into(),
            project: "p".into(),
            label: "a1".into(),
            worktree: String::new(),
            state: "idle".into(),
        })
        .unwrap();
    let max = crate::host_ask::MAX_PROMPT_LINE;
    assert_eq!(max, 128 * 1024);

    // (a) Exactly 128 KiB with its newline: taken, its request reaches the card's side, and with no card the connection closes.
    let (answer, closed) = send(&sock, &line("approval_request", true, max));
    assert_eq!(answer["result"], json!({"accepted": true}), "{answer}");
    assert!(closed);
    let command = taker.prompts.lock().unwrap()[0].1;
    assert!(command > 120 * 1024, "{command}");
    // An `input_request` is read the same way (the card's side decides it raises none).
    let (answer, _) = send(&sock, &line("input_request", true, max));
    assert_eq!(answer["result"], json!({"accepted": true}), "{answer}");
    assert_eq!(taker.prompts.lock().unwrap().len(), 2);

    // (b) One byte more: refused unread, as an oversized report is, and nothing reaches the card's side.
    let (answer, _) = send(&sock, &line("approval_request", true, max + 1));
    assert!(refused_as_too_long(&answer), "{answer}");

    // (c) A version 3 run's other lines keep 4 KiB: `tool_end` padded to 5 KiB, and a prompt line without a request.
    let asked = taker.asked.load(Ordering::SeqCst);
    for (event, request) in [("tool_end", false), ("approval_request", false)] {
        let (answer, _) = send(&sock, &line(event, request, 5 * 1024));
        assert!(refused_as_too_long(&answer), "{event}: {answer}");
    }
    // Just under 4 KiB they are reports as before (the exact edge is held by the report tests in `mesh_server/tests.rs`).
    let (answer, _) = send(&sock, &line("tool_end", false, MAX_REPORT_LINE));
    assert_eq!(answer["result"]["accepted"], true, "{answer}");
    // S2: none of these could be a prompt, so the run was not even asked whether it speaks version 3.
    assert_eq!(taker.asked.load(Ordering::SeqCst), asked);

    // (d) A run that does not speak version 3: a prompt with a 5 KiB request is refused by its length, and nothing reaches a card.
    taker.v3.store(false, Ordering::SeqCst);
    let (answer, _) = send(&sock, &line("approval_request", true, 5 * 1024));
    assert!(refused_as_too_long(&answer), "{answer}");
    // Its short prompt line is a plain report: taken, with no card.
    let (answer, _) = send(&sock, &line("approval_request", true, 1024));
    assert_eq!(answer["result"]["accepted"], true, "{answer}");
    assert_eq!(taker.prompts.lock().unwrap().len(), 2);

    server.unregister(&id);
    drop(server);
    let _ = std::fs::remove_dir_all(dir);
}
