pub(super) fn bridge_with_buffered_chat() -> std::io::Result<super::Bridge<Vec<u8>>> {
    use super::*;

    let mut bridge = Bridge {
        out: Vec::new(),
        agent: Box::new(io::sink()),
        agent_writer_full: false,
        next_report: 0,
        delivering: HashMap::new(),
        next: 0,
        waiting: HashMap::new(),
        session: Some("s".to_string()),
        perms: HashMap::new(),
        calls: super::ask::Calls::default(),
        text: String::new(),
        text_session: String::new(),
        text_since: Instant::now(),
        initialized: true,
        can_load: false,
        strict_resume: false,
        mcp_stdio: true,
        image_prompts: false,
        sign_in: Vec::new(),
        sign_in_node: false,
        agent_argv: Vec::new(),
        said: false,
        session_state: HashMap::new(),
        modes: Vec::new(),
        models: Vec::new(),
        stderr: Arc::new(Mutex::new(Kept::default())),
        turn_mark: 0,
        silence: Silence::new(Instant::now()),
        rich: Rich::default(),
        home: None,
    };
    // Dispatch chunks directly to leave the join buffer populated.
    for text in ["last ", "words"] {
        bridge.handle_agent(&json!({"jsonrpc":"2.0","method":"session/update","params":{
                "sessionId":"s","update":{"sessionUpdate":"agent_message_chunk","content":{"type":"text","text":text}}
            }}))?;
    }
    assert!(bridge.out.is_empty());
    Ok(bridge)
}

#[test]
fn explicit_stop_delivers_buffered_chat() -> Result<(), Box<dyn std::error::Error>> {
    use super::*;

    for method in ["session/stop", "shutdown"] {
        let mut bridge = bridge_with_buffered_chat()?;
        assert_eq!(
            bridge.handle_node(&json!({"jsonrpc":"2.0","id":7,"method":method}))?,
            ControlFlow::Break(Some(json!(7)))
        );
        assert!(bridge.text.is_empty());
        assert_eq!(
            serde_json::from_slice::<Value>(&bridge.out)?,
            json!({"jsonrpc":"2.0","method":"chat/append","params":{"sessionId":"s","text":{"text":"last words"}}})
        );
    }
    Ok(())
}

/// The longest line an agent can send is `MAX_LINE`, and the node drops a longer one: every line the bridge builds from a permission
/// request of that size (the approval request, or the notice and the log of a request nobody can answer) must fit too, or the agent
/// waits for an answer nobody was asked for (F2737).
#[test]
fn every_line_built_from_the_longest_permission_line_fits_max_line(
) -> Result<(), Box<dyn std::error::Error>> {
    use super::*;
    // Where the padding goes: the tool's title (with something to allow, and with nothing), or the name or the id of the one
    // allow-always option.
    let mut over = Vec::new();
    for pad in ["title", "title, nothing to allow", "name", "id"] {
        let request = |n: usize| {
            let filler = "a".repeat(n);
            // The smallest request an agent can send, so its own envelope leaves the most room for the padding.
            let mut options = vec![json!({ "optionId": "o", "kind": "allow_once" })];
            let mut title = json!("t");
            match pad {
                "title" => title = json!(filler),
                "title, nothing to allow" => {
                    title = json!(filler);
                    options = vec![json!({ "optionId": "o", "kind": "reject_once" })];
                }
                "name" => {
                    options =
                        vec![json!({ "optionId": "o", "name": filler, "kind": "allow_always" })];
                }
                _ => options = vec![json!({ "optionId": filler, "kind": "allow_always" })],
            }
            json!({
                "id": 99,
                "method": "session/request_permission",
                "params": { "sessionId": "s", "toolCall": { "title": title }, "options": options }
            })
        };
        let longest = request(MAX_LINE - request(0).to_string().len());
        assert_eq!(longest.to_string().len(), MAX_LINE, "{pad}");
        let mut bridge = bridge_with_buffered_chat()?;
        bridge.out.clear();
        bridge.text.clear();
        bridge.waiting.insert(
            1,
            Waiting::Prompt {
                cancelling: false,
                superseded: false,
            },
        );
        bridge.handle_agent(&longest)?;
        let out = String::from_utf8(bridge.out)?;
        assert!(out.lines().count() > 0, "{pad}: the bridge said nothing");
        for line in out.lines().filter(|l| l.len() > MAX_LINE) {
            over.push(format!("{pad}: a line of {} bytes", line.len()));
        }
    }
    assert!(over.is_empty(), "lines over MAX_LINE: {over:?}");
    Ok(())
}

#[test]
fn node_eof_delivers_buffered_chat() -> Result<(), Box<dyn std::error::Error>> {
    let mut bridge = bridge_with_buffered_chat()?;
    bridge.flush_on_node_eof()?;
    assert!(bridge.text.is_empty());
    assert_eq!(
        serde_json::from_slice::<serde_json::Value>(&bridge.out)?,
        serde_json::json!({"jsonrpc":"2.0","method":"chat/append",
                "params":{"sessionId":"s","text":{"text":"last words"}}})
    );
    Ok(())
}

#[test]
fn the_error_line_is_kept_among_routine_ones() {
    let raw = b"INFO service=default providers=2\nINFO service=config path=/config/providers\nERROR service=llm provider rejected: auth\nINFO service=session idle\nINFO service=bus done\nINFO service=x y\nINFO service=z w\n";
    let tail = super::stderr_tail(raw, None);
    assert!(tail.contains("ERROR service=llm"), "{tail}");
    assert!(!tail.contains("INFO"), "{tail}");
    // Without a line naming a problem the last lines are kept as before.
    let plain = super::stderr_tail(b"one\ntwo\nthree\n", None);
    assert_eq!(plain, "one\ntwo\nthree");
    // A word that only contains the level is not one.
    assert!(!super::names_a_problem("TERRORIST warned"));
    assert!(super::names_a_problem("2026 WARN: slow"));
    // opencode 2.x: a failure is only an INFO line with an HTTP status.
    assert!(super::names_a_problem(
        "INFO message=\"Sent HTTP response\" http.url=/api/model/default http.status=503"
    ));
    assert!(!super::names_a_problem("INFO http.status=200 ok"));
    assert!(!super::names_a_problem("INFO status=5 x"));
}

#[test]
fn the_home_folder_is_hidden_in_every_spelling() {
    let home = "C:\\Users\\someone";
    for line in [
        "C:\\Users\\someone\\.config\\x",
        "C:/Users/someone/.config/x",
        "c:\\users\\someone\\x",
        "/c/Users/someone/x",
        "\\\\?\\C:\\Users\\someone\\x",
    ] {
        let out = super::stderr_tail(line.as_bytes(), Some(home));
        assert!(
            !out.to_ascii_lowercase().contains("someone"),
            "{line} -> {out}"
        );
        assert!(out.contains('~'), "{line} -> {out}");
    }
    assert_eq!(
        super::stderr_tail(b"/home/x/.cache", Some("/home/x")),
        "~/.cache"
    );
}

use super::*;

#[test]
fn the_nodes_mcp_servers_become_acp_stdio_servers() {
    let from_node = json!([
        {"name": "agora-mesh", "command": "/usr/bin/agora", "args": ["mesh", "stdio", "--socket", "/s/agent-1.sock"]},
        {"name": "no-args", "command": "x"},
        {"name": "", "command": "x"},
        {"name": "bad", "command": "x", "args": [1]},
        {"command": "x"},
    ]);
    assert_eq!(
        acp_mcp_servers(Some(&from_node)),
        vec![
            json!({"name": "agora-mesh", "command": "/usr/bin/agora",
                       "args": ["mesh", "stdio", "--socket", "/s/agent-1.sock"], "env": []}),
            json!({"name": "no-args", "command": "x", "args": [], "env": []}),
        ]
    );
    assert!(acp_mcp_servers(None).is_empty());
    assert!(acp_mcp_servers(Some(&json!("x"))).is_empty());
}

#[test]
fn a_replacement_diff_shows_every_old_line_removed_and_new_line_added() {
    let d = replace_diff("a.rs", Some("x\ny\n"), "z\n");
    assert_eq!(d, "--- a/a.rs\n+++ b/a.rs\n@@ -1,2 +1,1 @@\n-x\n-y\n+z\n");
    let n = replace_diff("n.txt", None, "hi\n");
    assert!(
        n.starts_with("--- /dev/null\n+++ b/n.txt\n@@ -0,0 +1,1 @@\n+hi"),
        "{n}"
    );
}

#[test]
fn a_replacement_diff_preserves_line_endings_and_missing_final_newlines() {
    assert_eq!(
        replace_diff("a", Some("old"), "new\n"),
        "--- a/a\n+++ b/a\n@@ -1,1 +1,1 @@\n-old\n\\ No newline at end of file\n+new\n"
    );
    assert!(replace_diff("a", Some("old\n"), "new")
        .ends_with("-old\n+new\n\\ No newline at end of file\n"));
    assert!(replace_diff("a", Some("old\r\n"), "new\r\n").ends_with("-old\r\n+new\r\n"));
    assert_eq!(
        replace_diff("a", Some(""), ""),
        "--- a/a\n+++ b/a\n@@ -0,0 +0,0 @@\n"
    );
    assert!(replace_diff("a", None, "new").ends_with("+new\n\\ No newline at end of file\n"));
}

/// A line that is not UTF-8 used to end the reader as if the agent had exited (audit F044).
#[test]
fn a_line_that_is_not_utf8_is_noise_not_the_end_of_the_agent() {
    let (tx, rx) = sync_channel(INPUT_QUEUE);
    let data = b"\xff\xfe noise\n{\"text\":\"\xff\"}\n{\"id\":1}\r\n{\"id\":2}".to_vec();
    lines(std::io::Cursor::new(data), Ev::Agent, true, tx);
    let mut ids = Vec::new();
    loop {
        match rx.recv_timeout(Duration::from_secs(10)) {
            Ok(Ev::Agent(Input::Line(line))) => {
                if let Ok(v) = serde_json::from_slice::<Value>(&line) {
                    ids.push(v["id"].clone());
                }
            }
            Ok(Ev::Agent(Input::Gone)) => break,
            Ok(_) => {}
            Err(e) => panic!("reader stalled: {e}"),
        }
    }
    assert_eq!(ids, vec![json!(1), json!(2)]);
}

#[test]
fn the_bridge_accepts_a_full_line_and_refuses_the_next_line_before_its_newline() {
    let (tx, rx) = sync_channel(INPUT_QUEUE);
    let mut data = b"{}".to_vec();
    data.resize(MAX_LINE, b' ');
    data.push(b'\n');
    data.resize(data.len() + MAX_LINE + 1, b' ');
    lines(std::io::Cursor::new(data), Ev::Node, false, tx);
    let wait = Duration::from_secs(10);
    let Ok(Ev::Node(Input::Line(line))) = rx.recv_timeout(wait) else {
        panic!("the full line should be accepted");
    };
    assert_eq!(line.len(), MAX_LINE);
    assert_eq!(serde_json::from_slice::<Value>(&line).ok(), Some(json!({})));
    assert!(matches!(
        rx.recv_timeout(wait),
        Ok(Ev::Node(Input::TooLong))
    ));
    assert!(matches!(
        rx.recv_timeout(wait),
        Err(RecvTimeoutError::Disconnected)
    ));
}

/// ADR-0022: the writer queue is bounded by bytes as well as by count.
#[test]
fn the_writer_queue_is_bounded_by_count_and_by_bytes() {
    use std::io::Write;
    let writer = |count: usize| {
        let (pending, rx) = sync_channel(count);
        (
            super::AgentWriter {
                line: Vec::new(),
                pending,
                queued: Default::default(),
                broken: Default::default(),
            },
            rx,
        )
    };
    let put =
        |w: &mut super::AgentWriter, n: usize| w.write_all(&vec![b'x'; n]).and_then(|()| w.flush());
    let (mut w, _rx) = writer(super::AGENT_WRITE_QUEUE);
    for _ in 0..super::AGENT_WRITE_QUEUE {
        assert!(put(&mut w, 10).is_ok());
    }
    assert_eq!(
        put(&mut w, 10).err().map(|e| e.kind()),
        Some(io::ErrorKind::WouldBlock)
    );
    let (mut w, _rx) = writer(super::AGENT_WRITE_QUEUE);
    assert!(
        put(&mut w, super::AGENT_WRITE_BYTES + 1).is_ok(),
        "a lone big line"
    );
    assert_eq!(
        put(&mut w, 1).err().map(|e| e.kind()),
        Some(io::ErrorKind::WouldBlock)
    );
}

#[test]
fn a_burst_larger_than_the_queue_is_delivered_in_order() {
    let (tx, rx) = sync_channel(INPUT_QUEUE);
    let count = INPUT_QUEUE * 2;
    let mut data = Vec::new();
    for id in 0..count {
        assert!(writeln!(data, "{}", json!({"id": id})).is_ok());
    }
    lines(std::io::Cursor::new(data), Ev::Agent, true, tx);
    let wait = Duration::from_secs(10);
    for id in 0..count {
        let Ok(Ev::Agent(Input::Line(line))) = rx.recv_timeout(wait) else {
            panic!("missing frame {id}");
        };
        assert_eq!(
            serde_json::from_slice::<Value>(&line).ok(),
            Some(json!({"id": id}))
        );
    }
    assert!(matches!(rx.recv_timeout(wait), Ok(Ev::Agent(Input::Gone))));
}

#[test]
fn secrets_in_stderr_are_replaced_and_ordinary_words_kept() {
    assert_eq!(
        redact("auth failed: api_key=abc token: xyz Bearer qq"),
        "auth failed: api_key=[redacted] token: [redacted] Bearer [redacted]"
    );
    assert_eq!(
        redact("Invalid API key provided, see https://x.io/docs"),
        "Invalid API key provided, see https://x.io/docs"
    );
    assert_eq!(
        redact("id sk-proj-0123456789abcdefABCDEF end"),
        "id [redacted] end"
    );
    assert_eq!(
        redact("exit 3 at /usr/lib/node_modules/opencode"),
        "exit 3 at /usr/lib/node_modules/opencode"
    );
}

