//! The single Agora binary: `agora hub`, `agora node`, `agora tui`, and CLI subcommands.
//!
//! This build implements the node-local commands: `agora node run`, `agora agent start|stop|list`, and
//! `agora terminal attach`. Each CLI command sends protocol commands over the node's control socket
//! (`agora_node::control`): most send one, and the waits of `orchestrate` ask for the agent list again and again. All sentences come from `locales/` through `agora_i18n::Catalog`; the process
//! prints only ids, paths and codes of its own.

use std::io::{Read, Write};
use std::path::PathBuf;
use std::process::ExitCode;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::Duration;

use agora_i18n::{key, Arg, Catalog};
use agora_node::control::{Client, KIND_TERM_DATA, KIND_TERM_EXIT, KIND_TERM_SNAPSHOT};
use agora_node::daemon::{Node, NodeConfig};
use agora_node::supervisor::NodeLimits;
use agora_protocol::v1::{
    self, command_ok::Result as Ok_, command_request::Command as Cmd, param_value::Value,
};

/// Ctrl-] detaches from an attached terminal (like telnet), since everything else is the agent's input.
const DETACH: u8 = 0x1d;

/// Written to the user's own terminal before anything of the agent's (`terminal attach`): a kitty keyboard entry of our own on top
/// of the terminal's stack, so the flags the agent sets change only our entry, and detaching pops it and whatever the agent left
/// pushed above it ([`HostKeyboard`]); and the terminal's own alternate-scroll setting saved (XTSAVE `CSI ? 1007 s`), since the
/// repaint sets 1007 as the node's emulator has it (on) and terminals differ in their default.
const ATTACH_START: &[u8] = b"\x1b[>0u\x1b[?1007s";

/// Written to the user's own terminal on detach, after [`HostKeyboard::detach`] (the main screen, where our keyboard entry is, and
/// the pop of our entry and the agent's): the modes the node's repaint (ADR-0100) or the agent may have changed put back to a
/// terminal's defaults: mouse tracking and encodings, focus, bracketed paste, application cursor keys and keypad, insert and
/// newline off, autowrap on, alternate scroll off and then the terminal's own setting restored where it supports XTRESTORE
/// (`CSI ? 1007 r`; elsewhere off, xterm's default), a plain pen in ASCII, the cursor shown in the terminal's own shape. First the
/// scroll region the repaint (M7.10) or the agent set goes back to the whole screen, the cursor saved and restored around it
/// (DECSTBM homes the cursor); with whole-screen margins an origin mode left on addresses the screen as with it off.
const DETACH_RESET: &[u8] =
    b"\x1b7\x1b[r\x1b8\x1b[?1007l\x1b[?1007r\x1b[?9l\x1b[?1000l\x1b[?1002l\x1b[?1003l\x1b[?1005l\x1b[?1006l\x1b[?1015l\
\x1b[?1004l\x1b[?2004l\x1b[?1l\x1b>\x1b[4l\x1b[20l\x1b[?7h\x1b[0m\x1b(B\x0f\x1b[?25h\x1b[0 q";

/// The node's repaint as the user's own terminal gets it: without the kitty keyboard pop (`CSI < 32 u`) the node writes for a
/// window, which here would pop the user's terminal's own entries (a shell's or tmux's) below ours. The node writes it once, as
/// these exact bytes, after the drawing; nothing a program printed is in a repaint.
fn repaint_for_host(repaint: &[u8]) -> std::borrow::Cow<'_, [u8]> {
    const POP: &[u8] = b"\x1b[<32u";
    match repaint.windows(POP.len()).position(|w| w == POP) {
        Some(at) => std::borrow::Cow::Owned([&repaint[..at], &repaint[at + POP.len()..]].concat()),
        None => std::borrow::Cow::Borrowed(repaint),
    }
}
const TERMINAL_STREAM: u32 = 3;

/// What `terminal attach` has to pop from the user's own terminal on detach: its own kitty keyboard entry and the entries the agent
/// pushed above it on the main screen and did not pop (`CSI > f u` adds one, `CSI < n u` removes n, at least 1). Pushes on the
/// alternate screen are not counted: the terminal keeps a stack per screen and the alternate one goes with `CSI ? 1049 l`. Reads the
/// bytes written to the terminal (the repaint and the live output), across frame boundaries; not a hot path (one client).
#[derive(Default)]
struct HostKeyboard {
    /// 0 ground, 1 after ESC, 2 inside a CSI sequence.
    state: u8,
    started: bool,
    private: u8,
    number: u32,
    digits: bool,
    first: Option<u32>,
    /// The sequence names 47, 1047 or 1049 (the alternate screen).
    screen: bool,
    alt: bool,
    pushed: u32,
    /// Our own entry is gone: the agent popped past it, or reset the terminal. Only what it pushed since is popped on detach.
    gone: bool,
}

impl HostKeyboard {
    fn feed(&mut self, bytes: &[u8]) {
        for &b in bytes {
            match (self.state, b) {
                (_, 0x1b) => self.state = 1,
                (0, _) => {}
                (1, b'[') => {
                    *self = Self {
                        state: 2,
                        alt: self.alt,
                        pushed: self.pushed,
                        gone: self.gone,
                        ..Self::default()
                    };
                }
                (1, b'c') => {
                    // A full reset empties the terminal's stacks.
                    self.state = 0;
                    self.alt = false;
                    self.pushed = 0;
                    self.gone = true;
                }
                (1, _) => self.state = 0,
                (_, 0x18 | 0x1a) => self.state = 0,
                (_, b'<' | b'=' | b'>' | b'?') if !self.started => {
                    self.started = true;
                    self.private = b;
                }
                (_, b'0'..=b'9') => {
                    self.started = true;
                    self.digits = true;
                    self.number = self
                        .number
                        .saturating_mul(10)
                        .saturating_add(u32::from(b - b'0'));
                }
                (_, b';' | b':') => {
                    self.started = true;
                    self.end_number();
                }
                (_, 0x40..=0x7e) => {
                    self.end_number();
                    self.finish(b);
                    self.state = 0;
                }
                _ => self.started = true,
            }
        }
    }

    fn end_number(&mut self) {
        if self.digits {
            self.first.get_or_insert(self.number);
            if self.private == b'?' && matches!(self.number, 47 | 1047 | 1049) {
                self.screen = true;
            }
        }
        self.number = 0;
        self.digits = false;
    }

    fn finish(&mut self, fin: u8) {
        match (self.private, fin) {
            (b'>', b'u') if !self.alt => self.pushed = self.pushed.saturating_add(1),
            (b'<', b'u') if !self.alt => {
                let n = self.first.unwrap_or(1).max(1);
                if n > self.pushed && !self.gone {
                    // Past the agent's own entries: ours goes too, and some of the terminal's below it.
                    self.gone = true;
                }
                self.pushed = self.pushed.saturating_sub(n);
            }
            (b'?', b'h') if self.screen => self.alt = true,
            (b'?', b'l') if self.screen => self.alt = false,
            _ => {}
        }
    }

    /// Back to the main screen if the agent left the terminal on the alternate one (only then: xterm and xterm.js restore the saved
    /// cursor on `CSI ? 1049 l` even on the main screen, which would put the next lines over the top of it), then the pop of what
    /// the agent left pushed on the main screen and of our own entry while it is still there.
    fn detach(&self) -> Vec<u8> {
        let mut out = Vec::new();
        if self.alt {
            out.extend_from_slice(b"\x1b[?1049l");
        }
        let pop = self.pushed.saturating_add(u32::from(!self.gone));
        if pop > 0 {
            out.extend_from_slice(format!("\x1b[<{pop}u").as_bytes());
        }
        out
    }
}

mod accountcmd;
mod adaptercmd;
mod agentcmd;
mod alternatescmd;
mod askcmd;
mod broadcastcmd;
mod certs;
mod confinementcmd;
mod explaincmd;
mod flowcmd;
mod followcmd;
mod frontdoor;
mod githubcmd;
mod hold;
mod hub_token_list;
mod hubcli;
mod hubrestart;
mod joincmd;
mod manifestscmd;
mod manualcmd;
mod mcpbridge;
mod mcplaunch;
mod meshbridge;
mod meshstandbycmd;
mod messagetoolscmd;
mod nodepolicy;
mod openurlcmd;
mod orchestrate;
mod paircmd;
mod panelcmd;
mod pausecmd;
mod plugincmd;
mod pluginkit;
mod pricefeed;
mod quotacmd;
mod quotashow;
mod releasecheck;
mod releasehost;
mod releasescmd;
mod remotecmd;
mod reportcmd;
mod resetbuffercmd;
mod rootstepcmd;
mod secretcmd;
mod servicecmd;
mod standbycmd;
mod standbymove;
mod standbyrun;
mod statuslinecmd;
mod storagecheck;
mod supervise;
mod tailscale;
mod takeovercmd;
mod takeoverkeep;
mod takeoverpartcmd;
mod taskcmd;
mod teamcmd;
mod teamgrant;
mod teamkept;
mod themecmd;
mod trustcli;
mod tuicmd;
mod typingcmd;
mod update;
mod workspacescmd;

/// Everything `agora` prints for people goes out here (#1150). A reader that went away (`agora … | head -1`, `2>&1 | head`, a
/// closed terminal) is never a panic, as `println!` and `eprintln!` would make it, and never takes a running hub or node down: the
/// text is dropped and the command ends with its own exit code. `false` when the text could not be written, so a loop stops.
pub(crate) fn out_line(text: &str) -> bool {
    put(&mut std::io::stdout().lock(), text, b"\n")
}

/// [`out_line`] for stderr.
pub(crate) fn err_line(text: &str) -> bool {
    agora_platform::before_log_error();
    put(&mut std::io::stderr().lock(), text, b"\n")
}

/// [`err_line`] without the line break the caller brings its own of (`\r\n` while the keyboard is in raw mode).
pub(crate) fn err_text(text: &str) -> bool {
    put(&mut std::io::stderr().lock(), text, b"")
}

fn put(w: &mut impl std::io::Write, text: &str, end: &[u8]) -> bool {
    w.write_all(text.as_bytes())
        .and_then(|()| w.write_all(end))
        .and_then(|()| w.flush())
        .is_ok()
}

/// Keep redirected usage byte-for-byte intact. The console can wrap a long line in the middle
/// of an option, so break at a space first and indent continuations under their command.
fn usage_at(text: &str, width: Option<usize>) -> String {
    use agora_tui::app::text_width;
    let Some(width) = width else {
        return text.to_owned();
    };
    let mut rows = Vec::new();
    for line in text.lines() {
        if text_width(line) <= width {
            rows.push(line.to_owned());
            continue;
        }
        let indent = text_width(line) - text_width(line.trim_start());
        let mut row = String::new();
        let mut used = 0;
        let mut pad = indent;
        for word in line.split_whitespace() {
            let cells = text_width(word);
            if !row.is_empty() && used + 1 + cells > width {
                rows.push(std::mem::take(&mut row));
                pad = indent + 4;
            }
            if row.is_empty() {
                used = pad.min(width.saturating_sub(cells));
                row.push_str(&" ".repeat(used));
            } else {
                row.push(' ');
                used += 1;
            }
            row.push_str(word);
            used += cells;
        }
        rows.push(row);
    }
    rows.join("\n")
}

fn usage_width(stream: &impl std::io::IsTerminal) -> Option<usize> {
    stream
        .is_terminal()
        .then(|| agora_platform::terminal_size().map_or(80, |(cols, _)| usize::from(cols)))
}

/// One missing, extra, changed or transposed letter in an ASCII command name.
fn close_command(typed: &str, name: &str) -> bool {
    let (a, b) = (typed.as_bytes(), name.as_bytes());
    let same = a.iter().zip(b).take_while(|(x, y)| x == y).count();
    let (a, b) = (&a[same..], &b[same..]);
    match (a, b) {
        ([_, tail @ ..], other) if tail == other => true,
        (other, [_, tail @ ..]) if other == tail => true,
        ([_, x @ ..], [_, y @ ..]) if x == y => true,
        ([x, y, rest @ ..], [u, v, tail @ ..]) => x == v && y == u && rest == tail,
        _ => false,
    }
}

fn help_switch(word: &str) -> bool {
    matches!(word, "--help" | "-h")
}

/// `agora COMMAND --help` (or `-h`) asks for that command's usage. After an agent ID, these are prompt text.
fn wants_command_help(args: &[String]) -> bool {
    if args.first().map(String::as_str) == Some("agent")
        && args.get(1).map(String::as_str) == Some("prompt")
    {
        return args.len() == 3 && args.get(2).is_some_and(|word| help_switch(word));
    }
    args.len() >= 2 && args.last().is_some_and(|word| help_switch(word))
}

pub(crate) struct Say(Catalog);

impl Say {
    fn text(&self, id: &str, args: &[(&str, Arg)]) -> String {
        self.0.render(id, args).unwrap_or_else(|| id.to_string())
    }

    fn out(&self, id: &str, args: &[(&str, Arg)]) {
        out_line(&self.text(id, args));
    }

    fn err(&self, id: &str, args: &[(&str, Arg)]) {
        err_line(&self.text(id, args));
    }

    /// The lines of the usage page that belong to the command the person typed: those whose command word is its first word,
    /// narrowed to the ones that also name its second word. None when the first word is no command (t-9746).
    fn usage_lines(&self, args: &[String]) -> Vec<String> {
        let page = self.text(key!("cli-usage"), &[]);
        let mut words = args.iter().take_while(|a| !a.starts_with('-'));
        let Some(first) = words.next() else {
            return Vec::new();
        };
        // ADR-0188 decision 4: `agora node` is the earlier name of `agora wing`; its help is the wing lines.
        let first = if first == "node" {
            "wing"
        } else {
            first.as_str()
        };
        let named = |line: &str, word: &str| {
            let mut stripped = String::with_capacity(line.len());
            let mut depth = 0usize;
            for ch in line.chars() {
                match ch {
                    '[' => depth += 1,
                    ']' => depth = depth.saturating_sub(1),
                    _ if depth == 0 => stripped.push(ch),
                    _ => {}
                }
            }
            stripped
                .split_whitespace()
                .skip(2)
                .flat_map(|t| t.split(|c: char| !(c.is_alphanumeric() || c == '-' || c == '_')))
                .any(|w| w == word)
        };
        let of_command: Vec<&str> = page
            .lines()
            .filter(|line| {
                let mut tokens = line.split_whitespace();
                tokens.next() == Some("agora")
                    && tokens
                        .next()
                        .is_some_and(|t| t.split('|').any(|w| w == first))
            })
            .collect();
        let narrowed: Vec<&str> = match words.next() {
            Some(second) => of_command
                .iter()
                .copied()
                .filter(|line| named(line, second))
                .collect(),
            None => Vec::new(),
        };
        let shown = if narrowed.is_empty() {
            of_command
        } else {
            narrowed
        };
        let mut lines: Vec<String> = shown.into_iter().map(str::to_owned).collect();
        if first == "wing" && !lines.is_empty() {
            lines.push(format!(
                "  {}",
                self.text(key!("cli-usage-node-earlier"), &[])
            ));
        }
        lines
    }

    /// What a mistyped command prints after its error: the usage of that command, and where the page of all of them is.
    fn usage_text(&self, args: &[String]) -> String {
        let page = self.text(key!("cli-usage"), &[]);
        let all = self.text(key!("cli-usage-all"), &[]);
        let lines = self.usage_lines(args);
        if lines.is_empty() {
            return all;
        }
        format!(
            "{}\n{}\n{all}",
            page.lines().next().unwrap_or_default(),
            lines.join("\n")
        )
    }

    /// "The arguments were not understood", then the usage of the command typed.
    fn bad_arguments(&self) {
        self.err(key!("cli-bad-arguments"), &[]);
        self.usage_error();
    }

    fn usage_error(&self) {
        let wing = started_as_wing();
        let args = as_typed(std::env::args().skip(1).collect(), wing);
        err_line(&usage_at(
            &usage_as(&self.usage_text(&args), wing),
            usage_width(&std::io::stderr()),
        ));
    }

    fn help(&self, asked: &[String], wing: bool) {
        let text = if self.usage_lines(asked).is_empty() {
            self.text(key!("cli-usage"), &[])
        } else {
            self.usage_text(asked)
        };
        out_line(&usage_at(
            &usage_as(&text, wing),
            usage_width(&std::io::stdout()),
        ));
    }

    fn unknown_command(&self, word: &str) {
        // Echo only a short command word. Never repeat paths, control bytes or trailing arguments.
        if word.is_empty()
            || word.len() > 48
            || !word
                .chars()
                .all(|c| c.is_alphanumeric() || matches!(c, '-' | '_'))
        {
            self.err(key!("cli-bad-arguments"), &[]);
            return;
        }
        self.err(
            key!("cli-unknown-command"),
            &[("word", Arg::Str(word.into()))],
        );
        if word.len() < 3 || !word.is_ascii() {
            return;
        }
        let page = self.text(key!("cli-usage"), &[]);
        let typed = word.to_ascii_lowercase();
        let mut matches = page
            .lines()
            .filter_map(|line| {
                let mut words = line.split_whitespace();
                (words.next()? == "agora").then(|| words.next()).flatten()
            })
            .flat_map(|names| names.split('|'))
            .filter(|name| name.bytes().all(|b| b.is_ascii_lowercase() || b == b'-'))
            .filter(|name| *name == typed || close_command(&typed, name));
        if let Some(name) = matches.next() {
            if matches.all(|other| other == name) {
                self.err(key!("cli-did-you-mean"), &[("name", Arg::Str(name.into()))]);
            }
        }
    }

    /// A refused request whose `field` names something the person can act on has a sentence of its own
    /// (`cli-invalid-<field>`, dots as dashes), so it does not read like a protocol bug; the code stays the same.
    fn field_reason(&self, e: &v1::ErrorInfo, args: &[(&str, Arg)]) -> Option<String> {
        if e.code != "protocol.invalid_message" {
            return None;
        }
        let Some(Value::Str(field)) = e.params.get("field").and_then(|v| v.value.as_ref()) else {
            return None;
        };
        if field == "directory.git_root" {
            if let Some(Value::Str(reason)) = e.params.get("reason").and_then(|v| v.value.as_ref())
            {
                let key = match reason.as_str() {
                    "git_missing" => key!("cli-worktree-git-missing"),
                    "no_commit" => key!("cli-worktree-no-commit"),
                    "no_checkout" => key!("cli-worktree-no-checkout"),
                    _ => return None,
                };
                return Some(self.text(key, &[]));
            }
        }
        if field == "directory.identity_changed"
            && matches!(e.params.get("reason").and_then(|v| v.value.as_ref()), Some(Value::Str(r)) if r == "now_checkout")
        {
            return Some(self.text(key!("cli-invalid-directory-now-checkout"), &[]));
        }
        self.0
            .render(&format!("cli-invalid-{}", field.replace('.', "-")), args)
    }

    fn remote_error(&self, e: &v1::ErrorInfo) {
        err_line(&self.remote_error_text(e));
    }

    fn remote_error_text(&self, e: &v1::ErrorInfo) -> String {
        let args: Vec<(&str, Arg)> = e
            .params
            .iter()
            .filter_map(|(k, v)| match &v.value {
                Some(Value::Str(s)) => Some((k.as_str(), Arg::Str(s.clone()))),
                Some(Value::Int(i)) => Some((k.as_str(), Arg::Num(*i))),
                None => None,
            })
            .collect();
        let message = self
            .field_reason(e, &args)
            .unwrap_or_else(|| self.text(&e.code.replace('.', "-"), &args));
        // The sentence ends in a parameter from the other side (`adapter-agent_exited`'s `stderr_tail`), which may be empty or
        // end in a line break; the line printed ends at its text.
        let mut line = self.text(
            key!("cli-error"),
            &[
                ("code", e.code.as_str().into()),
                ("message", message.trim().into()),
            ],
        );
        let hint = match e.code.as_str() {
            "agent.not_found" if matches!(e.params.get("agent_id").and_then(|v| v.value.as_ref()), Some(Value::Str(id)) if !id.contains('/')) =>
            {
                key!("cli-agent-list-hint")
            }
            "project.not_found" => key!("cli-project-cwd-hint"),
            "agent.setting_unknown" => key!("cli-launch-setting-hint"),
            _ => return line,
        };
        line.push('\n');
        line.push_str(&self.text(hint, &[]));
        line
    }
}

pub(crate) fn home() -> PathBuf {
    if let Some(h) = std::env::var_os("AGORA_HOME").filter(|h| !h.is_empty()) {
        return PathBuf::from(h);
    }
    std::env::var_os("HOME")
        .or_else(|| std::env::var_os("USERPROFILE"))
        .map_or_else(
            || PathBuf::from(".agora"),
            |h| PathBuf::from(h).join(".agora"),
        )
}

/// t-5219 F2560: Agora's own folder is the person's only (0700, never through a link): a node or hub that makes it makes it so, and a
/// folder an older version left open to others is closed at the next start. Without it, another user on the machine could list what
/// it holds and enter what Agora keeps there open, such as a 0700 project's copy in an agent's worktree. A folder that is a link or
/// another user's is left as it is and said in the log: the start does not depend on it.
pub(crate) fn private_home(dir: &std::path::Path) {
    if let Err(e) = agora_platform::ensure_private_dir(dir) {
        agora_node::log_line!("{}: not closed to other users: {e}", dir.display());
    }
}

/// A node or hub starts: its log's lines carry their time from here on, and the first says which release starts and when, for what
/// follows it in the log without a time of its own (the start's sentences for a person, an agent's own error output). Operational log,
/// not UI text; on a terminal there is neither.
pub(crate) fn service_log(role: &str) -> Option<agora_platform::LogWriter> {
    agora_platform::time_log_lines();
    let writer = agora_platform::start_log_writer();
    if !std::io::IsTerminal::is_terminal(&std::io::stderr()) {
        agora_node::log_line!(
            "{role} starts: release {}, process {}",
            env!("CARGO_PKG_VERSION"),
            std::process::id()
        );
    }
    writer
}

