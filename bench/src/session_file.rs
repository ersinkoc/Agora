//! ADR-0168 (t-5520 S2a): the cost of reading a terminal agent's session file for its Chat view. A synthetic Claude Code file of
//! 64 MiB (records shaped like 2.1.341's, keys only, with made-up text) is read line by line by `agora_adapters::transcript`, as the
//! node's reader will: every line parsed, the pieces made. The figures are the reader's throughput and how long the node's
//! per-tick budget (1 MiB a tick, 4 MiB a second per watched agent, ADR-0168 decision 6) takes at it.
//!
//! Then the node's own reader (`agora_node::terminal_chat`, S2b) on the same file written to a temporary folder: a subscription's
//! first look (back from the end until the ring's 500 pieces are found) and one tick that reads 1 MiB the tool appended, both into a
//! chat board. The file is removed when the run ends.

use std::time::Instant;

use serde::{Deserialize, Serialize};

use agora_adapters::manifest::Manifest;
use agora_adapters::transcript::{position, read_line, Format};

/// The size of the synthetic file.
pub const FILE_BYTES: usize = 64 * 1024 * 1024;

/// The bytes the node reads per tick for one watched agent (ADR-0168 decision 6: 4 MiB a second at 250 ms).
pub const TICK_BYTES: usize = 1024 * 1024;

#[derive(Debug, Serialize, Deserialize)]
pub struct Report {
    pub commit: String,
    pub runs: usize,
    pub file_bytes: usize,
    pub lines: usize,
    pub pieces: usize,
    /// The best and the median run, MiB per second.
    pub best_mib_s: f64,
    pub median_mib_s: f64,
    /// One tick's bytes at the median throughput, in milliseconds.
    pub tick_ms: f64,
    /// The node's reader (S2b), median over the runs: a subscription's first look at the whole file, and one tick of 1 MiB
    /// appended, in milliseconds.
    pub node_first_look_ms: f64,
    pub node_tick_ms: f64,
}