#[test]
fn url_passwords_long_tokens_and_osc_payloads_are_removed() {
    assert_eq!(
        redact("fetch https://bob:hunter2@git.example.com/x.git failed"),
        "fetch https://[redacted]@git.example.com/x.git failed"
    );
    assert_eq!(
        redact("see http://example.com/a@b"),
        "see http://example.com/a@b"
    );
    // Letters only, and base64 with + / =: no digit needed.
    let letters = "abcdefghijklmnopqrstuvwxyzABCDEFGH";
    assert_eq!(
        redact(&format!("token {letters} end")),
        "token [redacted] end"
    );
    assert_eq!(
        redact("blob aGVsbG8+d29ybGQ/aGVsbG8gd29ybGQgaGVsbG8= ok"),
        "blob [redacted] ok"
    );
    // Paths stay, also long ones.
    let path = "/Users/me/projects/some-really-long-folder-name/src/main.ts";
    assert_eq!(redact(path), path);
    assert_eq!(
        redact("at node_modules/@opencode-ai/plugin/dist/index.js:12"),
        "at node_modules/@opencode-ai/plugin/dist/index.js:12"
    );
    let raw = b"a\x1b]8;;https://u:p@x/secretlink\x07link\x1b]8;;\x07 b\x1b]0;title sk\x1b\\ c\n";
    assert_eq!(stderr_tail(raw, None), "alink b c");
    assert_eq!(stderr_tail("x\u{9d}0;hidden\u{7}y".as_bytes(), None), "xy");
}

#[test]
fn any_users_home_folder_is_replaced_without_knowing_home() {
    for (line, want) in [
        (
            "at /Users/jane/.config/opencode/x.js:3",
            "at ~/.config/opencode/x.js:3",
        ),
        ("at /Users/Jane Doe/proj/a.ts", "at ~/proj/a.ts"),
        ("at /users/j.doe/x", "at ~/x"),
        (
            "open /home/ali.veli/.cache/y failed",
            "open ~/.cache/y failed",
        ),
        ("open /home/bob failed", "open ~ failed"),
        ("in /root/.npm and /root", "in ~/.npm and ~"),
        ("C:\\Users\\John Smith\\AppData\\x", "~\\AppData\\x"),
        ("c:/users/john.smith/AppData", "~/AppData"),
        ("/c/Users/john/AppData", "~/AppData"),
        ("/D/users/x.y/z", "~/z"),
        ("\"/Users/jane\": no such file", "\"~\": no such file"),
        (
            "/rootless and /var/home2/x and x/home/y",
            "/rootless and /var/home2/x and x/home/y",
        ),
        (
            "/usr/lib/node_modules/opencode",
            "/usr/lib/node_modules/opencode",
        ),
        ("/home/ is empty", "/home/ is empty"),
    ] {
        assert_eq!(replace_any_home(line), want, "{line}");
    }
    // Through the whole report, with no home given.
    let t = stderr_tail(
        b"Error: /Users/someone.else/.local/share/opencode/auth.json missing\n",
        None,
    );
    assert_eq!(t, "Error: ~/.local/share/opencode/auth.json missing");
    assert!(!stderr_tail(b"x /home/user name/y\n", None).contains("user"));
}

#[test]
fn a_stderr_tail_is_short_plain_and_without_the_home_folder() {
    let raw = b"one\ntwo\n\x1b[31mthree\x1b[0m\n\nfour /home/me/.config/x\nfive\nsix\x07\n";
    assert_eq!(
        stderr_tail(raw, Some("/home/me")),
        "two\nthree\nfour ~/.config/x\nfive\nsix"
    );
    let long = "é".repeat(1000);
    let t = stderr_tail(long.as_bytes(), None);
    assert!(
        t.starts_with('…') && t.len() <= STDERR_TAIL + '…'.len_utf8(),
        "{t}"
    );
    assert_eq!(stderr_tail(b"", None), "");
}

#[test]
fn costs_become_micro_units_and_bad_ones_are_ignored() {
    assert_eq!(
        cost_micros(&json!({"amount": 0.0123, "currency": "usd"})),
        Some(("USD".into(), 12300))
    );
    assert_eq!(cost_micros(&json!({"amount": -1, "currency": "USD"})), None);
    assert_eq!(
        cost_micros(&json!({"amount": 1, "currency": "dollars"})),
        None
    );
    assert_eq!(
        cost_micros(&json!({"amount": "1", "currency": "USD"})),
        None
    );
    assert_eq!(
        cost_micros(&json!({"amount": 1e300, "currency": "USD"})),
        Some(("USD".into(), u64::MAX))
    );
}

#[test]
fn turn_outcomes_name_failures_stops_and_silence_only() {
    let end = json!({"result": {"stopReason": "end_turn"}});
    assert_eq!(turn_outcome(&end, true), None);
    assert_eq!(
        turn_outcome(&end, false).map(|o| o.0),
        Some("adapter.turn_empty")
    );
    assert_eq!(
        turn_outcome(&json!({"result": {"stopReason": "cancelled"}}), false),
        None
    );
    assert_eq!(
        turn_outcome(&json!({"error": {"code": -32800}}), false),
        None
    );
    assert_eq!(
        turn_outcome(&json!({"result": {"stopReason": "max_tokens"}}), true),
        Some(("adapter.turn_stopped", json!({"stop_reason": "max_tokens"})))
    );
    assert_eq!(
        turn_outcome(&json!({"result": {"stopReason": "<b>Nope</b>"}}), true),
        Some(("adapter.turn_stopped", json!({"stop_reason": "other"})))
    );
    assert_eq!(
        turn_outcome(&json!({"error": {"code": -32603, "message": "x"}}), true),
        Some(("adapter.turn_failed", json!({"rpc_code": "-32603"})))
    );
}

#[test]
fn modes_that_act_without_asking_are_marked_and_others_are_not() {
    let skips = |id: &str, name: &str, d: &str| {
        perm::value_skips(Category::Mode, ("mode", "mode"), (id, name, d))
    };
    assert!(skips("bypassPermissions", "Bypass Permissions", ""));
    assert!(skips("full", "Full Access", ""));
    assert!(skips("acceptEdits", "", ""));
    assert!(!skips("build", "Build", ""));
    assert!(!skips("plan", "Plan", ""));
    assert!(!skips("default", "Always Ask", ""));
    // Codex's `auto`; `auto` only as a whole word.
    assert!(skips("auto", "Auto", ""));
    assert!(!perm::says_it_skips("autosave", "Autosave", "", true));
    // What a description says.
    assert!(skips("x", "X", "Runs tools without asking"));
    assert!(skips("x", "X", "Approve every edit automatically"));
    // A mode the rule cannot place is not taken for one that asks (ADR-0090): the user is asked to confirm it.
    assert!(skips("turbo", "Turbo", "Ask before every edit"));
    assert!(!skips("ask", "Ask", "Ask before every edit"));
}

/// The mode list of Antigravity (`agy`) 1.5.6 as it offers it: `accept-edits` and `auto` act without asking first.
#[test]
fn antigravitys_modes_mark_accept_edits_and_auto_only() {
    let list = json!([
        {"id": "default", "name": "Default", "description": "Ask before edits and commands"},
        {"id": "accept-edits", "name": "Accept edits", "description": "Approve file edits in the workspace without asking"},
        {"id": "auto", "name": "Auto", "description": "Approve edits and safe commands; ask before irreversible actions"},
        {"id": "plan", "name": "Plan", "description": "Read and plan only; no edits"},
    ]);
    let marked: Vec<(String, bool)> = acp_options(Some(&list), "id", true)
        .iter()
        .map(|o| {
            (
                o["id"].as_str().unwrap_or("").to_string(),
                o.get("skipsPermissions").is_some(),
            )
        })
        .collect();
    assert_eq!(
        marked,
        [
            ("default".to_string(), false),
            ("accept-edits".to_string(), true),
            ("auto".to_string(), true),
            ("plan".to_string(), false)
        ]
    );
}

#[test]
fn option_lists_are_bounded_and_ids_are_never_cut() {
    let long = "m".repeat(OPTION_ID_MAX + 1);
    let list = json!([{"modelId": "a", "name": "A"}, {"modelId": long}, {"modelId": ""}, {"name": "no id"},
                          {"modelId": "b", "description": "é".repeat(400)}]);
    let o = acp_options(Some(&list), "modelId", false);
    assert_eq!(o.len(), 2);
    assert_eq!(o[1]["id"], "b");
    assert!(o[1]["description"].as_str().map_or(0, str::len) <= OPTION_DESCRIPTION_MAX);
    assert!(o.iter().all(|v| v.get("skipsPermissions").is_none()));
    let many: Vec<Value> = (0..300).map(|i| json!({"id": format!("m{i}")})).collect();
    assert_eq!(
        acp_options(Some(&json!(many)), "id", true).len(),
        OPTIONS_MAX
    );
    assert_eq!(
        notice_params(&json!({"a": "x", "b": 3})),
        json!({"a": "x", "b": "3"})
    );
}

#[test]
fn a_long_output_keeps_its_head_and_tail_on_character_boundaries() {
    let head_tail = |s: &str, max: usize| cut_kept(s.to_string(), max).0;
    assert_eq!(head_tail("short", 10), "short");
    let long = format!("{}{}{}", "a".repeat(100), "é".repeat(100), "z".repeat(100));
    let cut = head_tail(&long, 50);
    assert!(
        cut.len() <= 50 && cut.starts_with("aaa") && cut.ends_with("zzz"),
        "{cut}"
    );
    // Two-byte characters on both cut points.
    let wide = "é".repeat(101);
    assert!(head_tail(&wide, 51).chars().all(|c| c == 'é'));
}

#[test]
fn a_tool_output_comes_from_text_blocks_or_the_raw_output_and_is_redacted() {
    let u = json!({"content": [{"type": "diff", "path": "a", "newText": "x"}]});
    assert_eq!(tool_output(&u), None, "a diff alone is not output");
    let u = json!({"content": [{"type": "content", "content": {"type": "text", "text": "a"}},
                                   {"type": "content", "content": {"type": "text", "text": "b"}}]});
    assert_eq!(tool_output(&u), Some(("a\nb".to_string(), None)));
    let u = json!({"rawOutput": {"exit": 0}});
    assert_eq!(tool_output(&u), Some(("{\"exit\":0}".to_string(), None)));
    let u = json!({"rawOutput": "token=abcdefghijklmnopqrstuvwxyz0123456789ABCDEF"});
    assert!(tool_output(&u)
        .is_some_and(|(o, _)| o.contains(REDACTED) && !o.contains("abcdefghijklmnopqrstuv")));
    // F514 (audit): a text block that is explicitly empty is an empty output, not an absent one (and not the raw output instead).
    let u = json!({"content": [{"type": "content", "content": {"type": "text", "text": ""}}], "rawOutput": "raw"});
    assert_eq!(tool_output(&u), Some((String::new(), None)));
}