/// Options shared by the subcommands, plus leftover positional arguments.
#[derive(Default)]
pub(crate) struct Opts {
    broadcast: Option<broadcastcmd::input::Draft>,
    socket: Option<PathBuf>,
    manifests: Option<PathBuf>,
    data: Option<PathBuf>,
    worktrees: Option<PathBuf>,
    cwd: Option<String>,
    separate_worktree: bool,
    accept_identity_change: bool,
    projects: Vec<PathBuf>,
    project: Option<String>,
    max_agents: Option<usize>,
    hub_dir: Option<PathBuf>,
    listen: Option<String>,
    web: Option<PathBuf>,
    keep: Option<usize>,
    names: Vec<String>,
    hub: Option<String>,
    ca: Option<PathBuf>,
    code: Option<String>,
    id: Option<String>,
    url: Option<String>,
    port: Option<u16>,
    ntfy: Option<String>,
    webhook: Option<String>,
    test: bool,
    yes: bool,
    /// ADR-0086 Amendment E (t-3558 S4b): `agora hub record --takeover-off`.
    takeover_off: bool,
    /// ADR-0086 Amendment E (t-6136): `agora hub record --takeover MACHINE[,…] [--voter MACHINE[,…]] --days N`.
    takeover_machines: Vec<String>,
    voters: Vec<String>,
    days: Option<u64>,
    unsigned: bool,
    /// `agora hub audit verify --allow-unlinked`: rows an older Agora wrote without links do not fail the check (during an update).
    allow_unlinked: bool,
    /// ADR-0086 step 4: `agora hub standby disable --delete-copy`.
    delete_copy: bool,
    /// ADR-0086 step 4: `agora hub takeover --from-standby [--max-behind-positions N]`.
    from_standby: bool,
    max_behind_positions: Option<u64>,
    /// F2403: `agora hub takeover --from-standby --yes --accept-unknown-lag`: an unattended takeover goes ahead although how far behind
    /// the copy is cannot be proven (the standby learns the hub's head only at a welcome).
    accept_unknown_lag: bool,
    /// ADR-0086 Amendment E (t-3558 S6b): `agora hub takeover --from-standby --yes --old-hub NAME --auto`, the takeover a won round
    /// starts, never typed: refused unless that round's file is there, fresh and of the copy's record (`standbyrun::take_won`).
    auto_takeover: bool,
    release_url: Option<String>,
    release_key: Option<PathBuf>,
    /// `agora hub releases add VERSION --channel C`: the channel the version must belong to.
    channel: Option<String>,
    version: Option<String>,
    check: bool,
    registry: Option<String>,
    role: Option<String>,
    /// ADR-0156 slice 2 (t-2155): `agora task advice --kind KIND` (a match, not a filter) and `--board MACHINE` (the machine whose own
    /// board holds the task; the shared board otherwise).
    kind: Option<String>,
    board: Option<String>,
    /// ADR-0156 slice 3 (t-3205 S9): `agora task transfer --to MACHINE/AGENT`.
    to: Option<String>,
    /// t-3205 S9: `agora task transfer --id HEX --claim N` repeats the hand-on printed with that id and claim.
    claim: Option<u64>,
    since: Option<u64>,
    /// ADR-0067 rung 3: `agora remote tailscale --serve` publishes the hub with `tailscale serve` (on `--port`, 8443 unless said).
    serve: bool,
    /// ADR-0067 rung 4: `agora remote proxy --trust-header NAME --host PUBLIC.NAME [--host ...] [--proxy-addr IP ...]`.
    trust_header: Option<String>,
    hosts: Vec<String>,
    proxy_addrs: Vec<String>,
    /// ADR-0065: `agora pair open --minutes N`.
    minutes: Option<u64>,
    who: Option<String>,
    root_key: Option<PathBuf>,
    /// ADR-0087 rung 3: `agora agent install NAME --list FILE [--go-back]`.
    list: Option<PathBuf>,
    go_back: bool,
    /// ADR-0061: `agora node trust --from-hub`, and the fingerprints `--yes` covers.
    from_hub: bool,
    fingerprints: Vec<String>,
    /// ADR-0061: also other people's devices (with their fingerprints), and replacing a key already trusted under the same id.
    include_others: bool,
    /// `agora supervise`: the front door that started it and holds the lock until it names the supervisor (`PID:START`).
    handoff: Option<String>,
    /// `agora supervise`: the Agora folder, for a service manager that cannot set `AGORA_HOME` (a Windows task).
    home: Option<PathBuf>,
    /// `agora supervise`: write to the role's log file itself (a service manager redirects nothing).
    log: bool,
    replace: bool,
    /// ADR-0086 step 3: `agora hub takeover --from EXPORT`, and with `--yes` the old hub's name it takes over (`--old-hub`).
    from: Option<PathBuf>,
    old_hub: Option<String>,
    /// ADR-0073: `agora hub machines forget --old` and `--refuse-return`.
    old: bool,
    /// ADR-0157 Amendment B: `agora hub folders [--machine NAME]` and `agora hub folders forget --machine NAME PATH`.
    machine: Option<String>,
    /// `agora down --agents`: also stops the agents the terminal holder keeps running (ADR-0079).
    agents: bool,
    /// t-2858: `agora confinement prepare-folder PATH --undo` puts back what the folder had.
    undo: bool,
    refuse_return: bool,
    /// `agora hub run --metrics`: the hub answers `GET /api/metrics` (owner only).
    metrics: bool,
    /// ADR-0088 Amendment A: `agora hub run --preview-ports FIRST-LAST`, the ports the hub gives previews (default the 16 after its own).
    preview_ports: Option<(u16, u16)>,
    /// ADR-0076: `agora hub metrics-token create NAME --expires DAYS`.
    expires: Option<u64>,
    ui: Option<String>,
    /// ADR-0062 item 4: `agora --resume ask|auto [--save]` and `agora node run --resume auto`.
    resume: Option<String>,
    /// ADR-0066: `agora agent start KIND --setting id=value` (repeatable).
    settings: Vec<String>,
    /// ADR-0059: `agora agent start KIND --option ID` (repeatable): a launch option the kind declares, such as `skip-permissions`.
    launch_options: Vec<String>,
    /// `agora agent start KIND --prompt TEXT`: the agent's first instruction, sent once it is ready.
    first_prompt: Option<String>,
    /// ADR-0060, #1137: `agora agent resume AGENT_ID --again`, Start again (a new session in the same folder) instead of Resume.
    again: bool,
    /// ADR-0210: `agora agent resume --paused`; `agora agent pause --all | --cancel PAUSE_ID` and `--after-restart go-on|wait`.
    paused: bool,
    all: bool,
    cancel: Option<String>,
    after_restart: Option<String>,
    /// `agora agent explain KIND --file SCREEN [--size COLSxROWS]`: the captured screen, and the terminal size to replay it on.
    file: Option<PathBuf>,
    size: Option<String>,
    save: bool,
    /// G8: `agora agent prompt AGENT_ID TEXT --wait [--timeout SECS] [--force]`, `agora agent wait AGENT_ID [--until STATE,...]` and
    /// `agora events [--agent ID] [--json]` ([`orchestrate`]).
    wait: bool,
    force: bool,
    timeout: Option<u64>,
    until: Option<String>,
    agent: Option<String>,
    json: bool,
    /// M5.7: `agora plugin pack FOLDER [--out FILE] [--write-hashes] [--watch]` ([`pluginkit`]).
    out: Option<PathBuf>,
    write_hashes: bool,
    watch: bool,
    /// ADR-0064: `agora workspaces clean [--older-than AGE] [--dry-run]`.
    older_than: Option<String>,
    dry_run: bool,
    /// ADR-0156 slice 1 (t-2286): `agora quota group set|clear ... [--account ID]` and
    /// `agora quota project PROJECT --share on|off [--route ROUTE]... [--no-routes]` ([`quotacmd`]).
    account: Option<String>,
    share: Option<String>,
    routes: Vec<String>,
    no_routes: bool,
    /// ADR-0155 slice 2 (t-2128 S5b): `agora team grant PROJECT_ID [--hours N] [--actions LIST] [--include-skip-permissions]`
    /// ([`teamgrant`]).
    hours: Option<u64>,
    actions: Option<String>,
    include_skip_permissions: bool,
    untrust: bool,
    policy_revision: Option<String>,
    positional: Vec<String>,
}

fn parse_uint<T: std::str::FromStr>(s: &str) -> Option<T> {
    (!s.is_empty() && s.bytes().all(|b| b.is_ascii_digit()))
        .then(|| s.parse().ok())
        .flatten()
}

/// Returns the translation key and arguments for one unrecognized policy line, never its value (t-19230).
fn policy_problem_message(
    line_no: usize,
    setting: Option<&str>,
) -> (&'static str, Vec<(&'static str, Arg)>) {
    match setting {
        Some(name) => (
            key!("cli-node-policy-not-understood-named"),
            vec![
                ("number", line_no.to_string().into()),
                ("name", name.to_string().into()),
            ],
        ),
        None => (
            key!("cli-node-policy-not-understood-line"),
            vec![("number", line_no.to_string().into())],
        ),
    }
}

/// Reports one policy line the node did not understand by its line number and safe setting name, never its value (t-19230).
fn say_policy_problem(say: &Say, line_no: usize, setting: Option<&str>) {
    let (k, args) = policy_problem_message(line_no, setting);
    say.err(k, &args);
}

#[cfg(test)]
fn parse(args: &[String]) -> Option<Opts> {
    parse_with_help_text(args, false, &mut None)
}

fn parse_with_help_text(
    args: &[String],
    prompt_text: bool,
    hint: &mut Option<&'static str>,
) -> Option<Opts> {
    let mut o = Opts::default();
    let mut it = args.iter();
    while let Some(a) = it.next() {
        match a.as_str() {
            "--socket" => o.socket = Some(it.next()?.into()),
            "--manifests" => o.manifests = Some(it.next()?.into()),
            "--data" => o.data = Some(it.next()?.into()),
            "--if-policy-revision" => o.policy_revision = Some(it.next()?.clone()),
            "--untrust" => o.untrust = true,
            "--cwd" => o.cwd = Some(it.next()?.clone()),
            "--worktree" => o.separate_worktree = true,
            "--again" => o.again = true,
            "--paused" => o.paused = true,
            "--all" => o.all = true,
            "--cancel" => o.cancel = Some(it.next()?.clone()),
            "--after-restart" => o.after_restart = Some(it.next()?.clone()),
            "--file" => o.file = Some(it.next()?.into()),
            "--size" => o.size = Some(it.next()?.clone()),
            "--accept-project-id-change" => o.accept_identity_change = true,
            "--worktrees" => o.worktrees = Some(it.next()?.into()),
            "--project" => {
                let v = it.next()?;
                o.projects.push(v.into());
                o.project = Some(v.clone());
            }
            "--max-agents" => o.max_agents = Some(parse_uint(it.next()?)?),
            "--hub-dir" => o.hub_dir = Some(it.next()?.into()),
            "--keep" => o.keep = Some(parse_uint(it.next()?)?),
            "--web" => o.web = Some(it.next()?.into()),
            "--listen" => o.listen = Some(it.next()?.clone()),
            "--name" => o.names.push(it.next()?.clone()),
            "--hub" => o.hub = Some(it.next()?.clone()),
            "--ca" => o.ca = Some(it.next()?.into()),
            "--code" => o.code = Some(it.next()?.clone()),
            "--id" => o.id = Some(it.next()?.clone()),
            "--port" => o.port = Some(parse_uint(it.next()?)?),
            "--url" => o.url = Some(it.next()?.clone()),
            "--ntfy" => o.ntfy = Some(it.next()?.clone()),
            "--webhook" => o.webhook = Some(it.next()?.clone()),
            "--test" => o.test = true,
            "--yes" => o.yes = true,
            "--takeover-off" => o.takeover_off = true,
            "--takeover" => o.takeover_machines.push(it.next()?.clone()),
            "--voter" => o.voters.push(it.next()?.clone()),
            "--days" => o.days = Some(parse_uint(it.next()?)?),
            "--metrics" => o.metrics = true,
            "--preview-ports" => {
                let (a, b) = it.next()?.split_once('-')?;
                let (a, b): (u16, u16) = (parse_uint(a)?, parse_uint(b)?);
                if a == 0 || b < a || b - a >= 256 {
                    return None;
                }
                o.preview_ports = Some((a, b));
            }
            "--serve" => o.serve = true,
            "--trust-header" => o.trust_header = Some(it.next()?.clone()),
            "--host" => o.hosts.push(it.next()?.clone()),
            "--proxy-addr" => o.proxy_addrs.push(it.next()?.clone()),
            "--expires" => o.expires = Some(parse_uint(it.next()?)?),
            "--old" => o.old = true,
            "--agents" => o.agents = true,
            "--undo" => o.undo = true,
            "--refuse-return" => o.refuse_return = true,
            "--unsigned" => o.unsigned = true,
            "--allow-unlinked" => o.allow_unlinked = true,
            "--delete-copy" => o.delete_copy = true,
            "--from-standby" => o.from_standby = true,
            "--max-behind-positions" => o.max_behind_positions = Some(it.next()?.parse().ok()?),
            "--accept-unknown-lag" => o.accept_unknown_lag = true,
            "--auto" => o.auto_takeover = true,
            "--release-url" => o.release_url = Some(it.next()?.clone()),
            "--release-key" => o.release_key = Some(it.next()?.into()),
            "--channel" => o.channel = Some(it.next()?.clone()),
            "--version" => o.version = Some(it.next()?.clone()),
            "--check" => o.check = true,
            "--registry" => o.registry = Some(it.next()?.clone()),
            "--minutes" => o.minutes = Some(parse_uint(it.next()?)?),
            "--since" => o.since = Some(parse_uint(it.next()?)?),
            "--who" => o.who = Some(it.next()?.clone()),
            "--role" => o.role = Some(it.next()?.clone()),
            "--kind" => o.kind = Some(it.next()?.clone()),
            "--board" => o.board = Some(it.next()?.clone()),
            "--machine" => o.machine = Some(it.next()?.clone()),
            "--to" => o.to = Some(it.next()?.clone()),
            "--claim" => o.claim = Some(parse_uint(it.next()?)?),
            "--root-key" => o.root_key = Some(it.next()?.into()),
            "--list" => o.list = Some(it.next()?.into()),
            "--go-back" => o.go_back = true,
            "--from-hub" => o.from_hub = true,
            "--fingerprint" => o.fingerprints.push(it.next()?.clone()),
            "--include-others" => o.include_others = true,
            "--handoff" => o.handoff = Some(it.next()?.clone()),
            "--home" => o.home = Some(it.next()?.into()),
            "--log" => o.log = true,
            "--replace" => o.replace = true,
            "--from" => o.from = Some(it.next()?.into()),
            "--old-hub" => o.old_hub = Some(it.next()?.clone()),
            "--ui" => o.ui = Some(it.next()?.clone()),
            "--resume" => o.resume = Some(it.next()?.clone()),
            "--setting" => o.settings.push(it.next()?.clone()),
            "--option" => o.launch_options.push(it.next()?.clone()),
            "--prompt" => o.first_prompt = Some(it.next()?.clone()),
            "--save" => o.save = true,
            "--wait" => o.wait = true,
            "--force" => o.force = true,
            "--timeout" => {
                let Some(seconds) = it.next().and_then(|v| parse_uint(v)) else {
                    *hint = Some(key!("cli-timeout-seconds"));
                    return None;
                };
                o.timeout = Some(seconds);
            }
            "--until" => o.until = Some(it.next()?.clone()),
            "--agent" => o.agent = Some(it.next()?.clone()),
            "--json" => o.json = true,
            "--out" => o.out = Some(it.next()?.into()),
            "--write-hashes" => o.write_hashes = true,
            "--watch" => o.watch = true,
            "--older-than" => {
                let Some(age) = it.next() else {
                    *hint = Some(key!("cli-older-than-age"));
                    return None;
                };
                o.older_than = Some(age.clone());
            }
            "--dry-run" => o.dry_run = true,
            "--account" => o.account = Some(it.next()?.clone()),
            "--share" => o.share = Some(it.next()?.clone()),
            "--route" => o.routes.push(it.next()?.clone()),
            "--no-routes" => o.no_routes = true,
            "--hours" => o.hours = Some(parse_uint(it.next()?)?),
            "--actions" => o.actions = Some(it.next()?.clone()),
            "--include-skip-permissions" => o.include_skip_permissions = true,
            s if prompt_text && help_switch(s) && !o.positional.is_empty() => {
                o.positional.push(a.clone())
            }
            s if s.starts_with("--") => return None,
            _ => o.positional.push(a.clone()),
        }
    }
    Some(o)
}

pub(crate) fn socket_path(o: &Opts) -> PathBuf {
    o.socket.clone().unwrap_or_else(|| home().join("node.sock"))
}

/// `agora acp-bridge [--runner-cwd DIR] [--strict-resume] -- AGENT ARGS...`: runs an ACP agent and speaks the adapter protocol on this
/// process's stdio (L2, the node starts it; see `agora-adapters::acp`). `--runner-cwd` starts the agent's command in `DIR` (#1150);
/// `--strict-resume` never opens a new conversation for a resume the agent cannot load (ADR-0154 Amendment A). Each flag once.
fn acp_bridge(args: &[String]) -> ExitCode {
    let mut options = agora_adapters::acp::Options::default();
    let mut args = args;
    loop {
        match args.split_first() {
            Some((flag, rest))
                if flag == agora_adapters::acp::RUNNER_CWD_FLAG && options.agent_cwd.is_none() =>
            {
                match rest.split_first() {
                    Some((dir, rest)) if !dir.is_empty() => {
                        options.agent_cwd = Some(std::path::PathBuf::from(dir));
                        args = rest;
                    }
                    _ => return ExitCode::from(2),
                }
            }
            Some((flag, rest))
                if flag == agora_adapters::acp::STRICT_RESUME_FLAG && !options.strict_resume =>
            {
                options.strict_resume = true;
                args = rest;
            }
            _ => break,
        }
    }
    let agent = args.strip_prefix(&["--".to_string()]).unwrap_or(args);
    if agent.is_empty() {
        return ExitCode::from(2);
    }
    match agora_adapters::acp::run_with(agent, &options, std::io::stdin(), std::io::stdout().lock())
    {
        Ok(()) => ExitCode::SUCCESS,
        Err(_) => ExitCode::from(1),
    }
}

fn main() -> ExitCode {
    if agora_platform::BrowserLauncher::running() {
        let say = Say(Catalog::for_locale(&agora_i18n::catalog::locale_from_env()));
        return openurlcmd::open_url(&say, std::env::args_os().skip(1));
    }
    // ADR-0160: a node's start step becomes a terminal agent with exactly the environment and descriptors the node gave it, so before
    // anything here reads or changes either; it prints nothing.
    if std::env::args_os().nth(1).as_deref()
        == Some(std::ffi::OsStr::new(agora_platform::START_STEP_ARG))
    {
        return agora_platform::start_step();
    }
    // F2451: the copy a download install makes where there is no `cp` (NixOS); it prints nothing.
    if std::env::args_os().nth(1).as_deref()
        == Some(std::ffi::OsStr::new(agora_platform::COPY_STEP_ARG))
    {
        let rest: Vec<std::ffi::OsString> = std::env::args_os().skip(2).collect();
        return agora_platform::copy_step(&rest);
    }
    // t-15499: asked by `agora update` of a program it checked: a number and nothing else, before anything here reads a home.
    if std::env::args_os()
        .skip(1)
        .eq(["hold", hold::LINK_VERSION_ARG])
    {
        println!("{}", agora_node::holder_link::LINK_VERSION_NEWEST);
        return ExitCode::SUCCESS;
    }
    // A role started by its supervisor ends with it (ADR-0062 item 8); first, before any thread exists, as it changes the environment.
    // What else the supervisor told it goes with it: it is for this process, never for an agent started from here (t-19541).
    agora_node::updates::take_supervisor_words(agora_platform::end_with_supervisor);
    if std::env::args().nth(1).as_deref() == Some("acp-bridge") {
        let args: Vec<String> = std::env::args().skip(2).collect();
        return acp_bridge(&args);
    }
    // ADR-0118: a terminal agent's hook, run by the tool, not by people: never a word and always success, so before any parsing that
    // could print or fail.
    if std::env::args().nth(1).as_deref() == Some("agent")
        && std::env::args().nth(2).as_deref() == Some("report")
    {
        let args: Vec<String> = std::env::args().skip(3).collect();
        return reportcmd::report(&args);
    }
    // ADR-0200 layer 1: a terminal agent's permission hook, run by the tool: prints a decision or nothing, always success.
    if std::env::args().nth(1).as_deref() == Some("agent")
        && std::env::args().nth(2).as_deref() == Some("ask")
    {
        let args: Vec<String> = std::env::args().skip(3).collect();
        return askcmd::ask(&args);
    }
    // ADR-0091 step 4: a tool's status line, run by the tool, often: what the person's own status line prints, or nothing.
    if std::env::args().nth(1).as_deref() == Some("agent")
        && std::env::args().nth(2).as_deref() == Some("statusline")
    {
        let args: Vec<String> = std::env::args().skip(3).collect();
        return statuslinecmd::statusline(&args);
    }
    let say = Say(Catalog::for_locale(&agora_i18n::catalog::locale_from_env()));
    if std::env::args_os().nth(1).as_deref() == Some(std::ffi::OsStr::new("root-step")) {
        let args: Vec<_> = std::env::args_os().skip(2).collect();
        return rootstepcmd::run(&args, &say);
    }
    // ADR-0196 (B): run by a program inside an agent with the address as it was given, so before the parsing of flags.
    if std::env::args_os().nth(1).as_deref() == Some(std::ffi::OsStr::new("open-url")) {
        // Only a single help switch goes through normal command help. Keep every other address as OS data.
        let mut rest = std::env::args_os().skip(2);
        if rest.len() != 1
            || !rest
                .next()
                .is_some_and(|a| a.to_str().is_some_and(help_switch))
        {
            return openurlcmd::open_url(&say, std::env::args_os().skip(2));
        }
    }
    // ADR-0188 (S3): started by the second name `wing`, `wing run` is `agora wing run`, and the help says `wing`.
    let wing = started_as_wing();
    let args = as_typed(std::env::args().skip(1).collect(), wing);
    if matches!(
        args.first().map(String::as_str),
        Some("--help" | "-h" | "help")
    ) {
        say.help(&[], wing);
        return ExitCode::SUCCESS;
    }
    if matches!(
        args.first().map(String::as_str),
        Some("--version" | "-V" | "version")
    ) {
        say.out(
            key!("cli-version"),
            &[("version", env!("CARGO_PKG_VERSION").into())],
        );
        return ExitCode::SUCCESS;
    }
    if wants_command_help(&args) {
        let asked = &args[..args.len() - 1];
        // The status alias is the top-level command, not the status of an account or a typing grant.
        if matches!(asked, [a, b] if a == "wing" && b == "status") {
            say.help(&["status".into()], wing);
        } else {
            say.help(asked, wing);
        }
        return ExitCode::SUCCESS;
    }
    let mut hint = None;
    let Some((words, opts)) = split_with_hint(&args, &mut hint) else {
        say.err(hint.unwrap_or(key!("cli-bad-arguments")), &[]);
        say.usage_error();
        return ExitCode::from(2);
    };
    let Some(run) = route(&words, &opts) else {
        if let Some(word) = words.first() {
            if say.usage_lines(&args).is_empty() {
                say.unknown_command(word);
            }
        }
        say.usage_error();
        return ExitCode::from(2);
    };
    run(&say, &opts)
}

/// The command words of a command line (at most two, before any flag) and its options; `None` for an unknown flag or a flag
/// without its value. `agora manual`'s test reads its command lines with this and [`route`], as `main` does.
#[cfg(test)]
pub(crate) fn split(args: &[String]) -> Option<(Vec<&str>, Opts)> {
    split_with_hint(args, &mut None)
}

