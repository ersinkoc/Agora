//! Scripted fake coding agent for tests: plays a TOML script of screen frames and delays to a terminal.
//!
//! `play` is the L0/L1 mode (screen output); `adapter` is a fake L3 adapter (JSON-RPC over stdio). `acp` is a fake ACP agent (L2) for the bridge in `agora-adapters`. `codex_app_server` answers what the node's Codex probe asks. `host` is a terminal agent that speaks ADR-0190's host protocol.

pub mod acp;
pub mod adapter;
pub mod codex_app_server;
pub mod fake_git;
pub mod host;
pub mod record;
pub mod relay;
pub mod self_update;

use std::io::{self, Write};
use std::time::Duration;

use serde::Deserialize;

/// ANSI: clear screen and move the cursor home.
const CLEAR_HOME: &str = "\x1b[2J\x1b[H";

/// A script: an ordered list of frames.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct Script {
    /// Optional label, only for humans reading the file.
    #[serde(default)]
    pub name: Option<String>,
    #[serde(rename = "frame", default)]
    pub frames: Vec<Frame>,
}

/// One screen frame.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct Frame {
    /// Screen contents. `\n` becomes CR LF on output.
    pub text: String,
    /// How long to hold this frame before the next one.
    #[serde(default)]
    pub delay_ms: u64,
    /// Clear the screen before drawing (default true). Set false to append, like scrolling output.
    #[serde(default = "default_clear")]
    pub clear: bool,
    /// ADR-0118: after drawing, report this state as a terminal agent's hook would (`agora agent report --state ...`; the program
    /// that runs it is the caller's, see [`play`]).
    #[serde(default)]
    pub report: Option<String>,
    /// ADR-0118: after drawing, run this hook event's commands from the settings file the agent was started with (`--settings`), as
    /// Claude Code would; `matcher` picks the entries with that matcher. t-6331: an `async` entry runs in the background, its end logged
    /// (`AGORA_FAKE_HOOK_LOG`) as `REWAKE[<event>]:<the first line of its standard error>` (`asyncRewake` and exit 2) or
    /// `ASYNC[<event>]:<exit code>`.
    #[serde(default)]
    pub hook: Option<String>,
    #[serde(default)]
    pub matcher: Option<String>,
    /// ADR-0175 (t-6330): more fields for the `hook` event's standard input, as a JSON object's text (`{"stop_hook_active": true}`).
    /// The hook's output is drawn after the frame as `HOOK[<event>]:<its first line>`.
    #[serde(default)]
    pub hook_input: Option<String>,
    /// Run the command from a child process that remains in the tree, as a nested session would.
    #[serde(default)]
    pub nested_hook: bool,
    /// ADR-0091 step 4: after drawing, run the status line command of the settings file (`--settings`) with this text on its standard
    /// input, as Claude Code does, and draw the first line it prints.
    #[serde(default)]
    pub statusline: Option<String>,
    /// ADR-0196 (B): after drawing, ask to open this address as a program the agent runs would (`agora open-url ADDRESS`, the same
    /// program as `report`), and log its exit code (`AGORA_FAKE_OPEN_LOG`) as `OPEN[<code>]`; what it
    /// writes to its standard error goes to that name with `.err`.
    #[serde(default)]
    pub open_url: Option<String>,
    /// T91: after drawing, sign in as a real agent does on its terminal: show this one-time code on the screen and keep it in the
    /// agent's own credentials file (`$AGORA_FAKE_AGENT_HOME/credentials`, only when that variable is set). Never anywhere else.
    #[serde(default)]
    pub signin: Option<String>,
    /// ADR-0145: after drawing, read one line from standard input, as a program's input box does (the terminal echoes it after the
    /// frame while it is typed), then show `SUBMITTED: <line>` on a line of its own once Enter came, and go on.
    #[serde(default)]
    pub input: bool,
    /// ADR-0175 (t-6330): before drawing, wait until this file exists (at most a minute), so a test can hold the agent between two
    /// hooks without typing into its terminal.
    #[serde(default)]
    pub wait_file: Option<String>,
    /// ADR-0168: append synthetic JSON lines to the test's AGORA_FAKE_TRANSCRIPT.
    #[serde(default)]
    pub transcript: Option<String>,
}

/// How long a frame waits for its `wait_file`.
const WAIT_FILE_MAX: Duration = Duration::from_secs(60);

fn default_clear() -> bool {
    true
}

/// Script loading errors.
#[derive(Debug)]
pub enum ScriptError {
    Parse(toml::de::Error),
    Empty,
}

impl std::fmt::Display for ScriptError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Parse(e) => write!(f, "invalid script: {e}"),
            Self::Empty => write!(f, "invalid script: no frames"),
        }
    }
}

impl std::error::Error for ScriptError {}

impl Script {
    /// Parse a script from TOML text.
    pub fn parse(src: &str) -> Result<Self, ScriptError> {
        let script: Self = toml::from_str(src).map_err(ScriptError::Parse)?;
        if script.frames.is_empty() {
            return Err(ScriptError::Empty);
        }
        Ok(script)
    }
}