/// A record of each shape, repeated until the file is [`FILE_BYTES`]: the person's message, the agent's thinking, text and a call,
/// its result (small, and every 16th one large), and the records the reader skips (the API's copy of a message, a mode).
fn synthetic_file() -> String {
    // Text with the escapes a real file is full of (line breaks, quotes, a tab, a non-ASCII letter written out), whole units only so
    // no escape is ever cut.
    const UNIT: &str = "lorem \\\"ipsum\\\" dolor\\n\\tsit \\u00e9t ";
    let filler = |n: usize| UNIT.repeat((n / UNIT.len()).max(1));
    let mut out = String::with_capacity(FILE_BYTES + 128 * 1024);
    let mut i = 0usize;
    while out.len() < FILE_BYTES {
        let ts = r#""timestamp":"2026-12-10T10:00:00.000Z""#;
        let lines = [
            format!(
                r#"{{"type":"user","userType":"external",{ts},"origin":{{"kind":"human"}},"message":{{"role":"user","content":"{}"}}}}"#,
                filler(200)
            ),
            format!(
                r#"{{"type":"assistant","userType":"external",{ts},"message":{{"id":"msg_{i}","role":"assistant","content":[{{"type":"thinking","thinking":"{}","signature":"{}"}}]}}}}"#,
                filler(2000),
                filler(300)
            ),
            format!(
                r#"{{"type":"assistant","userType":"external",{ts},"message":{{"id":"msg_{i}","role":"assistant","content":[{{"type":"text","text":"{}"}}]}}}}"#,
                filler(500)
            ),
            format!(
                r#"{{"type":"assistant","userType":"external",{ts},"message":{{"id":"msg_{i}","role":"assistant","content":[{{"type":"tool_use","id":"toolu_{i}","name":"Bash","input":{{"command":"{}"}},"caller":{{"type":"direct"}}}}]}}}}"#,
                filler(200)
            ),
            format!(
                r#"{{"type":"user","userType":"external",{ts},"message":{{"role":"user","content":[{{"type":"tool_result","tool_use_id":"toolu_{i}","content":"{}"}}]}},"toolUseResult":{{"stdout":"{}","stderr":"","interrupted":false,"isImage":false}}}}"#,
                filler(if i.is_multiple_of(16) {
                    64 * 1024
                } else {
                    4096
                }),
                filler(if i.is_multiple_of(16) {
                    64 * 1024
                } else {
                    4096
                })
            ),
            format!(
                r#"{{"type":"api-request-blob","hash":"h{i}","message":{{"role":"assistant","content":[{{"type":"text","text":"{}"}}]}}}}"#,
                filler(8000)
            ),
            format!(r#"{{"type":"mode","mode":"normal","sessionId":"s{i}"}}"#),
        ];
        for l in lines {
            out.push_str(&l);
            out.push('\n');
        }
        i += 1;
    }
    out
}

pub fn run(commit: &str, runs: usize) -> Result<Report, String> {
    let manifest = Manifest::parse(include_str!("../../manifests/agents/claude-code.toml"))
        .map_err(|e| e.to_string())?;
    let spec = manifest
        .reply
        .ok_or("the Claude Code manifest has no [reply]")?;
    let file = synthetic_file();
    let mut rates = Vec::with_capacity(runs);
    let (mut lines, mut pieces) = (0, 0);
    for _ in 0..runs.max(1) {
        let (mut l, mut p, mut offset) = (0usize, 0usize, 0u64);
        let started = Instant::now();
        for line in file.split_inclusive('\n') {
            let id = position(1, offset).ok_or("the file is past a position's reach")?;
            p += read_line(Format::ClaudeCodeJsonlV1, line.trim_end(), id, &spec).len();
            offset += line.len() as u64;
            l += 1;
        }
        let secs = started.elapsed().as_secs_f64();
        rates.push(file.len() as f64 / (1024.0 * 1024.0) / secs);
        (lines, pieces) = (l, p);
    }
    let (node_first_look_ms, node_tick_ms) = node_reader(&file, &spec, runs.max(1))?;
    rates.sort_by(f64::total_cmp);
    let median = rates[rates.len() / 2];
    let best = rates[rates.len() - 1];
    Ok(Report {
        commit: commit.to_string(),
        runs: rates.len(),
        file_bytes: file.len(),
        lines,
        pieces,
        best_mib_s: best,
        median_mib_s: median,
        tick_ms: TICK_BYTES as f64 / (1024.0 * 1024.0) / median * 1000.0,
        node_first_look_ms,
        node_tick_ms,
    })
}

/// A temporary folder removed when it goes, also on an error.
struct Scratch(std::path::PathBuf);

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// The node's reader on `file` written to disk: the median first look and the median tick of [`TICK_BYTES`] appended, in ms.
fn node_reader(
    file: &str,
    spec: &agora_adapters::manifest::ReplySpec,
    runs: usize,
) -> Result<(f64, f64), String> {
    use std::collections::HashMap;
    use std::io::Write;
    use std::sync::Arc;

    use agora_core::AgentId;
    use agora_node::chat::ChatBoard;
    use agora_node::last_reply::ReplyFiles;
    use agora_node::terminal_chat::TerminalChats;

    let dir =
        Scratch(std::env::temp_dir().join(format!("agora-bench-session-{}", std::process::id())));
    std::fs::create_dir_all(&dir.0).map_err(|e| e.to_string())?;
    let path = dir.0.join("session.jsonl");
    // Whole lines of the file's own records, about one tick's worth, to append.
    let mut more = String::new();
    for line in file.split_inclusive('\n') {
        if more.len() + line.len() > TICK_BYTES {
            break;
        }
        more.push_str(line);
    }
    let (mut looks, mut ticks) = (Vec::with_capacity(runs), Vec::with_capacity(runs));
    for _ in 0..runs {
        std::fs::write(&path, file).map_err(|e| e.to_string())?;
        let agent = AgentId::new("agent-bench");
        let files = Arc::new(ReplyFiles::default());
        files.set(HashMap::from([(agent.clone(), vec![path.clone()])]));
        let board = Arc::new(ChatBoard::new());
        let chats = TerminalChats::new(Arc::clone(&board), files);
        let started = Instant::now();
        chats.open(
            &agent,
            agora_node::terminal_chat::Source {
                format: Format::ClaudeCodeJsonlV1,
                spec: spec.clone(),
                glob: format!("{}/*.jsonl", dir.0.to_string_lossy()),
            },
            1,
        );
        looks.push(started.elapsed().as_secs_f64() * 1000.0);
        let (_snapshot, _subscription) = board.follow(&agent);
        std::fs::OpenOptions::new()
            .append(true)
            .open(&path)
            .and_then(|mut f| f.write_all(more.as_bytes()))
            .map_err(|e| e.to_string())?;
        let started = Instant::now();
        chats.tick(2);
        ticks.push(started.elapsed().as_secs_f64() * 1000.0);
    }
    looks.sort_by(f64::total_cmp);
    ticks.sort_by(f64::total_cmp);
    Ok((looks[looks.len() / 2], ticks[ticks.len() / 2]))
}