fn split_with_hint<'a>(
    args: &'a [String],
    hint: &mut Option<&'static str>,
) -> Option<(Vec<&'a str>, Opts)> {
    let words: Vec<&str> = args
        .iter()
        .map(String::as_str)
        .take(2)
        .take_while(|w| !w.starts_with("--"))
        .collect();
    let rest = args.get(words.len()..).unwrap_or(&[]);
    if words == ["hub", "broadcast"] {
        let (draft, hub_dir) = broadcastcmd::input::parse(rest)?;
        return Some((
            words,
            Opts {
                broadcast: Some(draft),
                hub_dir,
                ..Opts::default()
            },
        ));
    }
    parse_with_help_text(rest, words == ["agent", "prompt"], hint).map(|opts| (words, opts))
}

/// ADR-0188 decision 4 (S3): the words that follow `agora node`, which `agora wing` takes the same.
pub(crate) const NODE_WORDS: [&str; 14] = [
    "run",
    "enroll",
    "trust",
    "untrust",
    "follow",
    "typing",
    "message-tools",
    "flow",
    "trust-alternates",
    "secret",
    "account",
    "github",
    "stdio",
    "reset-buffer",
];

/// ADR-0188 decision 4 (S3): `agora wing <word>` is `agora node <word>`, one handler for both names, and `agora wing status` is
/// `agora status`. `agora node` stays an alias forever: the route table keeps its words, and nothing else changes here.
pub(crate) fn wing_words<'a>(words: &[&'a str]) -> Vec<&'a str> {
    match *words {
        ["wing", "status"] => vec!["status"],
        ["wing", word] if NODE_WORDS.contains(&word) => vec!["node", word],
        _ => words.to_vec(),
    }
}

/// ADR-0188 decision 4 (S3): whether this program was started by its second name, `wing`: its argv[0] (the name it was started by),
/// not the file it runs from, which a symlink resolves on Linux. Only the reading of its words and the help depend on it.
fn started_as_wing() -> bool {
    std::env::args_os().next().is_some_and(|a| {
        agora_platform::file_named(std::path::Path::new(&a), agora_platform::SECOND_NAME)
    })
}

/// ADR-0188 (S3): the words as typed under the second name. A node word first (`wing run`, `wing trust`) is the wing command's short
/// form, `agora wing run`; every other line (`wing status`, `wing agent list`, `wing wing run`) is the program's as typed.
pub(crate) fn as_typed(mut args: Vec<String>, wing: bool) -> Vec<String> {
    if wing
        && args
            .first()
            .is_some_and(|w| NODE_WORDS.contains(&w.as_str()))
    {
        args.insert(0, "wing".to_string());
    }
    args
}

/// ADR-0188 (S3): usage text as the second name shows it. A line's leading command `agora wing X` reads `wing X` and any other `agora`
/// reads `wing`, so the page names what the person can type; the text itself stays one Fluent message.
pub(crate) fn usage_as(text: &str, wing: bool) -> String {
    if !wing {
        return text.to_string();
    }
    text.lines()
        .map(|line| {
            let (pad, rest) = line.split_at(line.len() - line.trim_start().len());
            let rest = if let Some(r) = rest.strip_prefix("agora wing ") {
                format!("wing {r}")
            } else if let Some(r) = rest.strip_prefix("agora ") {
                format!("wing {r}")
            } else if rest == "agora" {
                "wing".to_string()
            } else {
                rest.replace(" agora --help", " wing --help")
            };
            format!("{pad}{rest}")
        })
        .collect::<Vec<_>>()
        .join("\n")
}

/// What a command runs, given how to say things and its options.
pub(crate) type Run<'a> = Box<dyn FnOnce(&Say, &Opts) -> ExitCode + 'a>;

/// The command the words name, or `None` when they name none (the usage page). Nothing runs here.
pub(crate) fn route<'a>(words: &[&'a str], opts: &Opts) -> Option<Run<'a>> {
    let words = wing_words(words);
    let run: Run<'a> = match *words.as_slice() {
        // ADR-0062: plain `agora` brings this machine's Agora up and opens it.
        [] => Box::new(frontdoor::front_door),
        ["web"] => Box::new(|say, _| frontdoor::web(say)),
        ["desktop"] => Box::new(|say, _| frontdoor::desktop(say)),
        ["status"] => Box::new(|say, o| frontdoor::status(say, &o.data)),
        ["down"] => Box::new(|say, o| frontdoor::down(say, o.agents)),
        ["service", op @ ("install" | "remove" | "status")] => {
            Box::new(move |say, _| servicecmd::service(say, op))
        }
        // ADR-0151 decision 4: the one-time root step on Ubuntu (`sudo agora confinement enable-namespaces`).
        ["confinement", op @ ("enable-namespaces" | "disable-namespaces")] => {
            Box::new(move |say, o| {
                confinementcmd::confinement(say, op, o.positional.first().map(String::as_str))
            })
        }
        // ADR-0050 Amendment F (t-10854): takes back every program tree kept open to confined agents (Windows).
        ["confinement", "forget-programs"] => Box::new(|say, o| {
            confinementcmd::forget_programs(
                say,
                &o.data.clone().unwrap_or_else(|| home().join("data")),
            )
        }),
        // t-2858 (ADR-0050 Amendment B, decision 2): the person fits one folder for confined agents on purpose (Windows).
        ["confinement", "prepare-folder"] => Box::new(|say, o| {
            confinementcmd::prepare_folder(say, o.positional.first().map(String::as_str), o.undo)
        }),
        ["node", "run"] => Box::new(node_run),
        // ADR-0065: the owner's switch for new machines, and a new machine asking to join.
        ["pair", op @ ("open" | "close" | "status")] => {
            Box::new(move |say, o| paircmd::pair(say, o, op))
        }
        ["join"] => {
            Box::new(|say, o| joincmd::join(say, o, o.positional.first().map(String::as_str)))
        }
        ["join", address] => Box::new(move |say, o| joincmd::join(say, o, Some(address))),
        // Started by the front door, not by people: not in the usage page.
        ["supervise", role] => Box::new(move |say, o| {
            supervise::supervise(
                say,
                role,
                &supervise::Start {
                    handoff: o.handoff.as_deref(),
                    home: o.home.clone(),
                    log: o.log,
                    resume: o.resume.as_deref(),
                },
            )
        }),
        // ADR-0079: the terminal holder, started by the node (not by people, so not in the usage page).
        ["hold"] => Box::new(hold::hold),
        ["hold", agora_node::holder::SECOND_ARG] => Box::new(hold::hold_second),
        ["agent", "start"] => Box::new(agent_start),
        ["project", "init"] => Box::new(project_init),
        ["agent", "stop"] => Box::new(agent_stop),
        ["agent", "prompt"] => Box::new(orchestrate::agent_prompt),
        ["agent", "wait"] => Box::new(orchestrate::agent_wait),
        ["events"] => Box::new(orchestrate::events),
        // ADR-0210: before and after a restart of the machine.
        ["agent", "pause"] => Box::new(pausecmd::pause),
        ["agent", "resume"] if opts.paused => Box::new(pausecmd::resume),
        ["agent", "resume"] => Box::new(agent_resume),
        ["agent", "list"] => Box::new(agent_list),
        // ADR-0167: the owner enrolls a running agent in Mesh standby for its run, through the node's data folder.
        ["agent", "standby"] => Box::new(meshstandbycmd::standby),
        ["agent", "kinds"] => Box::new(agent_kinds),
        ["agent", "explain"] => Box::new(explaincmd::explain),
        ["agent", "install"] => Box::new(agentcmd::install),
        // `split` keeps two words: the operation is the first positional (`agora agent source add FILE`).
        ["agent", "source"] if opts.positional.first().map(String::as_str) == Some("add") => {
            Box::new(agentcmd::source_add)
        }
        ["terminal", "attach"] => Box::new(terminal_attach),
        ["panel"] => Box::new(|say, _| panelcmd::panel(say)),
        ["doctor"] => Box::new(doctor),
        ["tui"] => Box::new(tuicmd::tui),
        // ADR-0155 slice 1: the roles of a project's agents, from the hub's machine.
        ["team", op @ ("show" | "lead" | "role" | "unbind")] => {
            Box::new(move |say, o| teamcmd::team(say, o, op))
        }
        // ADR-0155 slice 2 (t-2128 S5b): the owner's grant to the project's leader, signed by this machine's terminal key.
        ["team", "grant"] => Box::new(teamgrant::grant),
        // t-2128 S7b (c1): the owner drops what this machine kept of a shared team, while its local service is stopped.
        ["team", "reset-kept"] => Box::new(teamkept::reset),
        // ADR-0156 slice 1 (t-2286): the owner's quota groups and a project's quota settings, signed by this machine's terminal key.
        ["quota", word @ ("group" | "project")] => {
            Box::new(move |say, o| quotacmd::quota(say, o, word))
        }
        // ADR-0156 slice 2 (t-2155): what the hub answers about plan limits, read only.
        ["quota", "show"] => Box::new(quotashow::show),
        ["task", "advice"] => Box::new(quotashow::advice),
        // ADR-0156 slice 3 (t-3205 S9): a task's checkpoint, read, and the owner's hand-on at it.
        ["task", "checkpoint"] => Box::new(taskcmd::checkpoint),
        ["task", "transfer"] => Box::new(taskcmd::transfer),
        ["task", "take-back"] => Box::new(taskcmd::take_back),
        ["update"] => Box::new(update::update),
        // G10: how to drive and customize Agora, written for coding agents.
        ["manual"] => Box::new(|say, o| manualcmd::manual(say, o, None)),
        ["manual", topic] => Box::new(move |say, o| manualcmd::manual(say, o, Some(topic))),
        // M5.7: the plugin author's kit, on the author's own machine (the hub owner's are `agora hub plugin …`).
        ["plugin", op @ ("new" | "check" | "pack")] => {
            Box::new(move |say, o| pluginkit::plugin(say, op, o))
        }
        // t-15503: an older own copy of a built-in agent description, named and set aside.
        ["manifests", "older"] => Box::new(manifestscmd::older),
        ["manifests", "set-aside"] => Box::new(manifestscmd::set_aside),
        ["adapter", "install"] => Box::new(adaptercmd::install),
        ["adapter", "list"] => Box::new(adaptercmd::list),
        ["adapter", "remove"] => Box::new(adaptercmd::remove),
        ["adapter", "update"] => Box::new(adaptercmd::update),
        ["remote", op @ ("tailscale" | "proxy" | "status" | "off")] => {
            Box::new(move |say, o| remotecmd::remote(say, o, op))
        }
        ["password", op @ ("set" | "clear" | "status")] => {
            Box::new(move |say, o| hubcli::password(say, o, op))
        }
        ["hub", "broadcast"] => Box::new(broadcastcmd::run),
        ["hub", "run"] => Box::new(hubcli::hub_run),
        // ADR-0086 step 4: the standby runs on a machine that does not run the hub (it follows the hub its node follows).
        ["hub", "standby"] if opts.positional.first().map(String::as_str) == Some("run") => {
            Box::new(standbyrun::run)
        }
        ["hub", "standby"] if opts.positional.first().map(String::as_str) == Some("enable") => {
            Box::new(standbyrun::enable)
        }
        ["hub", "standby"] if opts.positional.first().map(String::as_str) == Some("disable") => {
            Box::new(|say, o| standbyrun::disable(say, o, o.delete_copy))
        }
        // A machine that does not run the hub (no hub folder) gets that said, not the database error these commands would hit.
        // The commands that create the hub folder themselves (`code`, `login`, `user`, `prices`, `ssh`, `notify`, `backup`,
        // `restore`) are not listed.
        ["hub", "fingerprint" | "ca" | "audit" | "devices" | "machines" | "folders" | "fleet"
        | "remote-helpers" | "task-review" | "themes" | "plugin" | "plugins" | "standby"]
            if !hubcli::hub_dir(opts).is_dir() =>
        {
            Box::new(hubcli::not_here)
        }
        ["hub", "user"]
            if opts.positional.as_slice() == ["list"] && !hubcli::hub_dir(opts).is_dir() =>
        {
            Box::new(hubcli::not_here)
        }
        ["hub", "code"] => Box::new(hubcli::hub_code),
        ["hub", "fingerprint"] => Box::new(hubcli::hub_fingerprint),
        ["hub", "ca"] => Box::new(hubcli::hub_ca),
        ["hub", "token"] => Box::new(hub_token_list::hub_token),
        ["hub", "login"] => Box::new(hubcli::hub_login),
        ["hub", "user"] => Box::new(hubcli::hub_user),
        ["hub", "fleet"] => Box::new(hubcli::hub_fleet),
        ["hub", "remote-helpers"] => Box::new(hubcli::hub_remote_helpers),
        ["hub", "task-review"] => Box::new(hubcli::hub_task_review),
        ["hub", "plugin"] => Box::new(hubcli::hub_plugin),
        // ADR-0019 Amendment A: the releases this hub keeps for its nodes' updates.
        ["hub", "releases"] => Box::new(releasescmd::hub_releases),
        ["hub", "metrics-token"] => Box::new(hubcli::hub_metrics_token),
        ["hub", "audit"] => Box::new(hubcli::hub_audit),
        ["hub", "standby"] => Box::new(standbycmd::hub_standby),
        ["hub", "devices"] => Box::new(hubcli::hub_devices),
        ["hub", "machines"] => Box::new(hubcli::hub_machines),
        ["hub", "folders"] => Box::new(hubcli::hub_folders),
        ["hub", "ssh"] => Box::new(hubcli::hub_ssh),
        ["hub", "prices"] => Box::new(hubcli::hub_prices),
        ["hub", "themes"] => Box::new(themecmd::hub_themes),
        ["hub", "plugins"] => Box::new(plugincmd::hub_plugins),
        ["hub", "notify"] => Box::new(hubcli::hub_notify),
        ["hub", "backup"] => Box::new(hubcli::hub_backup),
        ["hub", "restore"] => Box::new(hubcli::hub_restore),
        // ADR-0086 step 1: the hub's state, to move it.
        ["hub", "export"] => Box::new(hubcli::hub_export),
        ["hub", "record"] => Box::new(hubcli::hub_record),
        ["hub", "takeover"] => Box::new(takeovercmd::hub_takeover),
        ["hub", "import"] => Box::new(hubcli::hub_import),
        ["node", "enroll"] => Box::new(hubcli::node_enroll),
        ["node", "trust"] => Box::new(trustcli::node_trust),
        ["node", "follow"] => Box::new(followcmd::node_follow),
        ["node", "untrust"] => Box::new(trustcli::node_untrust),
        // ADR-0041 Amendment B, A2: whether typing into this machine's agents through the hub asks for a grant, chosen here.
        ["node", "typing"] => Box::new(typingcmd::typing),
        ["node", "message-tools"] => Box::new(messagetoolscmd::message_tools),
        ["node", "flow"] => Box::new(flowcmd::flow),
        ["node", "trust-alternates"] => Box::new(alternatescmd::trust),
        ["node", "secret"] => Box::new(secretcmd::secret),
        // t-10727: a machine whose update the hub refused as divergent sets its event buffer aside and starts over.
        ["node", "reset-buffer"] => Box::new(resetbuffercmd::reset_buffer),
        ["node", "account"] => Box::new(accountcmd::account),
        ["node", "github"] => Box::new(githubcmd::github),
        ["history", "purge"] => Box::new(history_purge),
        // ADR-0064: the workspaces this machine's node made for its agents.
        ["workspaces"] => Box::new(workspacescmd::list),
        ["workspaces", "clean"] => Box::new(workspacescmd::clean),
        ["node", "stdio"] => Box::new(|say, o| bridge_stdio(say, &socket_path(o))),
        // ADR-0122 Amendment A: the node's launcher for a shared MCP server that names a secret.
        ["mcp-launch"] => Box::new(mcplaunch::mcp_launch),
        // ADR-0133 decision 4: the node's bridge for a shared server at a URL whose headers name a secret (started by the agent's tool).
        ["mcp-bridge"] => Box::new(mcpbridge::mcp_bridge),
        ["mesh", "stdio"] => Box::new(|say, o| match &o.socket {
            // An agent's MCP client starts this as its mesh server; the node told it which socket is its own.
            Some(path) => match meshbridge::mesh_stdio(path) {
                Ok(code) => code,
                Err(e) => {
                    say_unreachable(say, path, &e);
                    ExitCode::from(1)
                }
            },
            None => {
                say.bad_arguments();
                ExitCode::from(2)
            }
        }),
        _ => return None,
    };
    Some(run)
}

/// ADR-0089 decision 3: `agora history purge` removes every chat transcript this machine's node keeps (`<data>/transcripts`). Files only:
/// a node that runs writes the turns that come after it again.
fn history_purge(say: &Say, opts: &Opts) -> ExitCode {
    let data = opts.data.clone().unwrap_or_else(|| home().join("data"));
    match agora_node::transcript::purge_all(&data) {
        Ok(()) => {
            say.out(key!("cli-history-purged"), &[]);
            ExitCode::SUCCESS
        }
        Err(_) => {
            say.err(key!("cli-history-purge-failed"), &[]);
            ExitCode::from(1)
        }
    }
}

/// `agora node stdio` and `agora mesh stdio`: carry a local socket over this process's stdin/stdout.
/// - `node stdio` bridges the node's framed protocol, so a remote hub can reach a node over
///   `ssh host agora node stdio` with no open port (ADR-0011). The node, its agents and its policy are unchanged, and
///   it never needs the hub.
/// - `mesh stdio --socket PATH` is what an agent's MCP client starts as its mesh server: it carries the MCP
///   conversation to that agent's own endpoint on the node.
fn bridge_stdio(say: &Say, path: &std::path::Path) -> ExitCode {
    // The control token is presented by the client (ADR-0082), so the hub that talks through this bridge needs nothing of it.
    let sock = match Client::connect(path).map(Client::into_stream) {
        Ok(sock) => sock,
        Err(e) => {
            say_unreachable(say, path, &e);
            return ExitCode::from(1);
        }
    };
    let Ok(mut from_node) = sock.try_clone() else {
        return ExitCode::from(1);
    };
    // node → stdout. Ends when the node closes the connection or the reader below shuts the socket.
    let out = std::thread::spawn(move || {
        let mut stdout = std::io::stdout().lock();
        let mut buf = [0u8; 16 * 1024];
        while let Ok(n) = from_node.read(&mut buf) {
            if n == 0
                || stdout
                    .write_all(&buf[..n])
                    .and_then(|()| stdout.flush())
                    .is_err()
            {
                break;
            }
        }
    });
    // stdin → node. EOF means the remote side hung up: close the socket so the thread above wakes.
    let mut to_node = sock;
    let mut stdin = std::io::stdin().lock();
    let mut buf = [0u8; 16 * 1024];
    while let Ok(n) = stdin.read(&mut buf) {
        if n == 0 || to_node.write_all(&buf[..n]).is_err() {
            break;
        }
    }
    let _ = to_node.shutdown();
    let _ = out.join();
    ExitCode::SUCCESS
}