/// Play `script` to `out`, calling `sleep` for each frame delay (injectable so tests do not wait).
pub fn play<W: Write>(
    script: &Script,
    out: &mut W,
    mut sleep: impl FnMut(Duration),
    mut report: impl FnMut(&Frame),
) -> io::Result<()> {
    for frame in &script.frames {
        if let Some(path) = &frame.wait_file {
            let end = std::time::Instant::now() + WAIT_FILE_MAX;
            while !std::path::Path::new(path).exists() && std::time::Instant::now() < end {
                std::thread::sleep(Duration::from_millis(20));
            }
        }
        if let Some(lines) = &frame.transcript {
            let path = std::env::var_os("AGORA_FAKE_TRANSCRIPT")
                .ok_or_else(|| io::Error::from(io::ErrorKind::InvalidInput))?;
            let mut file = std::fs::OpenOptions::new()
                .create(true)
                .append(true)
                .open(path)?;
            if file.metadata()?.len() == 0 {
                let usage = serde_json::json!({"type":"usage", "cwd":std::env::current_dir()?, "model":"m", "in":1, "out":1});
                writeln!(file, "{usage}")?;
            }
            writeln!(file, "{}", lines.trim_end_matches(['\r', '\n']))?;
        }
        if frame.clear {
            out.write_all(CLEAR_HOME.as_bytes())?;
        }
        out.write_all(frame.text.replace('\n', "\r\n").as_bytes())?;
        if let Some(code) = &frame.signin {
            write!(out, "Signed in with code {code}\r\n")?;
            if let Some(home) = std::env::var_os("AGORA_FAKE_AGENT_HOME") {
                let home = std::path::PathBuf::from(home);
                std::fs::create_dir_all(&home)?;
                std::fs::write(home.join("credentials"), code)?;
            }
        }
        out.flush()?;
        if frame.report.is_some()
            || frame.hook.is_some()
            || frame.statusline.is_some()
            || frame.open_url.is_some()
        {
            report(frame);
        }
        if frame.input {
            let mut line = String::new();
            io::stdin().read_line(&mut line)?;
            write!(out, "\r\nSUBMITTED: {}\r\n", line.trim_end())?;
            out.flush()?;
        }
        if frame.delay_ms > 0 {
            sleep(Duration::from_millis(frame.delay_ms));
        }
    }
    Ok(())
}

/// Write agent-like output (colored lines with CRLF) as fast as `out` accepts it, until a write fails (the
/// terminal closed) or `max_lines` is reached. Used by the benchmark harness to drive the PTY and VT path.
pub fn flood<W: Write>(out: &mut W, max_lines: Option<u64>) -> io::Result<u64> {
    const LINE: &[u8] = b"\x1b[32m\xe2\x97\x8f\x1b[0m Edit src/lib.rs: \x1b[1mfn flood()\x1b[0m -- some representative agent output text\r\n";
    // A batch per write keeps syscall overhead out of the measurement.
    let batch: Vec<u8> = LINE.repeat(128);
    let mut lines = 0;
    while max_lines.is_none_or(|m| lines < m) {
        out.write_all(&batch)?;
        lines += 128;
    }
    out.flush()?;
    Ok(lines)
}

#[cfg(test)]
#[allow(clippy::expect_used)] // expect is allowed in tests
mod tests {
    #[test]
    fn flood_stops_at_the_line_limit() {
        let mut out = Vec::new();
        let n = super::flood(&mut out, Some(200)).expect("write to vec");
        assert!((200..200 + 128).contains(&n));
        assert!(out.ends_with(b"\r\n"));
    }

    use super::*;

    #[test]
    fn rejects_empty_script() {
        assert!(matches!(Script::parse(""), Err(ScriptError::Empty)));
    }

    #[test]
    fn rejects_garbage() {
        assert!(matches!(
            Script::parse("frame = 3"),
            Err(ScriptError::Parse(_))
        ));
    }

    #[test]
    fn plays_frames_in_order_with_delays() {
        let script = Script::parse(
            "[[frame]]\ntext = \"a\\nb\"\ndelay_ms = 5\n[[frame]]\ntext = \"c\"\nclear = false\n",
        )
        .expect("valid script");
        let mut out = Vec::new();
        let mut sleeps = Vec::new();
        let mut reports: Vec<String> = Vec::new();
        play(
            &script,
            &mut out,
            |d| sleeps.push(d),
            |f| reports.push(f.report.clone().unwrap_or_default()),
        )
        .expect("write to vec");
        assert_eq!(out, b"\x1b[2J\x1b[Ha\r\nbc");
        assert_eq!(sleeps, vec![Duration::from_millis(5)]);
        assert!(reports.is_empty());
        let script =
            Script::parse("[[frame]]\ntext = \"q\"\nreport = \"blocked\"\n").expect("valid script");
        play(
            &script,
            &mut Vec::new(),
            |_| {},
            |f| reports.push(f.report.clone().unwrap_or_default()),
        )
        .expect("write to vec");
        assert_eq!(reports, ["blocked"]);
    }
}