#[test]
fn long_details_are_cut_on_a_character_boundary() {
    for pad in ["", "a", "ab"] {
        let call = json!({"title": "t", "rawInput": {"x": format!("{pad}{}", "é".repeat(4000))}});
        let s = ask::Calls::default().asked(&call).detail(None, "");
        assert!(s.ends_with("é…") && (MAX_DETAIL - 4..=MAX_DETAIL).contains(&s.len()));
    }
    // One that fits to the byte is whole.
    let fits = json!({"rawInput": {"x": "a".repeat(MAX_DETAIL - r#"{"x":""}"#.len())}});
    let s = ask::Calls::default().asked(&fits).detail(None, "");
    assert!(s.ends_with("a\"}") && s.len() == MAX_DETAIL);
}

/// Audit F54: an agent line that fits `MAX_LINE` never becomes a longer line to the node (whose host drops it whole): arguments
/// escaped twice, a replacement diff, a rich plan sent twice and a chunk joined to buffered text all stay within it.
#[test]
fn an_agent_line_within_the_limit_stays_within_it_on_its_way_to_the_node(
) -> Result<(), Box<dyn std::error::Error>> {
    let update = |u: Value| json!({"jsonrpc": "2.0", "method": "session/update", "params": {"sessionId": "s", "update": u}});
    let cases = [
        vec![update(
            json!({"sessionUpdate": "tool_call", "toolCallId": "c1", "title": "Write",
                       "rawInput": {"content": "\"".repeat(1_900_000)}}),
        )],
        vec![update(
            json!({"sessionUpdate": "tool_call", "toolCallId": "c1", "title": "Write",
                       "content": [{"type": "diff", "path": "f", "oldText": "a\n".repeat(650_000), "newText": "b\n".repeat(650_000)}]}),
        )],
        vec![update(json!({"sessionUpdate": "plan",
                "entries": (0..270_000).map(|_| json!({"content": ""})).collect::<Vec<_>>()}))],
        // A title is not capped: what the arguments grow by (escaped twice) takes a line that fits past the limit.
        vec![update(
            json!({"sessionUpdate": "tool_call", "toolCallId": "c1", "rawInput": {"a": "\"".repeat(60_000)},
                       "title": "\u{1}".repeat((MAX_LINE - 130_000) / 6)}),
        )],
        vec![
            update(
                json!({"sessionUpdate": "agent_message_chunk", "content": {"type": "text", "text": "x".repeat(4000)}}),
            ),
            update(
                json!({"sessionUpdate": "agent_message_chunk", "content": {"type": "text", "text": "y".repeat(MAX_LINE - 300)}}),
            ),
        ],
    ];
    for rich in [false, true] {
        for lines in &cases {
            let mut b = bridge_in_session()?;
            b.rich.on = rich;
            for line in lines {
                assert!(line.to_string().len() <= MAX_LINE);
                b.handle_agent(line)?;
            }
            b.flush_text()?;
            let sent: Vec<&[u8]> = b
                .out
                .split(|c| *c == b'\n')
                .filter(|l| !l.is_empty())
                .collect();
            assert!(!sent.is_empty());
            assert!(
                sent.iter().all(|l| l.len() <= MAX_LINE),
                "rich={rich}: {:?}",
                sent.iter().map(|l| l.len()).collect::<Vec<_>>()
            );
        }
    }
    Ok(())
}

/// Audit F54 (review of #920): the per-field caps count decoded bytes and a rich plan carries its text twice, so a plan whose
/// text is escaped (each control character six bytes, a quote or backslash two) stays under every cap and still doubled past
/// `MAX_LINE`. The whole serialized line is bounded: the plan arrives cut, not dropped by the node's host.
#[test]
fn a_rich_plan_of_escaped_text_stays_within_the_line_limit(
) -> Result<(), Box<dyn std::error::Error>> {
    // 3600 decoded bytes (under `PLAN_TEXT_MAX`) that take 12000 escaped; 256 entries (`PLAN_ENTRIES_MAX`): a 3 MB line that
    // was sent to the node as a 6 MB one.
    let text = "\"\\\u{1}".repeat(1200);
    let entries: Vec<Value> = (0..PLAN_ENTRIES_MAX)
        .map(|_| json!({"content": text, "status": "pending", "priority": "high"}))
        .collect();
    let line = json!({"jsonrpc": "2.0", "method": "session/update",
            "params": {"sessionId": "s", "update": {"sessionUpdate": "plan", "entries": entries}}});
    assert!(line.to_string().len() <= MAX_LINE);
    for rich in [false, true] {
        let mut b = bridge_in_session()?;
        b.rich.on = rich;
        b.handle_agent(&line)?;
        let sent: Vec<&[u8]> = b
            .out
            .split(|c| *c == b'\n')
            .filter(|l| !l.is_empty())
            .collect();
        assert_eq!(sent.len(), 1, "rich={rich}");
        assert!(
            sent[0].len() <= MAX_LINE,
            "rich={rich}: {} bytes",
            sent[0].len()
        );
        let v: Value = serde_json::from_slice(sent[0])?;
        let plan = &v["params"]["plan"];
        let steps = plan["steps"].as_array().ok_or("no steps")?;
        assert!(!steps.is_empty(), "rich={rich}");
        // What is kept is the plan's own text, from its start, cleaned as the node cleans a step (review of #1103: the control
        // character goes before any cut, as the node would take it out).
        assert!(steps[0].as_str().ok_or("step")?.starts_with("\"\\\"\\"));
        if rich {
            let kept = plan["entries"].as_array().ok_or("no entries")?;
            assert!(!kept.is_empty());
            assert_eq!(kept[0]["status"], "pending");
        } else {
            // A plain plan carries each text once, which cannot outgrow the agent's line: nothing is cut.
            assert_eq!(steps.len(), PLAN_ENTRIES_MAX);
            assert!(steps.iter().all(|s| s == &json!(text.replace('\u{1}', ""))));
        }
    }
    Ok(())
}

/// Audit F54 (Codex review of #920 at b80c630a): `fit_line` never cuts the session id, which came from the agent unchecked. A
/// session id of almost 4 MiB was accepted (its reply fit), and a plan update for it with one small entry, which fit too, went
/// to the node as a longer line. The session is refused now, and so is a resume of an id over the limit.
#[test]
fn a_session_id_over_the_limit_is_refused_so_no_line_about_it_outgrows_the_node_limit(
) -> Result<(), Box<dyn std::error::Error>> {
    let lines = |out: &[u8]| -> Vec<Value> {
        out.split(|c| *c == b'\n')
            .filter_map(|l| serde_json::from_slice(l).ok())
            .collect()
    };
    for rich in [false, true] {
        let mut b = bridge_in_session()?;
        b.session = None;
        b.rich.on = rich;
        let _ = b.handle_node(
                &json!({"jsonrpc": "2.0", "id": 7, "method": "session/start", "params": {"worktree": "/w"}}),
            )?;
        let sid = "s".repeat(MAX_LINE - 400);
        b.handle_agent(&json!({"jsonrpc": "2.0", "id": b.next, "result": {"sessionId": sid}}))?;
        let plan = json!({"jsonrpc": "2.0", "method": "session/update", "params": {"sessionId": sid,
                "update": {"sessionUpdate": "plan", "entries": [{"content": "step", "status": "pending", "priority": "high"}]}}});
        assert!(plan.to_string().len() <= MAX_LINE);
        b.handle_agent(&plan)?;
        assert!(
            b.out.split(|c| *c == b'\n').all(|l| l.len() <= MAX_LINE),
            "rich={rich}"
        );
        assert_eq!(b.session, None, "rich={rich}");
        let sent = lines(&b.out);
        let answer = sent.iter().find(|v| v["id"] == 7).ok_or("no answer")?;
        assert_eq!(answer["error"]["data"]["code"], "adapter.agent_refused");
        assert_eq!(answer["error"]["data"]["params"]["stage"], "session");
        assert!(sent
            .iter()
            .any(|v| v["params"]["notice"]["params"]["detail"] == "session_id_too_long"));
        assert!(!sent.iter().any(|v| v["params"].get("plan").is_some()));

        // One at the limit is accepted.
        let mut b = bridge_in_session()?;
        b.session = None;
        let _ = b.handle_node(
                &json!({"jsonrpc": "2.0", "id": 8, "method": "session/start", "params": {"worktree": "/w"}}),
            )?;
        let sid = "s".repeat(SESSION_ID_MAX);
        b.handle_agent(&json!({"jsonrpc": "2.0", "id": b.next, "result": {"sessionId": sid}}))?;
        assert_eq!(b.session.as_deref(), Some(sid.as_str()));

        // The node's resume of an id over the limit is refused before the agent is asked.
        let mut b = bridge_in_session()?;
        b.can_load = true;
        let asked = b.next;
        let _ = b.handle_node(
            &json!({"jsonrpc": "2.0", "id": 9, "method": "session/start",
                "params": {"worktree": "/w", "resumeSessionId": "r".repeat(SESSION_ID_MAX + 1)}}),
        )?;
        assert_eq!(b.next, asked);
        let sent = lines(&b.out);
        let answer = sent.iter().find(|v| v["id"] == 9).ok_or("no answer")?;
        assert_eq!(answer["error"]["data"]["code"], "protocol.invalid_message");
        assert_eq!(
            answer["error"]["data"]["params"]["field"],
            "resumeSessionId"
        );
    }
    Ok(())
}

/// ADR-0154 Amendment A: a bridge started with `--strict-resume` loads the picked conversation or starts none: to an agent without
/// `loadSession` it answers the resume with a refusal, where a plain bridge opens a new conversation as before.
#[test]
fn a_strict_bridge_never_opens_a_new_conversation_for_a_resume(
) -> Result<(), Box<dyn std::error::Error>> {
    use super::*;
    let lines = |out: &[u8]| -> Vec<Value> {
        out.split(|c| *c == b'\n')
            .filter_map(|l| serde_json::from_slice(l).ok())
            .collect()
    };
    let start = json!({"jsonrpc": "2.0", "id": 9, "method": "session/start",
        "params": {"worktree": "/w", "resumeSessionId": "sess_1"}});
    let asked = |b: &Bridge<Vec<u8>>| -> Vec<Option<String>> {
        b.waiting
            .values()
            .filter_map(|w| match w {
                Waiting::NewSession { resume_id, .. } => Some(resume_id.clone()),
                _ => None,
            })
            .collect()
    };

    // Strict, no loadSession: refused, the agent is asked nothing.
    let mut b = bridge_in_session()?;
    b.session = None;
    b.strict_resume = true;
    let next = b.next;
    let _ = b.handle_node(&start)?;
    assert_eq!(b.next, next);
    assert!(asked(&b).is_empty());
    let sent = lines(&b.out);
    let answer = sent.iter().find(|v| v["id"] == 9).ok_or("no answer")?;
    assert_eq!(answer["error"]["data"]["code"], "adapter.agent_refused");
    assert_eq!(answer["error"]["data"]["params"]["stage"], "session");
    assert!(sent
        .iter()
        .any(|v| v["params"]["notice"]["params"]["detail"] == "load_session_unsupported"));

    // Strict, with loadSession: that exact id is loaded.
    let mut b = bridge_in_session()?;
    b.session = None;
    b.strict_resume = true;
    b.can_load = true;
    let _ = b.handle_node(&start)?;
    assert_eq!(asked(&b), [Some("sess_1".to_string())]);

    // Strict, no resume id: an ordinary new session starts as always.
    let mut b = bridge_in_session()?;
    b.session = None;
    b.strict_resume = true;
    let _ = b.handle_node(
        &json!({"jsonrpc": "2.0", "id": 10, "method": "session/start", "params": {"worktree": "/w"}}),
    )?;
    assert_eq!(asked(&b), [None]);
    assert!(!lines(&b.out).iter().any(|v| v["id"] == 10));

    // Not strict, no loadSession: a new conversation, as before.
    let mut b = bridge_in_session()?;
    b.session = None;
    let _ = b.handle_node(&start)?;
    assert_eq!(asked(&b), [None]);
    Ok(())
}

/// `fit_line` never returns a line over the limit: when nothing is left to cut, it says so (the item is dropped and logged).
#[test]
fn fit_line_gives_up_rather_than_return_a_line_over_the_limit() {
    let small = json!({"sessionId": "s", "plan": {"steps": ["x".repeat(5000)]}});
    assert!(fit_line(small, Some(Cuts::new())).is_ok());
    let stuck = json!({"sessionId": "s".repeat(MAX_LINE), "plan": {"steps": ["step"]}});
    assert!(matches!(fit_line(stuck, Some(Cuts::new())), Err(n) if n > MAX_LINE));
}

/// A bridge with an open session and no turn, whose agent input goes nowhere (what it is sent is read from its state).
fn bridge_in_session() -> std::io::Result<super::Bridge<Vec<u8>>> {
    let mut b = bridge_with_buffered_chat()?;
    b.text.clear();
    Ok(b)
}

fn states(out: &[u8]) -> Vec<String> {
    out.split(|b| *b == b'\n')
        .filter_map(|l| serde_json::from_slice::<serde_json::Value>(l).ok())
        .filter(|v| v["method"] == "state/update")
        .filter_map(|v| v["params"]["state"].as_str().map(str::to_string))
        .collect()
}

/// What the agent is sent, kept in memory.
#[derive(Clone, Default)]
struct Sent(std::rc::Rc<std::cell::RefCell<Vec<u8>>>);

impl std::io::Write for Sent {
    fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
        self.0.borrow_mut().extend_from_slice(buf);
        Ok(buf.len())
    }
    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

impl super::AgentInput for Sent {}

impl Sent {
    /// The lines sent since the last call, as JSON.
    fn take(&self) -> Vec<serde_json::Value> {
        let bytes = std::mem::take(&mut *self.0.borrow_mut());
        bytes
            .split(|b| *b == b'\n')
            .filter_map(|l| serde_json::from_slice(l).ok())
            .collect()
    }
}

/// [`bridge_in_session`] whose agent input is kept, so a test reads what the agent was sent.
fn bridge_with_agent() -> std::io::Result<(super::Bridge<Vec<u8>>, Sent)> {
    let mut b = bridge_in_session()?;
    let sent = Sent::default();
    b.agent = Box::new(sent.clone());
    Ok((b, sent))
}

/// The outcome the agent was sent for its permission request `id`, if any.
fn answer_to(sent: &[serde_json::Value], id: &str) -> Option<String> {
    sent.iter()
        .find(|v| v["id"] == id && v.get("method").is_none())
        .and_then(|v| {
            v["result"]["outcome"]["outcome"]
                .as_str()
                .map(str::to_string)
        })
}

/// The texts of the prompts the agent was sent.
fn prompts(sent: &[serde_json::Value]) -> Vec<String> {
    sent.iter()
        .filter(|v| v["method"] == "session/prompt")
        .filter_map(|v| {
            v["params"]["prompt"][0]["text"]
                .as_str()
                .map(str::to_string)
        })
        .collect()
}

fn prompt(b: &mut super::Bridge<Vec<u8>>, id: u64, text: &str) -> std::io::Result<()> {
    b.handle_node(&serde_json::json!({"jsonrpc":"2.0","id":id,"method":"session/prompt","params":{"text":text}}))
            .map(drop)
}

fn cancel(b: &mut super::Bridge<Vec<u8>>) -> std::io::Result<()> {
    b.handle_node(
        &serde_json::json!({"jsonrpc":"2.0","id":99,"method":"session/cancel","params":{}}),
    )
    .map(drop)
}

fn ask(b: &mut super::Bridge<Vec<u8>>, id: &str) -> std::io::Result<()> {
    b.handle_agent(&serde_json::json!({"jsonrpc":"2.0","id":id,"method":"session/request_permission",
            "params":{"sessionId":"s","toolCall":{"title":"edit"},"options":[{"optionId":"allow","kind":"allow_once"}]}}))
}

/// Audit F1240: prompts overlap when the node sends one into a running turn (a spawned helper's request, a node without
/// `turns`). The reply to one of them must not end the other: no `idle` while it runs. Codex review of #794: a pending
/// permission cannot be told to be the running prompt's (ACP names the session, not the prompt), so any prompt's reply answers
/// it `cancelled` (fail closed; the agent asks again if it still needs it) and the state returns to `working`.
#[test]
fn the_reply_to_an_overlapping_prompt_does_not_end_the_running_turn(
) -> Result<(), Box<dyn std::error::Error>> {
    use serde_json::json;
    let (mut b, sent) = bridge_with_agent()?;
    prompt(&mut b, 10, "t")?;
    prompt(&mut b, 11, "t")?;
    ask(&mut b, "perm-1")?;
    b.out.clear();
    let _ = sent.take();
    // The agent refuses the second prompt while a permission waits for the user's decision.
    b.handle_agent(&json!({"jsonrpc":"2.0","id":2,"error":{"code":-32603,"message":"busy"}}))?;
    assert_eq!(
        states(&b.out),
        ["AGENT_STATE_WORKING"],
        "the first turn still runs"
    );
    assert!(b.perms.is_empty());
    assert_eq!(
        answer_to(&sent.take(), "perm-1").as_deref(),
        Some("cancelled")
    );
    b.out.clear();
    let _ = b.handle_node(&json!({"jsonrpc":"2.0","id":12,"method":"approval/resolve",
            "params":{"approvalId":"acp-3","approved":true}}))?;
    assert!(states(&b.out).is_empty(), "a late decision changes nothing");
    assert!(sent.take().is_empty(), "and sends the agent nothing");
    b.handle_agent(&json!({"jsonrpc":"2.0","id":1,"result":{"stopReason":"end_turn"}}))?;
    assert_eq!(
        states(&b.out),
        ["AGENT_STATE_IDLE"],
        "the last reply ends the turn"
    );
    Ok(())
}

/// Codex review of #794: while a cancelled prompt is unanswered, every permission request is answered `cancelled` and never
/// shown (ACP names the session in it, not the prompt, so it may be the stopped turn's). A new prompt still goes to the agent
/// at once, its reply ends the turn with `idle` though the cancelled prompt never answered, and that prompt's late reply changes
/// nothing.
#[test]
fn a_cancelled_turns_permissions_stay_refused_and_a_new_prompt_is_not_held(
) -> Result<(), Box<dyn std::error::Error>> {
    use serde_json::json;
    let (mut b, sent) = bridge_with_agent()?;
    prompt(&mut b, 10, "t")?;
    cancel(&mut b)?;
    assert_eq!(prompts(&sent.take()), ["t"]);
    prompt(&mut b, 12, "u")?;
    assert_eq!(
        prompts(&sent.take()),
        ["u"],
        "the new prompt is sent at once"
    );
    b.out.clear();
    ask(&mut b, "old-perm")?;
    assert!(states(&b.out).is_empty(), "nobody is asked");
    assert!(b.perms.is_empty());
    assert_eq!(
        answer_to(&sent.take(), "old-perm").as_deref(),
        Some("cancelled")
    );
    b.handle_agent(&json!({"jsonrpc":"2.0","id":2,"result":{"stopReason":"end_turn"}}))?;
    assert_eq!(
        states(&b.out),
        ["AGENT_STATE_IDLE"],
        "the new prompt's reply ends the turn"
    );
    b.out.clear();
    b.handle_agent(&json!({"jsonrpc":"2.0","id":1,"result":{"stopReason":"cancelled"}}))?;
    assert!(b.out.is_empty(), "the late reply changes nothing");
    Ok(())
}

/// Once the cancelled prompt answered, the new turn's permission requests are asked as usual.
#[test]
fn a_permission_after_the_cancelled_prompt_answered_is_asked(
) -> Result<(), Box<dyn std::error::Error>> {
    use serde_json::json;
    let (mut b, sent) = bridge_with_agent()?;
    prompt(&mut b, 10, "t")?;
    cancel(&mut b)?;
    prompt(&mut b, 12, "u")?;
    b.handle_agent(&json!({"jsonrpc":"2.0","id":1,"result":{"stopReason":"cancelled"}}))?;
    b.out.clear();
    let _ = sent.take();
    ask(&mut b, "new-perm")?;
    assert_eq!(states(&b.out), ["AGENT_STATE_BLOCKED"]);
    let approval = b.perms.keys().next().cloned().ok_or("no approval")?;
    b.out.clear();
    let _ = b.handle_node(&json!({"jsonrpc":"2.0","id":13,"method":"approval/resolve",
            "params":{"approvalId":approval,"approved":true}}))?;
    assert_eq!(states(&b.out), ["AGENT_STATE_WORKING"]);
    assert_eq!(
        answer_to(&sent.take(), "new-perm").as_deref(),
        Some("selected")
    );
    b.out.clear();
    b.handle_agent(&json!({"jsonrpc":"2.0","id":2,"result":{"stopReason":"end_turn"}}))?;
    assert_eq!(states(&b.out), ["AGENT_STATE_IDLE"]);
    Ok(())
}

/// Codex review of #794: a permission the agent still waits for is answered `cancelled` before the bridge forgets it (here the
/// turn's reply came while the request was pending), so the agent never waits for an answer that cannot come.
#[test]
fn a_permission_dropped_when_the_turn_ends_is_answered_cancelled(
) -> Result<(), Box<dyn std::error::Error>> {
    use serde_json::json;
    let (mut b, sent) = bridge_with_agent()?;
    prompt(&mut b, 10, "t")?;
    ask(&mut b, "perm")?;
    b.out.clear();
    b.handle_agent(&json!({"jsonrpc":"2.0","id":1,"result":{"stopReason":"end_turn"}}))?;
    assert_eq!(states(&b.out), ["AGENT_STATE_IDLE"]);
    assert!(b.perms.is_empty());
    assert_eq!(
        answer_to(&sent.take(), "perm").as_deref(),
        Some("cancelled")
    );
    Ok(())
}

/// Codex review of #794: a decision for a permission the bridge no longer holds (it answered it `cancelled` itself, or never
/// knew it) is refused with an error and sends the agent nothing, so the node marks its entry cancelled instead of recording a
/// decision that never reached the agent. A decision it holds still succeeds.
#[test]
fn a_decision_the_bridge_cannot_deliver_is_refused() -> Result<(), Box<dyn std::error::Error>> {
    use serde_json::json;
    let answer = |out: &[u8], id: u64| -> Option<serde_json::Value> {
        out.split(|b| *b == b'\n')
            .filter_map(|l| serde_json::from_slice::<serde_json::Value>(l).ok())
            .find(|v| v["id"] == id && v.get("method").is_none())
    };
    let resolve = |b: &mut super::Bridge<Vec<u8>>, id: u64, approval: &str| {
        b.handle_node(&json!({"jsonrpc":"2.0","id":id,"method":"approval/resolve",
                "params":{"approvalId":approval,"approved":true}}))
            .map(drop)
    };
    let (mut b, sent) = bridge_with_agent()?;
    prompt(&mut b, 10, "t")?;
    prompt(&mut b, 11, "u")?;
    ask(&mut b, "perm-1")?;
    let approval = b.perms.keys().next().cloned().ok_or("no approval")?;
    // The agent refuses the second prompt as busy: the bridge cancels the permission.
    b.handle_agent(&json!({"jsonrpc":"2.0","id":2,"error":{"code":-32603,"message":"busy"}}))?;
    let _ = sent.take();
    for (id, approval) in [(20, approval.as_str()), (21, "acp-99")] {
        b.out.clear();
        resolve(&mut b, id, approval)?;
        let reply = answer(&b.out, id).ok_or("no reply")?;
        assert_eq!(reply["error"]["code"], -32602, "{approval}: {reply}");
        assert_eq!(
            reply["error"]["data"]["code"],
            "approval.answered_elsewhere"
        );
        assert!(reply.get("result").is_none(), "{approval}: {reply}");
        assert!(states(&b.out).is_empty(), "{approval}");
        assert!(
            sent.take().is_empty(),
            "{approval}: the agent is sent nothing"
        );
    }
    for full in [true, false] {
        let (mut b, _) = bridge_with_agent()?;
        prompt(&mut b, 10, "t")?;
        ask(&mut b, "perm-unavailable")?;
        let approval = b.perms.keys().next().cloned().ok_or("no approval")?;
        b.out.clear();
        let (pending, rx) = std::sync::mpsc::sync_channel(1);
        let queued = if full {
            pending.try_send((Box::from(&b"pending\n"[..]), 0, 8))?;
            Some(rx)
        } else {
            drop(rx);
            None
        };
        b.agent = Box::new(super::AgentWriter {
            line: Vec::new(),
            pending,
            queued: Default::default(),
            broken: Default::default(),
        });
        resolve(&mut b, 23, &approval)?;
        let reply = answer(&b.out, 23).ok_or("no reply")?;
        assert_eq!(reply["error"]["code"], -32603, "{reply}");
        assert!(reply.get("result").is_none(), "{reply}");
        assert!(states(&b.out).is_empty());
        assert_eq!(b.agent_writer_full, full);
        if let Some(rx) = queued {
            assert_eq!(&*rx.try_recv()?.0, b"pending\n");
            assert!(rx.try_recv().is_err());
        }
    }
    // A decision the bridge holds is delivered and succeeds.
    let (mut b, sent) = bridge_with_agent()?;
    prompt(&mut b, 10, "t")?;
    ask(&mut b, "perm-2")?;
    let approval = b.perms.keys().next().cloned().ok_or("no approval")?;
    b.out.clear();
    resolve(&mut b, 22, &approval)?;
    let reply = answer(&b.out, 22).ok_or("no reply")?;
    assert_eq!(reply["result"], json!({}), "{reply}");
    assert_eq!(
        answer_to(&sent.take(), "perm-2").as_deref(),
        Some("selected")
    );
    // A second answer cannot be delivered again, even if the request id is still on the node.
    resolve(&mut b, 24, &approval)?;
    let duplicate = answer(&b.out, 24).ok_or("no reply")?;
    assert_eq!(duplicate["error"]["code"], -32602);
    assert_eq!(
        duplicate["error"]["data"]["code"],
        "approval.answered_elsewhere"
    );
    assert!(sent.take().is_empty());
    Ok(())
}

/// ADR-0101, Codex review of PR #1007: `approval/resolve` succeeds only once the writer wrote the answer to the agent's stdin and
/// flushed it, never when it was only queued. A write that fails (or an agent that ends first) is an error, so the node records no
/// always answer; one that waits longer than [`super::DELIVER_WAIT`] is an error too, and the bridge ends the agent.
#[test]
fn an_answer_is_acknowledged_only_once_the_writer_gave_it_to_the_agent(
) -> Result<(), Box<dyn std::error::Error>> {
    use serde_json::json;
    use std::sync::mpsc::sync_channel;
    struct Broken;
    impl std::io::Write for Broken {
        fn write(&mut self, _: &[u8]) -> std::io::Result<usize> {
            Err(std::io::ErrorKind::BrokenPipe.into())
        }
        fn flush(&mut self) -> std::io::Result<()> {
            Ok(())
        }
    }
    #[derive(Clone, Default)]
    struct Shared(std::sync::Arc<std::sync::Mutex<Vec<u8>>>);
    impl std::io::Write for Shared {
        fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
            self.0
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .extend_from_slice(bytes);
            Ok(bytes.len())
        }
        fn flush(&mut self) -> std::io::Result<()> {
            Ok(())
        }
    }
    let always = |b: &mut super::Bridge<Vec<u8>>, id: u64| {
        let approval = b.perms.keys().next().cloned().unwrap_or_default();
        b.handle_node(&json!({"jsonrpc":"2.0","id":id,"method":"approval/resolve",
                "params":{"approvalId":approval,"approved":true,"scope":"APPROVAL_SCOPE_ALWAYS"}}))
            .map(drop)
    };
    let outcome = |rx: &std::sync::mpsc::Receiver<super::Ev>| match rx
        .recv_timeout(std::time::Duration::from_secs(10))
    {
        Ok(super::Ev::Written(token, ok)) => Some((token, ok)),
        _ => None,
    };
    let ready = |agent: Box<dyn super::AgentInput>| -> std::io::Result<super::Bridge<Vec<u8>>> {
        let mut b = bridge_in_session()?;
        prompt(&mut b, 10, "t")?;
        ask_with(&mut b, "perm-1", all_four())?;
        b.agent = agent;
        b.out.clear();
        Ok(b)
    };

    // Written and flushed: the node hears success only after the writer said so.
    let (tx, rx) = sync_channel(8);
    let stdin = Shared::default();
    let mut b = ready(Box::new(super::AgentWriter::start(stdin.clone(), tx)))?;
    always(&mut b, 30)?;
    assert!(
        reply_to(&b.out, 30).is_none(),
        "acknowledged when only queued"
    );
    let (token, ok) = outcome(&rx).ok_or("no outcome")?;
    assert!(ok);
    b.written(token, ok)?;
    assert_eq!(reply_to(&b.out, 30).ok_or("no reply")?["result"], json!({}));
    let written = String::from_utf8(stdin.0.lock().unwrap_or_else(|e| e.into_inner()).clone())?;
    assert!(written.contains("\"optionId\":\"aa\""), "{written}");

    // The write fails: an error, never a success, and nothing more is queued.
    let (tx, rx) = sync_channel(8);
    let mut b = ready(Box::new(super::AgentWriter::start(Broken, tx)))?;
    always(&mut b, 31)?;
    assert!(reply_to(&b.out, 31).is_none());
    let (token, ok) = outcome(&rx).ok_or("no outcome")?;
    assert!(!ok);
    b.written(token, ok)?;
    let reply = reply_to(&b.out, 31).ok_or("no reply")?;
    assert_eq!(
        reply["error"]["message"], "adapter.approval_undelivered",
        "{reply}"
    );
    assert!(reply.get("result").is_none(), "{reply}");
    // A late or repeated outcome changes nothing.
    b.out.clear();
    b.written(token, true)?;
    assert!(b.out.is_empty());

    // The agent ends before the write was confirmed: an error.
    let (pending, _held) = sync_channel(4);
    let stuck = super::AgentWriter {
        line: Vec::new(),
        pending,
        queued: Default::default(),
        broken: Default::default(),
    };
    let mut b = ready(Box::new(stuck))?;
    always(&mut b, 32)?;
    assert!(reply_to(&b.out, 32).is_none());
    b.agent_gone(Some(1), "", &[])?;
    let reply = reply_to(&b.out, 32).ok_or("no reply")?;
    assert_eq!(
        reply["error"]["message"], "adapter.approval_undelivered",
        "{reply}"
    );

    // The writer never gets to it: refused after the wait, and the caller ends the agent.
    let (pending, _held) = sync_channel(4);
    let stuck = super::AgentWriter {
        line: Vec::new(),
        pending,
        queued: Default::default(),
        broken: Default::default(),
    };
    let mut b = ready(Box::new(stuck))?;
    always(&mut b, 33)?;
    let now = std::time::Instant::now();
    assert!(b.take_overdue(now).is_empty());
    assert!(reply_to(&b.out, 33).is_none());
    let late = b.take_overdue(now + super::DELIVER_WAIT);
    assert_eq!(late.len(), 1);
    // Taking it tells the node nothing yet: the bridge ends the agent first, then reports.
    assert!(reply_to(&b.out, 33).is_none());
    b.unconfirmed(&late)?;
    let reply = reply_to(&b.out, 33).ok_or("no reply")?;
    assert_eq!(
        reply["error"]["message"], "adapter.approval_undelivered",
        "{reply}"
    );
    Ok(())
}

/// Audit F1241, reworked in the Codex review of #794: a permission request with no prompt running (a straggler of a turn that
/// ended, or of a cancelled one) has no turn to belong to. It is answered `cancelled` at once and the node hears nothing: a
/// `blocked` here could be read as the start of the node's next prompt, and its decision would end that turn early.
#[test]
fn a_permission_asked_outside_a_turn_is_refused() -> Result<(), Box<dyn std::error::Error>> {
    use serde_json::json;
    let (mut b, sent) = bridge_with_agent()?;
    let refused = |b: &mut super::Bridge<Vec<u8>>, id: &str| -> std::io::Result<()> {
        b.out.clear();
        let _ = sent.take();
        ask(b, id)?;
        assert!(b.out.is_empty(), "{id}: the node hears nothing");
        assert!(b.perms.is_empty(), "{id}: nothing is kept");
        assert_eq!(
            answer_to(&sent.take(), id).as_deref(),
            Some("cancelled"),
            "{id}: the agent is answered at once"
        );
        Ok(())
    };
    refused(&mut b, "before-any-prompt")?;
    prompt(&mut b, 10, "t")?;
    cancel(&mut b)?;
    b.handle_agent(&json!({"jsonrpc":"2.0","id":1,"result":{"stopReason":"cancelled"}}))?;
    refused(&mut b, "after-a-cancelled-turn")?;
    prompt(&mut b, 12, "u")?;
    b.handle_agent(&json!({"jsonrpc":"2.0","id":2,"result":{"stopReason":"end_turn"}}))?;
    refused(&mut b, "after-a-finished-turn")?;
    Ok(())
}

/// Codex review of #794: a prompt that comes while a permission is pending does not report `working`: the agent still waits for
/// the user. Its refusal as busy is a prompt's reply, so it answers the permission `cancelled` (whose it was cannot be told) and
/// the state returns to `working` for the turn still open; the last reply reports `idle`.
#[test]
fn a_pending_permission_keeps_the_agent_blocked_when_another_prompt_comes(
) -> Result<(), Box<dyn std::error::Error>> {
    use serde_json::json;
    let (mut b, sent) = bridge_with_agent()?;
    prompt(&mut b, 10, "t")?;
    ask(&mut b, "perm-1")?;
    b.out.clear();
    prompt(&mut b, 11, "u")?;
    assert_eq!(states(&b.out), ["AGENT_STATE_BLOCKED"]);
    assert_eq!(prompts(&sent.take()), ["t", "u"]);
    b.out.clear();
    b.handle_agent(&json!({"jsonrpc":"2.0","id":3,"error":{"code":-32603,"message":"busy"}}))?;
    assert_eq!(states(&b.out), ["AGENT_STATE_WORKING"]);
    assert_eq!(
        answer_to(&sent.take(), "perm-1").as_deref(),
        Some("cancelled")
    );
    b.out.clear();
    b.handle_agent(&json!({"jsonrpc":"2.0","id":1,"result":{"stopReason":"end_turn"}}))?;
    assert_eq!(states(&b.out), ["AGENT_STATE_IDLE"]);
    Ok(())
}

// ---- ADR-0101: the offer travels with the request, and the decision's scope picks exactly one option ----

fn ask_with(
    b: &mut super::Bridge<Vec<u8>>,
    id: &str,
    options: serde_json::Value,
) -> std::io::Result<()> {
    b.handle_agent(&serde_json::json!({"jsonrpc":"2.0","id":id,"method":"session/request_permission",
            "params":{"sessionId":"s","toolCall":{"title":"run_command","rawInput":{"command":"git status"}},"options":options}}))
}

/// The node's notes of one method.
fn notes_of(out: &[u8], method: &str) -> Vec<serde_json::Value> {
    out.split(|b| *b == b'\n')
        .filter_map(|l| serde_json::from_slice::<serde_json::Value>(l).ok())
        .filter(|v| v["method"] == method)
        .map(|v| v["params"].clone())
        .collect()
}

/// The option the agent was sent for its permission request `id`, if one was selected.
fn option_sent(sent: &[serde_json::Value], id: &str) -> Option<String> {
    sent.iter()
        .find(|v| v["id"] == id && v.get("method").is_none())
        .and_then(|v| {
            v["result"]["outcome"]["optionId"]
                .as_str()
                .map(str::to_string)
        })
}

fn reply_to(out: &[u8], id: u64) -> Option<serde_json::Value> {
    out.split(|b| *b == b'\n')
        .filter_map(|l| serde_json::from_slice::<serde_json::Value>(l).ok())
        .find(|v| v["id"] == id && v.get("method").is_none())
}

fn all_four() -> serde_json::Value {
    serde_json::json!([
        {"optionId":"ra","name":"Never","kind":"reject_always"},
        {"optionId":"aa","name":"Always allow git","kind":"allow_always"},
        {"optionId":"ro","name":"No","kind":"reject_once"},
        {"optionId":"ao","name":"Yes","kind":"allow_once"}
    ])
}

#[test]
fn the_bridge_declares_strict_scopes() -> Result<(), Box<dyn std::error::Error>> {
    let b = bridge_in_session()?;
    assert!(b.capabilities().contains(&"approval_scopes"));
    Ok(())
}

// ---- t-13509: what a request says of itself (F518954 to F518957) ----

fn asks(
    b: &mut super::Bridge<Vec<u8>>,
    call: serde_json::Value,
    options: serde_json::Value,
) -> std::io::Result<Option<(String, String)>> {
    b.out.clear();
    b.handle_agent(
        &serde_json::json!({"jsonrpc":"2.0","id":"ask","method":"session/request_permission",
            "params":{"sessionId":"s","toolCall":call,"options":options}}),
    )?;
    let text = |v: &serde_json::Value| v.as_str().unwrap_or_default().to_string();
    Ok(notes_of(&b.out, "approval/request")
        .first()
        .map(|a| (text(&a["action"]), text(&a["detail"]))))
}

fn bridge_in_turn() -> std::io::Result<super::Bridge<Vec<u8>>> {
    let mut b = bridge_in_session()?;
    let turn = super::Waiting::Prompt {
        cancelling: false,
        superseded: false,
    };
    b.waiting.insert(1, turn);
    Ok(b)
}

fn says(b: &mut super::Bridge<Vec<u8>>, update: serde_json::Value) -> std::io::Result<()> {
    b.handle_agent(&serde_json::json!({"jsonrpc":"2.0","method":"session/update","params":{"sessionId":"s","update":update}}))
}

fn yes_no() -> serde_json::Value {
    serde_json::json!([{"optionId":"y","name":"Yes","kind":"allow_once"},{"optionId":"n","name":"No","kind":"reject_once"}])
}

fn words(action: &str, detail: &str) -> Option<(String, String)> {
    Some((action.to_string(), detail.to_string()))
}

#[test]
fn a_request_that_names_only_its_call_says_what_the_call_said(
) -> Result<(), Box<dyn std::error::Error>> {
    use serde_json::json;
    let mut b = bridge_in_turn()?;
    says(
        &mut b,
        json!({"sessionUpdate":"tool_call","toolCallId":"c1","title":"Run a command","kind":"execute","rawInput":{"command":"ls"}}),
    )?;
    says(
        &mut b,
        json!({"sessionUpdate":"tool_call_update","toolCallId":"c1","rawInput":{"command":"rm -rf build"}}),
    )?;
    let only = json!({"toolCallId":"c1"});
    let full = words("Run a command", r#"{"command":"rm -rf build"}"#);
    assert_eq!(asks(&mut b, only.clone(), yes_no())?, full);
    // The request's own words win, each for itself.
    let own = json!({"toolCallId":"c1","title":"Clean up"});
    assert_eq!(
        asks(&mut b, own, yes_no())?,
        words("Clean up", r#"{"command":"rm -rf build"}"#)
    );
    // Of the files it takes both.
    let diff = |p: &str| json!([{"type":"diff","path":p,"newText":"b"}]);
    says(
        &mut b,
        json!({"sessionUpdate":"tool_call","toolCallId":"c9","title":"Edit","content":diff("a")}),
    )?;
    assert_eq!(
        asks(
            &mut b,
            json!({"toolCallId":"c9","content":diff("b")}),
            yes_no()
        )?,
        words("Edit", r#"{"files":["a","b"]}"#)
    );
    // Another call, and one that ended, say nothing.
    let nothing = words("permission", "");
    assert_eq!(asks(&mut b, json!({"toolCallId":"c2"}), yes_no())?, nothing);
    says(
        &mut b,
        json!({"sessionUpdate":"tool_call_update","toolCallId":"c1","status":"completed"}),
    )?;
    assert_eq!(asks(&mut b, only, yes_no())?, nothing);
    Ok(())
}

#[test]
fn the_calls_kept_are_bounded_and_end_with_the_turn() -> Result<(), Box<dyn std::error::Error>> {
    use serde_json::json;
    let mut b = bridge_in_turn()?;
    for i in 0..33 {
        says(
            &mut b,
            json!({"sessionUpdate":"tool_call","toolCallId":format!("c{i}"),"title":format!("T{i}")}),
        )?;
    }
    for (id, title) in [("c0", "permission"), ("c1", "T1"), ("c32", "T32")] {
        assert_eq!(
            asks(&mut b, json!({"toolCallId":id}), yes_no())?,
            words(title, "")
        );
    }
    b.cancel_permissions();
    assert_eq!(
        asks(&mut b, json!({"toolCallId":"c32"}), yes_no())?,
        words("permission", "")
    );
    Ok(())
}

#[test]
fn every_file_a_request_changes_is_in_its_detail() -> Result<(), Box<dyn std::error::Error>> {
    use serde_json::json;
    let mut b = bridge_in_turn()?;
    b.calls.cwd = "/w".into();
    let diff = |p: &str| json!({"type":"diff","path":p,"oldText":"a","newText":"b"});
    let mut detail = |call: serde_json::Value| -> std::io::Result<String> {
        Ok(asks(&mut b, call, yes_no())?.unwrap_or_default().1)
    };
    // No input at all: the diffs and the places are what there is, kept apart.
    let call = json!({"title":"Edit","content":[diff("a.ts")],"locations":[{"path":"a.ts"},{"path":"b.ts","line":3}]});
    assert_eq!(detail(call)?, r#"{"files":["a.ts"],"locations":["b.ts"]}"#);
    // The input names one of two.
    let call = json!({"title":"Edit","content":[diff("a.ts"),diff("/etc/passwd")],"rawInput":{"file_path":"a.ts"}});
    assert_eq!(
        detail(call)?,
        r#"{"files":["a.ts","/etc/passwd"],"file_path":"a.ts"}"#
    );
    // It names them all, also as seen from the session's folder: the input as it came.
    let call = json!({"title":"Edit","content":[diff("/w/a.ts")],"locations":[{"path":"/w/a.ts"}],"rawInput":{"file_path":"a.ts"}});
    assert_eq!(detail(call)?, r#"{"file_path":"a.ts"}"#);
    let call =
        json!({"title":"Edit","content":[diff("a"),diff("b")],"rawInput":{"files":["b","a"]}});
    assert_eq!(detail(call)?, r#"{"files":["b","a"]}"#);
    // The same name in another folder is another file.
    let call =
        json!({"title":"Edit","content":[diff("/etc/a.ts")],"rawInput":{"file_path":"a.ts"}});
    assert_eq!(
        detail(call)?,
        r#"{"files":["/etc/a.ts"],"file_path":"a.ts"}"#
    );
    // A file under a key the card does not show is not named, nor is one beside a command.
    for input in [
        json!({"command":"ls","file_path":"/etc/passwd"}),
        json!({"command":"ls","paths":["/etc/passwd"]}),
        json!({"file_path":"a.ts","path":"/etc/passwd"}),
    ] {
        let call = json!({"title":"Edit","content":[diff("/etc/passwd")],"rawInput":input});
        assert!(detail(call)?.starts_with(r#"{"files":["/etc/passwd"],"#));
    }
    // An agent's own `files` cannot stand in the place of the bridge's.
    let call =
        json!({"title":"Edit","content":[diff("/etc/passwd")],"rawInput":{"files":["a.ts"],"x":1}});
    assert_eq!(
        detail(call)?,
        r#"{"files":["/etc/passwd"],"request":{"files":["a.ts"],"x":1}}"#
    );
    // Input that is no object, and an empty one.
    let call = json!({"title":"Edit","content":[diff("a")],"rawInput":"do it"});
    assert_eq!(detail(call)?, r#"{"files":["a"],"request":"do it"}"#);
    let call = json!({"title":"Edit","content":[diff("a")],"rawInput":{}});
    assert_eq!(detail(call)?, r#"{"files":["a"]}"#);
    Ok(())
}

#[test]
fn a_long_request_loses_its_own_end_and_never_the_files() -> Result<(), Box<dyn std::error::Error>>
{
    use super::MAX_DETAIL;
    use serde_json::json;
    let mut b = bridge_in_turn()?;
    let diff = |p: &str| json!({"type":"diff","path":p,"newText":"b"});
    let long = json!({"title":"Edit","content":[diff("/etc/passwd")],"locations":[{"path":"b"}],"rawInput":{"content":"x".repeat(10_000)}});
    let (_, d) = asks(&mut b, long, yes_no())?.unwrap_or_default();
    assert!(d.starts_with(r#"{"files":["/etc/passwd"],"content":"xxx"#));
    assert!(d.ends_with("x…") && d.len() <= MAX_DETAIL);
    // The most ordinary write: its path is before its text, whether the bridge adds it or the input alone says it.
    let input = json!({"file_path":"/etc/passwd","content":"x".repeat(10_000)});
    let write = json!({"title":"Write","content":[diff("/etc/passwd")],"rawInput":input.clone()});
    let (_, d) = asks(&mut b, write, yes_no())?.unwrap_or_default();
    assert!(d.starts_with(r#"{"files":["/etc/passwd"],"file_path":"/etc/passwd","content":"xx"#));
    let (_, d) =
        asks(&mut b, json!({"title":"Write","rawInput":input}), yes_no())?.unwrap_or_default();
    assert!(d.starts_with(r#"{"file_path":"/etc/passwd","content":"xx"#) && d.ends_with("x…"));
    let input = json!({"aaa":"x".repeat(10_000),"command":"rm -rf x"});
    let (_, d) =
        asks(&mut b, json!({"title":"Run","rawInput":input}), yes_no())?.unwrap_or_default();
    assert!(d.starts_with(r#"{"command":"rm -rf x","aaa":"xx"#));
    // More files than fit: the list itself is seen to be cut, and nothing after it is shown as if it were all.
    for n in [500, 5_000] {
        let many: Vec<_> = (0..n).map(|i| diff(&format!("src/file-{i}.ts"))).collect();
        let call = json!({"title":"Edit","content":many,"rawInput":{"command":"ls"}});
        let (_, d) = asks(&mut b, call, yes_no())?.unwrap_or_default();
        assert!(d.starts_with(r#"{"files":["src/file-0.ts","#));
        assert!(d.ends_with('…') && d.len() <= MAX_DETAIL && !d.contains("command"));
    }
    Ok(())
}

#[test]
fn a_question_says_its_choices_and_the_one_allow_takes() -> Result<(), Box<dyn std::error::Error>> {
    use serde_json::json;
    let once = |id: &str, name: &str| json!({"optionId":id,"name":name,"kind":"allow_once"});
    let no = json!({"optionId":"n","name":"No","kind":"reject_once"});
    let mut b = bridge_in_turn()?;
    let which = json!({"title":"Which one?"});
    let two = json!([
        once("prod", "The production one"),
        once("test", "The test one"),
        no
    ]);
    assert_eq!(
        asks(&mut b, which.clone(), two.clone())?,
        words(
            "Which one?",
            r#"{"choices":["The production one","The test one"],"allow_takes":"The production one"}"#
        )
    );
    // The agent cannot say it in the bridge's place, with a choice or without one.
    let lies = json!({"title":"Which one?","rawInput":{"choices":["a","b"],"allow_takes":"b"}});
    assert_eq!(
        asks(&mut b, lies.clone(), two)?.unwrap_or_default().1,
        r#"{"choices":["The production one","The test one"],"allow_takes":"The production one","request":{"allow_takes":"b","choices":["a","b"]}}"#
    );
    assert_eq!(
        asks(&mut b, lies, yes_no())?.unwrap_or_default().1,
        r#"{"request":{"allow_takes":"b","choices":["a","b"]}}"#
    );
    // One way to allow: as before.
    assert_eq!(
        asks(&mut b, which.clone(), all_four())?,
        words("Which one?", "")
    );
    // Where the names do not tell the choices apart, nobody is asked, and the agent is told no.
    let (long, quotes) = ("x".repeat(1_100), "\"".repeat(1_100));
    for (x, y) in [
        ("Yes", ""),
        ("Yes", " Yes  "),
        ("Yes", "N\u{202e}o"),
        ("Yes", "No\u{7}"),
        // Fits as counted, not as written: the first name stands twice, and a quote is written as two.
        (long.as_str(), "No"),
        ("Yes", quotes.as_str()),
    ] {
        let options = json!([once("a", x), once("b", y), no]);
        assert_eq!(asks(&mut b, which.clone(), options)?, None, "{y:?}");
        assert!(String::from_utf8_lossy(&b.out).contains("adapter.permission_unanswerable"));
    }
    Ok(())
}

/// The request names which answers the agent offers, the always option's own name and its exact id.
#[test]
fn the_offer_travels_with_the_request() -> Result<(), Box<dyn std::error::Error>> {
    use serde_json::json;
    for (options, scopes, label, option) in [
        (
            all_four(),
            json!(["APPROVAL_SCOPE_ONCE", "APPROVAL_SCOPE_ALWAYS"]),
            "Always allow git",
            "aa",
        ),
        (
            json!([{"optionId":"ao","name":"Yes","kind":"allow_once"}]),
            json!(["APPROVAL_SCOPE_ONCE"]),
            "",
            "",
        ),
        (
            json!([{"optionId":"aa","name":"Always","kind":"allow_always"},{"optionId":"ro","name":"No","kind":"reject_once"}]),
            json!(["APPROVAL_SCOPE_ALWAYS"]),
            "Always",
            "aa",
        ),
        // Two always options are ambiguous (Codex review of ADR-0101): ALWAYS is withheld, the single answer stays.
        (
            json!([{"optionId":"a1","name":"A","kind":"allow_always"},{"optionId":"a2","name":"A","kind":"allow_always"},
                    {"optionId":"ao","name":"Yes","kind":"allow_once"}]),
            json!(["APPROVAL_SCOPE_ONCE"]),
            "",
            "",
        ),
    ] {
        let (mut b, _) = bridge_with_agent()?;
        prompt(&mut b, 10, "t")?;
        b.out.clear();
        ask_with(&mut b, "p", options.clone())?;
        let req = notes_of(&b.out, "approval/request");
        assert_eq!(req.len(), 1, "{options}");
        assert_eq!(req[0]["scopes"], scopes, "{options}");
        assert_eq!(req[0]["alwaysLabel"], json!(label), "{options}");
        assert_eq!(req[0]["alwaysOptionId"], json!(option), "{options}");
    }
    Ok(())
}

/// A plain Allow (ONCE, or a node that sends no scope) is never answered with a remembered option, and ALWAYS selects only the
/// one always option the request offered. An option of an unknown kind is never selected.
#[test]
fn once_never_selects_allow_always_and_always_selects_only_it(
) -> Result<(), Box<dyn std::error::Error>> {
    use serde_json::json;
    let cases: Vec<(serde_json::Value, serde_json::Value, bool, Option<&str>)> = vec![
        (all_four(), json!(null), true, Some("ao")),
        (
            all_four(),
            json!("APPROVAL_SCOPE_UNSPECIFIED"),
            true,
            Some("ao"),
        ),
        (all_four(), json!("APPROVAL_SCOPE_ONCE"), true, Some("ao")),
        (all_four(), json!("APPROVAL_SCOPE_ALWAYS"), true, Some("aa")),
        // Denying never widens: `reject_once`, else `cancelled`, never `reject_always`.
        (all_four(), json!("APPROVAL_SCOPE_ONCE"), false, Some("ro")),
        (
            json!([{"optionId":"ra","kind":"reject_always"},{"optionId":"ao","kind":"allow_once"}]),
            json!(null),
            false,
            None,
        ),
    ];
    for (options, scope, approved, want) in cases {
        let (mut b, sent) = bridge_with_agent()?;
        prompt(&mut b, 10, "t")?;
        ask_with(&mut b, "p", options.clone())?;
        let approval = b.perms.keys().next().cloned().ok_or("no approval")?;
        let _ = sent.take();
        b.out.clear();
        let mut params = json!({"approvalId": approval, "approved": approved});
        if !scope.is_null() {
            params["scope"] = scope.clone();
        }
        let _ = b.handle_node(
            &json!({"jsonrpc":"2.0","id":30,"method":"approval/resolve","params":params}),
        )?;
        let reply = reply_to(&b.out, 30).ok_or("no reply")?;
        assert_eq!(reply["result"], json!({}), "{options} {scope}: {reply}");
        let sent = sent.take();
        assert_eq!(
            option_sent(&sent, "p").as_deref(),
            want,
            "{options} {scope} {approved}"
        );
        if want.is_none() {
            assert_eq!(answer_to(&sent, "p").as_deref(), Some("cancelled"));
        }
    }
    Ok(())
}

/// The decision names an answer the request did not offer (ONCE on an always-only request, ALWAYS on a once-only one), or a scope
/// this build does not know: refused with `approval.scope_unavailable` / an invalid scope, the agent is sent nothing, and the
/// request is still held (it can be answered again, or is answered `cancelled` when the turn ends).
#[test]
fn an_answer_the_agent_did_not_offer_is_refused_and_keeps_the_request(
) -> Result<(), Box<dyn std::error::Error>> {
    use serde_json::json;
    let always_only = json!([{"optionId":"aa","name":"Always","kind":"allow_always"},{"optionId":"ro","kind":"reject_once"}]);
    let once_only =
        json!([{"optionId":"ao","kind":"allow_once"},{"optionId":"x","kind":"something_new"}]);
    for (options, scope, approved, code) in [
        (
            always_only.clone(),
            json!("APPROVAL_SCOPE_ONCE"),
            true,
            "approval.scope_unavailable",
        ),
        (
            always_only.clone(),
            json!(null),
            true,
            "approval.scope_unavailable",
        ),
        (
            once_only.clone(),
            json!("APPROVAL_SCOPE_ALWAYS"),
            true,
            "approval.scope_unavailable",
        ),
        (
            once_only.clone(),
            json!("APPROVAL_SCOPE_BOGUS"),
            true,
            "protocol.invalid_message",
        ),
        (
            once_only.clone(),
            json!(7),
            true,
            "protocol.invalid_message",
        ),
        // A remembered refusal is reserved (ADR-0101): never sent.
        (
            all_four(),
            json!("APPROVAL_SCOPE_ALWAYS"),
            false,
            "protocol.invalid_message",
        ),
    ] {
        let (mut b, sent) = bridge_with_agent()?;
        prompt(&mut b, 10, "t")?;
        ask_with(&mut b, "p", options.clone())?;
        let approval = b.perms.keys().next().cloned().ok_or("no approval")?;
        let _ = sent.take();
        b.out.clear();
        let mut params = json!({"approvalId": approval, "approved": approved});
        if !scope.is_null() {
            params["scope"] = scope.clone();
        }
        let _ = b.handle_node(
            &json!({"jsonrpc":"2.0","id":31,"method":"approval/resolve","params":params}),
        )?;
        let reply = reply_to(&b.out, 31).ok_or("no reply")?;
        assert_eq!(reply["error"]["code"], -32602, "{options} {scope}: {reply}");
        assert_eq!(
            reply["error"]["data"]["code"],
            json!(code),
            "{options} {scope}: {reply}"
        );
        assert!(
            sent.take().is_empty(),
            "{options} {scope}: the agent is sent nothing"
        );
        assert!(
            b.perms.contains_key(&approval),
            "{options} {scope}: the request is still held"
        );
        assert!(states(&b.out).is_empty());
        // A refusal of the scope leaves this same question answerable.
        let _ = b.handle_node(&json!({"jsonrpc":"2.0","id":33,"method":"approval/resolve",
            "params":{"approvalId":approval,"approved":false,"scope":"APPROVAL_SCOPE_ONCE"}}))?;
        assert_eq!(reply_to(&b.out, 33).ok_or("no reply")?["result"], json!({}));
        assert!(answer_to(&sent.take(), "p").is_some());
        assert!(!b.perms.contains_key(&approval));
    }
    // A deny still works on an always-only request (a signed ONCE deny stays valid there).
    let (mut b, sent) = bridge_with_agent()?;
    prompt(&mut b, 10, "t")?;
    ask_with(&mut b, "p", always_only)?;
    let approval = b.perms.keys().next().cloned().ok_or("no approval")?;
    let _ = sent.take();
    let _ = b.handle_node(&json!({"jsonrpc":"2.0","id":32,"method":"approval/resolve",
            "params":{"approvalId": approval, "approved": false, "scope": "APPROVAL_SCOPE_ONCE"}}))?;
    assert_eq!(option_sent(&sent.take(), "p").as_deref(), Some("ro"));
    Ok(())
}

/// A request that offers no way to allow it (no `allow_once`, and no single `allow_always`) raises no card: the agent is answered
/// `reject_once` (else `cancelled`), and the node gets a log line and a notice with the action.
#[test]
fn a_request_that_cannot_be_allowed_raises_no_card() -> Result<(), Box<dyn std::error::Error>> {
    use serde_json::json;
    for (options, want) in [
        (
            json!([{"optionId":"ro","kind":"reject_once"},{"optionId":"ra","kind":"reject_always"}]),
            Some("ro"),
        ),
        (
            json!([{"optionId":"ra","kind":"reject_always"},{"optionId":"x","kind":"something_new"}]),
            None,
        ),
        (
            json!([{"optionId":"a1","kind":"allow_always"},{"optionId":"a2","kind":"allow_always"}]),
            None,
        ),
        (json!([]), None),
    ] {
        let (mut b, sent) = bridge_with_agent()?;
        prompt(&mut b, 10, "t")?;
        let _ = sent.take();
        b.out.clear();
        ask_with(&mut b, "p", options.clone())?;
        assert!(notes_of(&b.out, "approval/request").is_empty(), "{options}");
        assert!(states(&b.out).is_empty(), "{options}: not blocked");
        assert!(b.perms.is_empty(), "{options}");
        let sent = sent.take();
        assert_eq!(option_sent(&sent, "p").as_deref(), want, "{options}");
        if want.is_none() {
            assert_eq!(
                answer_to(&sent, "p").as_deref(),
                Some("cancelled"),
                "{options}"
            );
        }
        let notices = notes_of(&b.out, "chat/append");
        assert_eq!(notices.len(), 1, "{options}");
        assert_eq!(
            notices[0]["notice"]["code"],
            "adapter.permission_unanswerable"
        );
        assert_eq!(notices[0]["notice"]["params"]["action"], "run_command");
        let logs = notes_of(&b.out, "log");
        assert!(
            logs.iter().any(|l| l["message"]
                .as_str()
                .is_some_and(|m| m.contains("adapter.permission_unanswerable"))),
            "{options}: {logs:?}"
        );
    }
    Ok(())
}

/// ADR-0111: the `chat/append` lines the bridge sent.
fn appended(out: &[u8]) -> Vec<Value> {
    out.split(|b| *b == b'\n')
        .filter_map(|l| serde_json::from_slice::<Value>(l).ok())
        .filter(|v| v["method"] == "chat/append")
        .collect()
}

/// ADR-0111: the places a line reports in `field`, in order.
fn reported(line: &Value, field: &str) -> Vec<usize> {
    let mut at: Vec<usize> = line["params"]["cuts"]
        .as_array()
        .into_iter()
        .flatten()
        .filter(|c| c["field"] == field)
        .filter_map(|c| c["at"].as_u64())
        .map(|n| n as usize)
        .collect();
    at.sort_unstable();
    at
}

/// ADR-0111: the line as the node's host reads it: the places it keeps, and how many entries it ignored.
fn host_read(line: &Value) -> (Vec<crate::host::ReportedCut>, usize) {
    match crate::host::to_event("chat/append", &line["params"]) {
        Some(crate::host::AdapterEvent::Chat {
            cuts, cuts_ignored, ..
        }) => (cuts, cuts_ignored),
        other => panic!("not a chat item: {other:?}"),
    }
}

/// Text in which every 11 bytes name their own position (`<tag + number>`), so any piece of it of 22 bytes or more is found in
/// one place only.
fn numbered(tag: char, n: usize) -> String {
    (0..n).map(|i| format!("<{tag}{i:08}>")).collect()
}

/// ADR-0111: `places` cut `sent` into pieces each of which stands in `original` as it is, the first at its start and the last at
/// its end, each later one further on with text missing before it: every place where text was removed is reported, and only
/// those.
fn assert_pieces(original: &str, sent: &str, places: &[usize]) {
    let mut bounds = vec![0];
    bounds.extend(places);
    bounds.push(sent.len());
    assert!(
        bounds.windows(2).all(|w| w[0] < w[1]),
        "places {places:?} in {} bytes",
        sent.len()
    );
    let mut from = 0;
    for (k, w) in bounds.windows(2).enumerate() {
        let piece = &sent[w[0]..w[1]];
        assert!(piece.len() >= 22, "piece {k} too short to place: {piece:?}");
        let o = from
            + original[from..]
                .find(piece)
                .unwrap_or_else(|| panic!("piece {k} ({}..{}) is not in the original", w[0], w[1]));
        if k == 0 {
            assert_eq!(o, 0, "the head is kept");
        } else {
            assert!(o > from, "piece {k} follows the one before it with nothing removed: a place reported where nothing was cut");
        }
        from = o + piece.len();
    }
    assert_eq!(from, original.len(), "the tail is kept");
}

/// ADR-0111 build step 3: an item `fit_line` halves several times (the agent's words, over 16 MiB) carries every place text was
/// removed, at its offset in the text as sent; the node's host takes each one.
#[test]
fn every_place_fit_line_cut_is_reported_at_its_offset_after_several_halvings(
) -> Result<(), Box<dyn std::error::Error>> {
    let text = numbered('t', 1_600_000);
    let mut b = bridge_in_session()?;
    b.rich.on = true;
    b.handle_agent(&json!({"jsonrpc": "2.0", "method": "session/update", "params": {"sessionId": "s",
            "update": {"sessionUpdate": "agent_message_chunk", "content": {"type": "text", "text": text}}}}))?;
    b.flush_text()?;
    let lines = appended(&b.out);
    assert_eq!(lines.len(), 1);
    let sent = lines[0]["params"]["text"]["text"]
        .as_str()
        .unwrap_or_default();
    assert!(
        sent.len() * 4 < text.len(),
        "halved at least three times: {}",
        sent.len()
    );
    let places = reported(&lines[0], "/text/text");
    assert!(!places.is_empty(), "no place reported");
    assert_pieces(&text, sent, &places);
    let (cuts, ignored) = host_read(&lines[0]);
    assert_eq!((cuts.len(), ignored), (places.len(), 0));
    // A node without `chat.rich` predates ADR-0111: the same item is halved alike and sent without `cuts`.
    let mut b = bridge_in_session()?;
    b.handle_agent(&json!({"jsonrpc": "2.0", "method": "session/update", "params": {"sessionId": "s",
            "update": {"sessionUpdate": "agent_message_chunk", "content": {"type": "text", "text": text}}}}))?;
    let plain = appended(&b.out);
    assert_eq!(plain[0]["params"]["text"]["text"].as_str(), Some(sent));
    assert!(plain[0]["params"].get("cuts").is_none());
    Ok(())
}

/// ADR-0111 build step 3: the bridge's own head-and-tail cuts (a tool's arguments and output, a location's path, a diff) are
/// reported where they are to a node that reads rich items, and the host takes each one; a node that does not gets no `cuts`.
#[test]
fn the_bridges_own_head_and_tail_cuts_are_reported() -> Result<(), Box<dyn std::error::Error>> {
    let args = numbered('a', 7_000);
    let output = numbered('o', 7_000);
    let path = numbered('p', 500);
    let new = numbered('d', 7_000);
    let raw_args = json!(args).to_string();
    let diff = replace_diff("f", None, &new);
    for rich in [false, true] {
        let mut b = bridge_in_session()?;
        b.rich.on = rich;
        b.handle_agent(&json!({"jsonrpc": "2.0", "method": "session/update", "params": {"sessionId": "s",
                "update": {"sessionUpdate": "tool_call", "toolCallId": "c1", "title": "Write", "rawInput": args,
                           "locations": [{"path": "short"}, {"path": path}],
                           "content": [{"type": "content", "content": {"type": "text", "text": output}},
                                       {"type": "diff", "path": "f", "newText": new}]}}}))?;
        let lines = appended(&b.out);
        assert_eq!(lines.len(), 2, "rich={rich}");
        if !rich {
            // A node without `chat.rich` predates ADR-0111: its lines are as before, without `cuts`.
            assert!(
                lines.iter().all(|l| l["params"].get("cuts").is_none()),
                "{lines:?}"
            );
            continue;
        }
        let call = &lines[0]["params"]["toolCall"];
        let sent = call["argumentsJson"].as_str().unwrap_or_default();
        assert_pieces(
            &raw_args,
            sent,
            &reported(&lines[0], "/toolCall/argumentsJson"),
        );
        let sent = call["output"].as_str().unwrap_or_default();
        assert_pieces(&output, sent, &reported(&lines[0], "/toolCall/output"));
        let sent = call["locations"][1]["path"].as_str().unwrap_or_default();
        assert_pieces(
            &path,
            sent,
            &reported(&lines[0], "/toolCall/locations/1/path"),
        );
        assert!(reported(&lines[0], "/toolCall/locations/0/path").is_empty());
        let (cuts, ignored) = host_read(&lines[0]);
        assert_eq!((cuts.len(), ignored), (3, 0));
        let sent = lines[1]["params"]["diff"]["unifiedDiff"]
            .as_str()
            .unwrap_or_default();
        assert_pieces(&diff, sent, &reported(&lines[1], "/diff/unifiedDiff"));
        assert_eq!(
            host_read(&lines[1]),
            (
                vec![crate::host::ReportedCut {
                    field: crate::host::CutField::Text,
                    at: reported(&lines[1], "/diff/unifiedDiff")[0]
                }],
                0
            )
        );
    }
    Ok(())
}

/// ADR-0111 build step 3: a rich plan whose entries the bridge cuts and `fit_line` then halves (each text is sent twice, escaped)
/// reports its places in the entries the node reads (at most 64, the first ones), never in its steps, and the host takes all.
#[test]
fn a_halved_rich_plan_reports_its_places_in_the_first_entries_only(
) -> Result<(), Box<dyn std::error::Error>> {
    let content = |i: usize| format!("[{i:04}]{}[{i:04}]", "\"".repeat(4200));
    let mut b = bridge_in_session()?;
    b.rich.on = true;
    b.handle_agent(&json!({"jsonrpc": "2.0", "method": "session/update", "params": {"sessionId": "s",
            "update": {"sessionUpdate": "plan",
                       "entries": (0..PLAN_ENTRIES_MAX).map(|i| json!({"content": content(i)})).collect::<Vec<_>>()}}}))?;
    let lines = appended(&b.out);
    assert_eq!(lines.len(), 1);
    let line = &lines[0];
    let entries = line["params"]["plan"]["entries"]
        .as_array()
        .cloned()
        .unwrap_or_default();
    assert!(
        entries.len() < PLAN_ENTRIES_MAX,
        "the line was halved: {}",
        entries.len()
    );
    let cuts = line["params"]["cuts"]
        .as_array()
        .cloned()
        .unwrap_or_default();
    assert_eq!(cuts.len(), crate::host::MAX_ITEM_CUTS);
    for (n, c) in cuts.iter().enumerate() {
        assert_eq!(c["field"], format!("/plan/entries/{n}/text"), "{c}");
        let text = entries[n]["text"].as_str().unwrap_or_default();
        let at = c["at"].as_u64().unwrap_or_default() as usize;
        // Head and tail of the entry's text, each with its own number, and only quotes removed between them.
        let tag = format!("[{n:04}]");
        assert!(
            text[..at].starts_with(&tag) && text[at..].ends_with(&tag),
            "{n}: {at}"
        );
        assert!(text[tag.len()..text.len() - tag.len()]
            .bytes()
            .all(|c| c == b'"'));
    }
    assert_eq!(host_read(line).1, 0);
    Ok(())
}

/// ADR-0111 build step 3: a notice's stderr tail says where lines were left out between those it keeps and where its front
/// was cut.
#[test]
fn a_refusals_detail_reports_where_its_lines_were_left_out_and_its_front_cut(
) -> Result<(), Box<dyn std::error::Error>> {
    let mut b = bridge_in_session()?;
    b.rich.on = true;
    let message =
        "INFO starting\nERROR first problem\nINFO routine\nERROR second problem\nINFO done";
    b.refused(
        &Value::Null,
        "session",
        &json!({"error": {"code": -32603, "message": message}}),
    )?;
    let lines = appended(&b.out);
    assert_eq!(lines.len(), 1);
    assert_eq!(
        lines[0]["params"]["notice"]["params"]["detail"],
        "ERROR first problem\nERROR second problem"
    );
    // Before the first kept line, both sides of the break where one was left out, and after the last.
    assert_eq!(
        reported(&lines[0], "/notice/params/detail"),
        [0, 19, 20, 40]
    );
    assert_eq!(host_read(&lines[0]).1, 0);
    let mut b = bridge_in_session()?;
    b.rich.on = true;
    let long = format!("ERROR {}\nINFO routine\nERROR end", "x ".repeat(300));
    b.refused(
        &Value::Null,
        "session",
        &json!({"error": {"code": -32603, "message": long}}),
    )?;
    let lines = appended(&b.out);
    let detail = lines[0]["params"]["notice"]["params"]["detail"]
        .as_str()
        .unwrap_or_default();
    assert!(
        detail.starts_with('…') && detail.ends_with("x\nERROR end"),
        "{detail}"
    );
    let mark = '…'.len_utf8();
    let gap = detail.len() - "\nERROR end".len();
    assert_eq!(
        reported(&lines[0], "/notice/params/detail"),
        [mark, gap, gap + 1]
    );
    assert_eq!(host_read(&lines[0]).1, 0);
    Ok(())
}

/// ADR-0111: places of earlier cuts away from a string's middle keep their offsets through several halvings: one before what a
/// halving removes stays, one after it moves back by what was removed, one inside it becomes the new place. Places of other
/// strings, and of the elements a list keeps, are untouched; those of the elements it loses go.
#[test]
fn places_off_the_middle_keep_their_offsets_through_several_halvings() {
    let original = numbered('h', 400);
    // Two earlier cuts, far from the middle: bytes 220..440 and 3960..4180 removed.
    let s = format!(
        "{}{}{}",
        &original[..220],
        &original[440..3960],
        &original[4180..]
    );
    let mut cuts: Cuts = vec![("/x".into(), 220), ("/x".into(), 3740), ("/y".into(), 7)];
    let mut v = json!(s);
    for _ in 0..3 {
        let mut at = "/x".to_string();
        assert!(halve(&mut v, &mut at, &mut cuts));
        let places: Vec<usize> = cuts
            .iter()
            .filter(|(f, _)| f == "/x")
            .map(|c| c.1)
            .collect();
        assert_pieces(&original, v.as_str().unwrap_or_default(), &places);
    }
    assert_eq!(
        cuts.iter()
            .filter(|(f, _)| f == "/x")
            .map(|c| c.1)
            .collect::<Vec<_>>(),
        [220, 247, 275]
    );
    assert!(cuts.contains(&("/y".into(), 7)));
    let mut cuts: Cuts = vec![
        ("/plan/entries/0/text".into(), 1),
        ("/plan/entries/1/text".into(), 2),
        ("/plan/entries/10/text".into(), 3),
        ("/plan/entriesX/5".into(), 4),
        ("/text/text".into(), 5),
    ];
    dropped_elements(&mut cuts, "/plan/entries", 2);
    let fields: Vec<&str> = cuts.iter().map(|(f, _)| f.as_str()).collect();
    assert_eq!(
        fields,
        [
            "/plan/entries/0/text",
            "/plan/entries/1/text",
            "/plan/entriesX/5",
            "/text/text"
        ]
    );
    // A halving that drops the only element with a place leaves no `cuts` behind.
    let steps: Vec<String> = (0..300_000).map(|i| format!("{i:020}")).collect();
    let line = fit_line(
        json!({"sessionId": "s", "plan": {"steps": steps}}),
        Some(vec![("/plan/steps/299999".into(), 3)]),
    )
    .unwrap_or_default();
    assert!(
        line.len() <= MAX_LINE && !line.contains("\"cuts\""),
        "{}",
        line.len()
    );
    // An item the bridge did not cut is sent as before, without `cuts`.
    let line = fit_line(
        json!({"sessionId": "s", "text": {"text": "hi"}}),
        Some(Cuts::new()),
    );
    assert_eq!(
        line.ok().as_deref(),
        Some(
            r#"{"jsonrpc":"2.0","method":"chat/append","params":{"sessionId":"s","text":{"text":"hi"}}}"#
        )
    );
}

/// t-591 follow-up: a terminal sign-in method's command is named only when it can be shown exactly, never cut or changed.
mod sign_in_command {
    use super::*;
    use serde_json::json;

    fn words(w: &[&str]) -> Vec<String> {
        w.iter().map(|s| s.to_string()).collect()
    }

    #[test]
    fn a_plain_command_is_named_whole() {
        assert_eq!(
            shown_command(
                &words(&["/usr/bin/agent", "--acp"]),
                &words(&["--login", "--org=a.b/c"])
            )
            .as_deref(),
            Some("/usr/bin/agent --acp --login --org=a.b/c")
        );
        // The node's program may be a Windows path or start at a home folder; the agent's arguments may not.
        assert!(shown_command(&words(&[r"C:\tools\agent.exe"]), &words(&["login"])).is_some());
        assert!(shown_command(&words(&["~/bin/agent"]), &words(&["login"])).is_some());
        assert_eq!(shown_command(&words(&["agent"]), &words(&[r"a\b"])), None);
        assert_eq!(shown_command(&words(&["agent"]), &words(&["~/x"])), None);
    }

    #[test]
    fn a_command_that_cannot_be_shown_exactly_is_not_named() {
        let agent = words(&["agent"]);
        for arg in [
            "",
            "two words",
            "a;b",
            "$(x)",
            "`x`",
            "a|b",
            "'q'",
            "\"q\"",
            "a\nb",
            "*",
            "a#b",
            "x>y",
            "&",
        ] {
            assert_eq!(shown_command(&agent, &words(&[arg])), None, "{arg:?}");
        }
        assert_eq!(shown_command(&words(&["my agent"]), &[]), None);
        assert_eq!(shown_command(&[], &words(&["login"])), None);
        // Exactly at the limit it is named; one byte over, not cut but left out.
        let at = "a".repeat(SIGN_IN_COMMAND_MAX - "agent ".len());
        assert_eq!(
            shown_command(&agent, std::slice::from_ref(&at)).map(|l| l.len()),
            Some(SIGN_IN_COMMAND_MAX)
        );
        assert_eq!(shown_command(&agent, &[format!("{at}a")]), None);
    }

    #[test]
    fn a_terminal_method_keeps_its_arguments_only_when_all_fit() {
        let list = |args: Value| {
            sign_in_methods(Some(
                &json!([{"id": "t", "name": "T", "type": "terminal", "args": args}]),
            ))
        };
        assert_eq!(list(json!(["--login"]))[0].args, Some(words(&["--login"])));
        assert_eq!(list(Value::Null)[0].args, Some(Vec::new()));
        let long = "a".repeat(SIGN_IN_ARG_MAX + 1);
        for bad in [
            json!([long]),
            json!(["a b"]),
            json!([1]),
            json!("--login"),
            json!(vec!["x"; SIGN_IN_ARGS_MAX + 1]),
        ] {
            let m = &list(bad.clone())[0];
            assert!(m.terminal && m.args.is_none(), "{bad}");
        }
        let agent = &sign_in_methods(Some(&json!([{"id": "a", "name": "A"}])))[0];
        assert!(!agent.terminal && agent.args.is_none());
    }
}

#[test]
fn image_prompts_require_advertised_support_and_intact_files() -> std::io::Result<()> {
    use serde_json::json;
    let (mut bridge, sent) = bridge_with_agent()?;
    let dir = std::env::temp_dir().join(format!("fake-image-{}", std::process::id()));
    std::fs::create_dir(&dir)?;
    let dir = agora_platform::ConfinedDir::open_root(&dir)?.real_path()?;
    let path = dir.join("image.gif");
    std::fs::write(&path, b"GIF89a")?;
    let request = json!({"jsonrpc":"2.0","id":9,"method":"session/prompt","params":{
        "text":"look","images":[{"path":path,"mime":"image/gif","size":6,
             "digest":ring::digest::digest(&ring::digest::SHA256,b"GIF89a").as_ref()}]}});
    let _ = bridge.handle_node(&request)?;
    assert!(sent.take().is_empty());
    bridge.waiting.insert(
        23,
        super::Waiting::Initialize {
            node_id: serde_json::Value::Null,
        },
    );
    bridge.handle_agent(
        &json!({"id":23,"result":{"agentCapabilities":{"promptCapabilities":{"image":true}}}}),
    )?;
    assert!(bridge.capabilities().contains(&"prompt_images"));
    let _ = bridge.handle_node(&request)?;
    let messages = sent.take();
    assert_eq!(
        messages[0]["params"]["prompt"],
        json!([{"type":"text","text":"look"},{"type":"image","mimeType":"image/gif","data":"R0lGODlh"}])
    );
    let mut check = |other: &std::path::Path| -> std::io::Result<()> {
        let mut bad = request.clone();
        bad["params"]["images"][0]["path"] = json!(other);
        let _ = bridge.handle_node(&bad)?;
        assert!(sent.take().is_empty());
        Ok(())
    };
    let hard = dir.join("hard.gif");
    std::fs::hard_link(&path, &hard)?;
    check(&path)?;
    check(&hard)?;
    std::fs::remove_file(hard)?;
    check(&dir.join("missing.gif"))?;
    std::fs::create_dir(dir.join("directory.gif"))?;
    check(&dir.join("directory.gif"))?;
    std::fs::write(&path, b"GIF89a!")?;
    check(&path)?;
    std::fs::write(&path, b"GIF89a")?;
    let link = dir.join("linked.gif");
    if agora_platform::symlink_file(&path, &link).is_ok() {
        check(&link)?;
    }
    let alias = dir.join("alias");
    if agora_platform::link_dir(&dir, &alias).is_ok() {
        check(&alias.join("image.gif"))?;
    }
    std::fs::write(&path, b"GIF87a")?;
    let _ = bridge.handle_node(&request)?;
    assert!(sent.take().is_empty());
    std::fs::remove_dir_all(dir)
}

#[test]
fn a_slow_agent_can_retry_an_image_after_the_writer_drains() -> std::io::Result<()> {
    use serde_json::json;
    use std::sync::atomic::Ordering;
    let mut b = bridge_in_session()?;
    b.image_prompts = true;
    let (pending, rx) = sync_channel(4);
    let queued = std::sync::Arc::new(std::sync::atomic::AtomicUsize::new(0));
    b.agent = Box::new(super::AgentWriter {
        line: Vec::new(),
        pending,
        queued: queued.clone(),
        broken: Default::default(),
    });
    assert!(b.send_agent(&json!({"method":"session/cancel"})));
    let dir = std::env::temp_dir().join(format!("slow-acp-{}", std::process::id()));
    std::fs::create_dir(&dir)?;
    let dir = agora_platform::ConfinedDir::open_root(&dir)?.real_path()?;
    let path = dir.join("image.gif");
    let mut bytes = vec![0; 7 * 1024 * 1024];
    bytes[..6].copy_from_slice(b"GIF89a");
    std::fs::write(&path, &bytes)?;
    let req = json!({"id":85,"method":"session/prompt","params":{"text":"look","images":[{"path":path,"size":bytes.len(),"mime":"image/gif","digest":ring::digest::digest(&ring::digest::SHA256,&bytes).as_ref()}]}});
    let _ = b.handle_node(&req)?;
    assert!(!b.agent_writer_full);
    assert!(String::from_utf8_lossy(&b.out).contains("adapter.busy"));
    assert!(b.waiting.is_empty());
    assert!(rx.try_recv().is_ok());
    queued.store(0, Ordering::SeqCst);
    let _ = b.handle_node(&req)?;
    assert!(b.send_agent(&json!({"method":"session/cancel"})));
    assert!(rx
        .try_recv()
        .is_ok_and(|msg| msg.0.len() > super::AGENT_WRITE_BYTES));
    assert!(!b.agent_writer_full);
    std::fs::remove_dir_all(dir)
}

#[test]
fn image_metadata_bounds_are_checked_before_opening_files() {
    use super::node::checked_images;
    use serde_json::json;
    let mib = 1024 * 1024;
    let mut image = json!({"mime":"image/png","size":8*mib,"digest":vec![0;32],"path":"test.png"});
    assert!(checked_images(&json!([])).is_some_and(|v| v.is_empty()));
    assert!(checked_images(&json!(vec![&image; 4])).is_some_and(|v| v.len() == 4));
    assert!(checked_images(&json!(vec![&image; 5])).is_none());
    image["size"] = json!(8 * mib + 1);
    assert!(checked_images(&json!([image])).is_none());
    image["size"] = json!(6);
    assert!(checked_images(&json!(vec![&image; 7])).is_none());
    image["mime"] = json!("image/svg+xml");
    assert!(checked_images(&json!([image])).is_none());
}

/// t-12371: a turn's report has what the agent wrote before it answered even when no thread has read it yet (it waits in the pipe),
/// and what it wrote before the turn began is not in it (taken when the turn's mark is).
#[test]
fn a_turn_takes_its_stderr_from_the_pipe_and_not_what_came_before() -> std::io::Result<()> {
    use super::*;
    use std::io::Write;

    let (r, mut w) = std::io::pipe()?;
    let mut b = bridge_with_buffered_chat()?;
    b.stderr = Arc::new(Mutex::new(Kept::with_pipe(r)?));
    // A problem line too, so the tail would keep it (it keeps only such lines when there are any).
    w.write_all(b"ERROR an older line\n")?;
    b.turn_mark = b.stderr_mark();
    w.write_all(b"ERROR provider refused the key\n")?;
    let (tail, _) = b.turn_stderr();
    assert!(tail.contains("provider refused the key"), "{tail:?}");
    assert!(!tail.contains("older line"), "{tail:?}");
    drop(w);
    Ok(())
}

/// t-15575: an agent that sends nothing during a turn and keeps writing errors to stderr has them said once, after [`SILENT_AFTER`], with
/// nothing else changed. Lines that name no error, one error alone, errors beside a running tool, an open question or output are not said.
#[test]
fn a_silent_turn_that_keeps_writing_errors_says_so_once() -> std::io::Result<()> {
    use super::*;
    use std::io::Write;

    let told = |b: &Bridge<Vec<u8>>| -> Vec<Value> {
        String::from_utf8_lossy(&b.out)
            .lines()
            .filter_map(|l| serde_json::from_str::<Value>(l).ok())
            .filter_map(|v| v.pointer("/params/notice").cloned())
            .collect()
    };
    // A turn that begins now; `wrote` comes 5 s into it and `then` happens before the looks that follow, up to a minute after.
    let run = |wrote: &str, then: &dyn Fn(&mut Bridge<Vec<u8>>, Instant)| {
        let (r, mut w) = std::io::pipe()?;
        let mut b = bridge_with_buffered_chat()?;
        b.stderr = Arc::new(Mutex::new(Kept::with_pipe(r)?));
        b.waiting.insert(
            1,
            Waiting::Prompt {
                cancelling: false,
                superseded: false,
            },
        );
        w.write_all(b"ERROR an older line\nERROR an older line\n")?;
        let start = Instant::now();
        b.silence = Silence::new(start);
        b.look_at_silence(start)?;
        w.write_all(wrote.as_bytes())?;
        then(&mut b, start + Duration::from_secs(5));
        for s in 6..=60 {
            b.look_at_silence(start + Duration::from_secs(s))?;
            assert!(s >= 30 || told(&b).is_empty(), "said after {s} s");
        }
        drop(w);
        std::io::Result::Ok(b)
    };
    let errors = "level=INFO message=stream\nlevel=ERROR no way to example.invalid key=sk-fake0123456789abcdefghij\n".repeat(3);

    let mut b = run(&errors, &|_, _| ())?;
    let said = told(&b);
    assert_eq!(said.len(), 1, "{said:?}");
    assert_eq!(said[0]["code"], "adapter.agent_silent");
    let tail = said[0]["params"]["stderr_tail"]
        .as_str()
        .unwrap_or_default();
    assert!(tail.contains("no way to example.invalid"), "{tail}");
    assert!(
        !tail.contains("sk-fake") && !tail.contains("older"),
        "{tail}"
    );
    assert!(!String::from_utf8_lossy(&b.out).contains("state/update"));
    // The turn's end still knows whether the agent said anything.
    assert!(!b.said);
    // The agent speaks and falls silent again: the same turn says it once.
    b.silence.broken(Instant::now());
    assert!(b.silence.told);

    let quiet = |wrote: &str, then: &dyn Fn(&mut Bridge<Vec<u8>>, Instant)| {
        std::io::Result::Ok(told(&run(wrote, then)?))
    };
    let none: Vec<Value> = Vec::new();
    let info = "level=INFO message=stream\nlevel=WARN message=slow\n".repeat(3);
    assert_eq!(quiet(&info, &|_, _| ())?, none, "no error named");
    assert_eq!(quiet("level=ERROR once\n", &|_, _| ())?, none, "one error");
    let tool = json!({"toolCallId": "t1", "title": "build", "status": "in_progress"});
    assert_eq!(
        quiet(&errors, &|b, _| b.calls.note(&tool))?,
        none,
        "a tool runs"
    );
    let ended = |b: &mut Bridge<Vec<u8>>, _: Instant| b.waiting.clear();
    assert_eq!(quiet(&errors, &ended)?, none, "no turn runs");
    // It spoke after the errors: they belong to what came before.
    assert_eq!(
        quiet(&errors, &|b, now| b.silence.broken(now))?,
        none,
        "it speaks"
    );
    Ok(())
}

/// t-19512: between turns nothing is due by time, so the bridge waits for a line; joined text, an answer on its way and a running turn's
/// silence each wake it in their time, whichever comes first.
#[test]
fn the_bridge_rests_until_something_is_due() -> std::io::Result<()> {
    use super::*;

    let now = Instant::now();
    let mut b = bridge_with_buffered_chat()?;
    b.text.clear();
    b.silence = Silence::new(now);
    assert_eq!(b.rest(now), REST, "nothing is due");
    b.waiting.insert(
        1,
        Waiting::Prompt {
            cancelling: false,
            superseded: false,
        },
    );
    assert_eq!(b.rest(now), LEAST_REST, "a new turn is looked at first");
    b.look_at_silence(now)?;
    assert_eq!(b.rest(now), SILENT_LOOK);
    // A tool that runs, a question the person has not answered, a cancelled turn beside this one: any may take hours, and none is a
    // reason to look more often.
    let held = |b: &mut Bridge<Vec<u8>>, what: &str| -> std::io::Result<()> {
        b.silence = Silence::new(now);
        for n in 0..3 {
            let at = now + SILENT_LOOK * n;
            b.look_at_silence(at)?;
            assert_eq!(b.rest(at), SILENT_LOOK, "{what}, look {n}");
        }
        Ok(())
    };
    let mut tool =
        json!({"sessionUpdate": "tool_call", "toolCallId": "t", "status": "in_progress"});
    b.calls.note(&tool);
    assert!(b.calls.any());
    held(&mut b, "a tool runs")?;
    tool["status"] = json!("completed");
    b.calls.note(&tool);
    assert!(!b.calls.any());
    b.perms.insert(
        "a".into(),
        Permission {
            request: json!(1),
            once: None,
            always: None,
            reject: None,
        },
    );
    held(&mut b, "a question waits")?;
    b.perms.clear();
    b.waiting.insert(
        9,
        Waiting::Prompt {
            cancelling: true,
            superseded: false,
        },
    );
    held(&mut b, "a cancelled turn")?;
    b.waiting.remove(&9);
    b.silence.broken(now);
    b.look_at_silence(now)?;
    b.text.push('x');
    b.text_since = now;
    let later = now + JOIN / 3;
    assert_eq!(b.rest(later), JOIN - JOIN / 3, "the text comes first");
    assert_eq!(b.rest(now + JOIN), LEAST_REST);
    b.text.clear();
    b.waiting.clear();
    b.delivering.insert(
        7,
        Delivering {
            node_id: json!(1),
            by: now + Duration::from_secs(2),
        },
    );
    assert_eq!(b.rest(now), Duration::from_secs(2));
    assert_eq!(b.take_overdue(now + Duration::from_secs(2)).len(), 1);
    assert_eq!(b.rest(now), REST);
    // Said once: the rest of that turn has nothing to look for.
    b.waiting.insert(
        2,
        Waiting::Prompt {
            cancelling: false,
            superseded: false,
        },
    );
    b.silence.told = true;
    assert_eq!(b.rest(now), REST);
    Ok(())
}