/// `agora doctor`: checks that explain most "it does not work" reports.
/// The locale key of a doctor check's sentence, by its id (and, for some, its status or detail); `None` for an id without one.
fn doctor_sentence(c: &agora_node::doctor::Check) -> Option<&'static str> {
    use agora_node::doctor::Status;
    Some(match (c.id, c.status) {
        ("version", _) => key!("doctor-version"),
        ("root-update-current", _) => key!("doctor-root-update-current"),
        ("root-update-applying", _) => key!("doctor-root-update-applying"),
        ("root-update-applying-stopped", _) => key!("doctor-root-update-applying-stopped"),
        ("root-update-applying-stopped-waiting", _) => {
            key!("doctor-root-update-applying-stopped-waiting")
        }
        ("root-update-restart-pending", _) => key!("doctor-root-update-restart-pending"),
        ("root-update-marker-blocked", _) => key!("doctor-root-update-marker-blocked"),
        ("root-update-blocked", _) => key!("doctor-root-update-blocked"),
        ("root-update-inbox", _) => key!("doctor-root-update-inbox"),
        ("root-update-status", _) => key!("doctor-root-update-status"),
        ("root-update-stuck", _) => key!("doctor-root-update-stuck"),
        ("root-update-watcher", _) => key!("doctor-root-update-watcher"),
        ("root-update-service-folder", _) => key!("doctor-root-update-service-folder"),
        ("host-protocol", _) => key!("doctor-host-protocol"),
        ("host-events-unknown", _) => key!("doctor-host-events-unknown"),
        ("second-name-stale", _) => key!("doctor-second-name-stale"),
        ("release-host", _) => key!("doctor-release-host"),
        ("release-host-http", _) => key!("doctor-release-host-http"),
        ("pty", Status::Ok) => key!("doctor-pty"),
        ("pty", _) => key!("doctor-pty-unsupported"),
        ("local-sockets", Status::Ok) => key!("doctor-local-sockets"),
        ("local-sockets", _) => key!("doctor-local-sockets-unsupported"),
        ("sandbox", Status::Ok) => key!("doctor-sandbox"),
        ("sandbox", _) => key!("doctor-sandbox-unsupported"),
        ("sandbox-line", _) => key!("doctor-sandbox-line"),
        ("offline-full", _) => key!("doctor-offline-full"),
        ("offline-tcp", _) => key!("doctor-offline-tcp"),
        ("offline-unsupported", _) => key!("doctor-offline-unsupported"),
        ("sockets-profile", _) => key!("doctor-sockets-profile"),
        ("sockets-token", _) => key!("doctor-sockets-token"),
        ("sockets-kernel", _) => key!("doctor-sockets-kernel"),
        ("confined-powershell", _) => key!("doctor-confined-powershell"),
        ("confined-folder-unlabelable", _) => key!("doctor-confined-folder-unlabelable"),
        ("confined-shared-shm", _) => key!("doctor-confined-shared-shm"),
        ("private-temp-missing", _) => key!("doctor-private-temp-missing"),
        ("shutdown-notice-missing", _) => key!("doctor-shutdown-notice-missing"),
        ("disk-low", Status::Fail) => key!("doctor-disk-full"),
        ("disk-low", _) => key!("doctor-disk-low"),
        ("temp-low", _) => key!("doctor-temp-low"),
        ("open-files", Status::Fail) => key!("doctor-open-files-full"),
        ("open-files", _) => key!("doctor-open-files-low"),
        ("show-secret", _) => key!("doctor-show-secret"),
        ("agent-install-dir-refused", _) => key!("doctor-agent-install-dir-refused"),
        ("manifest-invalid", _) => key!("doctor-manifest-invalid"),
        ("confined-namespaces", _) => key!("doctor-confined-namespaces"),
        ("confined-held", _) => key!("doctor-confined-held"),
        ("confined-not-held", _) => key!("doctor-confined-not-held"),
        ("confined-held-old-keeper", _) => key!("doctor-confined-held-old-keeper"),
        ("confined-held-no-step-keeper", _) => key!("doctor-confined-held-no-step-keeper"),
        ("hook-grant-kept", _) => key!("doctor-hook-grant-kept"),
        ("program-read-kept", Status::Ok) => key!("doctor-program-read-kept"),
        ("program-read-kept", _) => key!("doctor-program-read-kept-incomplete"),
        ("program-reads-unreadable", _) => key!("doctor-program-reads-unreadable"),
        ("confined-namespaces-off", _) => key!("doctor-confined-namespaces-off"),
        ("confined-namespaces-profile-moved", _) => {
            key!("doctor-confined-namespaces-profile-moved")
        }
        ("confined-namespaces-profile-writable", _) => {
            key!("doctor-confined-namespaces-profile-writable")
        }
        ("confined-namespaces-node-replaced", _) => {
            key!("doctor-confined-namespaces-node-replaced")
        }
        ("store-alias", _) => key!("doctor-store-alias"),
        ("hub-event-refused", _) => key!("doctor-hub-event-refused"),
        ("hub-record-unreadable", _) => key!("doctor-hub-record-unreadable"),
        ("hub-record-not-set-aside", _) => key!("doctor-hub-record-not-set-aside"),
        ("hub-record-kept-aside", _) => key!("doctor-hub-record-kept-aside"),
        ("activity-kept-aside", _) => key!("doctor-activity-kept-aside"),
        ("event-buffer-set-aside", _) => key!("doctor-event-buffer-set-aside"),
        ("sockets-pipes-ignored", _) => key!("doctor-sockets-pipes-ignored"),
        ("sockets-abstract", _) => key!("doctor-sockets-abstract"),
        ("sockets-none", _) => key!("doctor-sockets-none"),
        ("env-scrubbed", _) => key!("doctor-env-scrubbed"),
        ("env-passed", _) => key!("doctor-env-passed"),
        ("git-identity-missing", _) => key!("doctor-git-identity-missing"),
        ("github-key-readable", _) => key!("doctor-github-key-readable"),
        ("github-gh-read-off", _) => key!("doctor-github-gh-read-off"),
        ("github-gh-binding", _) => key!("doctor-github-gh-binding"),
        ("github-gh-binding-off", _) => key!("doctor-github-gh-binding-off"),
        ("github-gh-binding-no-gh", _) => key!("doctor-github-gh-binding-no-gh"),
        ("control-token-reachable", _) => key!("doctor-control-token-reachable"),
        ("protected-path-reachable", _) => key!("doctor-protected-path-reachable"),
        ("git", Status::Ok) => key!("doctor-git"),
        ("git", _) => match std::env::consts::OS {
            "windows" => key!("doctor-git-missing-windows"),
            "macos" => key!("doctor-git-missing-macos"),
            _ => key!("doctor-git-missing"),
        },
        ("trusted-alternates", Status::Ok) => key!("doctor-trusted-alternates"),
        ("trusted-alternates", _) => key!("doctor-trusted-alternates-unreadable"),
        ("data-dir", Status::Ok) => key!("doctor-data-dir"),
        ("data-dir", _) => key!("doctor-data-dir-unwritable"),
        ("node", Status::Ok) => key!("doctor-node"),
        ("node", _) => key!("doctor-node-not-running"),
        ("node-not-answering", _) => key!("doctor-node-not-answering"),
        ("manifests", _) => key!("doctor-manifests"),
        ("agent-installed", _) => key!("doctor-agent-installed"),
        ("agent-missing", _) => key!("doctor-agent-missing"),
        ("agent-outside-path", _) => key!("doctor-agent-outside-path"),
        ("agent-broken", _) => key!("doctor-agent-broken"),
        ("agent-unsafe", _) => key!("doctor-agent-unsafe"),
        ("registry-kinds", _) => key!("doctor-registry-kinds"),
        ("registry-off", _) => key!("doctor-registry-off"),
        ("registry-denied", _) => key!("doctor-registry-denied"),
        ("runner-folders-left", _) => key!("doctor-runner-folders-left"),
        ("agent-list-aside", _) => key!("doctor-agent-list-aside"),
        ("session-mismatch", _) => key!("doctor-session-mismatch"),
        ("board-rows-aside", _) => key!("doctor-board-rows-aside"),
        ("board-rows-aside-unreadable", _) => key!("doctor-board-rows-aside-unreadable"),
        ("board-rows-aside-near-full", _) => key!("doctor-board-rows-aside-near-full"),
        ("accounts-left", _) => key!("doctor-accounts-left"),
        ("board-team-aside", _) => key!("doctor-board-team-aside"),
        ("board-team-part-aside", _) => key!("doctor-board-team-part-aside"),
        ("board-team-aside-unreadable", _) => key!("doctor-board-team-aside-unreadable"),
        ("board-project-former-id", _) => key!("doctor-board-project-former-id"),
        ("manifest-older", _) => key!("doctor-manifest-older"),
        ("manifest-passed-over", _) => key!("doctor-manifest-passed-over"),
        ("policy-path-dropped", _) => key!("doctor-policy-path-dropped"),
        ("policy-path-missing", _) => key!("doctor-policy-path-missing"),
        ("policy-write-terminals", _) => key!("doctor-policy-write-terminals"),
        ("policy-restart", _) => key!("doctor-policy-restart"),
        ("policy-changed", _) => key!("doctor-policy-changed"),
        ("signed-commands", _) => key!("doctor-signed-commands"),
        ("signed-commands-team", _) => key!("doctor-signed-commands-team"),
        ("signed-commands-none", _) => key!("doctor-signed-commands-none"),
        ("signed-commands-unparseable", _) => key!("doctor-signed-commands-unparseable"),
        ("signed-commands-misspelled", _) => key!("doctor-signed-commands-misspelled"),
        ("typing-asks", _) => key!("doctor-typing-asks"),
        ("typing-team-asks", _) => key!("doctor-typing-team-asks"),
        ("typing-never-asks", _) => key!("doctor-typing-never-asks"),
        ("signed-detail", _) => key!("doctor-signed-detail"),
        ("signed-detail-optional", _) => key!("doctor-signed-detail-optional"),
        ("node-project-missing", _) => key!("doctor-node-project-missing"),
        ("worktrees-open", _) => key!("doctor-worktrees-open"),
        ("worktrees-unchecked", _) => key!("doctor-worktrees-unchecked"),
        ("standby-revoked", _) => key!("doctor-standby-revoked"),
        ("standby-schema", _) => key!("doctor-standby-schema"),
        ("standby-copy-broken", _) => key!("doctor-standby-copy-broken"),
        ("cert-node", Status::Ok) => key!("doctor-cert-node"),
        ("cert-node", Status::Warn) => key!("doctor-cert-node-soon"),
        ("cert-node", _) if c.detail == certs::UNUSABLE => key!("doctor-cert-node-unusable"),
        ("cert-node", _) => key!("doctor-cert-node-expired"),
        ("cert-renew-join-again", _) => key!("doctor-cert-renew-join-again"),
        ("cert-renew-superseded", _) => key!("doctor-cert-renew-superseded"),
        ("cert-renew-rejected", _) => key!("doctor-cert-renew-rejected"),
        ("cert-renew-clock", _) => key!("doctor-cert-renew-clock"),
        ("cert-renew-hub-old", _) => key!("doctor-cert-renew-hub-old"),
        ("cert-renew-pending", _) => key!("doctor-cert-renew-pending"),
        ("cert-hub", Status::Ok) => key!("doctor-cert-hub"),
        ("cert-hub", Status::Warn) => key!("doctor-cert-hub-soon"),
        ("cert-hub", _) if c.detail == certs::UNUSABLE => key!("doctor-cert-hub-unusable"),
        ("cert-hub", _) => key!("doctor-cert-hub-expired"),
        ("devices", _) => key!("doctor-devices"),
        ("devices-none", _) => key!("doctor-devices-none"),
        ("hub-record-untrusted", _) => key!("doctor-hub-record-untrusted"),
        ("hub-record-trust-file", _) => key!("doctor-hub-record-trust-file"),
        ("skip-permissions", _) => key!("doctor-skip-permissions"),
        ("mesh-tell-idle", _) => key!("doctor-mesh-tell-idle"),
        ("mesh-standby", _) => key!("doctor-mesh-standby"),
        ("mesh-standby-none", _) => key!("doctor-mesh-standby-none"),
        ("mesh-standby-off", _) => key!("doctor-mesh-standby-off"),
        ("mesh-standby-budget", _) => key!("doctor-mesh-standby-budget"),
        ("mesh-host-unreached", _) => key!("doctor-mesh-host-unreached"),
        ("mesh-host-restarted", _) => key!("doctor-mesh-host-restarted"),
        ("mesh-host-restarted-keeper", _) => key!("doctor-mesh-host-restarted-keeper"),
        ("mesh-stand", _) => key!("doctor-mesh-stand"),
        ("mesh-wake-terminal-off", _) => key!("doctor-mesh-wake-terminal-off"),
        ("mesh-wake-terminal-leader", _) => key!("doctor-mesh-wake-terminal-leader"),
        ("mesh-wake-terminal-any", _) => key!("doctor-mesh-wake-terminal-any"),
        ("message-tools-allowed", _) => key!("doctor-message-tools-allowed"),
        ("message-tools-ask", _) => key!("doctor-message-tools-ask"),
        ("mesh-wake-numbers", _) => key!("doctor-mesh-wake-numbers"),
        ("mesh-wake-number-ignored", _) => key!("doctor-mesh-wake-number-ignored"),
        ("mesh-peer-mail-on", _) => key!("doctor-mesh-peer-mail-on"),
        ("mesh-peer-mail-off", _) => key!("doctor-mesh-peer-mail-off"),
        ("mesh-wake-resume-off", _) => key!("doctor-mesh-wake-resume-off"),
        ("mesh-wake-resume-leader", _) => key!("doctor-mesh-wake-resume-leader"),
        ("mesh-wake-resume-any", _) => key!("doctor-mesh-wake-resume-any"),
        ("mesh-resume-last", _) => key!("doctor-mesh-resume-last"),
        ("mesh-resume-held", _) => key!("doctor-mesh-resume-held"),
        ("notice-left-in-box", _) => key!("doctor-notice-left-in-box"),
        ("notice-box-occupied", _) => key!("doctor-notice-box-occupied"),
        ("notice-box-narrow", _) => key!("doctor-notice-box-narrow"),
        ("policy-problems", _) => key!("doctor-policy-problems"),
        ("hub-policy-problems", _) => key!("doctor-hub-policy-problems"),
        ("policy-unreadable", _) => key!("doctor-policy-unreadable"),
        ("github-config-unreadable", _) => key!("doctor-github-config-unreadable"),
        ("github-config-invalid", _) => key!("doctor-github-config-invalid"),
        ("folder-open", _) => key!("doctor-folder-open"),
        ("ledger-unreadable", _) => key!("doctor-ledger-unreadable"),
        ("link-ca-invalid", _) => key!("doctor-link-ca-invalid"),
        ("remote-password-set", _) => key!("doctor-remote-password-set"),
        ("remote-password-missing", _) => key!("doctor-remote-password-missing"),
        ("remote-password-missing-tailnet", _) => {
            key!("doctor-remote-password-missing-tailnet")
        }
        ("remote-public-listen", _) => key!("doctor-remote-public-listen"),
        ("remote-funnel", _) => key!("doctor-remote-funnel"),
        ("remote-tailnet", _) => key!("doctor-remote-tailnet"),
        ("remote-tailnet-unreachable", _) => key!("doctor-remote-tailnet-unreachable"),
        ("remote-names-missing", _) => key!("doctor-remote-names-missing"),
        ("remote-proxy-on", _) => key!("doctor-remote-proxy-on"),
        ("remote-proxy-listen", _) => key!("doctor-remote-proxy-listen"),
        ("remote-proxy-damaged", _) => key!("doctor-remote-proxy-damaged"),
        ("firewall-allowed", _) => key!("doctor-firewall-allowed"),
        ("firewall-not-allowed", _) => key!("doctor-firewall-not-allowed"),
        ("firewall-blocked", _) => key!("doctor-firewall-blocked"),
        ("holder-refused", _) => key!("doctor-holder-refused"),
        ("holder-link-legacy", _) => key!("doctor-holder-link-legacy"),
        ("holder-no-tokens", _) => key!("doctor-holder-no-tokens"),
        ("agent-list", _) => key!("doctor-agent-list"),
        ("agent-list-expiring", _) => key!("doctor-agent-list-expiring"),
        ("agent-list-expired", _) => key!("doctor-agent-list-expired"),
        ("agent-list-refused", _) => key!("doctor-agent-list-refused"),
        ("agent-list-record", _) => key!("doctor-agent-list-record"),
        ("rules-list", _) => key!("doctor-rules-list"),
        ("rules-list-none", _) => key!("doctor-rules-list-none"),
        ("rules-list-expired", _) => key!("doctor-rules-list-expired"),
        ("rules-list-refused", _) => key!("doctor-rules-list-refused"),
        ("rules-list-record", _) => key!("doctor-rules-list-record"),
        ("rules-list-entry", _) => key!("doctor-rules-list-entry"),
        ("credential", _) => key!("doctor-credential"),
        ("credential-none", Status::Ok) => key!("doctor-credential-none-open"),
        ("credential-none", _) => key!("doctor-credential-none"),
        ("credential-unlisted", _) => key!("doctor-credential-unlisted"),
        ("credential-refused", _) => key!("doctor-credential-refused"),
        ("credential-malformed", _) => key!("doctor-credential-malformed"),
        ("credential-environment", _) => key!("doctor-credential-environment"),
        ("credential-one-pipe", _) => key!("doctor-credential-one-pipe"),
        ("manifest-parse", _) => key!("doctor-manifest-parse"),
        ("manifest-field", _) => key!("doctor-manifest-field"),
        ("manifest-engine", _) => key!("doctor-manifest-engine"),
        ("login-start", _) => key!("doctor-login-start"),
        ("login-start-none", _) => key!("doctor-login-start-none"),
        ("login-start-program", _) => key!("doctor-login-start-program"),
        ("login-start-partly", _) => key!("doctor-login-start-partly"),
        ("desktop-app", Status::Ok) => key!("doctor-desktop-app"),
        ("desktop-app-none", _) => key!("doctor-desktop-app-none"),
        ("desktop-app-missing", _) => key!("doctor-desktop-app-missing"),
        _ => return None,
    })
}

/// t-8085: the disk that holds the node's data folder, and the hub's folder when this machine has one, is nearly full or full. For
/// `agora doctor`, and `agora status` says the full one. Both say that the folder for temporary files is nearly full.
fn disk_checks_here(
    data: &std::path::Path,
    hub: &std::path::Path,
) -> Vec<agora_node::doctor::Check> {
    let mut folders = vec![data];
    if hub.exists() {
        folders.push(hub);
    }
    let mut checks = agora_node::doctor::disk_checks(
        &folders,
        agora_node::doctor::disk_space_of,
        storagecheck::is_full,
    );
    checks.extend(agora_node::doctor::temp_check(
        &std::env::temp_dir(),
        &folders,
        agora_node::doctor::disk_space_of,
        |f| agora_platform::free_space(f).ok(),
    ));
    checks
}

/// t-13471: the running local service, hub and keeper of agents, those that have few open files left. For `agora doctor`, and `agora
/// status` says the full ones.
fn open_files_checks_here(home: &std::path::Path) -> Vec<agora_node::doctor::Check> {
    let services: Vec<(&str, u32)> = [
        ("node", frontdoor::role_process(home, frontdoor::Role::Node)),
        ("hub", frontdoor::role_process(home, frontdoor::Role::Hub)),
    ]
    .into_iter()
    .filter_map(|(name, pid)| Some((name, pid?)))
    .chain(
        agora_node::holder_note::keeper_processes(home)
            .into_iter()
            .map(|pid| ("keeper", pid)),
    )
    .collect();
    agora_node::doctor::open_files_checks(&services, agora_platform::open_files_of)
}

fn doctor(say: &Say, o: &Opts) -> ExitCode {
    use agora_node::doctor::{healthy, run_reading, Inputs, Status};
    let h = home();
    let data = o.data.clone().unwrap_or_else(|| h.join("data"));
    let (mut checks, reading) = run_reading(&Inputs {
        data_dir: data.clone(),
        socket: socket_path(o),
        manifests_dir: o.manifests.clone().unwrap_or_else(|| h.join("manifests")),
        agora_home: agora_adapters::package::agora_home(),
    });
    checks.extend(disk_checks_here(&data, &hubcli::hub_dir(o)));
    if let Some(detail) = earlier_list(&data) {
        checks.push(agora_node::doctor::Check {
            id: "agent-list-aside",
            status: Status::Warn,
            detail,
            args: Vec::new(),
        });
    }
    checks.extend(open_files_checks_here(&h));
    // The folder agents' copies of the person's projects go in, as `agora wing run` takes it: open to other users is a note.
    checks.extend(agora_node::doctor::worktree_folder_checks(
        &o.worktrees.clone().unwrap_or_else(|| h.join("worktrees")),
    ));
    checks.extend(alternatescmd::doctor(o));
    // ADR-0151 decision 4: the AppArmor profile that gives confined agents namespaces names a program an update moved.
    checks.extend(confinementcmd::doctor());
    checks.extend(rootstepcmd::doctor());
    checks.extend(update::second_name_doctor());
    checks.extend(releasehost::doctor(o));
    // Certificates last 90 days and renew themselves (ADR-0085): the days left, and what a refused renewal needs.
    checks.extend(certs::checks_now(&hubcli::link_dir(), &hubcli::hub_dir(o)));
    // ADR-0067 rung 3: how the hub is reached from outside this machine, and whether the screen password protects it.
    checks.extend(remotecmd::checks(o));
    // ADR-0093 and ADR-0137: warn about the running holder's older link version.
    checks.extend(agora_node::doctor::holder_checks(&h, &reading));
    agora_node::doctor::say_keeper_first(&mut checks);
    // t-3228 follow-up: a project of this machine's node that it cannot open any more, so the node runs without it.
    if let Some(m) = frontdoor::load(&h) {
        checks.extend(agora_node::doctor::project_checks(&m.node_projects));
        // F519301: whether this machine's Agora comes back by itself after a restart of the computer.
        if agora_platform::services_available() {
            checks.extend(servicecmd::doctor_checks(servicecmd::at_login(&h, &m)));
            if let Ok(own) = agora_platform::own_program() {
                checks.extend(servicecmd::other_program_checks(
                    &servicecmd::registered_programs(),
                    &own,
                ));
            }
        }
    }
    // ADR-0048 Amendment F: the desktop app `agora --ui desktop` opens, found or not.
    checks.extend(frontdoor::desktop_app_checks(
        frontdoor::load(&h).is_some_and(|m| m.ui == frontdoor::Ui::Desktop),
    ));
    // ADR-0086 step 4: a standby copy kept after the hub said this machine was removed, refused for another schema, or not writable.
    if frontdoor::load(&h).is_some_and(|m| m.has("standby")) {
        checks.extend(standbyrun::doctor_checks(&standbyrun::standby_dir()));
    }
    // ADR-0019 Amendment C, C1 (t-5509): a hub policy file the hub does not understand turns its release check off.
    checks.extend(releasecheck::doctor_checks(&hubcli::hub_dir(o)));
    // ADR-0142 Amendment B: the signed agent list a release brought, and how long it lasts.
    checks.extend(agora_node::doctor::agent_list_checks(
        &h,
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |d| u64::try_from(d.as_millis()).unwrap_or(u64::MAX)),
    ));
    for c in &checks {
        // An id without an arm of its own is a bug (`every_doctor_id_of_the_node_has_its_own_sentence`); its fallback stays visible.
        let sentence = doctor_sentence(c).unwrap_or(key!("doctor-manifest-invalid"));
        let detail: Arg = match (c.id, c.detail.parse::<i64>()) {
            (
                "manifests"
                | "devices"
                | "policy-problems"
                | "hub-policy-problems"
                | "cert-node"
                | "cert-hub"
                | "holder-refused"
                | "agent-list"
                | "agent-list-expiring"
                | "rules-list"
                | "registry-kinds"
                | "registry-denied"
                | "runner-folders-left"
                | "board-rows-aside"
                | "board-rows-aside-near-full",
                Ok(n),
            ) => Arg::Num(n),
            _ => c.detail.as_str().into(),
        };
        let mut args = vec![("detail", detail)];
        args.extend(c.args.iter().map(|(k, v)| (*k, Arg::from(v.as_str()))));
        let text = say.text(sentence, &args);
        let status = say.text(
            match c.status {
                Status::Ok => key!("doctor-status-ok"),
                Status::Warn => key!("doctor-status-warn"),
                Status::Fail => key!("doctor-status-fail"),
            },
            &[],
        );
        say.out(
            key!("doctor-line"),
            &[("status", status.into()), ("text", text.into())],
        );
    }
    if healthy(&checks) {
        say.out(key!("doctor-summary-ok"), &[]);
        ExitCode::SUCCESS
    } else {
        say.err(key!("doctor-summary-problems"), &[]);
        ExitCode::from(1)
    }
}

/// How long a node's start tries again to read a link folder that is there but cannot be read (a volume still being mounted) before it
/// ends: longer than `agora_core::restart::RestartRule::default().refusal_ms`, so its supervisor takes the end for a crash and starts it
/// again later instead of giving up.
const LINK_UNREADABLE_RETRY: std::time::Duration = std::time::Duration::from_secs(15);

/// ADR-0104 O2: the longest `agora node` takes from a stop request (`SIGTERM`, `SIGINT`, `SIGHUP`; Unix) to its end. It stops cleanly
/// within it (the node's drain waits at most `agora_node::daemon::LOCK_WAIT` and `DRAIN_WAIT`, 3 s together, for the supervisor's lock
/// and the held adapters' readers, and `LOOP_WAIT`, 1 s, for the commands already running; the rest is local writes, and those come
/// first when the lock is busy), and ends anyway when it passes, whatever still runs. Under every wait for it: `agora down` waits 10 s for the
/// supervisor, which ends right after the node (`frontdoor::stop_role`, also used by `agora service remove`), and the systemd unit's
/// `TimeoutStopSec` is 25 s. Windows ends the node with `TerminateProcess`, which cannot be caught.
const NODE_STOP_DEADLINE: Duration = Duration::from_secs(5);
/// How long a node that stops waits for its hub link to close, after its state is written: a local hub takes milliseconds, a far one a
/// round trip or two, and one that answers nothing is not waited for.
const LINK_END_WAIT: Duration = Duration::from_secs(1);

/// The longest a stop watch sleeps before it looks for a caught stop request again; the request itself wakes it.
pub(crate) const STOP_LOOK: Duration = Duration::from_secs(5);

/// ADR-0104 O2: from now on a stop request does not end `agora node` at once once its node is up (`up` set): what this returns says
/// it arrived, so the node stops cleanly, and the process ends anyway [`NODE_STOP_DEADLINE`] after it. Before the node is up there is
/// nothing to keep, and a request ends the process at once, as a second request always does. `None` where stop requests are not
/// caught or the watch could not start (Windows: the session's end is the request): a request then ends the process at once, as before.
fn node_stop_watch(up: Arc<AtomicBool>, tx: std::sync::mpsc::Sender<()>) -> Option<()> {
    if !agora_platform::STOP_REQUESTS_CAUGHT {
        return None;
    }
    // The watch first: requests are caught only once something is there to act on them.
    std::thread::Builder::new()
        .name("agora-stop-watch".into())
        .spawn(move || loop {
            if agora_platform::wait_stop_request(STOP_LOOK) {
                if !up.load(Ordering::Acquire) {
                    agora_platform::end_as_stopped();
                }
                let _ = tx.send(());
                let deadline = std::time::Instant::now() + NODE_STOP_DEADLINE;
                std::thread::sleep(NODE_STOP_DEADLINE - Duration::from_millis(200));
                // Leave the writer the last 200 ms. A stuck disk can lose this line but must never delay the stop.
                agora_platform::log_deadline(format_args!(
                    "node: still stopping near the {} s deadline",
                    NODE_STOP_DEADLINE.as_secs()
                ));
                std::thread::sleep(deadline.saturating_duration_since(std::time::Instant::now()));
                agora_platform::end_as_stopped();
            }
        })
        .ok()?;
    agora_platform::catch_stop_requests_once().ok()?;
    Some(())
}

/// t-13471: room for many agents, before anything is opened or started. A system that refuses it leaves the limit as it was.
pub(crate) fn raise_open_files(who: &str) {
    if let Err(e) = agora_platform::raise_open_files() {
        // Operational log, not UI text. Never a panic (a closed stderr).
        agora_platform::log_line(format_args!(
            "{who}: the limit on open files stays as it was: {e}"
        ));
    }
}

fn node_run(say: &Say, o: &Opts) -> ExitCode {
    let log = service_log("node");
    // ADR-0160: the node's terminal starts go through `agora start-step` (this program's own image), never a fork of the node.
    agora_platform::start_terminals_through_step();
    raise_open_files("node");
    // A crash can leave folder permissions for a confined agent behind (Windows); nothing is running yet, so undo them.
    agora_platform::recover_sandbox_leftovers();
    if !matches!(o.resume.as_deref(), None | Some("auto" | "ask")) {
        say.bad_arguments();
        return ExitCode::from(2);
    }
    let h = home();
    private_home(&h);
    // ADR-0104 O2: a stop request from here on ends the node cleanly (its agents in the holder keep running), within the deadline, once
    // the node is up; before, at once.
    let up = Arc::new(AtomicBool::new(false));
    let (stop_tx, stop_rx) = std::sync::mpsc::channel();
    let watching = node_stop_watch(Arc::clone(&up), stop_tx.clone()).is_some();
    // t-13371: told of a log off, a shutdown or a restart before the agents are (Windows), so an agent Windows ends is not taken for
    // one that ended by itself.
    if let Err(e) = agora_platform::hear_session_end_first() {
        // Operational log, not UI text; the start goes on.
        agora_platform::log_line(format_args!(
            "node: not told of the session's end first: {e}"
        ));
    }
    // A machine enrolled with a hub reports under the id the hub's certificate names. A link folder another command held past every
    // working hold is not read (it may be half saved) and the node does not start with no link or half of one: it ends, and its
    // supervisor starts it again later (Codex review of F1031). A folder that cannot be read yet (a volume still being mounted) is tried
    // again for a while first: an end that soon after the start would be taken for a refusal, and the supervisor would not try again.
    let started = std::time::Instant::now();
    let link = loop {
        match hubcli::load_link(socket_path(o)) {
            Err(e)
                if e.kind() != std::io::ErrorKind::TimedOut
                    && started.elapsed() < LINK_UNREADABLE_RETRY =>
            {
                std::thread::sleep(std::time::Duration::from_secs(1));
            }
            r => break r,
        }
    };
    let link = match link {
        Ok(link) => link,
        Err(e) => {
            let dir = ("dir", hubcli::link_dir().display().to_string().into());
            if e.kind() == std::io::ErrorKind::TimedOut {
                say.err(key!("cli-link-busy"), &[dir]);
            } else {
                say.err(
                    key!("cli-link-unreadable"),
                    &[dir, ("reason", e.to_string().into())],
                );
            }
            return ExitCode::from(1);
        }
    };
    // ADR-0067 Amendment A3 (t-6760): a node on the machine the hub runs on (its folder is here) can turn Tailscale access on or off
    // for the owner's signed request, with the code `agora remote` runs; a node on any other machine installs nothing and offers nothing.
    if hubcli::hub_dir(o).join(hubcli::LISTEN_FILE).is_file()
        || hubcli::hub_dir(o).join("hub.db").is_file()
    {
        agora_node::remote_access::install(std::sync::Arc::new(remotecmd::WindowRunner {
            dir: hubcli::hub_dir(o),
        }));
        // ADR-0067 Amendment B (t-15510): the public name of a proxy, with the code and the lock of `agora remote proxy`.
        agora_node::remote_proxy::install(std::sync::Arc::new(remotecmd::ProxyRunner {
            dir: hubcli::hub_dir(o),
        }));
    }
    let cfg = NodeConfig {
        // `agora` passes `--resume auto` unless the owner said no (ADR-0062 item 4).
        resume_all: o.resume.as_deref() == Some("auto"),
        node_id: link
            .as_ref()
            .map_or_else(|| "local".to_string(), |(id, _)| id.clone()),
        socket: socket_path(o),
        data_dir: o.data.clone().unwrap_or_else(|| h.join("data")),
        worktree_root: o.worktrees.clone().unwrap_or_else(|| h.join("worktrees")),
        manifests_dir: o.manifests.clone().unwrap_or_else(|| h.join("manifests")),
        projects: o.projects.clone(),
        limits: NodeLimits {
            max_agents: o.max_agents,
        },
    };
    if let Some(parent) = cfg.socket.parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    agora_node::git::trusted_alternates::configure(&cfg.data_dir);
    // t-5157: once per start, the line `agora doctor` would give when the namespace profile names another program (each confined
    // start alone says only `userns_restricted`).
    if let Some(m) = confinementcmd::ProfileMoved::here() {
        agora_node::log_line!("{}", m.log_line());
        // ADR-0151 (t-10724): and each `NodeOnline` says so, with the command, for the machine's card.
        agora_node::agent_namespaces::configure_profile_moved(m.command());
    }
    // ADR-0151 Amendment A (t-6046): each `NodeOnline` says the step left as administrator after an update, from the note that update
    // left in this home, while the command installs over the program the namespaces profile names.
    agora_node::root_step::configure(agora_node::root_step::Source {
        note: agora_node::root_step::note_path(&h),
        named: confinementcmd::profile_program(),
    });
    // t-13685: on a standby machine the node says whether it could take the hub over, as `agora status` finds it.
    let (at, data) = (h.clone(), cfg.data_dir.clone());
    agora_node::standby_ready::configure(move || {
        standbyrun::ready_word(
            &at,
            &data,
            &at.join("standby"),
            agora_node::grants::now_ms(),
        )
    });
    // ADR-0210: before a pause a person is told whether this node starts by itself after a restart of the machine.
    agora_node::login_service::set_name(servicecmd::service_name(frontdoor::Role::Node));
    // ADR-0079: agents start through the terminal holder where there is one, so they outlive this node.
    let node = match Node::start_with_holder(&cfg, hold::setup_for_node(&h)) {
        Ok(n) => n,
        // Audit F2040: another node holds this data folder (or its control socket); nothing was read or written.
        Err(agora_node::daemon::NodeError::Io(e)) if e.kind() == std::io::ErrorKind::AddrInUse => {
            // `agora down` stops the service of this home, so it is named only when no other folder or socket was asked for.
            let here = if o.data.is_none() && o.socket.is_none() {
                "yes"
            } else {
                "no"
            };
            say.err(
                key!("cli-node-in-use"),
                &[
                    ("dir", cfg.data_dir.display().to_string().into()),
                    ("here", here.into()),
                ],
            );
            return ExitCode::from(1);
        }
        Err(e) => {
            // A write that failed because the data folder is full, read-only or closed says which folder and what to do.
            let code = storagecheck::say_if_unwritable(say, &cfg.data_dir);
            if code.is_none() {
                err_line(&e.to_string());
            }
            return ExitCode::from(code.unwrap_or(1));
        }
    };
    // ADR-0088: a preview never reaches this machine's hub, the hub this node dials, or the panel, wherever their folders are.
    {
        use agora_node::preview::PortSource;
        let link = hubcli::link_dir();
        node.previews.add_sources([
            PortSource::Listen(hubcli::hub_dir(o).join(hubcli::LISTEN_FILE)),
            PortSource::HubUrl(link.join("url")),
            PortSource::Port(link.join("panel-port")),
            PortSource::HubCa(hubcli::hub_dir(o).join("ca.pem")),
            PortSource::HubCa(link.join("ca.pem")),
            PortSource::HubIssuer(agora_hub::ca::HUB_CA_NAME.to_string()),
        ]);
        node.previews
            .add_sources(agora_node::preview::default_sources(&h));
    }
    // ADR-0104 O2: from here a stop request is a clean stop.
    up.store(true, Ordering::Release);
    // ADR-0019 Amendment A: up on this machine (its control socket bound, its ledger read): what a supervisor waits for after an
    // update, whether or not a hub is reached.
    let run_dir = h.join("run");
    let started_dir = run_dir.clone();
    let keepers = node.holder_hub();
    supervise::say_started(move || {
        agora_node::updates::write_started(
            &started_dir,
            env!("CARGO_PKG_VERSION"),
            std::process::id(),
        )?;
        // ADR-0079 Amendment B decision 3: the release stays, so a new keeper may start beside one from an earlier version.
        if let Some(keepers) = &keepers {
            keepers.allow_beside();
        }
        Ok(())
    });
    // ...and how the update the previous node handed over went (done, or put back by the supervisor).
    node.updates.report_previous();
    // Under a supervisor that restarts into an update (it names the program it runs), the node can put a release in place and hand
    // over: a clean stop, then the end with EXIT_UPDATE.
    let update_exit = Arc::new(AtomicBool::new(false));
    if let Some(program) = agora_node::updates::supervised_program() {
        // t-15525: the standby copy of this home goes on with this release too.
        standbymove::spawn(h.clone(), program.to_path_buf());
        let (tx, flag) = (stop_tx.clone(), Arc::clone(&update_exit));
        node.updates
            .set_apply(Arc::new(agora_node::updates::Swap::new(
                program.to_path_buf(),
                run_dir,
                cfg.data_dir.clone(),
                Box::new(move || {
                    flag.store(true, Ordering::Release);
                    let _ = tx.send(());
                }),
            )));
    }
    // An earlier run's link state is never read as this run's; a node without a hub has none.
    agora_node::link_state::LinkState::clear(&cfg.data_dir);
    for (path, reason) in &node.manifest_problems {
        err_line(&format!("{}: {reason}", path.display()));
    }
    // t-3228 follow-up: a project folder the node cannot open does not stop it; said here, with what to do.
    for path in &node.missing_projects {
        say.err(
            key!("cli-node-project-missing"),
            &[("path", path.display().to_string().into())],
        );
    }
    // ADR-0059: a policy line the node did not understand forbids starting agents that do not ask, until it is fixed.
    if node.policy_problem_locs.is_empty() && !node.policy_problems.is_empty() {
        // read_policy() sets `problems = ["unreadable"]` and returns before `policy_of()` when the file cannot be read.
        say.err(key!("cli-node-policy-unreadable"), &[]);
    } else {
        for (line_no, setting) in &node.policy_problem_locs {
            say_policy_problem(say, *line_no, setting.as_deref());
        }
    }
    // Events recorded under another name (before enrollment, as `local`) are never sent to the hub, which would refuse them: kept
    // on disk under a new name, and said here so nothing is lost silently.
    if let Some(s) = &node.events_set_aside {
        say.err(
            key!("cli-node-events-set-aside"),
            &[
                ("node_id", cfg.node_id.clone().into()),
                ("old_id", s.old_id.clone().into()),
                ("path", s.path.display().to_string().into()),
            ],
        );
    }
    if o.data.is_some() && link.is_some() {
        say.err(
            key!("cli-node-link-custom-data"),
            &[("dir", hubcli::link_dir().display().to_string().into())],
        );
    }
    say.out(
        key!("cli-node-listening"),
        &[("socket", cfg.socket.display().to_string().into())],
    );
    // K19: an OS shutdown that announces itself (Linux: logind) is heard before anything is signalled, and the node writes its state
    // first. The hold is shown under this program's name, with the reason in the person's words. Operational log, not UI text: where
    // there is no such notice, the stop request alone does it, as before.
    let who = std::env::current_exe()
        .ok()
        .and_then(|p| p.file_stem().map(|s| s.to_string_lossy().into_owned()))
        .unwrap_or_else(|| env!("CARGO_PKG_NAME").to_string());
    let why = say.text(key!("cli-node-shutdown-hold"), &[]);
    if let Err(e) = node.watch_os_shutdown(&who, &why) {
        if e.kind() != std::io::ErrorKind::Unsupported {
            agora_platform::log_line(format_args!(
                "node: no OS shutdown notice ({e}); a shutdown still stops the node cleanly"
            ));
        }
    }
    // Connect to the hub in the background when enrolled. Agents never depend on it: events wait in the buffer.
    let mut _renewal = None;
    let uplink = link.and_then(|(_, mut l)| {
        // ADR-0085: the certificate is renewed by the node itself when a third of its life is left, and the next connection uses the
        // new one. A failure here changes nothing for the agents or the connection that is up.
        let dir = hubcli::link_dir();
        let renewer = agora_node::link_renewal::Renewer::new(
            dir.clone(),
            || agora_hub::ca::new_device_request().ok(),
            move || {
                hubcli::hold_link(&dir).map(|held| Box::new(held) as Box<dyn std::any::Any + Send>)
            },
        );
        renewer.set_running_id(&cfg.node_id);
        l.certs = Some(renewer.clone());
        _renewal = agora_node::link_renewal::spawn(renewer).ok();
        // Messages for agents on other machines go through the hub connection (ADR-0031).
        let out = agora_node::uplink_client::MeshOut::new();
        node.mesh.set_remote(out.clone());
        let out_for_helpers = out.clone();
        l.mesh_out = Some(out);
        l.grants = Some(Arc::clone(&node.grants));
        l.mesh = Some(Arc::clone(&node.mesh));
        l.spawner = Some(Arc::clone(&node.spawner));
        node.spawner.set_link(out_for_helpers.clone());
        // ADR-0122: the shared items are asked for and fetched on the same connection.
        l.shared = Some(Arc::clone(&node.shared));
        // ADR-0160 Amendment A decision 7 (t-6584 step 8): whether this node keeps its confined agents, read at each dial.
        l.holder_confined = Some(Arc::clone(&node.holder_confined));
        // ADR-0019 Amendment A: an update's release comes over the same connection.
        node.updates.set_link(out_for_helpers.clone());
        node.shared.set_link(out_for_helpers);
        l.devices = Some(Arc::clone(&node.devices));
        l.state_dir = Some(cfg.data_dir.clone());
        // ADR-0086 step 3: where the hub of this machine's Agora answers `AGORA-FIND1` now, asked when its hub has been away a while.
        agora_node::hub_find::set_finder(Box::new(crate::joincmd::find_group_hubs));
        agora_node::uplink_client::spawn(Arc::clone(&node.events), l).ok()
    });
    // Run until the process is stopped; the socket file is replaced on next start. ADR-0104 O2: on a stop request the node stops cleanly
    // (it records what the held adapters said and it had not recorded, writes the conversation, the usage and the ledger, and lets the
    // held agents go; no agent is ended) and the process then ends as the request would have ended it.
    // Without a stop watch only an update ends it (the sender kept here keeps the wait open otherwise).
    let _ = stop_rx.recv();
    if update_exit.load(Ordering::Acquire) {
        // ADR-0019 Amendment A: the same clean stop (the held agents keep running), then the end its supervisor restarts at once;
        // within the stop deadline whatever happens.
        let _ = std::thread::Builder::new()
            .name("agora-update-deadline".into())
            .spawn(|| {
                std::thread::sleep(NODE_STOP_DEADLINE);
                std::process::exit(agora_node::updates::EXIT_UPDATE);
            });
        let _ =
            std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| node.stop_keeping_agents()));
        if let Some(u) = uplink {
            u.end(LINK_END_WAIT);
        }
        drop(log);
        std::process::exit(agora_node::updates::EXIT_UPDATE);
    }
    let _ = watching;
    // Whatever happens in the stop (a panic included), the process ends as the request would have ended it.
    let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| node.stop_keeping_agents()));
    // Last, once everything is written: the hub is told that this machine closed its link.
    if let Some(u) = uplink {
        u.end(LINK_END_WAIT);
    }
    drop(log);
    agora_platform::end_as_stopped()
}

/// How long a command waits for the node to answer at all before it is sent (F518977).
pub(crate) const NODE_ANSWER_WAIT: std::time::Duration = std::time::Duration::from_secs(15);

fn connect_starting<T>(
    path: &std::path::Path,
    wait: std::time::Duration,
    mut open: impl FnMut(std::time::Duration) -> std::io::Result<T>,
    waiting: impl FnOnce(),
) -> std::io::Result<T> {
    use std::io::ErrorKind;
    use std::time::{Duration, Instant};
    let began = Instant::now();
    let mut notice = Some(waiting);
    loop {
        // Only the connection is retried. The command itself is sent once, after this returns.
        let error = match open(NODE_ANSWER_WAIT.saturating_sub(began.elapsed())) {
            Err(e) if matches!(e.kind(), ErrorKind::NotFound | ErrorKind::ConnectionRefused) => e,
            other => return other,
        };
        if began.elapsed() >= wait || !node_runs_beside(path) {
            return Err(error);
        }
        if began.elapsed() >= Duration::from_millis(500) {
            if let Some(tell) = notice.take() {
                tell();
            }
        }
        std::thread::sleep(Duration::from_millis(100).min(wait.saturating_sub(began.elapsed())));
        if began.elapsed() >= wait {
            return Err(error);
        }
    }
}

fn connect(say: &Say, o: &Opts) -> Result<Client, ExitCode> {
    let path = socket_path(o);
    connect_starting(
        &path,
        std::time::Duration::from_secs(5),
        |left| Client::connect_within(&path, left),
        || say.err(key!("cli-node-starting"), &[]),
    )
    .map_err(|e| {
        say_unreachable(say, &path, &e);
        ExitCode::from(1)
    })
}

/// Why the node's control socket could not be opened: refused (another user, or a confined agent: the socket is owner-only and a
/// sandbox may not reach it, T16) is not the same as no node at all, and saying "no node is listening" for it hides a refusal. Nor is a
/// node that `runs` but takes no connection (its table of open files is full, it is just starting or stopping): the advice to start one
/// would bring a second node.
fn unreachable_key(e: &std::io::Error, runs: impl FnOnce() -> bool) -> &'static str {
    if e.kind() == std::io::ErrorKind::PermissionDenied {
        key!("cli-node-refused")
    } else if runs() {
        key!("cli-node-not-answering")
    } else {
        key!("cli-node-not-running")
    }
}

pub(crate) use agora_node::daemon::node_holds_data;

/// Whether a running node holds the data folder beside its socket (its `data.lock`). `false` when that cannot be told: a node with its
/// data folder or its socket elsewhere.
fn node_runs_beside(socket: &std::path::Path) -> bool {
    socket
        .parent()
        .is_some_and(|home| node_holds_data(&home.join("data")))
}

fn say_unreachable(say: &Say, path: &std::path::Path, e: &std::io::Error) {
    say.err(
        unreachable_key(e, || node_runs_beside(path)),
        &[("socket", path.display().to_string().into())],
    );
}

/// Send one command; print the error (and return failure) if the node refuses it.
fn call(say: &Say, c: &mut Client, cmd: Cmd) -> Result<v1::CommandOk, ExitCode> {
    call_with_cwd(say, c, cmd, None)
}

fn call_with_cwd(
    say: &Say,
    c: &mut Client,
    cmd: Cmd,
    cwd: Option<&str>,
) -> Result<v1::CommandOk, ExitCode> {
    match c.call(cmd) {
        Ok(Ok(ok)) => Ok(ok),
        // ADR-0082: no readable control token (a confined agent): say that, not "you are not signed in".
        Ok(Err(e)) if e.code == agora_protocol::ErrorCode::AuthUnauthenticated.as_str() => {
            say.err(key!("cli-node-needs-token"), &[]);
            Err(ExitCode::from(1))
        }
        Ok(Err(e)) => {
            // A bare missing name can be tried as a registered project. The caller still knows it was a folder.
            let folder = cwd.filter(|_| e.code == "project.not_found"
                || (e.code == "protocol.invalid_message"
                    && matches!(e.params.get("field").and_then(|v| v.value.as_ref()), Some(Value::Str(f)) if f == "directory.path")));
            if let Some(path) = folder {
                let message = say.text(
                    key!("cli-cwd-unavailable"),
                    &[("path", agora_node::device_trust::shown(path, 512).into())],
                );
                say.err(
                    key!("cli-error"),
                    &[
                        ("code", e.code.as_str().into()),
                        ("message", message.into()),
                    ],
                );
            } else {
                say.remote_error(&e);
            }
            Err(ExitCode::from(1))
        }
        Err(e) => {
            say_unanswered(say, &e);
            Err(ExitCode::from(1))
        }
    }
}

/// Why a command sent to the node got no answer. A node that closes the connection first (its table of open files is full, or it is
/// stopping) may or may not have carried the command out, so that is said, not the system's "Connection reset by peer" (t-13471).
fn say_unanswered(say: &Say, e: &std::io::Error) {
    use std::io::ErrorKind;
    match e.kind() {
        ErrorKind::ConnectionReset
        | ErrorKind::ConnectionAborted
        | ErrorKind::BrokenPipe
        | ErrorKind::UnexpectedEof => say.err(key!("cli-node-closed"), &[]),
        _ => {
            err_line(&e.to_string());
        }
    }
}

fn selected_path(o: &Opts) -> String {
    // A registered name is resolved on the node, even if the caller has a different same-named folder.
    if o.cwd.is_none() {
        if let Some(project) = &o.project {
            if !project.contains(['/', '\\']) {
                return project.clone();
            }
        }
    }
    let path = o
        .cwd
        .clone()
        .or_else(|| o.project.clone())
        .unwrap_or_else(|| {
            std::env::current_dir().map_or(String::new(), |p| p.to_string_lossy().into_owned())
        });
    std::fs::canonicalize(&path).map_or(path, |p| p.to_string_lossy().into_owned())
}
fn inspect_directory(
    say: &Say,
    c: &mut Client,
    o: &Opts,
    create: bool,
) -> Result<v1::DirectoryInfo, ExitCode> {
    match call_with_cwd(
        say,
        c,
        Cmd::DirectoryInspect(v1::DirectoryInspect {
            path: selected_path(o),
            create_project_id: create,
            authorization: None,
        }),
        o.cwd.as_deref(),
    )? {
        v1::CommandOk {
            result: Some(Ok_::DirectoryInfo(i)),
        } => Ok(i),
        _ => Err(ExitCode::from(1)),
    }
}
fn project_init(say: &Say, o: &Opts) -> ExitCode {
    let mut c = match connect(say, o) {
        Ok(c) => c,
        Err(e) => return e,
    };
    match inspect_directory(say, &mut c, o, true) {
        Ok(i) => {
            say.out(
                key!("cli-project-identity"),
                &[("id", i.project_id.into()), ("path", i.path.into())],
            );
            ExitCode::SUCCESS
        }
        Err(e) => e,
    }
}

fn agent_start(say: &Say, o: &Opts) -> ExitCode {
    let Some(kind) = o.positional.first() else {
        say.usage_error();
        return ExitCode::from(2);
    };
    if o.first_prompt
        .as_deref()
        .is_some_and(|t| t.trim().is_empty())
    {
        say.usage_error();
        return ExitCode::from(2);
    }
    // ADR-0066: `id=value` each; the node checks the id and the value against its manifest.
    let Some(settings) = o
        .settings
        .iter()
        .map(|s| {
            s.split_once('=').map(|(id, value)| v1::LaunchSetting {
                id: id.to_string(),
                value: value.to_string(),
            })
        })
        .collect::<Option<Vec<_>>>()
    else {
        say.bad_arguments();
        return ExitCode::from(2);
    };
    let mut c = match connect(say, o) {
        Ok(c) => c,
        Err(code) => return code,
    };
    let info = match inspect_directory(say, &mut c, o, false) {
        Ok(i) => i,
        Err(e) => return e,
    };
    let cmd = Cmd::AgentLaunch(v1::AgentLaunch {
        account_id: String::new(),
        resume_session_id: String::new(),
        kind: kind.clone(),
        path: info.path,
        project_id: info.project_id,
        separate_worktree: o.separate_worktree,
        accept_identity_change: o.accept_identity_change,
        authorization: None,
        // ADR-0059: an option named on this command line is chosen and, by being typed here, confirmed, as the window's confirmation
        // confirms it. The node still checks each against the kind's manifest and its own `skip_permissions` policy, and refuses
        // what either does not allow.
        launch_options: o.launch_options.clone(),
        confirmed_launch_options: o.launch_options.clone(),
        settings,
    });
    match call(say, &mut c, cmd) {
        Ok(v1::CommandOk {
            result: Some(Ok_::AgentLaunch(r)),
        }) => {
            say.out(
                key!("cli-agent-started"),
                &[
                    ("agent_id", r.agent_id.clone().into()),
                    ("worktree", r.path.into()),
                ],
            );
            let Some(text) = o.first_prompt.clone() else {
                return ExitCode::SUCCESS;
            };
            if first_prompt(say, &mut c, &r.agent_id, text) {
                say.out(
                    key!("cli-agent-prompted"),
                    &[("agent_id", r.agent_id.into())],
                );
            } else {
                // The agent runs, only its first instruction was not sent (the node's reason is said above): success, with one line
                // naming the running agent, so a script never starts a second one.
                say.err(
                    key!("cli-agent-prompt-not-sent"),
                    &[("agent_id", r.agent_id.into())],
                );
            }
            ExitCode::SUCCESS
        }
        Ok(_) => ExitCode::from(1),
        Err(code) => code,
    }
}

/// How long `agora agent start --prompt` tries to give a terminal agent its first instruction while the agent is still starting: as
/// long as the node waits for a helper's first prompt (ADR-0145).
const FIRST_PROMPT_WAIT: std::time::Duration = std::time::Duration::from_secs(120);

/// Sends a new agent its first instruction. A terminal agent whose input box is not showing yet refuses it (`agent.blocked`,
/// `reason = not_ready`: nothing typed, or only its first characters, which the node's next try goes on from), so it is sent again
/// every half second until it is taken or [`FIRST_PROMPT_WAIT`] passes.
/// `false`, with the node's reason said, when it was not sent.
fn first_prompt(say: &Say, c: &mut Client, agent_id: &str, text: String) -> bool {
    let until = std::time::Instant::now() + FIRST_PROMPT_WAIT;
    let mut said_waiting = false;
    loop {
        let sent = c.call(Cmd::AgentPrompt(v1::AgentPrompt {
            attachment_ids: Vec::new(),
            agent_id: agent_id.to_string(),
            text: text.clone(),
        }));
        let starting = matches!(&sent, Ok(Err(e))
            if e.code == agora_protocol::ErrorCode::AgentBlocked.as_str()
                && e.params.get("reason").and_then(|p| p.value.as_ref())
                    == Some(&v1::param_value::Value::Str("not_ready".into())));
        if starting && std::time::Instant::now() < until {
            // Once, so a script's reader knows why nothing happens for a while.
            if !said_waiting {
                said_waiting = true;
                say.err(
                    key!("cli-agent-prompt-waiting"),
                    &[("agent_id", agent_id.into())],
                );
            }
            std::thread::sleep(std::time::Duration::from_millis(500));
            continue;
        }
        return match sent {
            Ok(Ok(_)) => true,
            Ok(Err(e)) => {
                say.remote_error(&e);
                false
            }
            Err(e) => {
                say_unanswered(say, &e);
                false
            }
        };
    }
}

/// Ledger::open preserves an unreadable list as ledger.json.unreadable-TIME, with a suffix on collision.
/// Look at file names only. A copy the person has moved elsewhere no longer needs a warning.
fn earlier_list(data: &std::path::Path) -> Option<String> {
    use agora_node::ledger::{LEDGER_DIR, LEDGER_FILE};
    let dir = data.join(LEDGER_DIR);
    if !std::fs::symlink_metadata(&dir).ok()?.is_dir() {
        return None;
    }
    let prefix = format!("{LEDGER_FILE}.unreadable-");
    std::fs::read_dir(dir).ok()?.flatten().find_map(|entry| {
        let name = entry.file_name();
        let suffix = name.to_str()?.strip_prefix(&prefix)?;
        let mut parts = suffix.splitn(2, '-');
        parts.next()?.parse::<u64>().ok()?;
        if let Some(copy) = parts.next() {
            if !(2..=1000).contains(&copy.parse::<u32>().ok()?) {
                return None;
            }
        }
        if !entry.file_type().ok()?.is_file() {
            return None;
        }
        Some(entry.path().display().to_string())
    })
}

fn warn_about_earlier_list(say: &Say, data: &std::path::Path) {
    if let Some(path) = earlier_list(data) {
        say.err(key!("doctor-agent-list-aside"), &[("detail", path.into())]);
    }
}

/// `agora agent list`: one line per agent, columns separated by tabs (id, kind, state, running or stopped), and, after a node restart,
/// the agents it found interrupted (ADR-0107) with a fifth column; see [`agent_list_lines`].
fn agent_list(say: &Say, o: &Opts) -> ExitCode {
    let mut c = match connect(say, o) {
        Ok(c) => c,
        Err(code) => return code,
    };
    match call(say, &mut c, Cmd::AgentList(v1::AgentList::default())) {
        Ok(v1::CommandOk {
            result: Some(Ok_::AgentList(list)),
        }) => {
            let data = o.data.clone().unwrap_or_else(|| home().join("data"));
            let lines = agent_list_lines(&list);
            if lines.is_empty() {
                say.out(key!("cli-agent-list-empty"), &[]);
                warn_about_earlier_list(say, &data);
            }
            for line in lines {
                if !out_line(&line) {
                    break;
                }
            }
            // t-577: a run kept from before the node's policy confined its agents more says so, on the error stream, so the lines
            // above stay what scripts read. The node's session ledger has both levels.
            let entries = agora_node::ledger::read_entries(&data).unwrap_or_default();
            for note in restart_notes(&list, &entries) {
                match note {
                    RestartNote::Stricter { agent, now, next } => say.err(
                        key!("cli-agent-restart-confines-more"),
                        &[
                            ("agent", agent.into()),
                            ("now", now.into()),
                            ("next", next.into()),
                        ],
                    ),
                    RestartNote::Unknown { agent, next } => say.err(
                        key!("cli-agent-confinement-unknown"),
                        &[("agent", agent.into()), ("next", next.into())],
                    ),
                }
            }
            ExitCode::SUCCESS
        }
        Ok(_) => ExitCode::from(1),
        Err(code) => code,
    }
}

/// t-577: what `agora agent list` says about a running agent's confinement.
#[derive(Debug, PartialEq, Eq)]
enum RestartNote {
    /// It runs at `now`, and a restart would confine it at the stricter `next`.
    Stricter {
        agent: String,
        now: String,
        next: String,
    },
    /// The level it was launched with is not known (a run from before the node recorded it), and a launch now gets `next`.
    Unknown { agent: String, next: String },
}

/// The notes for the running agents in `list`, from the session ledger's `entries`: nothing for an agent whose next level is not
/// written yet, or not stricter than the one it runs at; an unknown launched level is said, not guessed, unless a launch now is `off`
/// (a restart could not confine it more).
fn restart_notes(
    list: &v1::AgentListResult,
    entries: &[agora_node::ledger::Entry],
) -> Vec<RestartNote> {
    let rank = |l: &str| match l {
        "off" => Some(0),
        "worktree" => Some(1),
        "worktree-offline" => Some(2),
        _ => None,
    };
    list.agents
        .iter()
        .filter(|a| a.running)
        .filter_map(|a| {
            let e = entries.iter().find(|e| e.agent_id == a.agent_id)?;
            let next = e.confinement_next.clone()?;
            match e.confinement.as_deref() {
                Some(now) if rank(&next)? > rank(now)? => Some(RestartNote::Stricter {
                    agent: a.agent_id.clone(),
                    now: now.to_string(),
                    next,
                }),
                Some(_) => None,
                None if next == "off" => None,
                None => Some(RestartNote::Unknown {
                    agent: a.agent_id.clone(),
                    next,
                }),
            }
        })
        .collect()
}

/// An agent state as the fixed token the command line prints (`agora agent list`, `agora agent wait`, `agora events --json`), for scripts.
fn state_word(s: i32) -> &'static str {
    v1::AgentState::try_from(s).map_or("unknown", |s| match s {
        v1::AgentState::Working => "working",
        v1::AgentState::Blocked => "blocked",
        v1::AgentState::Idle => "idle",
        v1::AgentState::Done => "done",
        v1::AgentState::Unspecified => "unknown",
    })
}

/// The lines of `agora agent list`, one list in id order (`agent-2` before `agent-10`) across the node's agents and the ones it found
/// interrupted. An agent's line is `id, kind, state, running|stopped`, as it always was. ADR-0107: an interrupted agent's line has its
/// last state, `interrupted` in the fourth column and what can be done in a fifth: `still-running` (its process outlived the node;
/// `agora agent stop` ends it, and Resume waits until then), `resume`, or `start-again` (no session to continue). Fixed tokens like
/// `running` and `stopped`, not prose, so scripts can read them.
fn agent_list_lines(list: &v1::AgentListResult) -> Vec<String> {
    let mut rows: Vec<(&str, String)> = list
        .agents
        .iter()
        .map(|a| {
            (
                a.agent_id.as_str(),
                format!(
                    "{}\t{}\t{}\t{}",
                    a.agent_id,
                    a.kind,
                    state_word(a.state),
                    if a.running { "running" } else { "stopped" }
                ),
            )
        })
        .chain(list.interrupted.iter().map(|i| {
            let next = if i.still_running {
                "still-running"
            } else if i.resumable {
                "resume"
            } else {
                "start-again"
            };
            (
                i.agent_id.as_str(),
                format!(
                    "{}\t{}\t{}\tinterrupted\t{next}",
                    i.agent_id,
                    i.kind,
                    state_word(i.last_state)
                ),
            )
        }))
        .collect();
    // Stable: rows with the same number keep the node's order.
    rows.sort_by_key(|(id, _)| {
        id.strip_prefix("agent-")
            .and_then(|n| n.parse::<u64>().ok())
            .unwrap_or(u64::MAX)
    });
    rows.into_iter().map(|(_, line)| line).collect()
}

/// One line of `agora agent kinds`: `KIND<TAB>NAME<TAB>installed|missing`, and a fourth column where there is more to say. The third
/// column keeps its two words: scripts read it (docs/manual/scripting.md).
fn kind_line(k: &v1::AgentKind) -> String {
    let mut line = format!(
        "{}\t{}\t{}",
        k.kind,
        k.display_name,
        if k.installed { "installed" } else { "missing" }
    );
    // ADR-0069 Amendment B: the fixed folder off the node's PATH that holds the program of a missing kind.
    if !k.found_outside.is_empty() {
        line.push('\t');
        line.push_str(&k.found_outside);
    } else if k.installed && agora_adapters::registry_convert::is_package_runner(&k.program) {
        // F519302: only the package runner (`npx`) is here; it downloads the agent at its first start.
        line.push_str("\tdownloads");
    }
    line
}

/// `agora agent kinds`: the agents this node can start, and whether each is installed.
fn agent_kinds(say: &Say, o: &Opts) -> ExitCode {
    let mut c = match connect(say, o) {
        Ok(c) => c,
        Err(code) => return code,
    };
    match call(say, &mut c, Cmd::AgentKinds(v1::AgentKinds {})) {
        Ok(v1::CommandOk {
            result: Some(Ok_::AgentKinds(list)),
        }) => {
            if list.kinds.is_empty() {
                say.out(key!("cli-agent-kinds-empty"), &[]);
            }
            for k in &list.kinds {
                if !out_line(&kind_line(k)) {
                    break;
                }
            }
            ExitCode::SUCCESS
        }
        Ok(_) => ExitCode::from(1),
        Err(code) => code,
    }
}

fn agent_stop(say: &Say, o: &Opts) -> ExitCode {
    let Some(id) = o.positional.first() else {
        say.usage_error();
        return ExitCode::from(2);
    };
    let mut c = match connect(say, o) {
        Ok(c) => c,
        Err(code) => return code,
    };
    match call(
        say,
        &mut c,
        Cmd::AgentStop(v1::AgentStop {
            agent_id: id.clone(),
            stop_helpers: false,
        }),
    ) {
        Ok(_) => {
            say.out(
                key!("cli-agent-stopped"),
                &[("agent_id", id.as_str().into())],
            );
            ExitCode::SUCCESS
        }
        Err(code) => code,
    }
}

/// `agora agent resume AGENT_ID [--again]` (#1137): brings back an agent `agora agent list` shows as interrupted, under the same id in
/// the same folder: with its own session (Resume, `resume` in the list), or with `--again` a new one (Start again, `start-again`). The
/// same `AgentResume` the window and the terminal client send (ADR-0060); unsigned, as `agora agent start` is, since the local socket is
/// this machine's own user (ADR-0082). The node answers why it cannot (`agent.not_interrupted`, `agent.session_missing`, ...).
fn agent_resume(say: &Say, o: &Opts) -> ExitCode {
    let Some(id) = o.positional.first() else {
        say.usage_error();
        return ExitCode::from(2);
    };
    let mut c = match connect(say, o) {
        Ok(c) => c,
        Err(code) => return code,
    };
    let cmd = Cmd::AgentResume(v1::AgentResume {
        agent_id: id.clone(),
        new_session: o.again,
        authorization: None,
    });
    match call(say, &mut c, cmd) {
        Ok(v1::CommandOk {
            result: Some(Ok_::AgentLaunch(r)),
        }) => {
            say.out(
                if o.again {
                    key!("cli-agent-started-again")
                } else {
                    key!("cli-agent-resumed")
                },
                &[("agent_id", r.agent_id.into()), ("worktree", r.path.into())],
            );
            ExitCode::SUCCESS
        }
        Ok(_) => ExitCode::from(1),
        Err(code) => code,
    }
}

fn terminal_attach(say: &Say, o: &Opts) -> ExitCode {
    let Some(agent) = o.positional.first() else {
        say.usage_error();
        return ExitCode::from(2);
    };
    let terminal_id = format!("t-{agent}");
    let mut c = match connect(say, o) {
        Ok(c) => c,
        Err(code) => return code,
    };
    let Ok(raw) = agora_platform::RawMode::enable() else {
        say.err(key!("cli-attach-needs-terminal"), &[]);
        return ExitCode::from(1);
    };
    // Match the node's terminal to ours, then follow it.
    if let Some((cols, rows)) = agora_platform::terminal_size() {
        let _ = c.call(Cmd::TerminalResize(v1::TerminalResize {
            terminal_id: terminal_id.clone(),
            cols: u32::from(cols),
            rows: u32::from(rows),
        }));
    }
    let subscribed = c.call_on(
        TERMINAL_STREAM,
        Cmd::TerminalSubscribe(v1::TerminalSubscribe {
            terminal_id: terminal_id.clone(),
            format: "terminal.raw".into(),
            history_lines: 0,
        }),
    );
    match subscribed {
        Ok(Ok(_)) => {}
        Ok(Err(mut e)) => {
            drop(raw);
            // F518972: the node names the terminal it was asked for; the person typed the agent's id.
            for v in e.params.values_mut() {
                if matches!(&v.value, Some(Value::Str(s)) if *s == terminal_id) {
                    v.value = Some(Value::Str(agent.clone()));
                }
            }
            say.remote_error(&e);
            return ExitCode::from(1);
        }
        Err(e) => {
            drop(raw);
            say_unanswered(say, &e);
            return ExitCode::from(1);
        }
    }

    let detach = Arc::new(AtomicBool::new(false));
    if let Ok(writer) = c.writer() {
        let (detach, terminal_id) = (Arc::clone(&detach), terminal_id.clone());
        // Detached thread: it ends with the process (a blocked stdin read cannot be interrupted).
        let _ = std::thread::Builder::new()
            .name("agora-attach-stdin".into())
            .spawn(move || {
                let mut buf = [0u8; 4096];
                let mut stdin = std::io::stdin().lock();
                while let Ok(n) = stdin.read(&mut buf) {
                    if n == 0 {
                        break;
                    }
                    let cut = buf[..n].iter().position(|b| *b == DETACH);
                    let data = buf[..cut.unwrap_or(n)].to_vec();
                    if !data.is_empty()
                        && writer
                            .send(Cmd::TerminalInput(v1::TerminalInput {
                                terminal_id: terminal_id.clone(),
                                data,
                            }))
                            .is_err()
                    {
                        break;
                    }
                    if cut.is_some() {
                        detach.store(true, Ordering::Release);
                        break;
                    }
                }
                detach.store(true, Ordering::Release);
            });
    }

    // Follow the window being resized: the loop wakes every 100 ms anyway, so compare the size then (no signal
    // handling, so it works the same wherever terminals do).
    let resizer = c.writer().ok();
    let mut last_size = agora_platform::terminal_size();
    let mut stdout = std::io::stdout();
    let _ = stdout.write_all(ATTACH_START).and_then(|()| stdout.flush());
    let mut keyboard = HostKeyboard::default();
    // t-5244 F2572, the rule of t-832 F2250: the program's control strings (the clipboard, OSC 52; the title; links; DCS, APC, PM,
    // SOS) never reach the person's terminal, whichever client attaches; text and CSI pass, so it still draws.
    let mut strings = agora_tui::passthrough::StringFilter::new();
    let mut shown = Vec::new();
    loop {
        let now = agora_platform::terminal_size();
        if now != last_size {
            last_size = now;
            if let (Some(w), Some((cols, rows))) = (&resizer, now) {
                let _ = w.send(Cmd::TerminalResize(v1::TerminalResize {
                    terminal_id: terminal_id.clone(),
                    cols: u32::from(cols),
                    rows: u32::from(rows),
                }));
            }
        }
        match c.read_frame(Some(Duration::from_millis(100))) {
            Ok(Some(f)) if f.stream_id == TERMINAL_STREAM => match f.kind {
                KIND_TERM_SNAPSHOT => {
                    shown.clear();
                    strings.feed(&repaint_for_host(&f.payload), &mut shown);
                    keyboard.feed(&shown);
                    let _ = stdout.write_all(&shown).and_then(|()| stdout.flush());
                }
                KIND_TERM_DATA => {
                    shown.clear();
                    strings.feed(&f.payload, &mut shown);
                    keyboard.feed(&shown);
                    let _ = stdout.write_all(&shown).and_then(|()| stdout.flush());
                }
                KIND_TERM_EXIT => break,
                // t-12083: the node let go of the terminal (it is stopping; the holder keeps the agent running), so nothing more comes.
                agora_protocol::frame::STREAM_CLOSE => break,
                _ => {}
            },
            Ok(Some(_)) => {}
            Ok(None) => {}
            // The node went away: nothing left to show.
            Err(_) => break,
        }
        if detach.load(Ordering::Acquire) {
            break;
        }
    }
    let _ = stdout
        .write_all(&keyboard.detach())
        .and_then(|()| stdout.write_all(DETACH_RESET))
        .and_then(|()| stdout.flush());
    drop(raw);
    out_line("");
    say.out(
        key!("cli-terminal-detached"),
        &[("agent_id", agent.as_str().into())],
    );
    ExitCode::SUCCESS
}

#[cfg(test)]
mod host_keyboard_tests {
    use super::HostKeyboard;

    fn pops(stream: &[u8], split: usize) -> String {
        let mut k = HostKeyboard::default();
        for c in stream.chunks(split) {
            k.feed(c);
        }
        String::from_utf8_lossy(&k.detach()).into_owned()
    }

    #[test]
    fn detach_pops_our_entry_and_what_the_agent_left_on_the_main_screen() {
        for split in [1, 3, 1 << 16] {
            for (stream, want, what) in [
                (&b""[..], "\x1b[<1u", "our entry"),
                (b"\x1b[>5u\x1b[>7u", "\x1b[<3u", "and two of the agent's"),
                (b"\x1b[>5u\x1b[>7u\x1b[<u", "\x1b[<2u", "one it popped"),
                // The agent popped ours and the terminal's below it: nothing of ours is left to pop.
                (b"\x1b[>5u\x1b[<9u", "", "past ours"),
                (
                    b"\x1b[>5u\x1b[<9u\x1b[>3u",
                    "\x1b[<1u",
                    "what it pushed after that",
                ),
                (b"\x1bc", "", "a full reset"),
                // On the alternate screen the stack is the screen's own and goes with it; detach leaves that screen first.
                (
                    b"\x1b[>1u\x1b[?1049h\x1b[>5u\x1b[>7u",
                    "\x1b[?1049l\x1b[<2u",
                    "alternate screen",
                ),
                (
                    b"\x1b[?1049h\x1b[>5u\x1b[?1049l\x1b[>3u",
                    "\x1b[<2u",
                    "back on the main screen",
                ),
                (
                    b"\x1b[?1;1049h\x1b[>5u",
                    "\x1b[?1049l\x1b[<1u",
                    "1049 in a list",
                ),
                // Other sequences ending in u or h change nothing: restore cursor, set flags, an ordinary mode.
                (b"\x1b[u\x1b[=5;1u\x1b[?2004h\x1b[>5u", "\x1b[<2u", "others"),
            ] {
                assert_eq!(pops(stream, split), want, "{what}, split {split}");
            }
        }
    }

    /// M7.10: the repaint can now set the agent's scroll region and origin mode on the user's own terminal; detaching gives the
    /// whole screen back and leaves the cursor where it was.
    #[test]
    fn detach_gives_the_whole_screen_back_and_keeps_the_cursor() {
        use agora_vt::{AlacrittyTerminal, Margins, Size, Terminal};
        let size = Size { cols: 20, rows: 10 };
        for agent in [
            &b"\x1b[3;7r\x1b[?6h\x1b[2;4H"[..],
            b"\x1b[3;7r\x1b[6;5H",
            b"\x1b[9;2H",
        ] {
            let mut user = AlacrittyTerminal::new(size);
            user.feed(agent);
            let cursor = user.cursor();
            user.feed(super::DETACH_RESET);
            assert_eq!(user.cursor().row, cursor.row);
            assert_eq!(user.cursor().col, cursor.col);
            assert_eq!(user.margins(), Some(Margins { top: 0, bottom: 9 }));
            user.feed(b"\x1b[10;1Hend\n");
            assert_eq!(
                user.line(8),
                "end",
                "a line feed at the bottom scrolls the whole screen"
            );
        }
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod unreachable_tests {
    use super::*;
    use std::io::{Error, ErrorKind};

    #[test]
    fn a_refused_control_socket_is_not_worded_as_a_stopped_node() {
        assert_eq!(
            unreachable_key(&Error::from(ErrorKind::PermissionDenied), || true),
            "cli-node-refused"
        );
        assert_eq!(
            unreachable_key(&Error::from(ErrorKind::NotFound), || false),
            "cli-node-not-running"
        );
        assert_eq!(
            unreachable_key(&Error::from(ErrorKind::ConnectionRefused), || false),
            "cli-node-not-running"
        );
        for kind in [ErrorKind::ConnectionRefused, ErrorKind::NotFound] {
            assert_eq!(
                unreachable_key(&Error::from(kind), || true),
                "cli-node-not-answering"
            );
        }
        for c in [Catalog::english(), Catalog::turkish()] {
            let t = c.render("cli-node-refused", &[("socket", "S".into())]);
            assert!(t.as_deref().is_some_and(|t| t.contains('S')), "{t:?}");
        }
    }

    /// A lock let go is free once no process another test forks meanwhile still holds the file it inherited.
    pub(crate) fn wait_for_free_data(data: &std::path::Path) {
        let until = std::time::Instant::now() + std::time::Duration::from_secs(20);
        while node_holds_data(data) {
            assert!(std::time::Instant::now() < until, "the lock stays held");
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
    }

    #[test]
    fn t19217_waits_for_a_starting_service_but_not_for_a_stopped_or_refusing_one() {
        use std::time::{Duration, Instant};
        let home = std::env::temp_dir().join(format!("ag-join-{}", std::process::id()));
        std::fs::create_dir(&home).unwrap();
        let data = home.join("data");
        let socket = home.join("node.sock");
        std::fs::create_dir_all(&data).unwrap();
        let lock =
            agora_platform::open_lock_private(&data.join(agora_node::daemon::HOME_LOCK_FILE))
                .unwrap();
        let wait = Duration::from_secs(3);
        // No service holds the folder. Looking once is enough.
        let mut tries = 0;
        let result = connect_starting(
            &socket,
            wait,
            |_| {
                tries += 1;
                agora_platform::local_connect(&socket)
            },
            || panic!("no service to wait for"),
        );
        assert!(result.is_err());
        assert_eq!(tries, 1);

        lock.try_lock().unwrap();
        let refused = connect_starting(
            &socket,
            wait,
            |_| Err::<(), _>(Error::from(ErrorKind::PermissionDenied)),
            || panic!("refusal is final"),
        );
        assert_eq!(refused.unwrap_err().kind(), ErrorKind::PermissionDenied);

        // The socket becomes available just after the first failed attempt, while the same service holds data.
        let mut listener = None;
        let mut waits = 0;
        let connected = connect_starting(
            &socket,
            wait,
            |_| {
                let result = agora_platform::local_connect(&socket);
                if listener.is_none() {
                    assert!(result.is_err());
                    listener = Some(agora_platform::local_listen(&socket).unwrap());
                }
                result
            },
            || waits += 1,
        );
        assert!(connected.is_ok());
        assert_eq!(waits, 0);
        drop(connected);
        drop(listener);

        // A service holding its folder but not opening its socket must not keep the command waiting forever.
        let limit = Duration::from_millis(750);
        let began = Instant::now();
        let mut notices = 0;
        let result = connect_starting(
            &socket,
            limit,
            |_| Err::<(), _>(Error::from(ErrorKind::ConnectionRefused)),
            || notices += 1,
        );
        assert_eq!(result.unwrap_err().kind(), ErrorKind::ConnectionRefused);
        assert_eq!(notices, 1);
        assert!(began.elapsed() >= limit);
        assert!(began.elapsed() < wait);

        drop(lock);
        let _ = std::fs::remove_dir_all(home);
    }

    /// The data folder's lock tells a running node from none; looking makes no file and leaves the lock free.
    #[test]
    fn a_running_node_is_known_by_the_lock_on_its_data_folder() {
        let home = std::env::temp_dir().join(format!("agora-runs-beside-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&home);
        let (socket, data) = (home.join("node.sock"), home.join("data"));
        std::fs::create_dir_all(&data).unwrap();
        let at = data.join(agora_node::daemon::HOME_LOCK_FILE);
        assert!(!node_runs_beside(&socket));
        assert!(!at.exists(), "looking made the file");
        let lock = agora_platform::open_lock_private(&at).unwrap();
        assert!(!node_runs_beside(&socket), "a stopped node's file");
        lock.try_lock().unwrap();
        assert!(node_runs_beside(&socket));
        drop(lock);
        wait_for_free_data(&data);
        // A command that needs a stopped node's folder outlasts a look, and still refuses a running node.
        let look = std::fs::File::open(&at).unwrap();
        look.try_lock_shared().unwrap();
        let ends = std::thread::spawn(move || {
            std::thread::sleep(std::time::Duration::from_millis(30));
            drop(look);
        });
        let command = agora_platform::open_lock_private(&at).unwrap();
        agora_node::daemon::try_lock_data(&command).unwrap();
        ends.join().unwrap();
        let second = agora_platform::open_lock_private(&at).unwrap();
        assert!(matches!(
            agora_node::daemon::try_lock_data(&second),
            Err(std::fs::TryLockError::WouldBlock)
        ));
        drop((command, second));
        wait_for_free_data(&data);
        std::fs::remove_dir_all(&home).unwrap();
    }

    /// The doctor's audit (2026-12-17): every doctor line that asks for a restart of the local service names the command a person
    /// runs (`agora down`, then `agora`, or its login service), not `agora node run`, which starts a second, unsupervised one beside a
    /// running service; and the Turkish lines say "yerel hizmet", not the internal "node".
    #[test]
    fn a_kind_that_is_downloaded_at_its_first_start_says_so_beside_installed() {
        let line = |installed, program: &str, outside: &str| {
            kind_line(&v1::AgentKind {
                kind: "k".into(),
                display_name: "K".into(),
                installed,
                program: program.into(),
                found_outside: outside.into(),
                ..Default::default()
            })
        };
        assert_eq!(line(true, "claude", ""), "k\tK\tinstalled");
        for runner in ["npx", "npx.cmd", "uvx"] {
            assert_eq!(line(true, runner, ""), "k\tK\tinstalled\tdownloads");
        }
        assert_eq!(line(false, "npx", ""), "k\tK\tmissing");
        assert_eq!(
            line(false, "goose", "~/.local/bin"),
            "k\tK\tmissing\t~/.local/bin"
        );
    }

    #[test]
    fn doctor_restart_advice_names_the_front_door() {
        for key in [
            "doctor-policy-restart",
            "doctor-policy-changed",
            "doctor-policy-unreadable",
            "doctor-confined-namespaces-node-replaced",
        ] {
            for c in [Catalog::english(), Catalog::turkish()] {
                let t = c.render(key, &[("detail", "D".into())]).unwrap_or_default();
                assert!(
                    t.contains("agora down") && !t.contains("agora node run"),
                    "{key}: {t}"
                );
                assert!(!t.to_lowercase().contains("node"), "{key}: {t}");
            }
        }
    }

    /// The doctor's audit (2026-12-17, blackview): a keeper older than the installed Agora is found after the update, so its line
    /// says what to do now, not "before updating".
    #[test]
    fn doctor_keeper_line_says_what_to_do_now() {
        let args = [("pid", "42".into()), ("detail", "3".into())];
        for c in [Catalog::english(), Catalog::turkish()] {
            let keeper = c
                .render("doctor-holder-link-legacy", &args)
                .unwrap_or_default();
            assert!(keeper.contains("agora down --agents"), "{keeper}");
            for stale in ["Before updating", "Güncellemeden önce"] {
                assert!(!keeper.contains(stale), "{keeper}");
            }
        }
    }

    /// Codex re-review of F1031: a node that ends because its link folder cannot be read yet (a volume still being mounted) must not
    /// end so soon that its supervisor takes it for a refusal and stops trying.
    #[test]
    fn a_node_waits_for_an_unreadable_link_folder_longer_than_a_refusal() {
        let refusal = agora_core::restart::RestartRule::default().refusal_ms;
        assert!(LINK_UNREADABLE_RETRY.as_millis() > u128::from(refusal));
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod remote_error_tests {
    use super::*;
    use agora_protocol::{Error, ErrorCode};

    #[test]
    fn cli_guidance_for_an_unknown_launch_setting_keeps_the_name() {
        let error = Error::new(ErrorCode::AgentSettingUnknown)
            .with("kind", "example")
            .with("setting", "style")
            .to_info();
        for catalog in [Catalog::english(), Catalog::turkish()] {
            let text = Say(catalog).remote_error_text(&error);
            assert!(
                text.contains("agent.setting_unknown") && text.contains("style"),
                "{text}"
            );
            assert!(text.contains("--setting"), "{text}");
        }
    }

    #[test]
    fn cli_guidance_after_a_missing_name_keeps_the_error_and_its_code() {
        for catalog in [Catalog::english(), Catalog::turkish()] {
            let say = Say(catalog);
            for (code, key, name, hint) in [
                (
                    ErrorCode::AgentNotFound,
                    "agent_id",
                    "agent-3",
                    "agora agent list",
                ),
                (ErrorCode::ProjectNotFound, "project_id", "notes", "--cwd"),
            ] {
                let error = Error::new(code).with(key, name).to_info();
                let text = say.remote_error_text(&error);
                let (first, next) = text.split_once('\n').unwrap();
                assert!(
                    first.contains(&error.code) && first.contains(name),
                    "{text}"
                );
                assert!(next.contains(hint), "{text}");
            }
            let remote = Error::new(ErrorCode::AgentNotFound)
                .with("agent_id", "mac/agent-3")
                .to_info();
            let text = say.remote_error_text(&remote);
            assert!(
                text.contains("mac/agent-3") && !text.contains("agora agent list"),
                "{text}"
            );
        }
    }

    #[test]
    fn cli_guidance_for_git_and_pairing_names_the_next_command() {
        let git = doctor_sentence(&agora_node::doctor::Check {
            id: "git",
            status: agora_node::doctor::Status::Warn,
            detail: String::new(),
            args: Vec::new(),
        })
        .unwrap();
        for catalog in [Catalog::english(), Catalog::turkish()] {
            let say = Say(catalog);
            let line = say.text(git, &[]);
            assert!(line.contains("git --version"));
            assert_eq!(
                line.contains("xcode-select --install"),
                std::env::consts::OS == "macos"
            );
            assert_eq!(
                line.contains("Git for Windows"),
                std::env::consts::OS == "windows"
            );
            let shared = say.text(key!("pair-expired"), &[]);
            assert!(!shared.contains("agora join") && !shared.contains("agora pair open"));
            let expired = say.text(key!("join-pair-expired"), &[]);
            assert!(expired.contains("agora join") && expired.contains("agora pair open"));
            let away = say.text(
                key!("join-unreachable"),
                &[("reason", "offline".into()), ("address", "office".into())],
            );
            assert!(away.contains("office") && away.contains("agora status"));
        }
    }

    #[test]
    fn a_changed_project_identity_says_what_to_do_instead_of_reading_like_a_protocol_bug() {
        let e = Error::new(ErrorCode::ProtocolInvalidMessage)
            .with("field", "directory.identity_changed")
            .to_info();
        let en = Say(Catalog::english()).remote_error_text(&e);
        assert!(en.starts_with("Error protocol.invalid_message: "), "{en}");
        assert!(en.contains("--accept-project-id-change"), "{en}");
        assert!(!en.contains("not valid"), "{en}");
        let tr = Say(Catalog::turkish()).remote_error_text(&e);
        assert!(tr.contains("--accept-project-id-change"), "{tr}");
        assert!(tr.contains("proje kimliği"), "{tr}");
        // A plain folder that is a Git checkout now says so.
        let e = Error::new(ErrorCode::ProtocolInvalidMessage)
            .with("field", "directory.identity_changed")
            .with("reason", "now_checkout")
            .to_info();
        for (say, word) in [
            (Catalog::english(), "Git checkout now"),
            (Catalog::turkish(), "artık bir Git"),
        ] {
            let line = Say(say).remote_error_text(&e);
            assert!(
                line.contains(word) && line.contains("--accept-project-id-change"),
                "{line}"
            );
        }
        // A field without a sentence of its own keeps the generic one.
        let other = Error::new(ErrorCode::ProtocolInvalidMessage)
            .with("field", "directory.project_id")
            .to_info();
        let en = Say(Catalog::english()).remote_error_text(&other);
        assert!(en.contains("field: directory.project_id"), "{en}");
    }

    #[test]
    fn separate_worktree_refusals_name_the_next_step() {
        for (reason, command) in [
            ("git_missing", "git --version"),
            ("no_checkout", "git init"),
            ("no_commit", "git commit"),
        ] {
            let error = Error::new(ErrorCode::ProtocolInvalidMessage)
                .with("field", "directory.git_root")
                .with("reason", reason)
                .to_info();
            for say in [Say(Catalog::english()), Say(Catalog::turkish())] {
                let line = say.remote_error_text(&error);
                assert!(
                    line.contains(command) && !line.contains("directory.git_root"),
                    "{line}"
                );
            }
        }
    }

    #[test]
    fn an_error_whose_last_parameter_is_empty_or_padded_ends_at_its_text() {
        // `adapter-agent_exited` ends in the agent's last output, which can be empty or end in a line break.
        for (tail, end) in [("", "output:"), ("boom\n", "output: boom")] {
            let e = Error::new(ErrorCode::AdapterAgentExited)
                .with("stage", "turn")
                .with("exit_code", "1")
                .with("stderr_tail", tail)
                .to_info();
            let en = Say(Catalog::english()).remote_error_text(&e);
            assert!(en.ends_with(end), "{en:?}");
        }
    }
}

#[cfg(test)]
mod source_add_route_tests {
    #![allow(clippy::unwrap_used)]
    use super::*;

    #[test]
    fn github_post_commit_routes_with_the_nodes_data_folder() {
        let data = std::env::temp_dir().join(format!("agora-hook-cli-{}", std::process::id()));
        std::fs::create_dir(&data).unwrap();
        let args = [
            "node".to_string(),
            "github".into(),
            "post-commit".into(),
            "--data".into(),
            data.to_string_lossy().into_owned(),
        ];
        let (words, opts) = split(&args).unwrap();
        assert_eq!(opts.positional, ["post-commit"]);
        assert_eq!(opts.data.as_ref(), Some(&data));
        let invoke = || route(&words, &opts).unwrap()(&Say(Catalog::english()), &opts);
        assert_eq!(invoke(), ExitCode::from(1));
        std::fs::write(data.join("github.toml"), "local_post_commit = true\n").unwrap();
        assert_eq!(invoke(), ExitCode::SUCCESS);
        assert!(data.join("git-post-commit-wake").is_file());
        std::fs::remove_dir_all(&data).unwrap();
    }

    /// t-621 (gmktec): `agora agent source add FILE` routes as `main` routes it, through `split`; a two-word route that missed it
    /// printed the usage page.
    #[test]
    fn agent_source_add_is_routed_through_split() {
        let args: Vec<String> = ["agent", "source", "add", "list.json"]
            .iter()
            .map(|s| s.to_string())
            .collect();
        let (words, opts) = split(&args).unwrap();
        assert!(route(&words, &opts).is_some());
        assert_eq!(
            opts.positional,
            vec!["add".to_string(), "list.json".to_string()]
        );
        let other: Vec<String> = ["agent", "source", "remove", "x"]
            .iter()
            .map(|s| s.to_string())
            .collect();
        let (words, opts) = split(&other).unwrap();
        assert!(route(&words, &opts).is_none());
        // `agora node github forget ACTION` takes the same shape.
        let forget: Vec<String> = ["node", "github", "forget", "00"]
            .iter()
            .map(|s| s.to_string())
            .collect();
        let (words, opts) = split(&forget).unwrap();
        assert!(route(&words, &opts).is_some());
    }
}

#[cfg(test)]
mod agent_list_tests {
    use super::*;

    fn summary(id: &str, state: v1::AgentState, running: bool) -> v1::AgentSummary {
        v1::AgentSummary {
            agent_id: id.into(),
            kind: "shell".into(),
            state: state as i32,
            worktree_id: "/w".into(),
            terminal_id: String::new(),
            running,
            restarts: 0,
        }
    }

    fn interrupted(id: &str, resumable: bool, still_running: bool) -> v1::AgentInterrupted {
        v1::AgentInterrupted {
            agent_id: id.into(),
            kind: "claude-code".into(),
            project_id: "p".into(),
            folder: "/w".into(),
            parent_agent_id: String::new(),
            resumable,
            started_at_ms: 1,
            interrupted_at_ms: 2,
            last_state: v1::AgentState::Working as i32,
            still_running,
            parent_node_id: String::new(),
            parent_node_agent_id: String::new(),
            not_brought_back: String::new(),
            not_brought_back_code: String::new(),
            kept: 0,
        }
    }

    #[test]
    fn interrupted_agents_get_a_fifth_column_and_one_id_order_across_both_lists() {
        let list = v1::AgentListResult {
            agents: vec![
                summary("agent-2", v1::AgentState::Done, false),
                summary("agent-10", v1::AgentState::Idle, true),
            ],
            interrupted: vec![
                interrupted("agent-3", true, false),
                interrupted("agent-4", false, false),
                // A survivor can be resumable too: Resume waits until it is stopped, so it says still-running.
                interrupted("agent-11", true, true),
            ],
        };
        assert_eq!(
            agent_list_lines(&list),
            [
                "agent-2\tshell\tdone\tstopped",
                "agent-3\tclaude-code\tworking\tinterrupted\tresume",
                "agent-4\tclaude-code\tworking\tinterrupted\tstart-again",
                "agent-10\tshell\tidle\trunning",
                "agent-11\tclaude-code\tworking\tinterrupted\tstill-running",
            ]
        );
    }

    /// t-577: a running agent kept from before the policy confined it more is named with both levels; one whose launch level is not known
    /// says so, unless a launch now is `off`; nothing for one at the level a restart would give, for a stopped one, or without a ledger entry.
    #[test]
    fn a_run_that_a_restart_would_confine_more_is_named_and_an_unknown_one_is_not_guessed() {
        let entry = |id: &str, now: Option<&str>, next: Option<&str>| agora_node::ledger::Entry {
            agent_id: id.into(),
            kind: "shell".into(),
            confinement: now.map(str::to_string),
            confinement_next: next.map(str::to_string),
            ..Default::default()
        };
        let list = v1::AgentListResult {
            agents: vec![
                summary("agent-1", v1::AgentState::Idle, true),
                summary("agent-2", v1::AgentState::Idle, true),
                summary("agent-3", v1::AgentState::Idle, true),
                summary("agent-4", v1::AgentState::Idle, true),
                summary("agent-5", v1::AgentState::Idle, false),
                summary("agent-6", v1::AgentState::Idle, true),
                summary("agent-7", v1::AgentState::Idle, true),
            ],
            interrupted: Vec::new(),
        };
        let entries = vec![
            entry("agent-1", Some("off"), Some("worktree")),
            entry("agent-2", Some("worktree"), Some("worktree")),
            entry("agent-3", None, Some("worktree-offline")),
            entry("agent-4", None, Some("off")),
            entry("agent-5", Some("off"), Some("worktree")),
            entry("agent-6", Some("worktree-offline"), Some("worktree")),
        ];
        assert_eq!(
            restart_notes(&list, &entries),
            [
                RestartNote::Stricter {
                    agent: "agent-1".into(),
                    now: "off".into(),
                    next: "worktree".into()
                },
                RestartNote::Unknown {
                    agent: "agent-3".into(),
                    next: "worktree-offline".into()
                },
            ]
        );
    }

    /// An old node sends no interrupted agents: the lines are exactly the ones `agora agent list` printed before ADR-0107.
    #[test]
    fn without_interrupted_agents_the_lines_are_unchanged() {
        let list = v1::AgentListResult {
            agents: vec![
                summary("agent-1", v1::AgentState::Working, true),
                summary("agent-2", v1::AgentState::Unspecified, false),
            ],
            interrupted: Vec::new(),
        };
        assert_eq!(
            agent_list_lines(&list),
            [
                "agent-1\tshell\tworking\trunning",
                "agent-2\tshell\tunknown\tstopped"
            ]
        );
        assert!(agent_list_lines(&v1::AgentListResult::default()).is_empty());
    }

    /// Only interrupted agents: listed, and the "no agents" sentence is not said (the caller says it for no lines at all).
    #[test]
    fn a_node_with_only_interrupted_agents_has_lines() {
        let list = v1::AgentListResult {
            agents: Vec::new(),
            interrupted: vec![interrupted("agent-1", true, false)],
        };
        assert_eq!(
            agent_list_lines(&list),
            ["agent-1\tclaude-code\tworking\tinterrupted\tresume"]
        );
    }

    #[test]
    fn f502_parse_uint_rejects_plus() {
        let s = |v: &str| v.to_string();
        assert!(parse(&[s("--port"), s("+8443")]).is_none());
        assert!(parse(&[s("--max-agents"), s("+5")]).is_none());
        assert!(parse(&[s("--preview-ports"), s("+1000-1005")]).is_none());
        assert!(parse(&[s("--timeout"), s("+10")]).is_none());
        assert_eq!(
            parse(&[s("--port"), s("8443")]).and_then(|o| o.port),
            Some(8443)
        );
    }
}

/// Every check the node's doctor can make (`check("<id>", …)` in `agora_node::doctor`) has a sentence of its own: an id without an arm
/// fell back to the sentence of an invalid manifest (found with K19's `shutdown-notice-missing`).
#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod doctor_sentence_tests {
    use super::*;
    use agora_node::doctor::{Check, Status};

    /// The literal ids `check(` is called with in `source`, in order of first appearance.
    fn check_ids(source: &str) -> Vec<String> {
        let mut ids = Vec::new();
        for (at, _) in source.match_indices("check(") {
            // Only the function itself, not `shm_check(`, `store_alias_check(` or `.check(`.
            let before = source[..at].chars().next_back();
            if before.is_some_and(|c| c.is_alphanumeric() || c == '_' || c == '.') {
                continue;
            }
            let rest = source[at + "check(".len()..].trim_start();
            let Some(rest) = rest.strip_prefix('"') else {
                continue;
            };
            let Some(end) = rest.find('"') else { continue };
            let id = &rest[..end];
            if !id.is_empty()
                && id
                    .chars()
                    .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-')
                && !ids.iter().any(|known| known == id)
            {
                ids.push(id.to_string());
            }
        }
        ids
    }

    /// A machine where agents are not confined has nothing to fix when no credential is stored: the line is `[ok]`, so it must not
    /// open like a failure ("No credential found"); where agents are confined it is a warning and keeps the warning's words.
    #[test]
    fn no_stored_credential_reads_as_fine_where_agents_are_not_confined() {
        let sentence = |status| {
            doctor_sentence(&Check {
                id: "credential-none",
                status,
                detail: String::new(),
                args: Vec::new(),
            })
            .unwrap()
        };
        let (ok, warn) = (sentence(Status::Ok), sentence(Status::Warn));
        assert_ne!(ok, warn);
        for (lang, key, bad) in [
            ("en", ok, "No credential found"),
            ("tr", ok, "kimlik bilgisi bulunamadı"),
        ] {
            let all = match lang {
                "en" => include_str!("../../../locales/en/cli.ftl"),
                _ => include_str!("../../../locales/tr/cli.ftl"),
            };
            let line = all
                .lines()
                .find(|l| l.starts_with(&format!("{key} =")))
                .unwrap();
            assert!(!line.contains(bad), "{lang}: {line}");
        }
        let en = include_str!("../../../locales/en/cli.ftl");
        assert!(en
            .lines()
            .any(|l| l.starts_with(&format!("{warn} =")) && l.contains("No credential found")));
    }

    #[test]
    fn every_doctor_id_of_the_node_has_its_own_sentence() {
        let ids = check_ids(include_str!("../../agora-node/src/doctor.rs"));
        assert!(ids.len() > 30, "{ids:?}");
        assert!(
            ids.iter().any(|id| id == "shutdown-notice-missing"),
            "{ids:?}"
        );
        let missing: Vec<&String> = ids
            .iter()
            .filter(|id| {
                [Status::Ok, Status::Warn, Status::Fail]
                    .iter()
                    .all(|&status| {
                        doctor_sentence(&Check {
                            id: Box::leak(id.to_string().into_boxed_str()),
                            status,
                            detail: String::new(),
                            args: Vec::new(),
                        })
                        .is_none()
                    })
            })
            .collect();
        assert!(
            missing.is_empty(),
            "doctor ids without a sentence: {missing:?}"
        );
    }
}

/// The usage page lists every command and flag the parser knows, so it cannot lag them again: this reads the sources of [`route`] and
/// [`parse`] (the command table and the flag table are code, not data) and fails on a command or a flag the page does not name.
#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod usage_page_tests {
    use agora_i18n::Catalog;
    use std::collections::BTreeSet;

    /// What people do not type: started by Agora itself, or a switch only Agora's own processes pass.
    const NOT_FOR_PEOPLE_COMMANDS: [&str; 4] = ["supervise", "hold", "mcp-launch", "mcp-bridge"];
    /// `--auto` is parsed for `hub record` (ADR-0086 Amendment E) and read by nothing yet, so there is nothing to list.
    const NOT_FOR_PEOPLE_FLAGS: [&str; 6] = [
        "--",
        "--auto",
        "--handoff",
        "--home",
        "--log",
        "--if-policy-revision",
    ];

    /// The text of a source file with `\n` line ends: a Windows checkout has `\r\n`, and the markers below end in `\n`.
    fn lf(text: &str) -> String {
        text.replace("\r\n", "\n")
    }

    fn source(from: &str, to: &str) -> String {
        source_of(include_str!("main.rs"), from, to)
    }

    fn source_of(all: &str, from: &str, to: &str) -> String {
        let all = &lf(all);
        let start = all.find(from).unwrap_or_else(|| panic!("{from}"));
        let end = start + all[start..].find(to).unwrap_or_else(|| panic!("{to}"));
        all[start..end].to_string()
    }

    fn quoted(s: &str) -> Vec<String> {
        s.split('"').skip(1).step_by(2).map(String::from).collect()
    }

    /// The command words of each arm of `route`: `["a", "b"]`, with `op @ ("x" | "y")` and `"x" | "y"` as alternatives.
    fn commands() -> BTreeSet<Vec<String>> {
        let mut out = BTreeSet::new();
        for line in source("pub(crate) fn route<", "_ => return None").lines() {
            let t = line.trim_start();
            let Some(rest) = t.strip_prefix('[') else {
                continue;
            };
            let Some(end) = rest.find(']') else { continue };
            let mut words: Vec<Vec<String>> = Vec::new();
            for part in rest[..end].split(',') {
                let alts = quoted(part);
                if !alts.is_empty() {
                    words.push(alts);
                }
            }
            // Only the first two words name a command; a later word that is a binding (`topic`) is none.
            if words.is_empty() {
                continue;
            }
            let first = &words[0][0];
            match words.get(1) {
                Some(second) => {
                    for w in second {
                        out.insert(vec![first.clone(), w.clone()]);
                    }
                }
                None => {
                    out.insert(vec![first.clone()]);
                }
            }
        }
        out
    }

    fn flags() -> BTreeSet<String> {
        quoted(&source("fn parse_with_help_text(", "\n}\n"))
            .into_iter()
            .filter(|w| w.starts_with("--"))
            .collect()
    }

    fn usage_lines() -> Vec<String> {
        Catalog::english()
            .render("cli-usage", &[])
            .unwrap()
            .lines()
            .map(|l| l.trim().to_string())
            .filter(|l| l.starts_with("agora"))
            .collect()
    }

    fn has_word(line: &str, word: &str) -> bool {
        line.split(|c: char| !(c.is_alphanumeric() || c == '-' || c == '_'))
            .any(|w| w == word)
    }

    #[test]
    fn both_locales_list_grant_actions_and_the_options_of_the_right_command() {
        let parser = source("fn parse_with_help_text(", "\n}\n");
        for catalog in [Catalog::english(), Catalog::turkish()] {
            let say = super::Say(catalog);
            let help = |words: &[&str]| {
                say.usage_text(&words.iter().map(|w| w.to_string()).collect::<Vec<_>>())
            };
            let grant = help(&["team", "grant"]);
            let bad = say.text(
                agora_i18n::key!("cli-team-grant-bad-actions"),
                &[("actions", "invalid".into())],
            );
            for action in agora_protocol::team_grant::ACTIONS {
                assert!(has_word(&grant, action), "{action}: {grant}");
                assert!(has_word(&bad, action), "{action}: {bad}");
            }
            let doctor = help(&["doctor"]);
            let list = help(&["agent", "list"]);
            for field in ["data", "manifests", "socket", "hub_dir", "release_url"] {
                let assignment = format!("=> o.{field} =");
                let arm = parser
                    .lines()
                    .find(|line| line.contains(&assignment))
                    .unwrap();
                let flag = &quoted(arm)[0];
                assert!(has_word(&doctor, flag), "{flag}: {doctor}");
                if matches!(field, "data" | "socket") {
                    assert!(has_word(&list, flag), "{flag}: {list}");
                }
            }
        }
    }

    #[test]
    fn every_command_and_flag_the_parser_knows_is_on_the_usage_page() {
        let usage = usage_lines();
        let mut missing = Vec::new();
        for c in commands() {
            if NOT_FOR_PEOPLE_COMMANDS.contains(&c[0].as_str()) {
                continue;
            }
            // ADR-0188: the page shows `agora node`'s commands under their main word, `agora wing`.
            let first = if c[0] == "node" {
                "wing"
            } else {
                c[0].as_str()
            };
            let found = usage.iter().any(|l| {
                let mut w = l.split_whitespace().skip(1);
                w.next() == Some(first) && c.iter().skip(1).all(|x| has_word(l, x))
            }) || (c.len() == 1 && c[0].is_empty());
            if !found {
                missing.push(format!("command: agora {}", c.join(" ")));
            }
        }
        for f in flags() {
            if NOT_FOR_PEOPLE_FLAGS.contains(&f.as_str()) {
                continue;
            }
            if !usage.iter().any(|l| has_word(l, &f)) {
                missing.push(format!("flag: {f}"));
            }
        }
        // `agora wing github` takes its operation as a word after the command, outside `route`.
        let github = usage
            .iter()
            .find(|l| l.starts_with("agora wing github"))
            .unwrap();
        let ops = source_of(
            include_str!("githubcmd.rs"),
            "pub fn github(",
            "let Some(bytes)",
        );
        let arms: String = ops
            .lines()
            .filter(|l| {
                let t = l.trim_start();
                t.starts_with("[\"") || t.contains("args == [\"") || t.starts_with("let [\"")
            })
            .collect::<Vec<_>>()
            .join("\n");
        for op in quoted(&arms) {
            if !has_word(github, &op) {
                missing.push(format!("command: agora wing github {op}"));
            }
        }
        assert!(missing.is_empty(), "not on the usage page: {missing:#?}");
    }

    /// ADR-0188 (S3): `agora wing` and `agora node` take the same words to one handler, `agora wing status` is `agora status`,
    /// and none of them is a first word of its own, so the second name `wing` can take them first (`wing run`).
    #[test]
    fn wing_and_node_name_the_same_commands() {
        use super::{parse, route, wing_words, NODE_WORDS};
        let opts = parse(&[]).unwrap();
        for word in NODE_WORDS {
            assert_eq!(wing_words(&["wing", word]), ["node", word]);
            assert_eq!(wing_words(&["node", word]), ["node", word]);
            assert!(route(&["wing", word], &opts).is_some(), "agora wing {word}");
            assert!(route(&["node", word], &opts).is_some(), "agora node {word}");
        }
        assert_eq!(wing_words(&["wing", "status"]), ["status"]);
        assert!(route(&["wing", "status"], &opts).is_some());
        assert!(route(&["wing", "bogus"], &opts).is_none());
        assert!(route(&["wing"], &opts).is_none());
        // Every `node` arm of the table is one of these words, and they are exactly its `node` arms.
        let node: BTreeSet<String> = commands()
            .into_iter()
            .filter(|c| c[0] == "node")
            .map(|c| c[1].clone())
            .collect();
        let words: BTreeSet<String> = NODE_WORDS.iter().map(|w| w.to_string()).collect();
        assert_eq!(node, words);
        let first: BTreeSet<String> = commands().into_iter().map(|c| c[0].clone()).collect();
        for word in NODE_WORDS {
            assert!(!first.contains(word), "{word} is a first word too");
        }
    }
}

#[cfg(test)]
mod usage_for_tests {
    use super::*;

    #[test]
    fn terminal_help_wraps_whole_words_only_and_redirected_help_stays_verbatim() {
        for locale in ["en", "tr"] {
            let say = Say(Catalog::for_locale(locale));
            for page in [
                say.text(key!("cli-usage"), &[]),
                say.usage_text(&args(&["team", "grant"])),
            ] {
                assert_eq!(usage_at(&page, None), page);
                for width in [40, 80, 120] {
                    let shown = usage_at(&page, Some(width));
                    assert!(shown.split_whitespace().eq(page.split_whitespace()));
                    for row in shown.lines() {
                        assert!(
                            agora_tui::app::text_width(row) <= width
                                || row.split_whitespace().count() == 1,
                            "{locale} {width} {row}"
                        );
                    }
                    assert!(shown.contains("agora team grant"));
                    assert!(shown.contains("--include-skip-permissions"));
                }
            }
        }
    }

    fn say() -> Say {
        Say(Catalog::english())
    }

    fn args(words: &[&str]) -> Vec<String> {
        words.iter().map(|w| w.to_string()).collect()
    }

    /// t-9746: a mistyped command shows the usage of that command, not the page of all of them.
    #[test]
    fn a_mistyped_command_shows_its_own_usage_lines_only() {
        let say = say();
        let text = say.usage_text(&args(&["hub", "user", "add"]));
        assert!(text.contains("agora hub user add NAME"), "{text}");
        assert!(!text.contains("agora wing enroll"), "{text}");
        assert!(text.lines().count() < 15, "{text}");
        let pair = say.usage_text(&args(&["pair", "open", "--minutes", "x"]));
        assert!(pair.contains("agora pair open"), "{pair}");
        assert!(!pair.contains("agora hub user add"), "{pair}");
    }

    #[test]
    fn a_word_that_is_no_command_points_to_the_whole_page() {
        let say = say();
        let text = say.usage_text(&args(&["bogus"]));
        assert!(text.contains("agora --help"), "{text}");
        assert!(!text.contains("agora hub user add"), "{text}");
    }

    /// Every first word of the usage page finds its own lines, so no command is left with only the pointer.
    #[test]
    fn every_command_of_the_usage_page_finds_its_lines() {
        let say = say();
        let page = say.text(key!("cli-usage"), &[]);
        for line in page
            .lines()
            .map(str::trim)
            .filter(|l| l.starts_with("agora "))
        {
            let Some(word) = line.split_whitespace().nth(1) else {
                continue;
            };
            if word.starts_with('[') || word.starts_with('-') {
                continue;
            }
            let word = word.split('|').next().unwrap_or(word);
            let text = say.usage_text(&args(&[word]));
            assert!(text.contains(line), "{word}: {text}");
        }
    }

    /// ADR-0188 (S3): the help of `agora node` and of `agora wing` is the wing lines, then the line that says both names always work;
    /// no other command's help says it.
    #[test]
    fn the_node_and_wing_help_show_the_wing_lines_and_the_earlier_name() {
        for say in [Say(Catalog::english()), Say(Catalog::turkish())] {
            let earlier = say.text(key!("cli-usage-node-earlier"), &[]);
            for asked in [
                &["node"][..],
                &["wing"],
                &["node", "trust"],
                &["wing", "trust"],
            ] {
                let text = say.usage_text(&args(asked));
                assert!(text.contains("agora wing trust"), "{asked:?}: {text}");
                assert!(!text.contains("agora node trust"), "{asked:?}: {text}");
                assert!(text.contains(&earlier), "{asked:?}: {text}");
            }
            assert!(!say.usage_text(&args(&["hub"])).contains(&earlier));
            assert!(say.text(key!("cli-usage"), &[]).contains(&earlier));
        }
    }

    /// ADR-0188 (S3): under the second name a node word first is the wing command's short form, and the help says `wing`; under any
    /// other name nothing changes.
    #[test]
    fn the_second_name_reads_wing_run_and_shows_wing_in_its_help() {
        assert_eq!(
            as_typed(args(&["run", "--resume", "auto"]), true),
            args(&["wing", "run", "--resume", "auto"])
        );
        assert_eq!(
            as_typed(args(&["trust", "--from-hub"]), true)[..2],
            args(&["wing", "trust"])
        );
        for same in [
            &["status"][..],
            &["agent", "list"],
            &["wing", "run"],
            &["node", "run"],
            &[],
        ] {
            assert_eq!(as_typed(args(same), true), args(same));
        }
        assert_eq!(as_typed(args(&["run"]), false), args(&["run"]));
        let say = say();
        let page = usage_as(&say.text(key!("cli-usage"), &[]), true);
        assert!(page.contains("  wing run [--socket PATH]"), "{page}");
        assert!(page.contains("  wing hub run"), "{page}");
        assert!(
            !page.lines().any(|l| l.trim_start().starts_with("agora ")),
            "{page}"
        );
        let narrowed = usage_as(&say.usage_text(&as_typed(args(&["trust"]), true)), true);
        assert!(narrowed.contains("  wing trust DEVICE_ID"), "{narrowed}");
        assert!(narrowed.contains("wing --help"), "{narrowed}");
        assert!(
            narrowed.contains(&say.text(key!("cli-usage-node-earlier"), &[])),
            "{narrowed}"
        );
        assert_eq!(usage_as("  agora wing run", false), "  agora wing run");
    }

    #[test]
    fn help_after_a_command_asks_for_that_commands_usage() {
        assert!(wants_command_help(&args(&["join", "--help"])));
        assert!(wants_command_help(&args(&["hub", "user", "-h"])));
        assert!(!wants_command_help(&args(&["--help"])));
        assert!(wants_command_help(&args(&["agent", "prompt", "--help"])));
        assert!(wants_command_help(&args(&["agent", "prompt", "-h"])));
        for word in ["--help", "-h"] {
            assert!(
                !wants_command_help(&args(&["agent", "prompt", "agent-1", word])),
                "text typed to an agent is not a request for help"
            );
        }
    }

    #[test]
    fn usage_lines_skip_bracketed_options_and_match_subcommands() {
        let say = say();
        let wait_lines = say.usage_lines(&args(&["agent", "wait", "x"]));
        assert_eq!(wait_lines.len(), 1, "{wait_lines:?}");
        assert!(wait_lines[0].contains("agora agent wait"), "{wait_lines:?}");
        assert!(
            !wait_lines.iter().any(|l| l.contains("agent pause")),
            "{wait_lines:?}"
        );
        for (pair, needle) in [
            (&["hub", "user"][..], "agora hub user"),
            (&["adapter", "update"][..], "agora adapter install"),
            (&["remote", "status"][..], "agora remote tailscale"),
            (&["hub", "token"][..], "agora hub token"),
        ] {
            let lines = say.usage_lines(&args(pair));
            assert!(
                lines.iter().any(|l| l.contains(needle)),
                "{pair:?} -> {lines:?}"
            );
        }
        let tr = Say(Catalog::for_locale("tr"));
        assert!(!tr
            .text(
                key!("cli-adapter-not-installed"),
                &[("name", "nope".into())]
            )
            .contains("is not installed"));
        assert!(tr
            .text(key!("cli-pause-bad-minutes"), &[("max", 120i64.into())])
            .contains("120"));
        assert!(tr
            .text(key!("cli-pause-bad-after-restart"), &[])
            .contains("go-on"));
    }

    #[test]
    fn every_cli_usage_subcommand_finds_its_own_line() {
        let say = say();
        let page = say.text(key!("cli-usage"), &[]);
        for line in page
            .lines()
            .map(str::trim)
            .filter(|l| l.starts_with("agora "))
        {
            let tokens: Vec<&str> = line.split_whitespace().collect();
            if tokens.len() < 2 {
                continue;
            }
            let first = tokens[1].split('|').next().unwrap_or_default();
            if first.starts_with('[') || first.starts_with('-') {
                continue;
            }
            let mut stripped = String::new();
            let mut depth = 0usize;
            for ch in line.chars() {
                match ch {
                    '[' => depth += 1,
                    ']' => depth = depth.saturating_sub(1),
                    _ if depth == 0 => stripped.push(ch),
                    _ => {}
                }
            }
            if let Some(second) = stripped.split_whitespace().nth(2) {
                if !second.starts_with('-')
                    && second.chars().all(|c| c.is_ascii_lowercase() || c == '-')
                {
                    let found = say.usage_lines(&args(&[first, second]));
                    assert!(
                        found.iter().any(|l| l.trim() == line),
                        "{first} {second} did not find {line:?}, got {found:?}"
                    );
                }
            }
        }
    }

    #[test]
    #[allow(clippy::unwrap_used)]
    fn no_debug_error_names_go_into_cli_output() {
        // What a program says, without its test modules (rustfmt ends each with a brace at the line's start).
        fn product(text: &str) -> String {
            let (mut out, mut lines) = (String::new(), text.lines().peekable());
            while let Some(line) = lines.next() {
                if line != "#[cfg(test)]" && !line.starts_with("#[cfg(all(test,") {
                    out.push_str(line);
                    out.push('\n');
                    continue;
                }
                while lines.next_if(|l| l.starts_with("#[")).is_some() {}
                if lines.peek().is_some_and(|l| l.ends_with('{')) {
                    for l in lines.by_ref() {
                        if l == "}" {
                            break;
                        }
                    }
                }
            }
            out
        }
        let mut folders = vec![std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src")];
        let (mut read, mut found) = (0, Vec::new());
        while let Some(dir) = folders.pop() {
            for entry in std::fs::read_dir(&dir).unwrap() {
                let path = entry.unwrap().path();
                if path.is_dir() {
                    folders.push(path);
                } else if path.extension().is_some_and(|e| e == "rs") && !path.ends_with("tests.rs")
                {
                    read += 1;
                    // The standby's own state file is read by this program only, and its detail is not shown.
                    for line in product(&std::fs::read_to_string(&path).unwrap()).lines() {
                        if !line.contains("write_state(")
                            && [r#"format!("{e:?}")"#, r#"format!("{err:?}")"#]
                                .iter()
                                .any(|w| line.contains(w))
                        {
                            found.push(format!("{}: {}", path.display(), line.trim()));
                        }
                    }
                }
            }
        }
        assert!(read > 50, "only {read} files read");
        assert!(
            found.is_empty(),
            "an error's Debug name goes out: {found:#?}"
        );
        let tr = Say(Catalog::for_locale("tr"));
        let en = Say(Catalog::for_locale("en"));
        for k in [
            "cli-reason-curl-missing",
            "cli-reason-no-random",
            "cli-reason-unexpected-answer",
            "cli-reason-sign-failed",
            "cli-reason-no-own-program",
            "cli-reason-enroll-url",
            "cli-client-unreachable",
            "cli-client-no-route",
            "cli-client-refused",
            "cli-client-too-many",
            "pair-hub-no-answer",
            "cli-adapter-registry-malformed",
            "cli-adapter-registry-bad-signature",
            "cli-adapter-package-malformed",
        ] {
            let t = tr.text(k, &[]);
            let e = en.text(k, &[]);
            assert_ne!(t, k, "missing tr key {k}");
            assert_ne!(e, k, "missing en key {k}");
            assert_ne!(t, e, "untranslated tr key {k}");
        }
    }

    #[test]
    #[allow(clippy::unwrap_used)]
    fn policy_problem_sentence_never_holds_value() {
        let pol = agora_node::daemon::policy_of(
            "token = secret_abc\nghp_abc123=\ntoken abc==\nbogus_setting = bad_val\n",
        );
        let en = Catalog::for_locale("en");
        let tr = Catalog::for_locale("tr");
        for (line_no, setting) in &pol.problem_locs {
            let (k, args) = super::policy_problem_message(*line_no, setting.as_deref());
            for t in [&en, &tr] {
                let s = t.render(k, &args).unwrap();
                assert!(!s.contains("secret_abc"), "leaked value: {s}");
                assert!(!s.contains("ghp_abc123"), "leaked token name: {s}");
                assert!(!s.contains("bad_val"), "leaked value: {s}");
            }
        }
        assert_eq!(pol.problem_locs[0], (1, Some("token".into())));
        assert_eq!(pol.problem_locs[1], (2, None));
        assert_eq!(pol.problem_locs[2], (3, None));
        assert_eq!(pol.problem_locs[3], (4, Some("bogus_setting".into())));
    }

    #[test]
    #[allow(clippy::unwrap_used)]
    fn unreadable_policy_reports_unreadable_sentence() {
        let dir =
            std::env::temp_dir().join(format!("agora-t19230-unreadable-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("policy");
        // Bytes that are not UTF-8 fail read_to_string on Linux, macOS, and Windows alike.
        std::fs::write(&path, [0xff, 0xfe, 0x80]).unwrap();
        let pol = agora_node::daemon::read_policy(&path);
        assert_eq!(pol.problems, vec!["unreadable".to_string()]);
        assert!(pol.problem_locs.is_empty());
        let en = Catalog::for_locale("en");
        let tr = Catalog::for_locale("tr");
        assert!(en
            .render(key!("cli-node-policy-unreadable"), &[])
            .unwrap()
            .contains("cannot be read"));
        assert!(tr
            .render(key!("cli-node-policy-unreadable"), &[])
            .unwrap()
            .contains("okunamıyor"));
        let _ = std::fs::remove_dir_all(&dir);
    }
}
