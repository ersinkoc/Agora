//! `agora` with no arguments: the front door (ADR-0062, rung 1 of `docs/map.md`).
//!
//! The first time, a short choice writes `<AGORA_HOME>/machine.toml` (what this machine runs; never a secret). Every time after, the
//! roles it remembers (a hub, then a node enrolled with that hub) are started **detached** when they are not running, and the
//! interface opens signed in: the terminal client by default, the browser with `agora web` or `--ui web`. Closing or killing the
//! interface changes nothing for the hub, the node or the agents: they are processes of their own. `agora status` shows them and
//! `agora down` stops what the front door started.
//!
//! A browser is opened only on a machine with a screen, outside CI and unless `AGORA_NO_BROWSER` is set ([`may_open_browser`]);
//! otherwise the address is printed. `agora web` needs no terminal for it (a desktop launcher or shortcut runs it with none); `agora
//! panel`, which runs until Ctrl+C, does. On a machine that only joined a hub elsewhere, `agora web` runs the hub's panel (`agora panel`, ADR-0056 Amendment A),
//! and so does plain `agora` when its interface is the browser (M7.6); it holds the terminal while it runs and fails when the hub does
//! not answer.

use std::io::{BufRead, IsTerminal, Write};
use std::net::{IpAddr, Ipv4Addr, SocketAddr, TcpListener, TcpStream, UdpSocket};
use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::time::{Duration, Instant};

use agora_i18n::{key, Arg};
use agora_node::holder_note::Place;
use agora_node::link_state::{self, LinkState};
use agora_protocol::v1::{self, command_ok::Result as Ok_, command_request::Command as Cmd};
use agora_tui::client::{sign_in, Hub, Session, Update};

use crate::hubcli::{enroll_unless_linked, new_enrollment_code, new_login_code, EnrollFailure};
use crate::{home, Opts, Say};

pub(crate) const MACHINE_FILE: &str = "machine.toml";
const DEFAULT_PORT: u16 = 7443;
/// How long a started hub or node has to answer before the front door gives up and points at its log.
const WAIT: Duration = Duration::from_secs(20);
/// A log larger than this at start is renamed to `<name>.1` (replacing the previous one) and a new one begun.
pub(crate) const LOG_LIMIT: u64 = 5 * 1024 * 1024;

/// The interface `agora` opens.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Ui {
    Tui,
    Web,
    /// ADR-0048 Amendment F: the installed desktop app, on this machine's hub (the browser when there is no app).
    Desktop,
    None,
}

impl Ui {
    /// What a machine without a saved choice opens: the browser window on a desktop, the terminal client when there is no screen
    /// to open a browser on (an SSH session, or Linux with no display).
    pub(crate) fn default_for(env: &dyn Fn(&str) -> bool) -> Ui {
        let ssh = env("SSH_CONNECTION") || env("SSH_TTY");
        let headless_linux =
            std::env::consts::OS == "linux" && !env("DISPLAY") && !env("WAYLAND_DISPLAY");
        if ssh || headless_linux {
            Ui::Tui
        } else {
            Ui::Web
        }
    }

    fn system_default() -> Ui {
        Ui::default_for(&|k| std::env::var_os(k).is_some_and(|v| !v.is_empty()))
    }

    fn parse(s: &str) -> Option<Ui> {
        match s {
            "tui" => Some(Ui::Tui),
            "web" => Some(Ui::Web),
            "desktop" => Some(Ui::Desktop),
            "none" => Some(Ui::None),
            _ => None,
        }
    }

    fn as_str(self) -> &'static str {
        match self {
            Ui::Tui => "tui",
            Ui::Web => "web",
            Ui::Desktop => "desktop",
            Ui::None => "none",
        }
    }
}

/// `<AGORA_HOME>/machine.toml`: what this machine runs. Owner-only; never holds a secret (codes, tokens and keys stay in the hub's
/// folder and the link folder).
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Machine {
    /// `hub`, `node`.
    pub roles: Vec<String>,
    pub ui: Ui,
    /// The address the hub listens on (`127.0.0.1:7443`, or `0.0.0.0:PORT` when other machines may connect).
    pub hub_listen: String,
    /// The names in the hub's certificate.
    pub hub_names: Vec<String>,
    pub hub_dir: PathBuf,
    /// The folders the node offers as projects.
    pub node_projects: Vec<PathBuf>,
    /// ADR-0062 item 4: whether the node brings back by itself the agents that were running when it stopped (`resume = "auto"`) or
    /// only offers them (`"ask"`, also any other value). `None`: never answered (a file written before this setting existed), which
    /// is ask until the owner answers the question at the next `agora` in a terminal: an upgrade never turns it on silently.
    pub resume: Option<bool>,
}

impl Machine {
    pub(crate) fn has(&self, role: &str) -> bool {
        self.roles.iter().any(|r| r == role)
    }

    /// The hub's port.
    fn port(&self) -> Option<u16> {
        self.hub_listen.rsplit_once(':')?.1.parse().ok()
    }

    /// Where this machine reaches its own hub (loopback, whatever address the hub listens on).
    fn local_addr(&self) -> Option<String> {
        crate::hubcli::local_dial_addr(&self.hub_listen)
            .or_else(|| Some(format!("127.0.0.1:{}", self.port()?)))
    }

    /// The settings of a machine that joined a hub elsewhere (ADR-0065): it runs a node and no hub, and offers no folder yet (any folder
    /// is chosen later in the interface). `ui` is the system default, as for a first run.
    pub(crate) fn joined(home: &Path) -> Machine {
        Machine {
            roles: vec!["node".into()],
            ui: Ui::system_default(),
            hub_listen: String::new(),
            hub_names: Vec::new(),
            hub_dir: home.join("hub"),
            node_projects: Vec::new(),
            resume: None,
        }
    }

    pub(crate) fn to_toml(&self) -> String {
        let list = |v: &[String]| {
            let items: Vec<String> = v.iter().map(|s| quote(s)).collect();
            format!("[{}]", items.join(", "))
        };
        let paths: Vec<String> = self
            .node_projects
            .iter()
            .map(|p| p.to_string_lossy().into_owned())
            .collect();
        format!(
            "# What this machine runs (ADR-0062). Written by `agora`; it never holds a secret.\n\
             roles = {}\n\
             ui = {}\n\
             hub_listen = {}\n\
             hub_names = {}\n\
             hub_dir = {}\n\
             node_projects = {}\n{}",
            list(&self.roles),
            quote(self.ui.as_str()),
            quote(&self.hub_listen),
            list(&self.hub_names),
            quote(&self.hub_dir.to_string_lossy()),
            list(&paths),
            self.resume.map_or_else(String::new, |r| format!(
                "resume = {}\n",
                quote(if r { "auto" } else { "ask" })
            )),
        )
    }

    /// Reads the file `to_toml` writes (a small subset of TOML: one `key = "string"` or `key = ["string", ...]` per line).
    pub(crate) fn parse(text: &str) -> Option<Machine> {
        let mut roles = None;
        let mut ui = Ui::system_default();
        let mut hub_listen = None;
        let mut hub_names = Vec::new();
        let mut hub_dir = None;
        let mut node_projects = Vec::new();
        // ADR-0062 item 4: not answered unless the file says (a file from before the setting was never asked).
        let mut resume = None;
        for line in text.lines() {
            let line = line.trim();
            if line.is_empty() || line.starts_with('#') {
                continue;
            }
            let (k, v) = line.split_once('=')?;
            let v = v.trim();
            match k.trim() {
                "roles" => roles = Some(parse_list(v)?),
                "ui" => ui = Ui::parse(&parse_string(v)?.0)?,
                "hub_listen" => hub_listen = Some(parse_string(v)?.0),
                "hub_names" => hub_names = parse_list(v)?,
                "hub_dir" => hub_dir = Some(PathBuf::from(parse_string(v)?.0)),
                "node_projects" => {
                    node_projects = parse_list(v)?.into_iter().map(PathBuf::from).collect()
                }
                // Only "auto" is yes: an unknown word is the stricter answer.
                "resume" => resume = Some(parse_string(v)?.0 == "auto"),
                // Keys of a later version are kept by that version; this one ignores them.
                _ => {}
            }
        }
        let roles: Vec<String> = roles?;
        let m = Machine {
            hub_listen: hub_listen.unwrap_or_default(),
            hub_dir: hub_dir.unwrap_or_default(),
            roles,
            ui,
            hub_names,
            node_projects,
            resume,
        };
        if m.has("hub") && (m.port().is_none() || m.hub_dir.as_os_str().is_empty()) {
            return None;
        }
        Some(m)
    }
}

fn quote(s: &str) -> String {
    let mut out = String::from("\"");
    for c in s.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            c if (c as u32) < 0x20 || c == '\u{7f}' => {
                out.push_str(&format!("\\u{:04X}", c as u32))
            }
            c => out.push(c),
        }
    }
    out.push('"');
    out
}

/// A basic TOML string at the start of `s`: its value and what follows it.
fn parse_string(s: &str) -> Option<(String, &str)> {
    let rest = s.strip_prefix('"')?;
    let mut out = String::new();
    let mut chars = rest.char_indices();
    while let Some((i, c)) = chars.next() {
        match c {
            '"' => return Some((out, &rest[i + 1..])),
            '\\' => match chars.next()?.1 {
                '"' => out.push('"'),
                '\\' => out.push('\\'),
                'n' => out.push('\n'),
                't' => out.push('\t'),
                'u' => {
                    let hex: String = (0..4).filter_map(|_| chars.next().map(|x| x.1)).collect();
                    if hex.len() != 4 || !hex.chars().all(|c| c.is_ascii_hexdigit()) {
                        return None;
                    }
                    out.push(char::from_u32(u32::from_str_radix(&hex, 16).ok()?)?);
                }
                _ => return None,
            },
            c => out.push(c),
        }
    }
    None
}

fn parse_list(s: &str) -> Option<Vec<String>> {
    let mut rest = s.strip_prefix('[')?.trim_start();
    let mut out = Vec::new();
    loop {
        if let Some(r) = rest.strip_prefix(']') {
            return r.trim().is_empty().then_some(out);
        }
        let (v, r) = parse_string(rest)?;
        out.push(v);
        rest = r.trim_start();
        if let Some(r) = rest.strip_prefix(',') {
            rest = r.trim_start();
        } else if !rest.starts_with(']') {
            return None;
        }
    }
}

fn machine_path(home: &Path) -> PathBuf {
    home.join(MACHINE_FILE)
}

/// A configuration that cannot be read is not a request to start over.
pub(crate) fn settings_error(say: &Say, home: &Path) {
    let path = machine_path(home);
    if std::fs::symlink_metadata(&path).is_err_and(|e| e.kind() == std::io::ErrorKind::NotFound) {
        say.err(key!("frontdoor-not-set-up"), &[]);
    } else {
        say.err(
            key!("frontdoor-bad-machine-file"),
            &[("path", path.display().to_string().into())],
        );
    }
}

pub(crate) fn load(home: &Path) -> Option<Machine> {
    let path = machine_path(home);
    let text = std::fs::read_to_string(&path).ok()?;
    // Issue #877: an older version (or a `D:\` ACL) left it open, and another local user could change what this machine runs. It
    // is written owner-only today (ADR-0062); one left open is closed the next time it is read. Best effort.
    let _ = agora_platform::close_to_others(&path);
    Machine::parse(&text)
}

/// [`load`] that tells no settings (`None`) from settings that cannot be read (`Some(None)`).
pub(crate) fn settings(home: &Path) -> Option<Option<Machine>> {
    machine_path(home).exists().then(|| load(home))
}

/// Saves `m` unless the machine already has settings (a joined machine never overwrites what `agora` set up).
pub(crate) fn save_if_absent(home: &Path, m: &Machine) -> std::io::Result<()> {
    if machine_path(home).exists() {
        return Ok(());
    }
    save(home, m)
}

pub(crate) fn save(home: &Path, m: &Machine) -> std::io::Result<()> {
    std::fs::create_dir_all(home)?;
    agora_platform::write_private(&machine_path(home), m.to_toml().as_bytes())
}

/// The host name up to its first dot: `mac.lan` is `mac`.
fn short_name(hostname: &str) -> String {
    let h = hostname.trim();
    h.split('.').next().unwrap_or(h).to_string()
}

/// The machine's short name (`mac` for `mac.lan`) as a node id: lower case letters, digits, `_` and `-` (anything else becomes
/// `-`), at most 64 characters.
pub(crate) fn node_id_from(hostname: Option<String>) -> String {
    let id: String = short_name(&hostname.unwrap_or_default())
        .to_lowercase()
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | '-') {
                c
            } else {
                '-'
            }
        })
        .take(64)
        .collect();
    let id = id.trim_matches(['-', '.']).to_string();
    if id.is_empty() {
        "this-machine".into()
    } else {
        id
    }
}

/// This machine's IPv4 addresses on its networks, found without sending anything: a UDP socket "connected" towards an address only
/// picks the local address the system would route from.
fn lan_ipv4() -> Vec<Ipv4Addr> {
    let mut out = Vec::new();
    for probe in [
        "192.168.255.255:9",
        "10.255.255.255:9",
        "172.31.255.255:9",
        "8.8.8.8:9",
    ] {
        let found = UdpSocket::bind("0.0.0.0:0")
            .and_then(|s| s.connect(probe).map(|()| s))
            .and_then(|s| s.local_addr());
        if let Ok(SocketAddr::V4(a)) = found {
            let ip = *a.ip();
            if !ip.is_loopback() && !ip.is_unspecified() && !out.contains(&ip) {
                out.push(ip);
            }
        }
    }
    out
}

/// Whether something accepts connections at `addr`.
pub(crate) fn answers(addr: SocketAddr) -> bool {
    TcpStream::connect_timeout(&addr, Duration::from_millis(500)).is_ok()
}

/// The first port from `from` that `ip` can listen on and nobody answers on.
fn free_port(ip: IpAddr, from: u16) -> Option<u16> {
    (from..from.saturating_add(100)).find(|p| {
        if answers(SocketAddr::new(IpAddr::V4(Ipv4Addr::LOCALHOST), *p)) {
            return false;
        }
        // One at a time: each test listener is closed before the next is tried.
        let wanted = TcpListener::bind(SocketAddr::new(ip, *p)).is_ok();
        let loopback =
            TcpListener::bind(SocketAddr::new(IpAddr::V4(Ipv4Addr::LOCALHOST), *p)).is_ok();
        wanted && loopback
    })
}

/// The first-run choice.
enum Choice {
    Here,
    Alone,
    Join,
}

fn prompt(out: &mut dyn Write, text: &str) {
    // The question and the answer on one line.
    let _ = write!(out, "{text} ");
    let _ = out.flush();
}

fn read_answer(input: &mut dyn BufRead) -> Option<String> {
    let mut line = String::new();
    match input.read_line(&mut line) {
        Ok(0) | Err(_) => None,
        Ok(_) => Some(line.trim().to_lowercase()),
    }
}

/// Asks the first-run questions and builds the machine's settings (`None`: the person chose to join and gave no address).
fn ask(
    say: &Say,
    input: &mut dyn BufRead,
    out: &mut dyn Write,
    home: &Path,
    cwd: &Path,
    ui: Ui,
    resume: Option<bool>,
) -> Result<Option<Machine>, ExitCode> {
    // First run only. The probe leaves no settings behind. Saving still handles a later failure.
    if home.is_file() {
        say.err(
            key!("frontdoor-home-file"),
            &[("path", home.display().to_string().into())],
        );
        return Err(ExitCode::from(1));
    }
    if let Some(code) = crate::storagecheck::say_if_unwritable(say, home) {
        return Err(ExitCode::from(code));
    }
    let _ = writeln!(out, "{}", say.text(key!("frontdoor-welcome"), &[]));
    let _ = writeln!(out, "{}", say.text(key!("frontdoor-choice-here"), &[]));
    let _ = writeln!(out, "{}", say.text(key!("frontdoor-choice-alone"), &[]));
    let _ = writeln!(out, "{}", say.text(key!("frontdoor-choice-join"), &[]));
    let choice = loop {
        prompt(out, &say.text(key!("frontdoor-choose"), &[]));
        match read_answer(input).as_deref() {
            None => return Err(ExitCode::from(2)),
            Some("1") => break Choice::Here,
            Some("2") => break Choice::Alone,
            Some("3") => break Choice::Join,
            Some(_) => {}
        }
    };
    let lan = match choice {
        Choice::Join => {
            // ADR-0065: the person types the hub's address; with none, they are told that `agora join` finds hubs by itself.
            prompt(out, &say.text(key!("frontdoor-join-address"), &[]));
            let typed = read_answer(input).unwrap_or_default();
            if typed.is_empty() {
                let _ = writeln!(out, "{}", say.text(key!("join-help"), &[]));
                return Ok(None);
            }
            return match crate::joincmd::run(
                say,
                &typed,
                None,
                false,
                None,
                &agora_node::pairing_client::Timeouts::default(),
            ) {
                Ok(joined) => {
                    // ADR-0065 decision 5 (M7.5): the owner's devices, trusted in the same step if the owner says so here.
                    let _ = crate::joincmd::offer_devices(
                        say,
                        &crate::Opts::default(),
                        &joined.devices,
                    );
                    // A machine that only runs a node: the rest of the front door starts it and keeps it running.
                    let mut m = Machine::joined(home);
                    m.ui = ui;
                    m.resume = resume;
                    m.node_projects = offered_project(cwd);
                    Ok(Some(m))
                }
                Err(stop) => Err(stop.code()),
            };
        }
        Choice::Alone => false,
        Choice::Here => {
            prompt(out, &say.text(key!("frontdoor-lan-question"), &[]));
            matches!(
                read_answer(input).as_deref(),
                Some("y" | "yes" | "e" | "evet")
            )
        }
    };
    // ADR-0062 item 4: asked once, unless `--resume` already answered.
    let resume = resume.or_else(|| ask_resume(say, input, out));
    let ip = if lan {
        IpAddr::V4(Ipv4Addr::UNSPECIFIED)
    } else {
        IpAddr::V4(Ipv4Addr::LOCALHOST)
    };
    let Some(port) = free_port(ip, DEFAULT_PORT) else {
        say.err(
            key!("frontdoor-no-port"),
            &[("port", i64::from(DEFAULT_PORT).into())],
        );
        return Err(ExitCode::from(1));
    };
    let mut names = vec!["localhost".to_string()];
    if lan {
        if let Some(full) = agora_platform::hostname() {
            // The short name (`mac`) and, as a certificate name only, the full one (`mac.lan`).
            for h in [short_name(&full), full] {
                let h: String = h
                    .trim()
                    .to_lowercase()
                    .chars()
                    .filter(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '.'))
                    .collect();
                if !h.is_empty() && !names.contains(&h) {
                    names.push(h);
                }
            }
        }
        names.extend(lan_ipv4().iter().map(Ipv4Addr::to_string));
    }
    let projects = offered_project(cwd);
    Ok(Some(Machine {
        roles: vec!["hub".into(), "node".into()],
        ui,
        hub_listen: SocketAddr::new(ip, port).to_string(),
        hub_names: names,
        hub_dir: home.join("hub"),
        node_projects: projects,
        resume,
    }))
}

/// `agora [--ui tui|web|none [--save]]`: `--ui` alone applies to this run; with `--save` it becomes the default.
pub fn front_door(say: &Say, o: &Opts) -> ExitCode {
    let ui = match o.ui.as_deref().map(Ui::parse) {
        None => None,
        Some(Some(u)) => Some(u),
        Some(None) => {
            say.bad_arguments();
            return ExitCode::from(2);
        }
    };
    // ADR-0062 item 4: `--resume ask|auto` for this run (the node's supervisor gets it), kept with `--save`.
    let resume = match o.resume.as_deref() {
        None => None,
        Some("auto") => Some(true),
        Some("ask") => Some(false),
        Some(_) => {
            say.bad_arguments();
            return ExitCode::from(2);
        }
    };
    // `--listen ADDRESS`: where the hub listens (for a machine reached from outside, ADR-0067). The supervisor reads it from
    // `machine.toml`, so it is always saved.
    let listen = match o.listen.as_deref().map(str::parse::<SocketAddr>) {
        None => None,
        Some(Ok(l)) => Some(l.to_string()),
        Some(Err(_)) => {
            say.bad_arguments();
            return ExitCode::from(2);
        }
    };
    let h = home();
    let mut first_run = false;
    let mut port_named = false;
    let mut listen_changed = false;
    // F519301: a machine that joined has settings before its first `agora`, so its first run is the one that answers the resume question.
    let mut unanswered = false;
    let mut m = match load(&h) {
        Some(mut m) => {
            unanswered = m.resume.is_none();
            let mut changed = false;
            if let Some(l) = listen
                .as_ref()
                .filter(|l| m.has("hub") && **l != m.hub_listen)
            {
                m.hub_listen.clone_from(l);
                changed = true;
                listen_changed = true;
            }
            if let Some(u) = ui.filter(|u| o.save && *u != m.ui) {
                m.ui = u;
                changed = true;
            }
            let mut resume_saved = false;
            if let Some(r) = resume.filter(|r| o.save && m.resume != Some(*r)) {
                m.resume = Some(r);
                changed = true;
                resume_saved = true;
            }
            // ADR-0062 item 4: a machine set up before the question existed is asked once, at the first `agora` in a terminal; until
            // then (and when the input ends without an answer) nothing comes back by itself.
            if m.resume.is_none() && resume.is_none() && std::io::stdin().is_terminal() {
                if let Some(r) =
                    ask_resume(say, &mut std::io::stdin().lock(), &mut std::io::stdout())
                {
                    m.resume = Some(r);
                    changed = true;
                    resume_saved = true;
                }
            }
            if changed {
                if let Err(e) = save(&h, &m) {
                    return start_failed(say, &h, &e);
                }
            }
            if listen_changed {
                say.out(
                    key!("frontdoor-listen-saved"),
                    &[("addr", m.hub_listen.as_str().into())],
                );
            }
            if resume_saved {
                // A node running now (and its supervisor, for a restart after a crash) keeps what it started with.
                say.out(key!("frontdoor-resume-saved"), &[]);
            }
            m
        }
        None if machine_path(&h).exists() => {
            say.err(
                key!("frontdoor-bad-machine-file"),
                &[("path", machine_path(&h).display().to_string().into())],
            );
            return ExitCode::from(1);
        }
        None => {
            if !std::io::stdin().is_terminal() {
                say.err(
                    key!("frontdoor-get-started"),
                    &[("path", machine_path(&h).display().to_string().into())],
                );
                return ExitCode::from(2);
            }
            // A hub folder or a link made by hand (`agora hub run`, `agora node enroll`) may belong to a hub that runs now on a port
            // this file does not know: starting a second hub on the same database, or enrolling again, would break it.
            let by_hand = [h.join("hub").join("hub.db"), h.join("link").join("node-id")];
            if let Some(found) = by_hand.iter().find(|p| p.exists()) {
                say.err(
                    key!("frontdoor-set-up-by-hand"),
                    &[("path", found.display().to_string().into())],
                );
                return ExitCode::from(1);
            }
            let cwd = std::env::current_dir().unwrap_or_default();
            let asked = ask(
                say,
                &mut std::io::stdin().lock(),
                &mut std::io::stdout(),
                &h,
                &cwd,
                ui.filter(|_| o.save).unwrap_or_else(Ui::system_default),
                resume,
            );
            match asked {
                Ok(Some(mut m)) => {
                    if let Some(l) = listen.filter(|_| m.has("hub")) {
                        m.hub_listen = l;
                        port_named = true;
                    }
                    if let Err(e) = save(&h, &m) {
                        return start_failed(say, &h, &e);
                    }
                    say.out(
                        key!("frontdoor-saved"),
                        &[("path", machine_path(&h).display().to_string().into())],
                    );
                    first_run = true;
                    m
                }
                Ok(None) => return ExitCode::SUCCESS,
                Err(code) => return code,
            }
        }
    };
    // ADR-0086 Amendment F: this machine ran the hub before another one took over.
    if !first_run && std::io::stdin().is_terminal() {
        crate::takeoverkeep::offer_retire(say, &h, &mut m);
    }
    let started = if first_run && !port_named {
        first_up(say, &h, &mut m, resume)
    } else {
        up(say, &h, &m, resume)
    };
    let in_job = match started {
        Ok(in_job) => in_job,
        Err(code) => return code,
    };
    // The same invocation starts a stopped service. Only a listener still at its old address needs a restart.
    if listen_changed {
        let addr = [("addr", m.hub_listen.as_str().into())];
        match running_hub_listener(&h, &m) {
            Some(bound) if Some(bound) == m.hub_listen.parse().ok() => {}
            Some(_) if m.port() != Some(0) => say.out(key!("frontdoor-listen-restart"), &addr),
            _ => say.out(key!("frontdoor-listen-check"), &addr),
        }
    }
    // ADR-0062 item 6: the end of the first run asks once whether to start Agora at login. Always a question, never automatic; a no
    // (or no answer) leaves it to `agora service install`.
    // Only where this machine can register one (Linux: systemd's `systemctl`, found at run time).
    if (first_run || unanswered) && agora_platform::services_available() {
        let step = login_step(
            first_run,
            m.resume.is_some(),
            std::io::stdin().is_terminal(),
            || crate::servicecmd::at_login(&h, &m),
        );
        match step {
            LoginStep::Ask => {
                if ask_autostart(say, &mut std::io::stdin().lock(), &mut std::io::stdout()) {
                    // Registered for the roles that run now; the output says so (they run already, so nothing starts twice).
                    let _ = crate::servicecmd::install_at_setup(say, &h, &m);
                }
            }
            LoginStep::Later => say.out(key!("frontdoor-autostart-later"), &[]),
            LoginStep::NameOthers => crate::servicecmd::name_others(say, &h, &m),
            LoginStep::Nothing => {}
        }
    }
    let ui = ui.unwrap_or(m.ui);
    if ui == Ui::Desktop {
        return open_desktop(say, &h, &m, in_job);
    }
    // M7.6: a machine that joined a hub elsewhere opens the hub's panel through its node, as `agora web` does there (ADR-0056
    // Amendment A); it runs while the panel does.
    if opens_hubs_panel(&m, ui) {
        return crate::panelcmd::panel(say);
    }
    open(say, &h, &m, ui, in_job)
}

/// Whether the front door's window on this machine is the hub's panel: the browser is the interface and the machine runs a node and
/// no hub (it joined one elsewhere, ADR-0065). The terminal client and `--ui none` say that Agora runs, as before.
fn opens_hubs_panel(m: &Machine, ui: Ui) -> bool {
    ui == Ui::Web && !m.has("hub") && m.has("node")
}

/// ADR-0062 item 4: "Bring agents back by themselves after a restart? [Y/n]". Enter or yes is yes (the default the maintainer chose),
/// a no is no and says how to turn it on again; input that ended is no answer (`None`: asked again next time, nothing comes back by
/// itself meanwhile).
fn ask_resume(say: &Say, input: &mut dyn BufRead, out: &mut dyn Write) -> Option<bool> {
    prompt(out, &say.text(key!("frontdoor-resume-question"), &[]));
    let yes = wants_resume(read_answer(input).as_deref()?);
    if !yes {
        let _ = writeln!(out, "{}", say.text(key!("frontdoor-resume-off"), &[]));
    }
    Some(yes)
}

/// Only a no is a no: Enter, yes, or anything else is yes.
fn wants_resume(answer: &str) -> bool {
    !matches!(answer, "n" | "no" | "h" | "hayır" | "hayir")
}

/// What the end of a machine's setup does about starting at login.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum LoginStep {
    Ask,
    /// Nobody can answer here: say how to set it up, register nothing.
    Later,
    /// Something is registered: left as it is, and said when it is not this Agora's.
    NameOthers,
    Nothing,
}

/// F519301: the first run asks, and so does the run that answers the resume question on a machine that had settings without that answer
/// (it joined a hub elsewhere, or is older than the question). `answered`: the resume answer is kept now, so neither question comes
/// again, whatever the answer to this one. `at_login` is looked up only where it matters.
fn login_step(
    first_run: bool,
    answered: bool,
    terminal: bool,
    at_login: impl FnOnce() -> crate::servicecmd::AtLogin,
) -> LoginStep {
    use crate::servicecmd::AtLogin;
    if first_run {
        return LoginStep::Ask;
    }
    if terminal && !answered {
        return LoginStep::Nothing;
    }
    match (at_login(), terminal) {
        (AtLogin::Unset, true) => LoginStep::Ask,
        (AtLogin::Unset, false) => LoginStep::Later,
        (AtLogin::Set | AtLogin::Partly, true) => LoginStep::NameOthers,
        _ => LoginStep::Nothing,
    }
}

/// Whether the next `agora` in a terminal on this machine asks about starting at login (once its resume question is answered).
pub(crate) fn asks_at_login(home: &Path) -> bool {
    load(home).is_some_and(|m| {
        m.resume.is_none()
            && agora_platform::services_available()
            && login_step(false, true, true, || crate::servicecmd::at_login(home, &m))
                == LoginStep::Ask
    })
}

/// ADR-0086 Amendment F: this machine was given the hub at a terminal. The question about starting at login comes when nothing is
/// registered for its roles, as at the end of a first run.
pub(crate) fn ask_login_after_takeover(say: &Say, home: &Path, m: &Machine) {
    if agora_platform::services_available()
        && crate::servicecmd::at_login(home, m) == crate::servicecmd::AtLogin::Unset
        && ask_autostart(say, &mut std::io::stdin().lock(), &mut std::io::stdout())
    {
        let _ = crate::servicecmd::install_at_setup(say, home, m);
    }
}

/// ADR-0062 item 6: "Start Agora when you log in? [Y/n]". A no, or no answer at all, says how to set it up later.
fn ask_autostart(say: &Say, input: &mut dyn BufRead, out: &mut dyn Write) -> bool {
    prompt(out, &say.text(key!("frontdoor-autostart-question"), &[]));
    let yes = wants_autostart(read_answer(input).as_deref());
    if !yes {
        let _ = writeln!(out, "{}", say.text(key!("frontdoor-autostart-later"), &[]));
    }
    yes
}

/// The answer to "Start Agora when you log in? [Y/n]": Enter or yes is yes, no is no, and no answer at all (the input ended) is no.
fn wants_autostart(answer: Option<&str>) -> bool {
    matches!(answer, Some("" | "y" | "yes" | "e" | "evet"))
}

/// `agora web`: makes sure this machine's Agora runs, then opens it in the browser, signed in. A machine that only joined a hub
/// elsewhere opens the hub's panel through its node (ADR-0056 Amendment A): `agora web` there is `agora panel`, and runs while it does.
pub fn web(say: &Say) -> ExitCode {
    let h = home();
    let Some(m) = load(&h) else {
        settings_error(say, &h);
        return ExitCode::from(1);
    };
    let in_job = match up(say, &h, &m, None) {
        Ok(in_job) => in_job,
        Err(code) => return code,
    };
    if !m.has("hub") && m.has("node") {
        return crate::panelcmd::panel(say);
    }
    open(say, &h, &m, Ui::Web, in_job)
}

/// `agora desktop` (ADR-0048 Amendment F): `agora web` with the installed desktop app instead of the browser, on this machine's hub or,
/// on a machine that joined a hub elsewhere, on that hub.
pub fn desktop(say: &Say) -> ExitCode {
    let h = home();
    let Some(m) = load(&h) else {
        settings_error(say, &h);
        return ExitCode::from(1);
    };
    let in_job = match up(say, &h, &m, None) {
        Ok(in_job) => in_job,
        Err(code) => return code,
    };
    open_desktop(say, &h, &m, in_job)
}

/// Where the desktop app gets its releases from: the page beside the binaries `agora update` fetches.
fn desktop_app_page() -> String {
    crate::releasehost::Hosts::current(None)
        .first()
        .trim_end_matches("/download")
        .to_string()
}

/// The hub the desktop app opens and the file of the CA that signed its certificate: this machine's hub (where its listener is reached,
/// [`own_hub_authority`], and the hub's `ca.pem`), else the hub this machine joined (its link folder's address and `ca.pem`). `None` when neither is set up.
fn desktop_hub(home: &Path, m: &Machine) -> Option<(String, PathBuf)> {
    if m.has("hub") {
        let listen = own_hub_listener(home, m)?;
        return Some((own_hub_authority(listen), m.hub_dir.join("ca.pem")));
    }
    if !m.has("node") {
        return None;
    }
    let link = crate::hubcli::link_dir();
    let url = std::fs::read_to_string(link.join("url")).ok()?;
    Some((crate::panelcmd::hub_host_port(&url)?, link.join("ca.pem")))
}

/// What `agora --ui desktop` and `agora desktop` start the app with (ADR-0048 Amendment F): the hub's address and the path of its CA,
/// which the app's connect screen shows filled in, with the CA's fingerprint, for the person to connect. Never a sign-in code: a
/// program's arguments are readable by every user of the machine.
fn desktop_args(hub: &str, ca: &Path) -> Vec<std::ffi::OsString> {
    vec![
        "--hub".into(),
        hub.into(),
        "--ca".into(),
        ca.as_os_str().to_owned(),
    ]
}

/// Opens the installed desktop app on [`desktop_hub`], saying the CA's fingerprint the app shows, so the person can compare them. No app
/// found, or none that started: says where to get it, and opens the browser as `agora web` does.
fn open_desktop(say: &Say, home: &Path, m: &Machine, in_job: InJob) -> ExitCode {
    let Some((hub, ca)) = desktop_hub(home, m) else {
        say.out(running_key(in_job), &[]);
        return ExitCode::SUCCESS;
    };
    let fingerprint = std::fs::read_to_string(&ca)
        .ok()
        .and_then(|pem| agora_desktop_tunnel::fingerprint(&pem).ok());
    let Some(fingerprint) = fingerprint else {
        return failed(say, &ca.display().to_string());
    };
    match agora_platform::find_desktop_app() {
        Some(app) => match agora_platform::start_desktop_app(&app, &desktop_args(&hub, &ca)) {
            Ok(()) => {
                say.out(
                    key!("frontdoor-desktop-opened"),
                    &[
                        ("app", app.path.display().to_string().into()),
                        ("hub", hub.into()),
                        ("fingerprint", fingerprint.into()),
                    ],
                );
                return ExitCode::SUCCESS;
            }
            Err(e) => say.err(
                key!("frontdoor-desktop-failed"),
                &[
                    ("app", app.path.display().to_string().into()),
                    ("reason", e.to_string().into()),
                ],
            ),
        },
        None => say.out(
            key!("frontdoor-desktop-missing"),
            &[("url", desktop_app_page().into())],
        ),
    }
    if m.has("hub") {
        open(say, home, m, Ui::Web, in_job)
    } else {
        crate::panelcmd::panel(say)
    }
}

/// `agora doctor`'s line on the desktop app (ADR-0048 Amendment F): where it is, or that it is not installed, a warning only when this
/// machine opens it by default (`ui = "desktop"`), with where to get it.
pub(crate) fn desktop_app_checks(chosen: bool) -> Vec<agora_node::doctor::Check> {
    use agora_node::doctor::{Check, Status};
    let check = match agora_platform::find_desktop_app() {
        Some(app) => Check {
            id: "desktop-app",
            status: Status::Ok,
            detail: app.path.display().to_string(),
            args: Vec::new(),
        },
        None => Check {
            id: if chosen {
                "desktop-app-missing"
            } else {
                "desktop-app-none"
            },
            status: if chosen { Status::Warn } else { Status::Ok },
            detail: desktop_app_page(),
            args: Vec::new(),
        },
    };
    vec![check]
}

/// The variable that keeps every Agora command from opening a browser by itself (it prints the address instead).
pub(crate) const NO_BROWSER_ENV: &str = "AGORA_NO_BROWSER";

/// Whether a command may open a browser by itself: on a machine with a screen to show it on (not over SSH, not Linux without a display:
/// [`Ui::default_for`]), outside CI, unless [`NO_BROWSER_ENV`] says no, and, for a command that `needs_terminal`, only for a person at a
/// terminal (`at_terminal`). `agora web` does not need one: a desktop launcher or shortcut runs it without a terminal and must still open
/// the browser. `env` says whether a variable is set to something. Otherwise the command prints the address, which it does in any case.
pub(crate) fn may_open_browser(
    needs_terminal: bool,
    at_terminal: bool,
    env: &dyn Fn(&str) -> bool,
) -> bool {
    (at_terminal || !needs_terminal)
        && !env("CI")
        && !env(NO_BROWSER_ENV)
        && Ui::default_for(env) == Ui::Web
}

/// [`may_open_browser`] for this process: whether standard input is a terminal, and this process's environment.
pub(crate) fn may_open_browser_here(needs_terminal: bool) -> bool {
    may_open_browser(needs_terminal, std::io::stdin().is_terminal(), &|k| {
        std::env::var_os(k).is_some_and(|v| !v.is_empty())
    })
}

/// A failure to take or change a role's lock, said in words: a guard held too long by another process (stopped or hung) is named with
/// its file, anything else is passed on as the reason.
pub(crate) fn lock_failed(say: &Say, lock: &Path, e: &std::io::Error) -> ExitCode {
    let mut guard = lock.as_os_str().to_owned();
    guard.push(".guard");
    let path: Arg = PathBuf::from(guard).display().to_string().into();
    // The refusals of `agora_platform::open_lock_private` / `ensure_private_dir`, named for what they are.
    let id = match e.kind() {
        std::io::ErrorKind::TimedOut => key!("frontdoor-lock-busy"),
        std::io::ErrorKind::InvalidInput => key!("frontdoor-lock-unsafe"),
        std::io::ErrorKind::PermissionDenied => key!("frontdoor-lock-not-yours"),
        _ => return start_failed(say, lock.parent().unwrap_or(lock), e),
    };
    say.err(id, &[("path", path)]);
    ExitCode::from(1)
}

/// [`lock_failed`] after `agora down` stopped (or found ended) the lock's process: a busy guard leaves only its old lock file behind,
/// which the next start replaces, and is said that way.
fn down_lock_failed(say: &Say, lock: &Path, e: &std::io::Error) -> ExitCode {
    if e.kind() != std::io::ErrorKind::TimedOut {
        return lock_failed(say, lock, e);
    }
    let mut guard = lock.as_os_str().to_owned();
    guard.push(".guard");
    say.err(
        key!("down-lock-busy"),
        &[("path", PathBuf::from(guard).display().to_string().into())],
    );
    ExitCode::from(1)
}

/// A start that failed on a write in `dir`: a full, read-only or closed folder is named with what to do (t-13343), anything else is passed
/// on as the reason.
pub(crate) fn start_failed(say: &Say, dir: &Path, e: &std::io::Error) -> ExitCode {
    if let Some((length, limit)) = agora_platform::start_path_limit(dir, e) {
        say.err(
            key!("frontdoor-windows-path"),
            &[("length", length.into()), ("limit", limit.into())],
        );
        return ExitCode::from(1);
    }
    if crate::storagecheck::say_error(say, dir, e) {
        return ExitCode::from(1);
    }
    failed(say, &e.to_string())
}

fn failed(say: &Say, reason: &str) -> ExitCode {
    say.err(key!("frontdoor-failed"), &[("reason", reason.into())]);
    ExitCode::from(1)
}

fn open(say: &Say, home: &Path, m: &Machine, ui: Ui, in_job: InJob) -> ExitCode {
    let (Some(addr), true) = (hub_addr(home, m), m.has("hub")) else {
        // A machine that joined a hub elsewhere has nothing to open here: its window is the hub's.
        say.out(running_key(in_job), &[]);
        return ExitCode::SUCCESS;
    };
    match ui {
        Ui::None => {
            say.out(running_key(in_job), &[]);
            ExitCode::SUCCESS
        }
        Ui::Desktop => open_desktop(say, home, m, in_job),
        Ui::Tui => crate::tuicmd::tui(
            say,
            &Opts {
                hub: Some(addr),
                hub_dir: Some(m.hub_dir.clone()),
                ..Opts::default()
            },
        ),
        Ui::Web => {
            let code = match new_login_code(&m.hub_dir) {
                Ok(c) => c,
                Err(e) => {
                    say.err(key!("frontdoor-web-failed"), &[("reason", e.into())]);
                    return ExitCode::from(1);
                }
            };
            let Some(listen) = own_hub_listener(home, m) else {
                return failed(say, &m.hub_listen);
            };
            let url = web_sign_in_url(listen, &code);
            // No terminal needed: a desktop launcher or shortcut runs `agora web` without one.
            if may_open_browser_here(false) && agora_platform::open_url(&url).is_ok() {
                say.out(key!("frontdoor-web-opened"), &[]);
            } else {
                say.out(key!("frontdoor-web-url"), &[("url", url.into())]);
            }
            // The page is served with Agora's own certificate, so the first thing the person sees is the browser's warning.
            say.out(
                key!("frontdoor-web-certificate"),
                &[(
                    "address",
                    format!("https://{}/", own_hub_authority(listen)).into(),
                )],
            );
            ExitCode::SUCCESS
        }
    }
}

// ----- the roles and their locks -----

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum Role {
    Hub,
    Node,
    /// ADR-0086 step 4: this machine keeps a standby copy of the hub its node follows (`agora hub standby run`).
    Standby,
}

impl Role {
    pub(crate) fn from_name(name: &str) -> Option<Role> {
        match name {
            "hub" => Some(Role::Hub),
            "node" => Some(Role::Node),
            "standby" => Some(Role::Standby),
            _ => None,
        }
    }

    pub(crate) fn name(self) -> &'static str {
        match self {
            Role::Hub => "hub",
            Role::Node => "node",
            Role::Standby => "standby",
        }
    }

    pub(crate) fn lock(self, home: &Path) -> PathBuf {
        home.join("run").join(format!("{}.lock", self.name()))
    }

    pub(crate) fn log(self, home: &Path) -> PathBuf {
        home.join("logs").join(format!("{}.log", self.name()))
    }

    /// The folder this role keeps its data in, as [`command`] starts it.
    pub(crate) fn folder(self, home: &Path, m: &Machine) -> PathBuf {
        match self {
            Role::Hub => m.hub_dir.clone(),
            Role::Node => home.join("data"),
            Role::Standby => home.to_path_buf(),
        }
    }

    /// The sentence naming this role in messages.
    pub(crate) fn label(self, say: &Say) -> String {
        say.text(
            match self {
                Role::Hub => key!("frontdoor-role-hub"),
                Role::Node => key!("frontdoor-role-node"),
                Role::Standby => key!("frontdoor-role-standby"),
            },
            &[],
        )
    }
}

/// A lock file: the process holding a role, when it started (so a reused pid is not mistaken for it), its version and, only for one held
/// in its terminal's job, [`IN_JOB`]. An older version reads the first three words.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct LockInfo {
    pub(crate) pid: u32,
    pub(crate) start: u64,
    version: String,
    /// t-15974: this supervisor could not leave the job of the terminal that started it (Windows) and ends with it. Written with the
    /// process it is about, so it says nothing about any other.
    in_job: bool,
}

/// The word in a lock file for [`LockInfo::in_job`].
const IN_JOB: &str = "in-job";

impl LockInfo {
    pub(crate) fn of(pid: u32) -> Option<LockInfo> {
        Some(LockInfo {
            pid,
            start: agora_platform::process_start_time(pid)?,
            version: env!("CARGO_PKG_VERSION").to_string(),
            in_job: false,
        })
    }

    pub(crate) fn text(&self) -> String {
        let in_job = if self.in_job {
            format!(" {IN_JOB}")
        } else {
            String::new()
        };
        format!("{} {} {}{in_job}\n", self.pid, self.start, self.version)
    }

    fn parse(text: &str) -> Option<LockInfo> {
        let mut w = text.split_whitespace();
        Some(LockInfo {
            pid: w.next()?.parse().ok()?,
            start: w.next()?.parse().ok()?,
            version: w.next().unwrap_or("").to_string(),
            in_job: w.next() == Some(IN_JOB),
        })
    }

    pub(crate) fn alive(&self) -> bool {
        agora_platform::process_start_time(self.pid) == Some(self.start)
    }
}

pub(crate) fn read_lock(path: &Path) -> Option<LockInfo> {
    LockInfo::parse(&std::fs::read_to_string(path).ok()?)
}

/// The live holder of a role's lock, if any.
pub(crate) fn holder(home: &Path, role: Role) -> Option<LockInfo> {
    read_lock(&role.lock(home)).filter(LockInfo::alive)
}

/// The running node's process: the role itself, under a supervisor its `agora` child (the process that starts agents). `None` when
/// no node runs.
pub(crate) fn node_process(home: &Path) -> Option<u32> {
    role_process(home, Role::Node)
}

/// [`node_process`] of any role.
pub(crate) fn role_process(home: &Path, role: Role) -> Option<u32> {
    holder(home, role).map(|l| supervised_child(l.pid).unwrap_or(l.pid))
}

pub(crate) enum Claim {
    /// This process holds the lock now and must start the role.
    Mine,
    /// A live process holds it (a running role, or another `agora` starting it).
    Held,
}

/// Holds `<lock>.guard` exclusively (an OS file lock, released when the returned file is dropped or the process ends). Every change
/// of a role's lock happens under it: taking or replacing it ([`claim`], the front door's handover), and removing it
/// ([`remove_lock_of`]). So a check of what the lock names and the change that follows are one step for every other process: `agora
/// down` can never delete a lock that a new supervisor put in place between its check and its removal (Codex's review of #548).
///
/// The guard and its `run` folder are private (`agora_platform::open_lock_private`, `ensure_private_dir`): another local user can
/// neither hold the guard nor make it land on another file. Waiting for it is bounded ([`GUARD_WAIT`]): a holder that is stopped (or
/// hangs) makes this fail with `TimedOut`, never wait forever.
fn guard(lock: &Path) -> std::io::Result<std::fs::File> {
    guard_within(lock, GUARD_WAIT)
}

/// [`guard`], waiting at most `wait`.
fn guard_within(lock: &Path, wait: Duration) -> std::io::Result<std::fs::File> {
    if let Some(dir) = lock.parent().filter(|d| !d.as_os_str().is_empty()) {
        agora_platform::ensure_private_dir(dir)?;
    }
    let mut path = lock.as_os_str().to_owned();
    path.push(".guard");
    let file = agora_platform::open_lock_private(Path::new(&path))?;
    let end = Instant::now() + wait;
    loop {
        match file.try_lock() {
            Ok(()) => return Ok(file),
            Err(std::fs::TryLockError::WouldBlock) if Instant::now() < end => {
                std::thread::sleep(Duration::from_millis(20));
            }
            Err(std::fs::TryLockError::WouldBlock) => {
                return Err(std::io::Error::from(std::io::ErrorKind::TimedOut))
            }
            Err(std::fs::TryLockError::Error(e)) => return Err(e),
        }
    }
}

/// How long [`guard`] waits for another process to finish changing a role's lock. The longest a holder keeps it is `claim`'s 100 ms
/// pause, so this is only reached when the holder is stopped or hangs.
const GUARD_WAIT: Duration = Duration::from_secs(10);

/// Takes the role's lock for this process, replacing a stale one (its process ended, or its pid now belongs to another process).
pub(crate) fn claim(path: &Path) -> std::io::Result<Claim> {
    let me = LockInfo::of(std::process::id())
        .ok_or_else(|| std::io::Error::other("own start time unknown"))?;
    let _guard = guard(path)?;
    for _ in 0..3 {
        let mut options = std::fs::OpenOptions::new();
        options.write(true).create_new(true);
        match options.open(path) {
            Ok(mut f) => {
                f.write_all(me.text().as_bytes())?;
                return Ok(Claim::Mine);
            }
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => {
                if read_lock(path).is_some_and(|l| l.alive()) {
                    return Ok(Claim::Held);
                }
                // A lock just created and not written yet reads as empty: give its writer a moment before calling it stale.
                std::thread::sleep(Duration::from_millis(100));
                if read_lock(path).is_some_and(|l| l.alive()) {
                    return Ok(Claim::Held);
                }
                let _ = std::fs::remove_file(path);
            }
            Err(e) => return Err(e),
        }
    }
    Ok(Claim::Held)
}

/// Renames a log over 5 MiB to `<log>.1` before a new start.
///
/// Only a plain file in a real folder is renamed: a `logs` folder that is a link (or a log that is one) is left as it is, and the open
/// that follows refuses it (#556), so a rename never lands in another folder.
pub(crate) fn rotate(log: &Path) {
    let real_folder = log.parent().is_none_or(|dir| {
        std::fs::symlink_metadata(dir)
            .is_ok_and(|m| m.is_dir() && !m.file_type().is_symlink() && !is_reparse(&m))
    });
    let plain_big_file = std::fs::symlink_metadata(log)
        .is_ok_and(|m| m.is_file() && !is_reparse(&m) && m.len() > LOG_LIMIT);
    if real_folder && plain_big_file {
        let mut old = log.as_os_str().to_owned();
        old.push(".1");
        let _ = std::fs::rename(log, PathBuf::from(old));
    }
}

/// A Windows junction or other reparse point (which `is_symlink` does not always name); never true elsewhere.
fn is_reparse(m: &std::fs::Metadata) -> bool {
    agora_platform::is_reparse_point(m)
}

/// A live hub's bound address, when its listen record was written since the current lock. A saved `--listen` only takes effect on
/// the next start.
fn running_hub_listener(home: &Path, m: &Machine) -> Option<SocketAddr> {
    let modified = |p: &Path| std::fs::metadata(p).and_then(|d| d.modified()).ok();
    let record = m.hub_dir.join(crate::hubcli::LISTEN_FILE);
    let running =
        holder(home, Role::Hub).is_some() && modified(&record) >= modified(&Role::Hub.lock(home));
    if !running {
        return None;
    }
    std::fs::read_to_string(record).ok()?.trim().parse().ok()
}

/// Where this machine reaches its own hub now, falling back to the saved listener until the running hub records its address.
fn hub_addr(home: &Path, m: &Machine) -> Option<String> {
    running_hub_listener(home, m)
        .and_then(|addr| crate::hubcli::local_dial_addr(&addr.to_string()))
        .or_else(|| m.local_addr())
}

/// The host and port of a URL that reaches this machine's own hub on `listen`, for its node, its browser and its desktop app alike: a
/// wildcard listener or the default IPv4 loopback is reached through the certificate's `localhost` name. A specific address other
/// than that must be dialled at that address, which the leaf names when the hub binds (t-5316: `localhost` reaches nothing there).
fn own_hub_authority(listen: SocketAddr) -> String {
    if listen.ip().is_unspecified() || listen.ip() == IpAddr::V4(Ipv4Addr::LOCALHOST) {
        format!("localhost:{}", listen.port())
    } else {
        agora_protocol::dial::url_authority(&listen.to_string())
    }
}

fn own_hub_url(listen: SocketAddr) -> String {
    format!("wss://{}", own_hub_authority(listen))
}

/// The address this machine's hub listens on: the running hub's, else the saved one, else the default IPv4 loopback on the saved port.
fn own_hub_listener(home: &Path, m: &Machine) -> Option<SocketAddr> {
    running_hub_listener(home, m)
        .or_else(|| m.hub_listen.parse().ok())
        .or_else(|| Some(SocketAddr::new(IpAddr::V4(Ipv4Addr::LOCALHOST), m.port()?)))
}

/// The address `agora web` opens or prints: the hub's own page, with the one-time sign-in code in the fragment, which the browser
/// never sends; the page trades it for a session at once.
fn web_sign_in_url(listen: SocketAddr, code: &str) -> String {
    format!("https://{}/#code={code}", own_hub_authority(listen))
}

/// Keep the managed node's route in step with its own hub once the new listener is bound. The link's guard serializes this with
/// enrollment and takeover. A link to another CA still belongs to that hub.
pub(crate) fn update_local_link(
    home: &Path,
    hub_dir: &Path,
    listen: SocketAddr,
    ca_pem: &str,
) -> std::io::Result<()> {
    let dir = home.join("link");
    if !dir.join("node-id").exists()
        || !load(home).is_some_and(|m| m.has("hub") && m.has("node") && m.hub_dir == hub_dir)
    {
        return Ok(());
    }
    let held = crate::hubcli::hold_link(&dir)?;
    let ca = held.dir().join("ca.pem");
    let url = held.dir().join("url");
    let read = |path: &Path| {
        String::from_utf8(agora_platform::read_small_regular_file_no_follow(
            path,
            64 * 1024,
        )?)
        .map_err(|error| std::io::Error::new(std::io::ErrorKind::InvalidData, error))
    };
    if held.dir().join("node-id").exists() && read(&ca)?.trim() == ca_pem.trim() {
        let next = own_hub_url(listen);
        if read(&url)?.trim() != next {
            agora_platform::write_private(&url, next.as_bytes())?;
        }
    }
    Ok(())
}

/// Whether a node is at `socket`: it answers, or something took the connection and says nothing for two seconds (F518977: a node that
/// hangs is there, and must not be waited for without end).
pub(crate) fn node_is_there(socket: &Path) -> bool {
    match agora_node::control::Client::connect_within(socket, Duration::from_secs(2)) {
        Ok(_) => true,
        Err(e) => e.kind() == std::io::ErrorKind::TimedOut,
    }
}

/// Whether the role answers: the hub at its address, the node on its control socket.
pub(crate) fn role_answers(home: &Path, m: &Machine, role: Role) -> bool {
    match role {
        Role::Hub => hub_addr(home, m)
            .and_then(|a| a.parse().ok())
            .is_some_and(answers),
        Role::Node => node_is_there(&home.join("node.sock")),
        // The standby listens on nothing: nothing answers for it (its supervisor's lock says it runs, [`ensure`]); a supervisor never
        // takes it for one started elsewhere.
        Role::Standby => false,
    }
}

/// The command line that runs `role` (what its supervisor runs).
pub(crate) fn command(
    home: &Path,
    m: &Machine,
    role: Role,
) -> std::io::Result<std::process::Command> {
    let mut cmd = std::process::Command::new(agora_platform::own_program()?);
    cmd.env("AGORA_HOME", home).current_dir(home);
    match role {
        Role::Hub => {
            cmd.args(["hub", "run", "--listen", &m.hub_listen, "--hub-dir"])
                .arg(&m.hub_dir);
            for n in &m.hub_names {
                cmd.args(["--name", n]);
            }
        }
        Role::Node => {
            cmd.args(["node", "run"]);
            for p in &m.node_projects {
                cmd.arg("--project").arg(p);
            }
            // ADR-0062 item 4: the agents that were running come back when the node starts again (also under a supervisor or a
            // service, which run this same command).
            if m.resume == Some(true) {
                cmd.args(["--resume", "auto"]);
            }
        }
        Role::Standby => {
            cmd.args(["hub", "standby", "run"]);
        }
    }
    Ok(cmd)
}

/// The command line of `role`'s supervisor (`agora supervise <role>`), which runs [`command`] and starts it again after a crash.
/// The supervisor waits only for this process (`--handoff PID:START`, the holder of the lock now) to hand the lock over; any other
/// holder makes it refuse at once, so a supervisor never takes a lock that `agora down` just freed.
/// `resume` (ADR-0062 item 4): `--resume auto|ask` for this run instead of the machine file's setting.
fn supervisor_command(
    home: &Path,
    role: Role,
    resume: Option<bool>,
) -> std::io::Result<std::process::Command> {
    let me = LockInfo::of(std::process::id())
        .ok_or_else(|| std::io::Error::other("own start time unknown"))?;
    let mut cmd = std::process::Command::new(agora_platform::own_program()?);
    cmd.env("AGORA_HOME", home)
        .current_dir(home)
        .args(["supervise", role.name(), "--handoff"])
        .arg(format!("{}:{}", me.pid, me.start));
    if let Some(r) = resume {
        cmd.args(["--resume", if r { "auto" } else { "ask" }]);
    }
    Ok(cmd)
}

/// An expired or not-yet-valid certificate can be our own, including when the clock is off.
fn refused_answerer(err: &std::io::Error) -> Answerer {
    use tokio_rustls::rustls::{CertificateError as Cert, Error};
    match err.get_ref().and_then(|e| e.downcast_ref::<Error>()) {
        Some(Error::InvalidCertificate(
            Cert::Expired
            | Cert::ExpiredContext { .. }
            | Cert::NotValidYet
            | Cert::NotValidYetContext { .. },
        )) => Answerer::Unknown,
        Some(Error::InvalidCertificate(
            Cert::NotValidForName | Cert::NotValidForNameContext { .. },
        )) => Answerer::OwnOtherName,
        Some(_) => Answerer::Other,
        None => Answerer::Silent,
    }
}

/// A hub started by hand writes its bound address but holds no supervisor lock. The address
/// outlives it. Check the server against this home's CA without sending a client identity or
/// application data. None means a local problem prevented the check, so keep the usual startup path.
fn manual_hub(m: &Machine) -> Option<bool> {
    let listen = m.hub_listen.parse().ok()?;
    let addr = m.local_addr()?;
    addr.parse::<SocketAddr>().ok()?;
    if crate::hubcli::own_hub_addr(&m.hub_dir).as_ref() != Some(&addr) {
        return Some(false);
    }
    match who_answers(m, listen) {
        Answerer::Own => Some(true),
        Answerer::OwnOtherName | Answerer::Other | Answerer::Silent => Some(false),
        Answerer::NoCa | Answerer::Unknown => None,
    }
}

/// Whether the hub of `m` answers at its own address, with the certificate of this folder's CA.
pub(crate) fn own_hub_answers(m: &Machine) -> bool {
    manual_hub(m) == Some(true)
}

/// Who answers at the address this machine's hub listens on (or should), by the certificate shown there and this home's CA.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Answerer {
    /// This home's hub.
    Own,
    /// A certificate of this home's CA for another name.
    OwnOtherName,
    /// Another home's hub, or another program.
    Other,
    /// It took the connection and said nothing for three seconds, or closed it: another program, or a hub that starts or ends.
    Silent,
    /// This home has no CA yet: its hub makes one before it listens.
    NoCa,
    /// A local problem kept it from being checked (or a certificate out of its time, which can be our own).
    Unknown,
}

fn who_answers(m: &Machine, listen: SocketAddr) -> Answerer {
    if !m.hub_dir.join("ca.pem").exists() {
        return Answerer::NoCa;
    }
    check_answerer(m, listen).unwrap_or(Answerer::Unknown)
}

/// The check of [`who_answers`], without sending a client identity or application data. `None`: it could not be made.
fn check_answerer(m: &Machine, listen: SocketAddr) -> Option<Answerer> {
    use std::sync::Arc;
    use tokio_rustls::rustls::{
        self,
        pki_types::{pem::PemObject, CertificateDer, ServerName},
    };

    let addr: SocketAddr = crate::hubcli::local_dial_addr(&listen.to_string())?
        .parse()
        .ok()?;
    let pem = std::fs::read(m.hub_dir.join("ca.pem")).ok()?;
    let mut roots = rustls::RootCertStore::empty();
    for cert in CertificateDer::pem_slice_iter(&pem) {
        roots.add(cert.ok()?).ok()?;
    }
    if roots.is_empty() {
        return None;
    }
    let cfg = rustls::ClientConfig::builder_with_provider(Arc::new(
        rustls::crypto::ring::default_provider(),
    ))
    .with_safe_default_protocol_versions()
    .ok()?
    .with_root_certificates(roots)
    .with_no_client_auth();
    let connector = tokio_rustls::TlsConnector::from(Arc::new(cfg));
    let name = if listen.ip().is_unspecified() || listen.ip() == IpAddr::V4(Ipv4Addr::LOCALHOST) {
        ServerName::try_from("localhost").ok()?
    } else {
        ServerName::from(listen.ip())
    };
    // ensure can also run from a takeover inside another runtime.
    std::thread::Builder::new()
        .name("agora-hub-check".into())
        .spawn(move || {
            let rt = tokio::runtime::Builder::new_current_thread()
                .enable_all()
                .build()
                .ok()?;
            rt.block_on(async {
                let check = async {
                    let tcp = tokio::net::TcpStream::connect(addr).await.ok()?;
                    match connector.connect(name, tcp).await {
                        Ok(_) => Some(Answerer::Own),
                        Err(e) => Some(refused_answerer(&e)),
                    }
                };
                tokio::time::timeout(Duration::from_secs(3), check)
                    .await
                    .unwrap_or(Some(Answerer::Silent))
            })
        })
        .ok()?
        .join()
        .ok()?
}

/// How long [`ends_after_its_supervisor`] gives a role to end.
const ORPHAN_WAIT: Duration = Duration::from_secs(10);

/// Whether a role that answers although no live process holds its lock was the ended supervisor's and is gone now (or another `agora` has
/// started it again). A role ends with its supervisor ([`agora_platform::spawn_bound`]), but what it had open goes on answering for a
/// moment: taken for a running role, nothing would be started and nothing would run a moment later. One started by hand (`agora node run`)
/// takes no lock: it still answers after [`ORPHAN_WAIT`] beside a dead supervisor's lock, which is then removed, so this waits only once.
fn ends_after_its_supervisor(home: &Path, m: &Machine, role: Role) -> bool {
    let lock = role.lock(home);
    let Some(dead) = read_lock(&lock).filter(|l| !l.alive()) else {
        return false;
    };
    let data = home.join("data");
    let end = Instant::now() + ORPHAN_WAIT;
    // Two looks in a row: a busy machine's one missed answer must not start a second role beside one that runs.
    let mut missed = false;
    while Instant::now() < end {
        std::thread::sleep(Duration::from_millis(100));
        let gone =
            !role_answers(home, m, role) && (role != Role::Node || !crate::node_holds_data(&data));
        if holder(home, role).is_some() || (gone && missed) {
            return true;
        }
        missed = gone;
    }
    // Left where it is when it cannot be removed: the next start waits again.
    let _ = remove_lock_of(&lock, &dead);
    false
}

/// Starts `role` detached under its supervisor unless it runs already, then waits for it to answer. The lock is this process's
/// until the supervisor's id replaces it; the supervisor waits for that before it starts the role.
pub(crate) fn ensure(
    say: &Say,
    home: &Path,
    m: &Machine,
    role: Role,
    resume: Option<bool>,
) -> Result<InJob, ExitCode> {
    bring_up(say, home, m, role, resume, InJob::default()).map_err(|e| e.said(say, m))
}

/// t-15858: whether a role that runs could not leave the job of the terminal that started it (Windows), so it ends when that terminal
/// closes: one started now, or (t-15974) one found running, whose lock says so. The last line then keeps that warning
/// instead of promising it keeps running.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(crate) struct InJob(pub(crate) bool);

impl InJob {
    fn or(self, other: InJob) -> InJob {
        InJob(self.0 || other.0)
    }
}

/// The last line of a start: that Agora runs, and, when a role stayed in its terminal's job, that it ends with that terminal.
fn running_key(in_job: InJob) -> &'static str {
    if in_job.0 {
        key!("frontdoor-running-in-job")
    } else {
        key!("frontdoor-running")
    }
}

/// Why [`bring_up`] did not bring a role up.
enum NotUp {
    /// The hub's address is in use by another home's hub or another program. Not said yet.
    AddressTaken,
    /// Already said to the person.
    Said(ExitCode),
}

impl From<ExitCode> for NotUp {
    fn from(code: ExitCode) -> NotUp {
        NotUp::Said(code)
    }
}

impl NotUp {
    /// Says what was not said yet; the exit code.
    fn said(self, say: &Say, m: &Machine) -> ExitCode {
        match self {
            NotUp::AddressTaken => {
                say.err(
                    key!("frontdoor-address-busy"),
                    &[("addr", m.hub_listen.clone().into())],
                );
                ExitCode::from(1)
            }
            NotUp::Said(code) => code,
        }
    }
}

/// Ends the supervisor this process has just started, and its role with it, without a word.
fn end_own_start(lock: &Path) {
    let Some(l) = read_lock(lock) else {
        return;
    };
    let _ = agora_platform::terminate_if_started(l.pid, l.start);
    let end = Instant::now() + Duration::from_secs(10);
    while l.alive() && Instant::now() < end {
        std::thread::sleep(Duration::from_millis(50));
    }
    if !l.alive() {
        let _ = remove_lock_of(lock, &l);
    }
}

/// Whether `records` shows this hub start (at or after `started_at_ms`) refused because its
/// listen address was in use (`EXIT_ADDR_IN_USE`, `t-19412`).
fn lost_its_address(records: &[crate::supervise::Record], started_at_ms: u64) -> bool {
    records.last().is_some_and(|r| {
        r.at >= started_at_ms
            && r.kind == "refused"
            && r.end.signal == 0
            && r.end.code == i32::from(crate::hubcli::EXIT_ADDR_IN_USE)
    })
}

/// [`ensure`], leaving it to the caller to say that the hub's address is taken. `told`: this start has already told the person that the
/// role ends with its terminal.
fn bring_up(
    say: &Say,
    home: &Path,
    m: &Machine,
    role: Role,
    resume: Option<bool>,
    told: InJob,
) -> Result<InJob, NotUp> {
    let lock = role.lock(home);
    let log = role.log(home);
    let unheld = holder(home, role).is_none();
    let dead_lock = read_lock(&lock).is_some_and(|l| !l.alive());
    let node_holds = role == Role::Node && dead_lock && crate::node_holds_data(&home.join("data"));
    let answers = unheld
        && (role_answers(home, m, role) || node_holds)
        && !ends_after_its_supervisor(home, m, role);
    if answers && role == Role::Hub && manual_hub(m) == Some(false) && holder(home, role).is_none()
    {
        return Err(NotUp::AddressTaken);
    }
    let mut started_here = false;
    let mut started_at_ms: u64 = 0;
    let mut in_job = InJob::default();
    if unheld && !answers {
        let mine = claim(&lock).map_err(|e| lock_failed(say, &lock, &e))?;
        if let Claim::Mine = mine {
            started_here = true;
            started_at_ms = u64::try_from(
                std::time::SystemTime::now()
                    .duration_since(std::time::UNIX_EPOCH)
                    .unwrap_or_default()
                    .as_millis(),
            )
            .unwrap_or(u64::MAX);
            say.out(
                key!("frontdoor-starting"),
                &[("role", role.label(say).into())],
            );
            rotate(&log);
            let started = supervisor_command(home, role, resume)
                .and_then(|mut c| agora_platform::spawn_detached(&mut c, &log))
                .map(|d| {
                    if d.in_job {
                        in_job = InJob(true);
                        // Windows: the terminal's job would not let it go, so closing that terminal ends it. Said here and in its log.
                        let text = in_job_text(say, role);
                        crate::err_line(&text);
                        let _ = agora_platform::open_append_private(&log)
                            .and_then(|mut f| writeln!(f, "{text}"));
                    }
                    d.pid
                })
                .and_then(|pid| {
                    LockInfo::of(pid).ok_or_else(|| std::io::Error::other("ended at once"))
                })
                .and_then(|mut l| {
                    l.in_job = in_job.0;
                    let _guard = guard(&lock)?;
                    // Without its syncs (F518964): the supervisor waits for it, and a lock names nobody after a power cut.
                    agora_platform::write_private_quick(&lock, l.text().as_bytes())
                });
            if let Err(e) = started {
                // Only this process's own lock: a supervisor may hold it by now.
                if let Some(me) = LockInfo::of(std::process::id()) {
                    // A stale lock of its own is harmless (the next start takes it over), so a busy guard is not a second failure here.
                    let _ = remove_lock_of(&lock, &me);
                }
                // The log refused (a link, a second name, another user's file): said in words, with its path.
                if matches!(
                    e.kind(),
                    std::io::ErrorKind::InvalidInput | std::io::ErrorKind::PermissionDenied
                ) {
                    say.err(
                        key!("supervise-log-link"),
                        &[("log", log.display().to_string().into())],
                    );
                    return Err(ExitCode::from(1).into());
                }
                if crate::storagecheck::say_error(say, home, &e) {
                    return Err(ExitCode::from(1).into());
                }
                say.err(
                    key!("frontdoor-not-ready"),
                    &[
                        ("role", role.label(say).into()),
                        ("seconds", (WAIT.as_secs() as i64).into()),
                        ("log", log.display().to_string().into()),
                    ],
                );
                return Err(failed(say, &e.to_string()).into());
            }
        }
    }
    let end = Instant::now() + WAIT;
    // The standby answers nothing: it is up once its supervisor holds the lock.
    let ready =
        || role_answers(home, m, role) || (role == Role::Standby && holder(home, role).is_some());
    let mut silent = false;
    loop {
        // A process that ended will not answer: said now instead of at the end of the wait. Seen before the look at the address, never
        // after it: this start's hub ends when another one took the port, and that one answers from then on. (On Windows a look at a port
        // nobody listens on takes half a second, long enough for both to happen in it.)
        let ended = read_lock(&lock).is_some_and(|l| !l.alive());
        // t-19412: when this start's hub ended with EXIT_ADDR_IN_USE, advance to the next port
        // instead of probing who answers afterwards.
        if ended
            && started_here
            && role == Role::Hub
            && lost_its_address(&crate::supervise::read_record(home, role), started_at_ms)
        {
            end_own_start(&lock);
            return Err(NotUp::AddressTaken);
        }
        if ready() {
            // Something answers at the hub's address; whose it is, its certificate says. Two homes started in the same second can have
            // chosen one port: only one of their hubs gets it, and the other home must not take that one for its own.
            // Looked at where this home's hub listens now, which is not the saved address while a new one waits for the next start.
            let listen = own_hub_listener(home, m).filter(|_| role == Role::Hub);
            match listen.map(|l| who_answers(m, l)) {
                Some(Answerer::Other) => {
                    if started_here {
                        end_own_start(&lock);
                    }
                    return Err(NotUp::AddressTaken);
                }
                // The hub started here has ended, and something is there all the same: another's, however slow its answer.
                Some(Answerer::Silent | Answerer::NoCa) if ended && started_here => {
                    end_own_start(&lock);
                    return Err(NotUp::AddressTaken);
                }
                // One that ran before this start is up, as slow as a loaded machine may make its answer; only one started here is waited for.
                Some(Answerer::Silent) if !started_here && silent => break,
                Some(Answerer::Silent) => silent = true,
                Some(Answerer::NoCa) if running_hub_listener(home, m).is_some() => break,
                Some(Answerer::NoCa) => {}
                _ => break,
            }
        }
        // One found here that waits for free space (a service's) goes on by itself: said at once.
        if !started_here {
            if let Some(l) = holder(home, role).filter(|l| waits_for_space(home, m, role, l)) {
                waiting_space_line(say, role, l.pid);
                return Err(ExitCode::from(1).into());
            }
        }
        // One found here that was just ending (its supervisor killed a moment ago) is no failed start: it is started now.
        if ended && !started_here {
            return bring_up(say, home, m, role, resume, told).map(|j| j.or(in_job));
        }
        if ended || Instant::now() > end {
            say.err(
                key!("frontdoor-not-ready"),
                &[
                    ("role", role.label(say).into()),
                    ("seconds", (WAIT.as_secs() as i64).into()),
                    ("log", log.display().to_string().into()),
                ],
            );
            // Still running: it can be waiting for a folder that gives no answer, up to 50 s.
            if !ended && role == Role::Node {
                say.err(key!("frontdoor-node-still-starting"), &[]);
            }
            return Err(ExitCode::from(1).into());
        }
        std::thread::sleep(Duration::from_millis(100));
    }
    // The standby answers nothing: its supervisor still holding the lock a moment later is what says it started (one that ends at once
    // does not count).
    if role == Role::Standby {
        std::thread::sleep(Duration::from_millis(300));
        if holder(home, role).is_none() {
            say.err(
                key!("frontdoor-not-ready"),
                &[
                    ("role", role.label(say).into()),
                    ("seconds", (WAIT.as_secs() as i64).into()),
                    ("log", log.display().to_string().into()),
                ],
            );
            return Err(ExitCode::from(1).into());
        }
    }
    // t-15974: one found running that ends with the terminal that started it is said again, or the last line would promise otherwise.
    if !started_here && holder(home, role).is_some_and(|l| l.in_job) {
        in_job = InJob(true);
        if !told.0 {
            crate::err_line(&in_job_text(say, role));
        }
    }
    Ok(in_job)
}

/// The sentence that `role` ends with the terminal that started it.
fn in_job_text(say: &Say, role: Role) -> String {
    say.text(
        key!("frontdoor-in-job"),
        &[("role", role.label(say).into())],
    )
}

/// Brings up what the machine remembers: the hub, the node's enrollment with it (the first time), the node, and waits until the node
/// shows up at the hub.
/// `resume`: `agora --resume ask|auto` for this run, passed to the node's supervisor (only a node started now uses it).
fn up(say: &Say, home: &Path, m: &Machine, resume: Option<bool>) -> Result<InJob, ExitCode> {
    up_after(say, home, m, resume, InJob::default())
}

/// [`up`], where `hub`: this start brought the hub up already, and told the person when it ends with its terminal.
fn up_after(
    say: &Say,
    home: &Path,
    m: &Machine,
    resume: Option<bool>,
    hub: InJob,
) -> Result<InJob, ExitCode> {
    prepare(say, home, m)?;
    let mut in_job = hub;
    if m.has("hub") {
        let up = bring_up(say, home, m, Role::Hub, None, hub).map_err(|e| e.said(say, m))?;
        in_job = in_job.or(up);
    }
    if m.has("node") {
        if m.has("hub") && !crate::hubcli::link_dir().join("node-id").exists() {
            enroll_self(say, home, m)?;
        }
        in_job = in_job.or(ensure(say, home, m, Role::Node, resume)?);
        if m.has("hub") {
            wait_linked(say, home, m)?;
        }
    }
    // ADR-0086 step 4: the standby copy, on a machine whose node is enrolled (`agora hub standby enable` lists it).
    // Optional: a standby that does not start is said (by `ensure`) and never keeps the window from opening.
    if m.has("standby") && crate::hubcli::link_dir().join("node-id").exists() {
        if let Ok(j) = ensure(say, home, m, Role::Standby, None) {
            in_job = in_job.or(j);
        }
    }
    Ok(in_job)
}

/// [`up`] at the end of a first run, whose port was chosen by looking (`free_port`): one that somebody else took before the hub listened
/// is replaced by the next free one, in `m` and in its file. Only here: nobody has been given the address yet.
fn first_up(
    say: &Say,
    home: &Path,
    m: &mut Machine,
    resume: Option<bool>,
) -> Result<InJob, ExitCode> {
    let mut chosen = m.clone();
    let mut in_job = InJob::default();
    if chosen.has("hub") {
        prepare(say, home, &chosen)?;
        let mut left = FIRST_PORTS;
        loop {
            match bring_up(say, home, &chosen, Role::Hub, None, InJob::default()) {
                Ok(j) => {
                    in_job = j;
                    break;
                }
                Err(NotUp::AddressTaken) if left > 0 => {
                    left -= 1;
                    let next = chosen.hub_listen.parse::<SocketAddr>().ok().and_then(|a| {
                        let port = free_port(a.ip(), a.port().checked_add(1)?)?;
                        Some(SocketAddr::new(a.ip(), port))
                    });
                    let Some(next) = next else {
                        return Err(NotUp::AddressTaken.said(say, &chosen));
                    };
                    chosen.hub_listen = next.to_string();
                    save(home, &chosen).map_err(|e| start_failed(say, home, &e))?;
                }
                Err(e) => return Err(e.said(say, &chosen)),
            }
        }
    }
    *m = chosen;
    up_after(say, home, m, resume, in_job)
}

/// How many times a first run goes on to another port.
const FIRST_PORTS: usize = 10;

/// Agora's folders, and the check of the hub's address, before anything is started.
fn prepare(say: &Say, home: &Path, m: &Machine) -> Result<(), ExitCode> {
    // t-5219 F2560: Agora's folder is made (or closed) as the person's only before anything is put in it.
    crate::private_home(home);
    for d in ["logs", "run"] {
        std::fs::create_dir_all(home.join(d)).map_err(|e| start_failed(say, home, &e))?;
    }
    if m.has("hub") {
        // ADR-0067: the hub is never started on a public address without the screen password; said here, in words, instead of in a log.
        crate::remotecmd::check_listen(say, &m.hub_dir, &m.hub_listen)?;
    }
    Ok(())
}

/// Enrolls this machine's node with this machine's own hub: a one-time code made here and used at once, never shown. Nothing is enrolled
/// when the link folder got a link since `up` looked (another `agora` started at the same time, audit F1030): the look is made again,
/// and the enrollment and the save follow it, under the folder's guard.
fn enroll_self(say: &Say, home: &Path, m: &Machine) -> Result<(), ExitCode> {
    let (Some(listen), Ok(ca_pem)) = (
        running_hub_listener(home, m).or_else(|| m.hub_listen.parse().ok()),
        std::fs::read_to_string(m.hub_dir.join("ca.pem")),
    ) else {
        return Err(failed(say, &m.hub_dir.join("ca.pem").display().to_string()));
    };
    let code = new_enrollment_code(&m.hub_dir).map_err(|e| failed(say, &e))?;
    let id = node_id_from(agora_platform::hostname());
    match enroll_unless_linked(&own_hub_url(listen), &ca_pem, &code, &id) {
        Ok(_) => Ok(()),
        Err(
            EnrollFailure::Refused(code)
            | EnrollFailure::Other(code)
            | EnrollFailure::NotSaved(code)
            | EnrollFailure::Link(code),
        ) => Err(failed(say, &code)),
        Err(EnrollFailure::Ended(e)) => Err(failed(say, &crate::trustcli::link_reason(say, e))),
        Err(EnrollFailure::AnswerInvalid(what)) => {
            say.err(key!("cli-enroll-answer-invalid"), &[("what", what.into())]);
            Err(ExitCode::from(1))
        }
    }
}

/// Waits until this machine's own hub sees the node online (when the node is linked to it).
fn wait_linked(say: &Say, home: &Path, m: &Machine) -> Result<(), ExitCode> {
    let (Ok(Some((node_id, link))), Some(addr), Ok(ca_pem)) = (
        crate::hubcli::load_link(home.join("node.sock")),
        hub_addr(home, m),
        std::fs::read_to_string(m.hub_dir.join("ca.pem")),
    ) else {
        return Ok(());
    };
    // The pinned CA identifies this hub even while the node's saved destination still names the previous listener.
    if link.ca_pem.trim() != ca_pem.trim() {
        return Ok(());
    }
    let hub = Hub { addr, ca_pem };
    let end = Instant::now() + WAIT;
    let mut answered = false;
    let mut token: Option<String> = None;
    while Instant::now() < end {
        if token.is_none() {
            token = new_login_code(&m.hub_dir)
                .ok()
                .and_then(|c| sign_in(&hub, &c).ok());
        }
        if let Some(t) = &token {
            if let Ok(mut s) = Session::connect(&hub, t) {
                let until = Instant::now() + Duration::from_secs(2);
                while Instant::now() < until {
                    if let Update::Snapshot(snap) = s.next(Duration::from_millis(500)) {
                        answered = true;
                        if snap.nodes.iter().any(|n| n.node_id == node_id && n.online) {
                            return Ok(());
                        }
                        break;
                    }
                }
            }
        }
        std::thread::sleep(Duration::from_millis(300));
    }
    say.err(
        key!("frontdoor-not-linked"),
        &[
            ("seconds", (WAIT.as_secs() as i64).into()),
            ("log", Role::Node.log(home).display().to_string().into()),
        ],
    );
    // A snapshot proves only that the hub answered. Neither a timeout nor a missing name proves it forgot this node.
    if answered && may_need_link_help(LinkState::read(&home.join("data"))) {
        say.err(key!("frontdoor-hub-answered"), &[]);
        link_help(say, &m.hub_dir, hub.addr, true);
    }
    Err(ExitCode::from(1))
}

/// Show one path as an argument in the shell used by the install guide.
pub(crate) fn shell_path(folder: &Path) -> String {
    let path = folder.to_string_lossy();
    if agora_platform::SHELL_SCRIPTS_RUN {
        return format!("'{}'", path.replace('\'', "'\\''"));
    }
    // PowerShell also treats typographic quotes as delimiters. Keep the expression a single argument.
    let mut quoted = String::new();
    let mut expression = false;
    for c in path.chars() {
        match c {
            '\'' => quoted.push_str("''"),
            '‘' | '’' | '‚' | '‛' => {
                expression = true;
                quoted.push_str(&format!("' + [char]{} + '", c as u32));
            }
            _ => quoted.push(c),
        }
    }
    if expression {
        format!("('{quoted}')")
    } else {
        format!("'{quoted}'")
    }
}

fn link_help(say: &Say, dir: &Path, address: String, error: bool) {
    let line = |key: &str, args: &[(&str, Arg)]| {
        if error {
            say.err(key, args);
        } else {
            say.out(key, args);
        }
    };
    line(key!("frontdoor-check-import-link"), &[]);
    line(
        key!("frontdoor-import-pair"),
        &[("dir", shell_path(dir).into())],
    );
    line(
        key!("frontdoor-import-join"),
        &[("address", address.into())],
    );
    line(key!("frontdoor-import-restart"), &[]);
}

/// Keep the usual diagnostic for a refusal, a certificate or network problem, or an unknown state.
fn may_need_link_help(state: Option<LinkState>) -> bool {
    matches!(
        state,
        Some(LinkState::Down {
            code: link_state::OTHER | link_state::CLOSED,
            ..
        })
    )
}

/// Import moves only the database. Read settings without changing permissions or starting anything here.
pub(crate) fn after_import(say: &Say, home: &Path, dir: &Path) {
    let machine = std::fs::read_to_string(machine_path(home))
        .ok()
        .and_then(|text| Machine::parse(&text));
    let same = |other: &Path| {
        dir == other
            || std::fs::canonicalize(dir)
                .is_ok_and(|d| std::fs::canonicalize(other).is_ok_and(|o| o == d))
    };
    if let Some(m) = machine.filter(|m| m.has("hub") && same(&m.hub_dir)) {
        say.out(key!("cli-hub-import-configured"), &[]);
        if m.has("node") && home.join("link/node-id").is_file() {
            if let Some(address) = m.local_addr() {
                link_help(say, &m.hub_dir, address, false);
            }
        }
        return;
    }
    let key = if same(&home.join("hub")) && !machine_path(home).exists() {
        key!("cli-hub-import-no-setup")
    } else {
        key!("cli-hub-import-other-dir")
    };
    say.out(key, &[]);
    say.out(
        key!("cli-hub-import-manual"),
        &[("dir", shell_path(dir).into())],
    );
}

// ----- status and down -----

/// What the node says when `agora status` asks for its agents.
enum Agents {
    Running(i64),
    /// It answered without a list: it refused the token or the command.
    Unsaid,
    /// No connection, or no answer within [`AGENTS_WAIT`]: the system also takes a connection for a node that never looks at it.
    Silent,
}

const AGENTS_WAIT: Duration = Duration::from_secs(5);

/// The number of agents running on the node, if it says so in time.
fn agents_running(home: &Path) -> Agents {
    let socket = home.join("node.sock");
    let (tx, rx) = std::sync::mpsc::channel();
    // On a thread of its own: the list has no limit of its own. The thread ends with this command.
    std::thread::spawn(move || {
        let said = agora_node::control::Client::connect_within(&socket, AGENTS_WAIT)
            .and_then(|mut c| c.call(Cmd::AgentList(v1::AgentList::default())));
        let _ = tx.send(match said {
            Ok(Ok(v1::CommandOk {
                result: Some(Ok_::AgentList(list)),
            })) => Agents::Running(list.agents.iter().filter(|a| a.running).count() as i64),
            Ok(_) => Agents::Unsaid,
            Err(e) if e.kind() == std::io::ErrorKind::PermissionDenied => Agents::Unsaid,
            Err(_) => Agents::Silent,
        });
    });
    rx.recv_timeout(AGENTS_WAIT).unwrap_or(Agents::Silent)
}

/// A line under a role in `agora status`, indented under it.
fn detail(say: &Say, id: &str, args: &[(&str, Arg)]) {
    crate::out_line(&format!("  {}", say.text(id, args)));
}

/// t-8835: said when a running service reports a version other than the installed program's, so a person can tell whether an update took
/// effect. Nothing for the same version, for a version not known (`None`, or a word that is not a version) or for no installed version; and
/// it never says the two cannot work together: a difference only means the running one has not restarted yet, or (F519250, `root_copy`,
/// asked only when there is a difference) that its login service runs the root-owned copy, which a restart does not renew.
pub(crate) fn older_build_line(
    say: &Say,
    running: Option<&str>,
    installed: &str,
    root_copy: impl FnOnce() -> Option<crate::rootstepcmd::RootCopy>,
) -> Option<String> {
    use crate::rootstepcmd::RootCopy;
    let running = running.filter(|v| agora_protocol::release::version_shape(v))?;
    if !agora_protocol::release::version_shape(installed) || running == installed {
        return None;
    }
    Some(say.text(
        match root_copy() {
            None => key!("status-running-other-build"),
            Some(RootCopy::Behind) => key!("status-running-other-build-root"),
            Some(RootCopy::Stuck) => key!("status-running-other-build-root-stuck"),
        },
        &[("running", running.into()), ("installed", installed.into())],
    ))
}

/// A line already rendered, indented under its role.
fn detail_text(line: &str) {
    crate::out_line(&format!("  {line}"));
}

/// The hub and id [`link_line`] names: while the link is up, the hub it is open to (`connected`). A machine enrolled with another hub
/// keeps its open link until its node starts again, so the hub it is set up for (`set_up`) would be said as connected before it is.
fn shown_link(
    set_up: Option<(String, String)>,
    state: Option<&LinkState>,
    connected: Option<(String, String)>,
) -> Option<(String, String)> {
    let set_up = set_up?;
    let open = connected.filter(|_| matches!(state, Some(LinkState::Up)));
    Some(open.unwrap_or(set_up))
}

/// The node's hub line in `agora status`. `link`: the hub and the id this machine is enrolled as, `None` when it is not enrolled.
/// `state`: `None` while the node is not running (nothing is said about a link that cannot be up), `Some(None)` for a node that
/// does not report its link (one started by an earlier version). "Connected" only for a link that is up now, never for the hub the
/// machine is merely configured for. `macos`: the pointer to the Local Network permission is added where the system blocks the way.
pub(crate) fn link_line(
    say: &Say,
    link: Option<(String, String)>,
    state: Option<Option<LinkState>>,
    macos: bool,
) -> Option<String> {
    let Some((hub, id)) = link else {
        return Some(say.text(key!("status-node-not-linked"), &[]));
    };
    let args = |reason: &str| -> Vec<(&str, Arg)> {
        vec![
            ("hub", hub.clone().into()),
            ("reason", reason.to_string().into()),
        ]
    };
    Some(match state? {
        None => say.text(key!("status-node-link-unknown"), &args("")),
        Some(LinkState::Up) => say.text(
            key!("status-node-linked"),
            &[("hub", hub.clone().into()), ("id", id.into())],
        ),
        Some(LinkState::Connecting) => say.text(key!("status-node-connecting"), &args("")),
        Some(LinkState::Down { code, param }) => {
            // Only "no route" is macOS's own refusal: a machine that is off, or no network at all, is not its doing (F517956).
            let macos = macos && (code != link_state::UNREACHABLE || link_state::no_route(&param));
            let key = match (code, macos) {
                (link_state::UNREACHABLE, true) => key!("status-node-link-unreachable-macos"),
                (link_state::UNREACHABLE, false) => key!("status-node-link-unreachable"),
                (link_state::NOT_PERMITTED, true) => key!("status-node-link-not-permitted-macos"),
                (link_state::NOT_PERMITTED, false) => key!("status-node-link-not-permitted"),
                (link_state::REFUSED, _) => key!("status-node-link-refused"),
                (link_state::CERTIFICATE, _) => key!("status-node-link-certificate"),
                (link_state::HUB_REFUSED, _) => key!("status-node-link-hub-refused"),
                (link_state::MACHINE_CERTIFICATE, _) => {
                    key!("status-node-link-machine-certificate")
                }
                (link_state::CLOSED, _) => key!("status-node-link-closed"),
                (link_state::EVENT_REFUSED, _) => key!("status-node-link-event-refused"),
                (link_state::RECORD_UNREADABLE, _) => key!("status-node-link-record-unreadable"),
                (link_state::RECORD_NOT_SET_ASIDE, _) => {
                    key!("status-node-link-record-not-set-aside")
                }
                _ => key!("status-node-link-other"),
            };
            say.text(key, &args(&param))
        }
    })
}

/// `agora status`'s line under a link that is still open to the hub this machine was enrolled with before: the hub it is set up for now
/// (`link/url`), and how it gets there. Without it, "connected to" the old one reads as a join that failed.
fn enrolled_elsewhere_line(say: &Say, link: &Path, data: &Path) -> Option<String> {
    let read = |n: &str| std::fs::read_to_string(link.join(n)).ok();
    let hub = read("url")?.trim().to_string();
    LinkState::connected_elsewhere(data, &read("ca.pem")?)
        .then(|| say.text(key!("status-node-linked-elsewhere"), &[("hub", hub.into())]))
}

/// `agora status`'s line about the last conflicting or other-Agora hub record this machine refused (ADR-0086 step 2), so the owner sees
/// that someone offered one; nothing when there was none.
fn hub_record_refused_line(say: &Say, data: &std::path::Path) -> Option<String> {
    let (code, epoch, serial, signer, at) = agora_node::hub_record::last_refused(data)?;
    let args: [(&str, Arg); 4] = [
        ("epoch", (epoch as i64).into()),
        ("serial", (serial as i64).into()),
        (
            "device",
            agora_node::device_trust::shown(&signer, 64).into(),
        ),
        ("when", crate::hubcli::utc(at).into()),
    ];
    Some(match code.as_str() {
        "hub.record_conflict" => say.text(key!("status-hub-record-conflict"), &args),
        _ => say.text(key!("status-hub-record-other-group"), &args),
    })
}

/// t-2555: the agents whose input box still holds a counted notice an older node typed and never entered, as the running node noted
/// them; the node never enters it, so the person is told where to press Enter.
fn notice_left_line(say: &Say, data: &std::path::Path) -> Option<String> {
    let left = agora_node::notice_box::read(data);
    if left.is_empty() {
        return None;
    }
    let ids: Vec<&str> = left.iter().map(|(id, _)| id.as_str()).collect();
    Some(say.text(
        key!("status-notice-left-in-box"),
        &[("agents", ids.join(", ").into())],
    ))
}

/// `agora status`'s line when the hub's record was refused because the device that signed it is not one of the owner's devices this
/// machine trusts: this machine would not follow a takeover until it does (white/agent-73, 0.3.52). Nothing once a record is taken.
fn hub_record_untrusted_line(say: &Say, data: &std::path::Path) -> Option<String> {
    let (code, _, _, signer, at) = agora_node::hub_record::last_untrusted(data)?;
    // t-11955: refused because this machine cannot read its revocations file: the file is what to fix, not the signer's trust.
    if code == agora_protocol::ErrorCode::DeviceTrustFileUnreadable.as_str() {
        return Some(say.text(
            key!("status-hub-record-trust-file"),
            &[
                ("file", agora_node::device_trust::REVOCATIONS_FILE.into()),
                ("when", crate::hubcli::utc(at).into()),
            ],
        ));
    }
    Some(say.text(
        key!("status-hub-record-untrusted"),
        &[
            (
                "device",
                agora_node::device_trust::shown(&signer, 64).into(),
            ),
            ("when", crate::hubcli::utc(at).into()),
        ],
    ))
}

/// ADR-0086 step 3: a machine that follows a takeover's epoch and has not reached that hub yet (no handshake with it since): so a
/// machine left behind is seen, with the hub it looks for.
fn hub_record_stranded_line(say: &Say, data: &std::path::Path) -> Option<String> {
    let r = agora_node::hub_record::read(data)?;
    if r.epoch < 2 || agora_node::hub_record::connected(data).is_some_and(|e| e >= r.epoch) {
        return None;
    }
    Some(say.text(
        key!("status-hub-record-not-reached"),
        &[
            ("epoch", (r.epoch as i64).into()),
            (
                "name",
                agora_node::device_trust::shown(&r.hub_name, 64).into(),
            ),
        ],
    ))
}

/// ADR-0086 Amendment E (t-3558 S4b): the last request to turn automatic takeover off from this machine, when the hub refused it
/// (from `<hub dir>/record-offer-result`); nothing once one was taken, or without the file.
fn record_offer_line(say: &Say, hub_dir: &std::path::Path, now_ms: u64) -> Option<String> {
    let text = std::fs::read_to_string(hub_dir.join(agora_hub::record_offer::RESULT_FILE)).ok()?;
    let r = agora_hub::record_offer::Outcome::parse(&text).filter(|r| !r.taken)?;
    Some(
        say.text(
            key!("status-hub-record-offer-refused"),
            &[
                (
                    "ago",
                    i64::try_from(now_ms.saturating_sub(r.at_ms) / 60_000)
                        .unwrap_or(i64::MAX)
                        .into(),
                ),
                ("reason", crate::hubcli::record_offer_reason(say, &r).into()),
            ],
        ),
    )
}

/// `agora status`'s line about the hub record this machine keeps (ADR-0086 step 2), or nothing without one.
/// ADR-0086 Amendment E (t-3558 S1): the hub's watch of the lease it would keep, from `<hub dir>/lease-observed`; `None` with fewer
/// than three machines, or without the file.
fn takeover_watch_line(say: &Say, hub_dir: &std::path::Path, now_ms: u64) -> Option<String> {
    let text = std::fs::read_to_string(hub_dir.join(agora_hub::lease_watch::FILE)).ok()?;
    takeover_watch_text(
        say,
        &agora_hub::lease_watch::Observed::parse(&text)?,
        now_ms,
    )
}

fn takeover_watch_text(
    say: &Say,
    o: &agora_hub::lease_watch::Observed,
    now_ms: u64,
) -> Option<String> {
    if !o.applies {
        return None;
    }
    let n = |v: u64| i64::try_from(v).unwrap_or(i64::MAX);
    let minutes = n(now_ms.saturating_sub(o.since_ms) / 60_000);
    let (machines, heard) = (n(o.machines), n(o.heard));
    // S4: automatic takeover is on, so the hub serves only while it hears most of its machines; paused, it says so in plain words
    // (a hub restarted alone starts paused until most of them are back).
    if o.enforced {
        return Some(if o.would_serve {
            say.text(
                key!("status-hub-takeover-on"),
                &[("machines", machines.into()), ("heard", heard.into())],
            )
        } else {
            say.text(
                key!("status-hub-takeover-paused"),
                &[
                    ("machines", machines.into()),
                    ("heard", heard.into()),
                    ("need", n(o.machines / 2 + 1).into()),
                    (
                        "ago",
                        n(now_ms.saturating_sub(o.last_lapse_ms) / 60_000).into(),
                    ),
                ],
            )
        });
    }
    Some(if o.lapses == 0 {
        say.text(
            key!("status-hub-takeover-watch-none"),
            &[
                ("machines", machines.into()),
                ("minutes", minutes.into()),
                ("heard", heard.into()),
            ],
        )
    } else {
        say.text(
            key!("status-hub-takeover-watch"),
            &[
                ("machines", machines.into()),
                ("lapses", n(o.lapses).into()),
                ("minutes", minutes.into()),
                ("longest", n(o.longest_lapse_ms / 1000).into()),
                (
                    "ago",
                    n(now_ms.saturating_sub(o.last_lapse_ms) / 60_000).into(),
                ),
                ("heard", heard.into()),
            ],
        )
    })
}

fn hub_record_line(say: &Say, data: &std::path::Path) -> Option<String> {
    let r = agora_node::hub_record::read(data)?;
    Some(say.text(
        key!("status-hub-record"),
        &[
            ("epoch", (r.epoch as i64).into()),
            ("serial", (r.serial as i64).into()),
            (
                "device",
                agora_node::device_trust::shown(&r.signer_device_id, 64).into(),
            ),
        ],
    ))
}

/// `agora status`'s lines about `update.auto` (t-645 step 4): what the running node found at its start (it updates itself from its hub,
/// or the setting does nothing and why), and the last update it made by itself with how long ago.
fn update_auto_lines(say: &Say, data: &std::path::Path, running: bool, now: u64) -> Vec<String> {
    let mut out = Vec::new();
    if let Some((auto, off)) = running
        .then(|| agora_node::updates::read_auto_state(data))
        .flatten()
    {
        let a: Arg = auto.clone().into();
        match off.as_str() {
            "" if auto != "off" => {
                out.push(say.text(key!("status-update-auto-on"), &[("channel", a)]))
            }
            "channel" => out.push(say.text(key!("status-update-auto-off-channel"), &[("auto", a)])),
            "supervisor" => {
                out.push(say.text(key!("status-update-auto-off-supervisor"), &[("auto", a)]))
            }
            "unreadable" => out.push(say.text(key!("status-update-auto-off-unreadable"), &[])),
            _ => {}
        }
    }
    if let Some((version, stage, at)) = agora_node::updates::read_auto_last(data) {
        let hours = (now.saturating_sub(at) / 3_600_000) as i64;
        let args: [(&str, Arg); 2] = [("version", version.into()), ("hours", hours.into())];
        out.push(if stage == "done" {
            say.text(key!("status-update-auto-last-done"), &args)
        } else {
            say.text(key!("status-update-auto-last-put-back"), &args)
        });
    }
    out
}

/// A supervisor keeps its original version across updates. Use the role's own start record only for its current child.
fn supervised_version(run: &Path, role: Role, child: u32) -> Option<String> {
    let (version, pid) = match role {
        Role::Hub => crate::hubrestart::read_started(run),
        Role::Node => agora_node::updates::read_started(run),
        Role::Standby => crate::standbymove::read_started(run),
    }?;
    (pid == child).then_some(version)
}

/// Keep the bound address (including a wildcard) distinct from a saved change and from the local dial address.
fn hub_listener_line(say: &Say, home: &Path, m: &Machine) -> String {
    let current = running_hub_listener(home, m);
    let key = match current {
        None => key!("status-hub-configured"),
        Some(addr) if Some(addr) != m.hub_listen.parse().ok() => key!("status-hub-next"),
        Some(_) => key!("status-hub"),
    };
    say.text(
        key,
        &[
            (
                "addr",
                current.map_or_else(String::new, |a| a.to_string()).into(),
            ),
            ("next", m.hub_listen.clone().into()),
            ("dir", m.hub_dir.display().to_string().into()),
        ],
    )
}

/// A report belongs to this hub run when either the direct holder or its supervised child wrote it.
fn audit_status_matches_run(
    counts: &agora_hub::hub::AuditCounts,
    holder: Option<(u32, u64)>,
    child: Option<(u32, u64)>,
) -> bool {
    [holder, child]
        .into_iter()
        .flatten()
        .any(|(pid, start)| counts.pid == u64::from(pid) && counts.process_start == start)
}

/// Whether the role's supervisor `l` waits for free space: it runs no child and the role's folder takes nothing. Its own record cannot
/// say so, as nothing can be written then.
fn waits_for_space(home: &Path, m: &Machine, role: Role, l: &LockInfo) -> bool {
    supervised_child(l.pid).is_none() && crate::storagecheck::is_full(&role.folder(home, m))
}

fn waiting_space_line(say: &Say, role: Role, pid: u32) {
    say.err(
        key!("status-waiting-space"),
        &[
            ("role", role.label(say).into()),
            ("pid", i64::from(pid).into()),
        ],
    );
}

/// `agora status`: one screen about what this machine runs.
pub fn status(say: &Say, o_data: &Option<PathBuf>) -> ExitCode {
    let h = home();
    let data = o_data.clone().unwrap_or_else(|| h.join("data"));
    crate::warn_about_earlier_list(say, &data);
    let Some(m) = load(&h) else {
        settings_error(say, &h);
        return ExitCode::from(1);
    };
    say.out(
        key!("status-machine"),
        &[
            ("path", machine_path(&h).display().to_string().into()),
            ("ui", m.ui.as_str().into()),
        ],
    );
    // t-13343: a full disk explains whatever else is wrong below, so it comes first. Tried here, as `agora doctor` does, so it is said while
    // nothing runs too.
    for c in crate::disk_checks_here(&data, &m.hub_dir) {
        let id = match (c.id, c.status) {
            ("temp-low", _) => key!("doctor-temp-low"),
            (_, agora_node::doctor::Status::Fail) => key!("doctor-disk-full"),
            _ => continue,
        };
        let mut args: Vec<(&str, Arg)> = vec![("detail", c.detail.into())];
        args.extend(c.args.into_iter().map(|(k, v)| (k, v.into())));
        detail(say, id, &args);
    }
    // t-13471: so does a service that can open no more files: it may not even answer below.
    for full in crate::open_files_checks_here(&h)
        .into_iter()
        .filter(|c| c.status == agora_node::doctor::Status::Fail)
    {
        let mut args: Vec<(&str, Arg)> = vec![("detail", full.detail.into())];
        args.extend(full.args.into_iter().map(|(k, v)| (k, v.into())));
        detail(say, key!("doctor-open-files-full"), &args);
    }
    let at_login_asked = agora_platform::services_available();
    for role in [Role::Hub, Role::Node, Role::Standby] {
        if !m.has(role.name()) {
            continue;
        }
        let log: Arg = role.log(&h).display().to_string().into();
        let label: Arg = role.label(say).into();
        let held = holder(&h, role);
        // F518976: a node that holds its data folder runs, also while it takes no connection (its table of open files is full).
        let node_runs = role == Role::Node && crate::node_holds_data(&data);
        // Nothing answers for a standby copy: it runs while its supervisor has a process for it (t-15600: after one crash it was
        // shown as not running for good).
        let copy_runs = role == Role::Standby
            && held
                .as_ref()
                .is_some_and(|l| supervised_child(l.pid).is_some());
        let answers = node_runs || copy_runs || role_answers(&h, &m, role);
        let waiting = held
            .as_ref()
            .filter(|_| !answers)
            .and_then(|l| crate::supervise::waiting_restart(&h, role).map(|r| (l.pid, r)));
        // Only a version reported by the running program can establish a mismatch with the installed build (t-8835).
        let mut running_version: Option<String> = None;
        match (held.clone(), answers) {
            // First, as a crash recorded before the disk was full is not what it waits for now.
            (Some(l), false) if waits_for_space(&h, &m, role, &l) => {
                say.out(
                    key!("status-waiting-space"),
                    &[("role", label), ("pid", i64::from(l.pid).into())],
                );
            }
            // Its supervisor runs, the role does not: it crashed and starts again shortly.
            (Some(_), _) if waiting.is_some() => {
                if let Some((pid, r)) = &waiting {
                    crate::out_line(&crate::supervise::restarting_line(say, role, *pid, r));
                }
            }
            (Some(l), _) => match supervised_child(l.pid) {
                Some(child) => {
                    let started = supervised_version(&h.join("run"), role, child);
                    running_version = started.clone();
                    say.out(
                        key!("status-running-supervised"),
                        &[
                            ("role", label),
                            ("pid", i64::from(child).into()),
                            ("supervisor", i64::from(l.pid).into()),
                            ("version", started.unwrap_or(l.version).into()),
                        ],
                    );
                }
                None => {
                    running_version = Some(l.version.clone());
                    say.out(
                        key!("status-running"),
                        &[
                            ("role", label),
                            ("pid", i64::from(l.pid).into()),
                            ("version", l.version.into()),
                        ],
                    );
                }
            },
            (None, true) if role == Role::Hub => say.out(
                match manual_hub(&m) {
                    Some(true) => key!("status-hub-manual"),
                    Some(false) if holder(&h, role).is_none() => key!("status-hub-busy"),
                    _ => key!("status-hub-unverified"),
                },
                &[("addr", m.hub_listen.clone().into())],
            ),
            (None, true) => say.out(key!("status-running-other"), &[("role", label)]),
            (None, false) => say.out(key!("status-stopped"), &[("role", label)]),
        }
        // F519301: a role that will not be there after the next restart of the computer.
        if at_login_asked {
            if let Some(line) = crate::servicecmd::not_at_login_line(say, &h, role) {
                detail_text(&line);
            }
        }
        // The installed program is this one: `agora status` runs from the launcher on disk.
        const INSTALLED: &str = env!("CARGO_PKG_VERSION");
        if let Some(line) = older_build_line(say, running_version.as_deref(), INSTALLED, || {
            crate::rootstepcmd::root_copy_behind(held.as_ref()?.pid, INSTALLED)
        }) {
            detail_text(&line);
        }
        match role {
            Role::Hub => {
                // The process may still answer connections after it stopped serving the previous epoch.
                if let Some(record) = agora_hub::hub_record::stepped_down_for(&m.hub_dir) {
                    detail(
                        say,
                        key!("status-hub-stepped-down"),
                        &[
                            (
                                "name",
                                agora_node::device_trust::shown(&record.hub_name, 64).into(),
                            ),
                            ("epoch", record.epoch.to_string().into()),
                        ],
                    );
                }
                detail_text(&hub_listener_line(say, &h, &m));
                if answers {
                    let holder_run = held.as_ref().map(|lock| (lock.pid, lock.start));
                    let child_run = held
                        .as_ref()
                        .and_then(|lock| supervised_child(lock.pid))
                        .and_then(|pid| {
                            agora_platform::process_start_time(pid).map(|start| (pid, start))
                        });
                    if let Some(version) = crate::hubrestart::read_started(&home().join("run"))
                        .and_then(|(v, _)| crate::supervise::slow_raise(&home().join("run"), &v))
                    {
                        detail(
                            say,
                            key!("status-hub-raise-too-slow"),
                            &[("version", version.into())],
                        );
                    }
                    let kept = agora_hub::store::raise::kept(
                        &m.hub_dir.join("hub.db"),
                        agora_node::grants::now_ms(),
                    );
                    if let Some((path, days)) = kept {
                        detail(
                            say,
                            key!("status-hub-database-kept"),
                            &[
                                ("path", path.display().to_string().into()),
                                ("days", i64::try_from(days).unwrap_or(i64::MAX).into()),
                            ],
                        );
                    }
                    match agora_hub::hub::AuditCounts::read(&m.hub_dir) {
                        Ok(counts)
                            if audit_status_matches_run(&counts, holder_run, child_run)
                                && (counts.delayed > 0 || counts.lost > 0) =>
                        {
                            let now = agora_node::grants::now_ms();
                            detail(
                                say,
                                key!("status-hub-audit-counts"),
                                &[
                                    (
                                        "delayed",
                                        i64::try_from(counts.delayed).unwrap_or(i64::MAX).into(),
                                    ),
                                    (
                                        "lost",
                                        i64::try_from(counts.lost).unwrap_or(i64::MAX).into(),
                                    ),
                                    (
                                        "since",
                                        i64::try_from(
                                            now.saturating_sub(counts.started_ms) / 60_000,
                                        )
                                        .unwrap_or(i64::MAX)
                                        .into(),
                                    ),
                                ],
                            );
                        }
                        Ok(counts) if audit_status_matches_run(&counts, holder_run, child_run) => {}
                        Err(_) => detail(say, key!("status-hub-audit-unknown"), &[]),
                        Ok(_) => detail(say, key!("status-hub-audit-unknown"), &[]),
                    }
                }
                // ADR-0086 Amendment E (t-3558 S1): what automatic takeover would have done, while it is off; only with three
                // machines or more, and only from a running hub's file.
                if let Some(line) = held.as_ref().and_then(|_| {
                    takeover_watch_line(say, &m.hub_dir, agora_node::grants::now_ms())
                }) {
                    detail_text(&line);
                }
                // ADR-0086 Amendment E (t-3558 S4b): the last `agora hub record --takeover-off` the hub refused, and why.
                if let Some(line) = record_offer_line(say, &m.hub_dir, agora_node::grants::now_ms())
                {
                    detail_text(&line);
                }
            }
            Role::Node => {
                let link = crate::hubcli::link_dir();
                let read = |n: &str| {
                    std::fs::read_to_string(link.join(n))
                        .ok()
                        .map(|t| t.trim().to_string())
                };
                let running = held.is_some() || answers;
                let state = running.then(|| LinkState::read(&data));
                if let Some(line) = link_line(
                    say,
                    shown_link(
                        read("url").zip(read("node-id")),
                        state.as_ref().and_then(Option::as_ref),
                        LinkState::connected(&data),
                    ),
                    state,
                    agora_platform::SERVICES_NEED_NETWORK_PERMISSION_AFTER_UPDATE,
                ) {
                    detail_text(&line);
                }
                if let Some(line) = running
                    .then(|| enrolled_elsewhere_line(say, &link, &data))
                    .flatten()
                {
                    detail_text(&line);
                }
                let agents = agents_running(&h);
                if node_runs && matches!(agents, Agents::Silent) {
                    detail(say, key!("status-node-not-answering"), &[]);
                }
                if let Agents::Running(n) = agents {
                    detail(say, key!("status-agents"), &[("count", n.into())]);
                } else if let Some(n) =
                    Some(agora_node::holder_note::agents_kept(&h)).filter(|n| *n > 0)
                {
                    // ADR-0079: the node is not running, the agents are; or it runs and does not say how many.
                    detail(
                        say,
                        if node_runs {
                            key!("status-agents-held")
                        } else {
                            key!("status-agents-kept")
                        },
                        &[("count", (n as i64).into())],
                    );
                }
                // ADR-0213: said while it is on, as the person's own reminder.
                if agora_node::daemon::read_policy(&data.join(agora_node::daemon::POLICY_FILE))
                    .unasked_tools
                {
                    detail(say, key!("status-message-tools-allowed"), &[]);
                }
                // ADR-0019 Amendment A decision 4 (t-645 step 4): whether the node updates itself, why not when it is set, and how
                // its last update by itself went.
                for line in update_auto_lines(say, &data, running, agora_node::grants::now_ms()) {
                    detail_text(&line);
                }
                // ADR-0086 step 2: the hub record this machine keeps, and which of the owner's devices confirmed it.
                if let Some(line) = hub_record_line(say, &data) {
                    detail_text(&line);
                }
                if let Some(line) = hub_record_refused_line(say, &data) {
                    detail_text(&line);
                }
                if let Some(line) = hub_record_untrusted_line(say, &data) {
                    detail_text(&line);
                }
                if let Some(line) = hub_record_stranded_line(say, &data) {
                    detail_text(&line);
                }
                // t-2555: only while the node runs (it removes its note when it starts, and keeps it while it looks at the agents).
                if let Some(line) = running.then(|| notice_left_line(say, &data)).flatten() {
                    detail_text(&line);
                }
                // t-6783: a holder of link version 1 or 2 is refused; it and its agents run on, unseen by the node.
                if let Some(refused) = agora_node::holder_note::refused_holder(&h) {
                    detail(
                        say,
                        key!("status-holder-refused"),
                        &[
                            ("count", (refused.kept as i64).into()),
                            ("pid", refused.pid.to_string().into()),
                            (
                                "beside",
                                if agora_node::holder::room_beside(&h) {
                                    "yes"
                                } else {
                                    "no"
                                }
                                .into(),
                            ),
                        ],
                    );
                }
            }
            // ADR-0086 step 4: the standby copy, from the files it writes (never its database).
            Role::Standby => {
                detail_text(&crate::standbyrun::status_line(
                    say,
                    &crate::standbyrun::standby_dir(),
                    held.is_some(),
                    agora_node::grants::now_ms(),
                ));
                detail_text(&crate::standbyrun::readiness_line(
                    say,
                    &h,
                    &data,
                    &crate::standbyrun::standby_dir(),
                    agora_node::grants::now_ms(),
                ));
                // ADR-0086 Amendment E (t-3558 S1): how often the hub went silent for 90 s or more, only while the standby runs.
                if let Some(line) = held.as_ref().and_then(|_| {
                    crate::standbyrun::silences_line(
                        say,
                        &crate::standbyrun::standby_dir(),
                        agora_node::grants::now_ms(),
                    )
                }) {
                    detail_text(&line);
                }
            }
        }
        for line in crate::supervise::status_lines(say, &h, role, held.is_some(), answers) {
            crate::out_line(&format!("  {line}"));
        }
        detail(say, key!("status-log"), &[("log", log)]);
    }
    ExitCode::SUCCESS
}

/// ADR-0019 Amendment C, C3 (t-5509): the node process the node's supervisor runs, `None` when no node runs under a supervisor (one
/// started by hand would not be started again, so a hub put back never ends it).
pub(crate) fn supervised_node(home: &Path) -> Option<u32> {
    holder(home, Role::Node).and_then(|l| supervised_child(l.pid))
}

/// The standby process the standby's supervisor runs, as [`supervised_node`].
pub(crate) fn supervised_standby(home: &Path) -> Option<u32> {
    holder(home, Role::Standby).and_then(|l| supervised_child(l.pid))
}

/// The role process a supervisor runs (its `agora` child), when `pid` is a supervisor; `None` for a role started without one (by an
/// earlier version).
fn supervised_child(pid: u32) -> Option<u32> {
    agora_platform::process_children(pid)
        .ok()?
        .into_iter()
        .find(|c| {
            agora_platform::process_name(*c).is_ok_and(|n| n.to_lowercase().starts_with("agora"))
        })
}

/// Removes the role's lock only while it still names `l` (the same pid and start time): a supervisor that took the lock after `l`
/// ended keeps it. An unreadable lock (one being written) is left alone too.
fn remove_lock_of(lock: &Path, l: &LockInfo) -> std::io::Result<()> {
    let _guard = guard(lock)?;
    if read_lock(lock).is_some_and(|now| now.pid == l.pid && now.start == l.start) {
        let _ = std::fs::remove_file(lock);
    }
    Ok(())
}

/// How many holders of one role `agora down` stops in a row: a supervisor that took the lock while the one before was being stopped is
/// stopped too.
const DOWN_ROUNDS: usize = 3;

/// Stops whoever holds `role`'s lock (its supervisor and the role with it), up to [`DOWN_ROUNDS`] holders in a row, saying so. Returns
/// whether it stopped one; a failure is said and makes `code` 1.
pub(crate) fn stop_role(
    say: &Say,
    h: &Path,
    machine: Option<&Machine>,
    role: Role,
    code: &mut ExitCode,
) -> bool {
    let lock = role.lock(h);
    // The lock is believed only in a folder its guard accepts (this user's, not a link): one that is not is refused before the
    // process it names is stopped, as a start refuses it, never after.
    if let Some(dir) = lock
        .parent()
        .filter(|d| std::fs::symlink_metadata(d).is_ok())
    {
        if let Err(e) = agora_platform::ensure_private_dir(dir) {
            *code = down_lock_failed(say, &lock, &e);
            return false;
        }
    }
    let mut stopped_any = false;
    for _ in 0..DOWN_ROUNDS {
        let Some(l) = read_lock(&lock) else {
            break;
        };
        if !l.alive() {
            // Its supervisor died (a closed pane, a crash): the role it ran is still going away, and its dead lock is what tells the
            // next start so (`ends_after_its_supervisor`). Removed only once the role is quiet, as below, or after the same 5 s.
            if let Some(m) = machine {
                let end = Instant::now() + Duration::from_secs(5);
                while role_answers(h, m, role) && Instant::now() < end {
                    std::thread::sleep(Duration::from_millis(100));
                }
            }
            if let Err(e) = remove_lock_of(&lock, &l) {
                *code = down_lock_failed(say, &lock, &e);
            }
            break;
        }
        let label: Arg = role.label(say).into();
        let supervised = supervised_child(l.pid).is_some();
        // Only the process the lock names (its pid and start time), never one given its pid since (t-832).
        if let Err(e) = agora_platform::terminate_if_started(l.pid, l.start) {
            say.err(
                key!("down-failed"),
                &[("role", label), ("reason", e.to_string().into())],
            );
            *code = ExitCode::from(1);
            break;
        }
        let end = Instant::now() + Duration::from_secs(10);
        while l.alive() && Instant::now() < end {
            std::thread::sleep(Duration::from_millis(100));
        }
        if l.alive() {
            say.err(
                key!("down-failed"),
                &[
                    ("role", label),
                    ("reason", say.text(key!("down-still-running"), &[]).into()),
                ],
            );
            // F518977: one that hangs takes no request to stop, and Agora ends nothing by force: the process to end by hand. Its
            // supervisor, asked to stop above, ends with it.
            let pid = supervised_child(l.pid).unwrap_or(l.pid);
            say.err(key!("down-end-by-hand"), &[("pid", pid.to_string().into())]);
            *code = ExitCode::from(1);
            break;
        }
        // The process ended; its lock could not be removed only when another process holds the guard (stopped or hung): said, and the
        // command fails, instead of waiting another round and calling it done.
        let removed = remove_lock_of(&lock, &l);
        // What the ended process had open (its socket, its port) can linger a moment; status reads them right after.
        if let Some(m) = machine {
            let end = Instant::now() + Duration::from_secs(5);
            while role_answers(h, m, role) && Instant::now() < end {
                std::thread::sleep(Duration::from_millis(100));
            }
        }
        stopped_any = true;
        say.out(
            if supervised {
                key!("down-stopped-supervised")
            } else {
                key!("down-stopped")
            },
            &[("role", label), ("pid", i64::from(l.pid).into())],
        );
        if let Err(e) = removed {
            *code = down_lock_failed(say, &lock, &e);
            break;
        }
    }
    stopped_any
}

/// ADR-0079: what `agora down` does about the terminal holder, after the node is stopped. The holder keeps the agents running
/// (plain `agora down` says how many); with `agents` it is asked to end them (`SIGTERM`: it ends every agent's group, then itself).
///
/// ADR-0079 Amendment B: a home can have two holders. Each is proved and ended alone, so one that cannot be ended does not keep the other.
fn stop_holder(say: &Say, h: &Path, agents: bool, code: &mut ExitCode) -> bool {
    if !agents {
        let running = agora_node::holder_note::agents_kept(h);
        if running == 0 {
            return false;
        }
        say.out(
            key!("down-agents-kept"),
            &[("count", (running as i64).into())],
        );
        return true;
    }
    let mut any = false;
    let mut stopped = None;
    for place in Place::ALL {
        match stop_holder_in(say, h, place, code) {
            Stopped::Nothing => {}
            Stopped::Said => any = true,
            Stopped::Agents(n) => stopped = Some(stopped.unwrap_or(0) + n),
        }
    }
    if let Some(n) = stopped {
        say.out(key!("down-agents-stopped"), &[("count", (n as i64).into())]);
    }
    any || stopped.is_some()
}

/// What [`stop_holder_in`] did.
enum Stopped {
    /// No holder there, or it was not ended (said).
    Nothing,
    /// Something was ended, and each part said.
    Said,
    /// The holder ended with this many agents.
    Agents(usize),
}

/// Ends the holder in one place with its agents.
fn stop_holder_in(say: &Say, h: &Path, place: Place, code: &mut ExitCode) -> Stopped {
    let Some((pid, start, running)) = crate::hold::read_identity(h, place) else {
        // Its note names no process that runs. A holder that answers all the same is another one than the note says: never guessed at.
        let until = Instant::now() + Duration::from_secs(1);
        let socket = agora_node::holder_link::socket_in(h, place);
        if agora_platform::local_connect_until(&socket, until).is_ok() {
            say.err(
                key!("down-holder-unproved"),
                &[("path", place.dir(h).display().to_string().into())],
            );
            *code = ExitCode::from(1);
        }
        return Stopped::Nothing;
    };
    let failed = |code: &mut ExitCode, reason: Arg| {
        say.err(
            key!("down-failed"),
            &[
                ("role", say.text(key!("down-holder"), &[]).into()),
                ("reason", reason),
            ],
        );
        *code = ExitCode::from(1);
    };
    // F517804: the agents are the holder's own children. One that could not be ended outlives it, and is not said to be stopped.
    let kept: Vec<_> = agora_platform::process_children(pid)
        .unwrap_or_default()
        .into_iter()
        .filter_map(|c| Some((c, agora_platform::process_start_time(c)?)))
        .collect();
    // Only the holder `hold.pid` names (its pid and start time), never a process given its pid since (t-832).
    if let Err(e) = agora_platform::terminate_if_started(pid, start) {
        failed(code, e.to_string().into());
        return Stopped::Nothing;
    }
    // The holder gives its agents a few seconds before it kills them.
    let end = Instant::now() + Duration::from_secs(10);
    let left = || {
        crate::hold::read_info(h, place).is_some()
            || kept
                .iter()
                .any(|(c, start)| agora_platform::process_start_time(*c) == Some(*start))
    };
    while left() && Instant::now() < end {
        std::thread::sleep(Duration::from_millis(100));
    }
    if crate::hold::read_info(h, place).is_some() {
        return if end_silent_holder(say, h, (pid, start), code) {
            Stopped::Said
        } else {
            Stopped::Nothing
        };
    }
    if left() {
        failed(code, say.text(key!("down-still-running"), &[]).into());
        return Stopped::Nothing;
    }
    Stopped::Agents(running)
}

/// ADR-0202 decision 2: the holder was asked to end and is still there: its agents are ended here, each one named, then the holder.
/// `true` when something was ended.
fn end_silent_holder(say: &Say, h: &Path, holder: (u32, u64), code: &mut ExitCode) -> bool {
    say.err(key!("down-holder-silent"), &[]);
    let entries = match agora_node::ledger::read_entries(&h.join("data")) {
        Ok(entries) => entries,
        Err(_) => {
            // Which agents it keeps cannot be known, so none is proved and the holder is left with them.
            say.err(
                key!("down-agents-unknown"),
                &[("pid", i64::from(holder.0).into())],
            );
            *code = ExitCode::from(1);
            return false;
        }
    };
    let done = agora_node::keeper_end::end_by_force(&entries, holder);
    let args = |n: &agora_node::keeper_end::Named| {
        [
            ("agent", n.agent.as_str().into()),
            ("pid", i64::from(n.pid).into()),
        ]
    };
    for n in &done.ended {
        say.out(key!("down-agent-ended"), &args(n));
    }
    for n in &done.unproved {
        say.err(key!("down-agent-unproved"), &args(n));
    }
    for n in &done.running {
        say.err(key!("down-agent-running"), &args(n));
    }
    if done.holder_ended {
        say.out(key!("down-holder-forced"), &[]);
    } else {
        say.err(
            key!("down-failed"),
            &[
                ("role", say.text(key!("down-holder"), &[]).into()),
                ("reason", say.text(key!("down-still-running"), &[]).into()),
            ],
        );
    }
    if !(done.holder_ended && done.unproved.is_empty() && done.running.is_empty()) {
        *code = ExitCode::from(1);
    }
    done.holder_ended || !done.ended.is_empty()
}

/// `agora down`: stops what the front door started, the node first, then the hub. Agents the terminal holder keeps running (ADR-0079)
/// keep running, and `agents` (`--agents`) stops them too.
pub fn down(say: &Say, agents: bool) -> ExitCode {
    let h = home();
    let machine = load(&h);
    let mut code = ExitCode::SUCCESS;
    let mut stopped_any = false;
    // The standby first (the least needed), then the node, then the hub.
    for role in [Role::Standby, Role::Node, Role::Hub] {
        stopped_any |= stop_role(say, &h, machine.as_ref(), role, &mut code);
    }
    // mac/agent-40 (RM-08): the hub just stopped may have left its SSH tunnels running, holding the far port; end them now rather than
    // at its next start (agent-86's review).
    if let Some(m) = machine.as_ref().filter(|m| m.has("hub")) {
        crate::hubcli::end_left_tunnels(&m.hub_dir.join(crate::hubcli::SSH_CHILDREN), true);
    }
    stopped_any |= stop_holder(say, &h, agents, &mut code);
    if !stopped_any && code == ExitCode::SUCCESS {
        say.out(key!("down-nothing"), &[]);
    }
    code
}

/// The folder the first run saves as the node's own project: only the root of a git checkout the node can open, so the node it starts
/// does not stop at once. A folder from `git init` with no commit yet has no project id (its root commit) and is not offered (t-3228);
/// it and any other folder are chosen later in the interface.
fn offered_project(cwd: &Path) -> Vec<PathBuf> {
    if cwd.join(".git").exists() && agora_node::git::discover_checkout(cwd).is_ok() {
        vec![cwd.to_path_buf()]
    } else {
        Vec::new()
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests {
    use super::*;

    #[test]
    fn audit_status_needs_this_run_or_its_supervised_child() {
        let counts = agora_hub::hub::AuditCounts {
            started_ms: 10,
            observed_ms: 20,
            pid: 42,
            process_start: 7,
            delayed: 1,
            lost: 0,
        };
        assert!(audit_status_matches_run(&counts, Some((42, 7)), None));
        assert!(audit_status_matches_run(
            &counts,
            Some((10, 4)),
            Some((42, 7))
        ));
        assert!(!audit_status_matches_run(&counts, Some((43, 7)), None));
        assert!(!audit_status_matches_run(&counts, Some((42, 8)), None));
        assert!(!audit_status_matches_run(&counts, None, None));
    }

    #[test]
    fn a_certificate_time_error_does_not_identify_a_different_hub() {
        use tokio_rustls::rustls::{CertificateError as Cert, Error};
        let check =
            |reason| refused_answerer(&std::io::Error::other(Error::InvalidCertificate(reason)));
        assert_eq!(check(Cert::Expired), Answerer::Unknown);
        assert_eq!(check(Cert::NotValidYet), Answerer::Unknown);
        assert_eq!(check(Cert::NotValidForName), Answerer::OwnOtherName);
        assert_eq!(check(Cert::UnknownIssuer), Answerer::Other);
        assert_eq!(check(Cert::BadSignature), Answerer::Other);
        // A connection that was closed says nothing about whose it is: this home's own hub ends one too when it stops.
        let closed = std::io::Error::from(std::io::ErrorKind::ConnectionReset);
        assert_eq!(refused_answerer(&closed), Answerer::Silent);
    }
    use agora_i18n::Catalog;

    fn say() -> Say {
        Say(Catalog::for_locale("en"))
    }

    /// t-15858: a start whose role could not leave its terminal's job (Windows) never ends on the promise that Agora keeps running when the
    /// window closes; its last line keeps the warning, in English and in Turkish. Any other start keeps the promise.
    #[test]
    fn a_start_held_in_its_terminals_job_is_never_promised_to_outlive_it() {
        assert_eq!(running_key(InJob(false)), "frontdoor-running");
        assert_ne!(running_key(InJob(true)), "frontdoor-running");
        assert_eq!(InJob(false).or(InJob(true)), InJob(true));
        assert_eq!(InJob(false).or(InJob(false)), InJob(false));
        for (locale, promise) in [
            ("en", "keeps running when you close"),
            ("tr", "kapatsanız da"),
        ] {
            let say = Say(Catalog::for_locale(locale));
            let promised = say.text(running_key(InJob(false)), &[]);
            assert!(promised.contains(promise), "{locale}: {promised}");
            let held = say.text(running_key(InJob(true)), &[]);
            assert_ne!(
                held,
                running_key(InJob(true)),
                "{locale}: the line is in the catalog"
            );
            assert!(!held.contains(promise), "{locale}: {held}");
        }
    }

    /// t-15974: the note that a supervisor ends with its terminal stands in its own lock: read back with it, never there for another, gone
    /// with the process it is about, and no word more in any other lock. A lock of an older version has none.
    #[test]
    fn a_lock_says_that_its_process_ends_with_its_terminal() {
        let home = tmp("lock-in-job");
        let lock = Role::Hub.lock(&home);
        std::fs::create_dir_all(lock.parent().unwrap()).unwrap();
        let mut me = LockInfo::of(std::process::id()).unwrap();
        assert_eq!(me.text().split_whitespace().count(), 3);
        me.in_job = true;
        std::fs::write(&lock, me.text()).unwrap();
        assert!(holder(&home, Role::Hub).unwrap().in_job);
        // The process ended (its number may be another's by now): nobody holds the role, whatever the note says.
        me.start += 1;
        std::fs::write(&lock, me.text()).unwrap();
        assert!(holder(&home, Role::Hub).is_none());
        // The next holder takes the stale lock over, and the note goes with it.
        assert!(matches!(claim(&lock).unwrap(), Claim::Mine));
        assert!(!holder(&home, Role::Hub).unwrap().in_job);
        assert!(!LockInfo::parse("7 9 0.3.106\n").unwrap().in_job);
        let _ = std::fs::remove_dir_all(home);
    }

    #[test]
    fn the_hub_folder_is_one_argument_in_the_install_guides_shell() {
        let path = Path::new("One's $two & three");
        if agora_platform::SHELL_SCRIPTS_RUN {
            assert_eq!(shell_path(path), r"'One'\''s $two & three'");
        } else {
            assert_eq!(shell_path(path), "'One''s $two & three'");
            assert_eq!(shell_path(Path::new("it’s")), "('it' + [char]8217 + 's')");
        }
    }

    #[test]
    fn a_refusal_is_not_a_reason_to_replace_a_link() {
        assert!(!may_need_link_help(None));
        assert!(!may_need_link_help(Some(LinkState::Up)));
        assert!(!may_need_link_help(Some(LinkState::Connecting)));
        for code in [
            link_state::HUB_REFUSED,
            link_state::MACHINE_CERTIFICATE,
            link_state::CERTIFICATE,
            link_state::REFUSED,
            link_state::EVENT_REFUSED,
            link_state::UNREACHABLE,
            link_state::RECORD_UNREADABLE,
            link_state::RECORD_NOT_SET_ASIDE,
        ] {
            assert!(!may_need_link_help(Some(LinkState::down(code, ""))));
        }
        assert!(may_need_link_help(Some(LinkState::down(
            link_state::CLOSED,
            ""
        ))));
        assert!(may_need_link_help(Some(LinkState::down_transport(
            "websocket: IO error (os error 10053)"
        ))));
    }

    #[test]
    fn status_uses_only_the_current_childs_own_start_record() {
        let run = tmp("status-version");
        assert_eq!(supervised_version(&run, Role::Hub, 41), None);
        agora_node::updates::write_started(&run, "0.3.90", 41).unwrap();
        assert_eq!(supervised_version(&run, Role::Hub, 41), None);
        crate::hubrestart::write_started(&run, "0.3.92", 42).unwrap();
        assert_eq!(
            supervised_version(&run, Role::Hub, 42).as_deref(),
            Some("0.3.92")
        );
        assert_eq!(
            supervised_version(&run, Role::Node, 41).as_deref(),
            Some("0.3.90")
        );
        assert_eq!(supervised_version(&run, Role::Hub, 41), None);
        assert_eq!(supervised_version(&run, Role::Node, 42), None);
        assert_eq!(supervised_version(&run, Role::Standby, 42), None);
        crate::standbymove::write_started(&run, "0.3.93", 43).unwrap();
        assert_eq!(
            supervised_version(&run, Role::Standby, 43).as_deref(),
            Some("0.3.93")
        );
        assert_eq!(supervised_version(&run, Role::Standby, 42), None);
    }

    /// t-8835: a running service whose version differs from the installed program's is said, with both versions; the same version, an
    /// unknown one and a word that is no version are not. A difference is never worded as an incompatibility.
    #[test]
    fn status_says_when_a_service_runs_another_build_than_the_installed_one() {
        let said = |running: Option<&str>, installed: &str| {
            older_build_line(&say(), running, installed, || None)
        };
        assert_eq!(said(Some("0.3.78"), "0.3.78"), None);
        assert_eq!(said(None, "0.3.79"), None);
        assert_eq!(said(Some(""), "0.3.79"), None);
        assert_eq!(said(Some("not a version"), "0.3.79"), None);
        assert_eq!(said(Some("0.3.78"), ""), None);
        let line = said(Some("0.3.78"), "0.3.79").unwrap();
        assert!(
            line.contains("0.3.78") && line.contains("0.3.79") && line.contains("agora down"),
            "{line}"
        );
        assert!(
            !line.contains("incompatible") && !line.contains("hub") && !line.contains("node"),
            "{line}"
        );
        // A newer running build than the installed one (a downgrade of the launcher) is a difference too.
        assert!(said(Some("0.3.80"), "0.3.79").is_some());
        let tr = older_build_line(
            &Say(Catalog::for_locale("tr")),
            Some("0.3.78"),
            "0.3.79",
            || None,
        )
        .unwrap();
        assert!(
            tr.contains("0.3.78") && tr.contains("0.3.79") && !tr.contains("{"),
            "{tr}"
        );
    }

    /// F519250: a login service that runs the root-owned copy is not renewed by a restart, so the line does not advise one; a release
    /// nothing takes up is said with the administrator's command. Asked only when the versions differ.
    #[test]
    fn status_of_a_root_owned_copy_advises_no_restart() {
        use crate::rootstepcmd::RootCopy;
        for locale in ["en", "tr"] {
            let say = Say(Catalog::for_locale(locale));
            let said =
                |copy| older_build_line(&say, Some("0.3.78"), "0.3.79", || Some(copy)).unwrap();
            let (behind, stuck) = (said(RootCopy::Behind), said(RootCopy::Stuck));
            for line in [&behind, &stuck] {
                assert!(line.contains("0.3.78") && line.contains("0.3.79"), "{line}");
                assert!(
                    !line.contains("agora down") && !line.contains('{'),
                    "{line}"
                );
            }
            assert!(behind.contains("agora doctor"), "{behind}");
            assert!(
                stuck.contains("sudo systemctl start agora-root-step.service"),
                "{stuck}"
            );
        }
        let same = older_build_line(&say(), Some("0.3.79"), "0.3.79", || unreachable!());
        assert_eq!(same, None);
    }

    /// ADR-0086 Amendment E (t-3558 S1): the hub's watch says what automatic takeover would have done, never that the hub paused, and
    /// nothing with fewer than three machines.
    #[test]
    fn the_takeover_watch_line_says_would_and_only_with_three_machines() {
        use agora_hub::lease_watch::Observed;
        const NOW: u64 = 1_800_000_000_000;
        let calm = Observed {
            since_ms: NOW - 30 * 60_000,
            applies: true,
            machines: 3,
            heard: 3,
            would_serve: true,
            ..Observed::default()
        };
        let line = takeover_watch_text(&say(), &calm, NOW).unwrap();
        assert!(
            line.contains("would not have paused in the last 30 min"),
            "{line}"
        );
        assert!(line.contains("it hears 3 of 3 now"), "{line}");
        // t-19300: the count is of running standby copies, not of connected machines; the line says which ones count.
        assert!(
            line.contains("each machine whose standby copy is running")
                && line.contains("a machine that is only connected is not counted"),
            "{line}"
        );
        let once = Observed {
            lapses: 1,
            last_lapse_ms: NOW - 5 * 60_000,
            longest_lapse_ms: 75_000,
            heard: 2,
            ..calm.clone()
        };
        let line = takeover_watch_text(&say(), &once, NOW).unwrap();
        assert!(
            line.contains("would have paused once in the last 30 min"),
            "{line}"
        );
        assert!(
            line.contains("the longest for 75 s, the last 5 min ago"),
            "{line}"
        );
        let twice = Observed {
            lapses: 2,
            ..once.clone()
        };
        let line = takeover_watch_text(&say(), &twice, NOW).unwrap();
        assert!(line.contains("would have paused 2 times"), "{line}");
        let tr = takeover_watch_text(&Say(Catalog::for_locale("tr")), &twice, NOW).unwrap();
        assert!(tr.contains("2 kez") && tr.contains("duraklardı"), "{tr}");
        assert!(tr.contains("yedek kopyası çalışan her makineyi"), "{tr}");
        let two = Observed {
            applies: false,
            machines: 0,
            ..once
        };
        assert_eq!(takeover_watch_text(&say(), &two, NOW), None);
        // S4: on, the line says so; paused (a hub restarted alone, say), it says why and what brings it back.
        let on = Observed {
            enforced: true,
            ..calm.clone()
        };
        let line = takeover_watch_text(&say(), &on, NOW).unwrap();
        assert!(line.contains("Automatic takeover is on"), "{line}");
        assert!(line.contains("hears 3 of its 3 machines"), "{line}");
        assert!(line.contains("only connected is not counted"), "{line}");
        // On, the machines counted are the signed list's, which have standby enabled already: no command to give.
        assert!(
            line.contains("Of these, it hears") && !line.contains("standby enable"),
            "{line}"
        );
        let paused = Observed {
            enforced: true,
            would_serve: false,
            heard: 1,
            last_lapse_ms: NOW - 2 * 60_000,
            ..calm.clone()
        };
        let line = takeover_watch_text(&say(), &paused, NOW).unwrap();
        assert!(line.contains("Your Agora is paused"), "{line}");
        assert!(line.contains("hears 1 of its 3 machines"), "{line}");
        assert!(line.contains("once it hears 2"), "{line}");
        assert!(line.contains("Your agents keep running"), "{line}");
        let tr = takeover_watch_text(&Say(Catalog::for_locale("tr")), &paused, NOW).unwrap();
        assert!(
            tr.contains("duraklatıldı") && tr.contains("yalnızca bağlı olan bir makine sayılmaz"),
            "{tr}"
        );
        // From the file, which a hub not running never shows (the caller asks only while it holds its lock).
        let dir = std::env::temp_dir().join(format!("agora-takeover-watch-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join(agora_hub::lease_watch::FILE), twice.render()).unwrap();
        assert!(takeover_watch_line(&say(), &dir, NOW)
            .unwrap()
            .contains("2 times"));
        std::fs::write(dir.join(agora_hub::lease_watch::FILE), "garbage").unwrap();
        assert_eq!(takeover_watch_line(&say(), &dir, NOW), None);
        // S4b: the last `agora hub record --takeover-off` the hub refused, and why; nothing once one was taken.
        let result = |o: agora_hub::record_offer::Outcome| {
            std::fs::write(dir.join(agora_hub::record_offer::RESULT_FILE), o.render()).unwrap();
        };
        assert_eq!(record_offer_line(&say(), &dir, NOW), None);
        let refused = agora_hub::record_offer::Outcome {
            at_ms: NOW - 3 * 60_000,
            taken: false,
            serial: 5,
            code: "hub.record_untrusted".into(),
            field: String::new(),
        };
        result(refused.clone());
        let line = record_offer_line(&say(), &dir, NOW).unwrap();
        assert!(line.contains("refused 3 min ago"), "{line}");
        assert!(
            line.contains("not signed by one of the owner's devices"),
            "{line}"
        );
        result(agora_hub::record_offer::Outcome {
            field: agora_hub::record_offer::FILE_FIELD.into(),
            code: "hub.record_invalid".into(),
            ..refused.clone()
        });
        let line = record_offer_line(&say(), &dir, NOW).unwrap();
        assert!(line.contains("another user could write it"), "{line}");
        result(agora_hub::record_offer::Outcome {
            taken: true,
            ..refused
        });
        assert_eq!(record_offer_line(&say(), &dir, NOW), None);
        std::fs::remove_dir_all(&dir).unwrap();
    }

    /// ADR-0086 step 2: `agora status` names the hub record the machine keeps, and says nothing without one (or for a file that is not
    /// one); a device id from the record cannot move the terminal.
    #[test]
    fn status_names_the_hub_record_the_machine_keeps() {
        use prost::Message;
        let data = std::env::temp_dir().join(format!("agora-status-record-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&data);
        std::fs::create_dir_all(&data).unwrap();
        assert_eq!(hub_record_line(&say(), &data), None);
        let r = agora_protocol::v1::HubRecord {
            epoch: 1,
            serial: 3,
            signer_device_id: "web-1\u{1b}[2J".into(),
            ..Default::default()
        };
        std::fs::write(data.join(agora_node::hub_record::FILE), r.encode_to_vec()).unwrap();
        // Epoch 1: never "not reached" (no takeover to follow).
        assert_eq!(hub_record_stranded_line(&say(), &data), None);
        // A takeover's epoch not reached yet: said, with the hub's name cleaned; reached: not said.
        let followed = agora_protocol::v1::HubRecord {
            epoch: 2,
            hub_name: "mac\u{202e}".into(),
            ..Default::default()
        };
        std::fs::write(
            data.join(agora_node::hub_record::FILE),
            followed.encode_to_vec(),
        )
        .unwrap();
        let stranded = hub_record_stranded_line(&say(), &data).unwrap();
        assert!(
            stranded.contains("epoch 2")
                && stranded.contains("(mac)")
                && !stranded.contains('\u{202e}'),
            "{stranded}"
        );
        agora_node::hub_record::note_connected(&data, 1);
        assert!(hub_record_stranded_line(&say(), &data).is_some());
        agora_node::hub_record::note_connected(&data, 2);
        assert_eq!(hub_record_stranded_line(&say(), &data), None);
        std::fs::write(data.join(agora_node::hub_record::FILE), r.encode_to_vec()).unwrap();
        let line = hub_record_line(&say(), &data).unwrap();
        assert!(
            line.contains("epoch 1") && line.contains("record 3") && line.contains("web-1"),
            "{line}"
        );
        assert!(!line.contains('\u{1b}'), "{line:?}");
        std::fs::write(
            data.join(agora_node::hub_record::FILE),
            b"\xff\xffnot a record",
        )
        .unwrap();
        assert_eq!(hub_record_line(&say(), &data), None);
        // A conflicting record someone offered, and one of another Agora: said, with when and by which device.
        assert_eq!(hub_record_refused_line(&say(), &data), None);
        std::fs::write(
            data.join(agora_node::hub_record::REFUSED_FILE),
            "hub.record_conflict 1 2 web-9 1700000000000\n",
        )
        .unwrap();
        let line = hub_record_refused_line(&say(), &data).unwrap();
        assert!(
            line.contains("epoch 1") && line.contains("record 2") && line.contains("web-9"),
            "{line}"
        );
        std::fs::write(
            data.join(agora_node::hub_record::REFUSED_FILE),
            "hub.record_other_group 3 1 web-9 1700000000000\n",
        )
        .unwrap();
        assert!(hub_record_refused_line(&say(), &data)
            .unwrap()
            .contains("another Agora"));
        // The hub's record signed by a device this machine does not trust as the owner's: said, with the device and what to run.
        assert_eq!(hub_record_untrusted_line(&say(), &data), None);
        std::fs::write(
            data.join(agora_node::hub_record::UNTRUSTED_FILE),
            "hub.record_untrusted 1 1 web-860d 1700000000000\n",
        )
        .unwrap();
        let line = hub_record_untrusted_line(&say(), &data).unwrap();
        assert!(
            line.contains("web-860d") && line.contains("agora wing trust --from-hub"),
            "{line}"
        );
        // t-2555: the agents whose box holds an old notice, named, with what to do there; nothing without a note.
        assert_eq!(notice_left_line(&say(), &data), None);
        std::fs::write(
            data.join(agora_node::notice_box::FILE),
            "agent-24 1700000000000\nmac/agent-40 1700000001000\n",
        )
        .unwrap();
        let line = notice_left_line(&say(), &data).unwrap();
        assert!(
            line.contains("agent-24, mac/agent-40") && line.contains("Enter"),
            "{line}"
        );
        let _ = std::fs::remove_dir_all(&data);
    }

    /// t-645 step 4: what `agora status` says of `update.auto`, from what the running node wrote at its start and its last update by
    /// itself.
    #[test]
    fn status_says_whether_the_node_updates_itself_and_why_not() {
        let data = std::env::temp_dir().join(format!("agora-status-auto-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&data);
        std::fs::create_dir_all(&data).unwrap();
        let lines = |running: bool| update_auto_lines(&say(), &data, running, 5 * 3_600_000 + 7);
        assert!(lines(true).is_empty());
        agora_node::updates::write_auto_state(&data, "stable", "").unwrap();
        assert_eq!(
            lines(true),
            ["updates itself from your Agora (update.auto = stable)"]
        );
        // Only for a node that runs: what it found at its start may be old.
        assert!(lines(false).is_empty());
        for (off, says) in [
            ("channel", "not the channel"),
            ("supervisor", "restart its service once"),
            ("unreadable", "could not be read"),
        ] {
            agora_node::updates::write_auto_state(
                &data,
                if off == "unreadable" {
                    "off"
                } else {
                    "preview"
                },
                off,
            )
            .unwrap();
            let l = lines(true);
            assert!(
                l.len() == 1 && l[0].contains("does nothing") && l[0].contains(says),
                "{l:?}"
            );
        }
        agora_node::updates::write_auto_state(&data, "off", "").unwrap();
        assert!(lines(true).is_empty());
        std::fs::write(
            data.join(agora_node::updates::AUTO_LAST_FILE),
            "0.3.51 done 7\n",
        )
        .unwrap();
        assert_eq!(lines(false), ["last update by itself: 0.3.51, 5 h ago"]);
        std::fs::write(
            data.join(agora_node::updates::AUTO_LAST_FILE),
            "0.3.52 put_back 5000000\n",
        )
        .unwrap();
        let l = lines(false);
        assert!(
            l[0].contains("0.3.52") && l[0].contains("put back") && l[0].contains("3 h ago"),
            "{l:?}"
        );
        // Garbled files say nothing.
        std::fs::write(
            data.join(agora_node::updates::AUTO_STATE_FILE),
            "sometimes -\n",
        )
        .unwrap();
        std::fs::write(
            data.join(agora_node::updates::AUTO_LAST_FILE),
            "../x done 1\n",
        )
        .unwrap();
        assert!(lines(true).is_empty());
        let _ = std::fs::remove_dir_all(&data);
    }

    fn line(state: Option<Option<LinkState>>, macos: bool) -> Option<String> {
        link_line(
            &say(),
            Some(("wss://hub.example:7444".into(), "mac".into())),
            state,
            macos,
        )
    }

    /// "Connected" is only for a link that is up now; every other state says not connected (the bug: it was printed for the
    /// configured hub whatever the link did).
    #[test]
    fn status_says_connected_only_for_a_link_that_is_up() {
        let up = line(Some(Some(LinkState::Up)), false).unwrap();
        assert!(
            up.starts_with("connected to wss://hub.example:7444 as mac"),
            "{up}"
        );
        let route = LinkState::down_transport("No route to host (os error 65)");
        for state in [
            Some(Some(LinkState::Connecting)),
            Some(None),
            Some(Some(route.clone())),
            Some(Some(LinkState::down_transport(
                "Connection refused (os error 61)",
            ))),
            Some(Some(LinkState::down_transport(
                "invalid peer certificate: UnknownIssuer",
            ))),
            Some(Some(LinkState::down_hub_refused("auth.unauthenticated"))),
            Some(Some(LinkState::down_transport(
                "received fatal alert: UnknownCA",
            ))),
            Some(Some(LinkState::down(link_state::CLOSED, ""))),
            Some(Some(LinkState::down(link_state::EVENT_REFUSED, "57"))),
            Some(Some(LinkState::down_transport("something new"))),
        ] {
            let t = line(state.clone(), false).unwrap();
            assert!(!t.starts_with("connected to"), "{state:?}: {t}");
            assert!(
                t.contains("not connected to") || t.contains("is not known"),
                "{t}"
            );
            assert!(!t.contains(" as mac"), "{t}");
        }
        // A node that is not running says nothing about a link; a machine that is not enrolled says so.
        assert_eq!(line(None, false), None);
        assert_eq!(
            link_line(&say(), None, Some(Some(LinkState::Up)), false).unwrap(),
            "not connected to an Agora"
        );
    }

    /// After `agora node enroll` with another hub the folder names the new hub while the running node still holds its link to the old
    /// one: "connected" names the hub it is connected to, and every other state the hub the machine is set up for.
    #[test]
    fn status_names_the_hub_the_running_link_is_open_to() {
        let set_up = || Some(("wss://new.example:7444".to_string(), "mac".to_string()));
        // The old hub may know this machine by another name.
        let open = || Some(("wss://old.example:7443".to_string(), "laptop".to_string()));
        let up = link_line(
            &say(),
            shown_link(set_up(), Some(&LinkState::Up), open()),
            Some(Some(LinkState::Up)),
            false,
        )
        .unwrap();
        assert!(
            up.starts_with("connected to wss://old.example:7443 as laptop"),
            "{up}"
        );
        // An older node's note has no address.
        assert_eq!(shown_link(set_up(), Some(&LinkState::Up), None), set_up());
        let down = LinkState::down(link_state::CLOSED, "");
        assert_eq!(shown_link(set_up(), Some(&down), open()), set_up());
        assert_eq!(shown_link(set_up(), None, open()), set_up());
        assert_eq!(shown_link(None, Some(&LinkState::Up), open()), None);
    }

    /// Under that line: the hub the machine is set up for and the restart that takes it there, only when it is another hub.
    #[test]
    fn status_says_how_a_machine_that_joined_another_hub_gets_there() {
        let d = std::env::temp_dir().join(format!("agora-elsewhere-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        let ca = rcgen::generate_simple_self_signed(vec!["hub".into()])
            .unwrap()
            .cert
            .pem();
        let fp = agora_node::pairing_client::ca_fingerprint(&ca).unwrap();
        std::fs::write(d.join("ca.pem"), &ca).unwrap();
        std::fs::write(d.join("url"), "wss://new.example:7444\n").unwrap();
        let note = |state: &str, ca: &str| {
            std::fs::write(
                d.join(link_state::FILE),
                format!("{state}\n12\nlaptop\nwss://old.example:7443\n{ca}\n"),
            )
            .unwrap();
        };
        // The same hub at another of its addresses.
        note("up", &fp);
        assert_eq!(enrolled_elsewhere_line(&say(), &d, &d), None);
        note("up", &"AB:".repeat(32));
        let line = enrolled_elsewhere_line(&say(), &d, &d).unwrap();
        assert!(
            line.contains("wss://new.example:7444") && line.contains("agora down"),
            "{line}"
        );
        note("connecting", &"AB:".repeat(32));
        assert_eq!(enrolled_elsewhere_line(&say(), &d, &d), None);
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn status_shows_the_reason_and_points_to_local_network_only_on_macos() {
        let route = Some(Some(LinkState::down_transport(
            "No route to host (os error 65)",
        )));
        let mac = line(route.clone(), true).unwrap();
        assert!(mac.contains("No route to host (os error 65)"), "{mac}");
        assert!(
            mac.contains("Local Network") && mac.contains("restart the local service once more"),
            "{mac}"
        );
        let other = line(route, false).unwrap();
        assert!(
            other.contains("os error 65") && !other.contains("Local Network"),
            "{other}"
        );
        let refused = line(
            Some(Some(LinkState::down_transport(
                "Connection refused (os error 61)",
            ))),
            true,
        )
        .unwrap();
        assert!(
            refused.contains("nothing is listening") && !refused.contains("Local Network"),
            "{refused}"
        );
        for gone in [
            "timed out",
            "Host is down (os error 64)",
            "Network is unreachable (os error 51)",
        ] {
            let off = line(Some(Some(LinkState::down_transport(gone))), true).unwrap();
            assert!(
                off.contains("cannot reach it") && off.contains(gone) && !off.contains("macOS"),
                "{off}"
            );
        }
        let tr = link_line(
            &Say(Catalog::for_locale("tr")),
            Some(("wss://h:1".into(), "m".into())),
            Some(Some(LinkState::down_transport(
                "No route to host (os error 65)",
            ))),
            true,
        )
        .unwrap();
        assert!(
            tr.contains("Yerel Ağ") && tr.contains("yeniden başlatın"),
            "{tr}"
        );
    }

    #[test]
    fn the_login_question_defaults_to_yes_but_never_answers_itself() {
        for yes in ["", "y", "yes", "e", "evet"] {
            assert!(wants_autostart(Some(yes)), "{yes:?}");
        }
        for no in ["n", "no", "h", "hayır", "later"] {
            assert!(!wants_autostart(Some(no)), "{no:?}");
        }
        // The input ended (no person answered): nothing is registered.
        assert!(!wants_autostart(None));
    }

    /// Linux's follow-up to #543: `agora down` deletes a lock only while it names the process it stopped. A lock another supervisor
    /// took in the meantime, or one still being written, stays.
    /// Codex's review of #548: the check of what the lock names and its removal are one step against a supervisor replacing it. Here
    /// the "supervisor" holds the guard while it replaces the lock; the removal that started meanwhile waits for it, then sees the new
    /// holder and keeps the lock. Without the guard it would have deleted the lock it checked a moment before.
    #[test]
    fn removing_a_lock_waits_for_a_replacement_in_progress() {
        let dir = tmp("guard");
        let lock = dir.join("node.lock");
        let me = LockInfo::of(std::process::id()).unwrap();
        let stopped = LockInfo {
            pid: me.pid,
            start: me.start + 1,
            version: String::new(),
            in_job: false,
        };
        std::fs::write(&lock, stopped.text()).unwrap();
        let held = guard(&lock).unwrap();
        let remover = {
            let (lock, stopped) = (lock.clone(), stopped.clone());
            // The guard waits 10 s. A runner that stalls the whole process longer than that (seen on Ubuntu CI: a 14 s gap) lets
            // the waiting thread run first when it resumes, past its deadline while the guard is still held: TimedOut, although
            // nothing is wrong. Tried again a bounded number of times; one that never gets the guard still fails.
            std::thread::spawn(move || {
                for _ in 0..3 {
                    match remove_lock_of(&lock, &stopped) {
                        Err(e) if e.kind() == std::io::ErrorKind::TimedOut => continue,
                        r => return r.unwrap(),
                    }
                }
                panic!("the guard was never let go");
            })
        };
        std::thread::sleep(Duration::from_millis(300));
        assert!(lock.exists(), "the removal did not wait for the guard");
        // The replacement: a new holder writes its lock, then lets go.
        std::fs::write(&lock, me.text()).unwrap();
        drop(held);
        remover.join().unwrap();
        assert_eq!(
            read_lock(&lock).map(|l| (l.pid, l.start)),
            Some((me.pid, me.start))
        );
        let _ = std::fs::remove_dir_all(dir);
    }

    /// Linux's review of #551: a holder of the guard that is stopped (or hangs) makes the next change wait a bounded time and fail
    /// with `TimedOut`, never forever.
    #[test]
    fn a_guard_held_by_another_waits_a_bounded_time() {
        let dir = tmp("guard-wait");
        let lock = dir.join("run").join("node.lock");
        let held = guard(&lock).unwrap();
        let started = Instant::now();
        let e = guard_within(&lock, Duration::from_millis(300)).unwrap_err();
        assert_eq!(e.kind(), std::io::ErrorKind::TimedOut);
        assert!(started.elapsed() < Duration::from_secs(5));
        drop(held);
        assert!(guard_within(&lock, Duration::from_millis(300)).is_ok());
        let _ = std::fs::remove_dir_all(dir);
    }

    /// Linux's follow-up to #560: when another process holds the guard, removing the lock fails (TimedOut) instead of returning as if
    /// done, so `agora down` can say so and fail.
    #[test]
    fn removing_a_lock_under_a_held_guard_fails() {
        let dir = tmp("guard-held-remove");
        let lock = dir.join("run").join("node.lock");
        let held = guard(&lock).unwrap();
        let me = LockInfo::of(std::process::id()).unwrap();
        std::fs::write(&lock, me.text()).unwrap();
        // A short wait, through the same path `remove_lock_of` takes.
        let e = guard_within(&lock, Duration::from_millis(200)).unwrap_err();
        assert_eq!(e.kind(), std::io::ErrorKind::TimedOut);
        drop(held);
        remove_lock_of(&lock, &me).unwrap();
        assert!(!lock.exists());
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn down_removes_only_the_lock_of_the_process_it_stopped() {
        let dir = tmp("lock-of");
        let lock = dir.join("node.lock");
        let me = LockInfo::of(std::process::id()).unwrap();
        let stopped = LockInfo {
            pid: me.pid,
            start: me.start + 1,
            version: String::new(),
            in_job: false,
        };
        std::fs::write(&lock, me.text()).unwrap();
        remove_lock_of(&lock, &stopped).unwrap();
        assert!(lock.exists(), "a newer holder's lock was deleted");
        std::fs::write(&lock, "").unwrap();
        remove_lock_of(&lock, &me).unwrap();
        assert!(lock.exists(), "a lock being written was deleted");
        std::fs::write(&lock, me.text()).unwrap();
        remove_lock_of(&lock, &me).unwrap();
        assert!(!lock.exists());
        let _ = std::fs::remove_dir_all(dir);
    }

    /// `agora down` refused a `run` folder that is a link only after it had stopped the process a lock there names: through a link
    /// to another Agora home's `run`, it stopped that home's hub. Now it is refused first (a start refuses it too) and the process
    /// and its lock stay; the same lock in a plain folder is stopped.
    #[test]
    fn down_refuses_a_linked_run_folder_before_stopping_anything() {
        let dir = tmp("run-link");
        let (home, elsewhere, plain) = (dir.join("home"), dir.join("elsewhere"), dir.join("plain"));
        for d in [&home, &elsewhere, &plain.join("run")] {
            std::fs::create_dir_all(d).unwrap();
        }
        // A live process for the lock to name: this test binary again, waiting in `supervise`'s child helper.
        let mut child = std::process::Command::new(std::env::current_exe().unwrap())
            .args([
                "--exact",
                "supervise::tests::child_helper",
                "--nocapture",
                "--test-threads=1",
            ])
            .env("AGORA_TEST_CHILD", "60000 0")
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .spawn()
            .unwrap();
        let held = LockInfo::of(child.id()).unwrap();
        std::fs::write(elsewhere.join("hub.lock"), held.text()).unwrap();
        agora_platform::link_dir(&elsewhere, &home.join("run")).unwrap();

        let mut code = ExitCode::SUCCESS;
        let stopped = stop_role(&say(), &home, None, Role::Hub, &mut code);
        let (survived, lock_kept) = (held.alive(), elsewhere.join("hub.lock").exists());

        // Control: the same lock in a plain `run` folder is believed, and its process is stopped.
        std::fs::write(plain.join("run").join("hub.lock"), held.text()).unwrap();
        let mut plain_code = ExitCode::SUCCESS;
        let plain_stopped = stop_role(&say(), &plain, None, Role::Hub, &mut plain_code);
        let _ = child.kill();
        let _ = child.wait();
        let _ = std::fs::remove_dir_all(dir);

        assert!(
            !stopped && survived,
            "a lock behind a linked run folder was acted on"
        );
        assert!(lock_kept);
        assert!(code == ExitCode::from(1));
        assert!(plain_stopped && plain_code == ExitCode::SUCCESS);
    }

    /// t-5316: the desktop app is given this machine's hub where it listens: `localhost` for a wildcard or the default loopback, the
    /// address itself otherwise (nothing answers on `localhost` there).
    #[test]
    fn the_desktop_app_reaches_the_own_hub_where_it_listens() {
        let home = tmp("desktop-hub");
        let mut m = Machine {
            roles: vec!["hub".into()],
            ui: Ui::None,
            hub_listen: "172.18.0.2:7443".into(),
            hub_names: vec!["localhost".into()],
            hub_dir: home.join("hub"),
            node_projects: vec![],
            resume: None,
        };
        let ca = m.hub_dir.join("ca.pem");
        assert_eq!(
            desktop_hub(&home, &m),
            Some(("172.18.0.2:7443".into(), ca.clone()))
        );
        m.hub_listen = "[fd00::5]:7443".into();
        assert_eq!(
            desktop_hub(&home, &m),
            Some(("[fd00::5]:7443".into(), ca.clone()))
        );
        for wildcard in ["0.0.0.0:7443", "[::]:7443", "127.0.0.1:7443"] {
            m.hub_listen = wildcard.into();
            assert_eq!(
                desktop_hub(&home, &m),
                Some(("localhost:7443".into(), ca.clone()))
            );
        }
        let _ = std::fs::remove_dir_all(home);
    }

    /// t-5316: `agora web`'s address. A wildcard or the default IPv4 loopback is the certificate's `localhost`; any other address is
    /// named in the leaf when the hub binds, so the browser is sent there (an IPv6 one in brackets, a zone as `%25`, RFC 6874).
    #[test]
    fn the_sign_in_address_is_where_the_hub_listens() {
        for (listen, host) in [
            ("0.0.0.0:7443", "localhost:7443"),
            ("[::]:7443", "localhost:7443"),
            ("127.0.0.1:7443", "localhost:7443"),
            ("127.0.0.2:7443", "127.0.0.2:7443"),
            ("172.18.0.2:7443", "172.18.0.2:7443"),
            ("[::1]:7443", "[::1]:7443"),
            ("[fd00::5]:7443", "[fd00::5]:7443"),
            ("[fe80::1%2]:7443", "[fe80::1%252]:7443"),
        ] {
            assert_eq!(
                web_sign_in_url(listen.parse().unwrap(), "AB12"),
                format!("https://{host}/#code=AB12"),
                "{listen}"
            );
        }
    }

    /// `agora --listen` changes the hub's address from its next start on, but the front door then looked for the running hub at the
    /// new address ("did not start", exit 1). A running hub is reached where it wrote that it listens, unless that record is older
    /// than the lock it runs under (left by the hub before); with no running hub, `hub_listen` decides.
    #[test]
    fn the_running_hub_is_reached_where_it_listens() {
        let home = tmp("hub-addr");
        let mut m = Machine {
            roles: vec!["hub".into()],
            ui: Ui::None,
            hub_listen: "127.0.0.1:7446".into(),
            hub_names: vec!["localhost".into()],
            hub_dir: home.join("hub"),
            node_projects: vec![],
            resume: None,
        };
        std::fs::create_dir_all(&m.hub_dir).unwrap();
        std::fs::create_dir_all(home.join("run")).unwrap();
        let record = m.hub_dir.join(crate::hubcli::LISTEN_FILE);
        let lock = Role::Hub.lock(&home);
        let touch = |p: &Path, t: std::time::SystemTime| {
            std::fs::File::options()
                .write(true)
                .open(p)
                .unwrap()
                .set_modified(t)
                .unwrap();
        };
        let at = std::time::SystemTime::now();
        let secs = Duration::from_secs(10);

        // No running hub: where `hub_listen` names, also with a record from a hub before.
        assert_eq!(hub_addr(&home, &m).as_deref(), Some("127.0.0.1:7446"));
        std::fs::write(&record, "127.0.0.1:7445").unwrap();
        assert_eq!(hub_addr(&home, &m).as_deref(), Some("127.0.0.1:7446"));
        // Running (the lock names this live process) and the record written after the lock: the record.
        std::fs::write(&lock, LockInfo::of(std::process::id()).unwrap().text()).unwrap();
        touch(&lock, at);
        touch(&record, at + secs);
        assert_eq!(hub_addr(&home, &m).as_deref(), Some("127.0.0.1:7445"));
        m.hub_listen = "127.0.0.1:7445".into();
        assert!(!hub_listener_line(&say(), &home, &m).contains("next start"));
        m.hub_listen = "127.0.0.1:7446".into();
        let line = hub_listener_line(&say(), &home, &m);
        assert!(line.contains("listens on 127.0.0.1:7445"), "{line}");
        assert!(line.contains("next start: 127.0.0.1:7446"), "{line}");
        // Its port, reached on loopback, as `hub_listen`'s is.
        std::fs::write(&record, "0.0.0.0:7447").unwrap();
        touch(&record, at + secs);
        assert_eq!(hub_addr(&home, &m).as_deref(), Some("127.0.0.1:7447"));
        assert!(hub_listener_line(&say(), &home, &m).contains("0.0.0.0:7447"));
        // A record older than the lock is a hub before's: not believed.
        touch(&record, at - secs);
        assert_eq!(hub_addr(&home, &m).as_deref(), Some("127.0.0.1:7446"));
        let line = hub_listener_line(&say(), &home, &m);
        assert!(
            !line.contains("listens on") && !line.contains("7447"),
            "{line}"
        );
        assert!(line.contains("127.0.0.1:7446"), "{line}");
        let _ = std::fs::remove_dir_all(home);
    }

    #[test]
    fn hub_addr_and_local_addr_preserve_ipv6_loopback() {
        let ipv6_addr_dir = tmp("ipv6-addr");
        let mut m = Machine::joined(&ipv6_addr_dir);
        m.hub_listen = "[::1]:7448".into();
        assert_eq!(m.local_addr().as_deref(), Some("[::1]:7448"));
        m.hub_listen = "[::]:7449".into();
        assert_eq!(m.local_addr().as_deref(), Some("[::1]:7449"));
    }

    #[test]
    fn a_new_local_listener_does_not_redirect_a_link_to_another_hub() {
        let home = tmp("other-hub-listener");
        let mut m = Machine::joined(&home);
        m.roles.push("hub".into());
        m.hub_listen = "127.0.0.1:7451".into();
        save(&home, &m).unwrap();
        let ca = agora_hub::ca::Ca::generate("local hub").unwrap();
        let other = agora_hub::ca::Ca::generate("other hub").unwrap();
        let dir = home.join("link");
        std::fs::create_dir_all(&dir).unwrap();
        let url = dir.join("url");
        let remote_url = "wss://other.example.test:7450";
        std::fs::write(&url, remote_url).unwrap();
        std::fs::write(dir.join("node-id"), "desk").unwrap();
        std::fs::write(dir.join("ca.pem"), other.cert_pem()).unwrap();

        update_local_link(
            &home,
            &m.hub_dir,
            m.hub_listen.parse().unwrap(),
            ca.cert_pem(),
        )
        .unwrap();

        assert_eq!(std::fs::read_to_string(url).unwrap(), remote_url);
        assert_eq!(
            std::fs::read_to_string(dir.join("ca.pem")).unwrap(),
            other.cert_pem()
        );
        let _ = std::fs::remove_dir_all(home);
    }

    /// A test's folder, removed when the test ends (before, every run left `agora-fd-*` folders in the temp folder). Bind it before what is
    /// started or opened in it, so that has ended by then.
    struct Tmp(std::path::PathBuf);

    impl std::ops::Deref for Tmp {
        type Target = std::path::PathBuf;
        fn deref(&self) -> &std::path::PathBuf {
            &self.0
        }
    }

    impl AsRef<std::path::Path> for Tmp {
        fn as_ref(&self) -> &std::path::Path {
            &self.0
        }
    }

    impl AsRef<std::ffi::OsStr> for Tmp {
        fn as_ref(&self) -> &std::ffi::OsStr {
            self.0.as_os_str()
        }
    }

    impl Drop for Tmp {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    fn tmp(name: &str) -> Tmp {
        let d = std::env::temp_dir().join(format!("agora-fd-{}-{name}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        Tmp(d)
    }

    /// Issue #877: a `machine.toml` an older version (or an open volume ACL) left readable and writable by others is closed the next
    /// time it is read.
    #[cfg(unix)]
    #[test]
    fn a_machine_file_left_open_is_closed_when_read() {
        use std::os::unix::fs::PermissionsExt;
        let h = tmp("machine-open");
        save(&h, &Machine::joined(&h)).unwrap();
        let path = machine_path(&h);
        std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o666)).unwrap();
        assert!(load(&h).is_some());
        assert_eq!(
            std::fs::metadata(&path).unwrap().permissions().mode() & 0o777,
            0o600
        );
        let _ = std::fs::remove_dir_all(h);
    }

    #[test]
    fn a_browser_is_opened_only_on_a_machine_with_a_screen_and_by_the_panel_only_at_a_terminal() {
        let env = |set: &'static [&'static str]| move |k: &str| set.contains(&k);
        let desktop: &[&str] = &["DISPLAY", "WAYLAND_DISPLAY"];
        for needs_terminal in [false, true] {
            assert!(may_open_browser(needs_terminal, true, &env(desktop)));
            // Negative controls, one reason each: CI, the opt-out, SSH, and Linux with no display; for every command.
            for refused in [
                &["DISPLAY", "CI"][..],
                &["DISPLAY", NO_BROWSER_ENV],
                &["DISPLAY", "SSH_CONNECTION"],
            ] {
                assert!(
                    !may_open_browser(needs_terminal, true, &env(refused)),
                    "{refused:?}"
                );
            }
            if std::env::consts::OS == "linux" {
                assert!(!may_open_browser(needs_terminal, true, &env(&[])));
            }
        }
        // Without a terminal: `agora web` (a desktop launcher or shortcut) still opens it; `agora panel` does not.
        assert!(may_open_browser(false, false, &env(desktop)));
        assert!(!may_open_browser(true, false, &env(desktop)));
        // Without a terminal the other gates still hold for `agora web`.
        assert!(!may_open_browser(false, false, &env(&["DISPLAY", "CI"])));
    }

    #[test]
    fn the_default_interface_is_the_browser_unless_there_is_no_screen() {
        let none = |_: &str| false;
        let ssh = |k: &str| k == "SSH_CONNECTION";
        assert_eq!(Ui::default_for(&ssh), Ui::Tui);
        if std::env::consts::OS == "linux" {
            assert_eq!(Ui::default_for(&none), Ui::Tui);
            assert_eq!(Ui::default_for(&|k: &str| k == "DISPLAY"), Ui::Web);
        } else {
            assert_eq!(Ui::default_for(&none), Ui::Web);
        }
    }

    #[test]
    fn the_machine_file_reads_back_what_it_wrote() {
        let m = Machine {
            roles: vec!["hub".into(), "node".into()],
            ui: Ui::Web,
            hub_listen: "0.0.0.0:7445".into(),
            hub_names: vec!["localhost".into(), "box".into(), "192.168.1.5".into()],
            hub_dir: PathBuf::from(r#"C:\Users\a "b"\.agora\hub"#),
            node_projects: vec![PathBuf::from("/home/a/proj"), PathBuf::from("/x\ty")],
            resume: Some(false),
        };
        assert_eq!(Machine::parse(&m.to_toml()), Some(m.clone()));
        // ADR-0086 step 4: the standby is a role like the others.
        let mut with_standby = m.clone();
        with_standby.roles.push("standby".into());
        assert_eq!(
            Machine::parse(&with_standby.to_toml()),
            Some(with_standby.clone())
        );
        assert_eq!(Role::from_name("standby"), Some(Role::Standby));
        assert_eq!(Role::Standby.name(), "standby");
        assert_eq!(m.local_addr().as_deref(), Some("127.0.0.1:7445"));
        assert_eq!(
            own_hub_url(m.hub_listen.parse().unwrap()),
            "wss://localhost:7445"
        );
        // t-966, RFC 6874: a scoped listener's zone delimiter is `%25` in the URL; addresses without a zone are as they were.
        assert_eq!(
            own_hub_url("[fe80::1%2]:7443".parse().unwrap()),
            "wss://[fe80::1%252]:7443"
        );
        assert_eq!(
            own_hub_url("192.168.1.5:7443".parse().unwrap()),
            "wss://192.168.1.5:7443"
        );
        assert_eq!(
            own_hub_url("[fd00::5]:7443".parse().unwrap()),
            "wss://[fd00::5]:7443"
        );
        // Unknown keys are ignored; a hub without an address is not a usable file.
        let text = format!("{}future = \"x\"\n", m.to_toml());
        assert!(Machine::parse(&text).is_some());
        assert_eq!(
            Machine::parse("roles = [\"hub\"]\nhub_dir = \"/h\"\n"),
            None
        );
        assert_eq!(Machine::parse("roles = [\"hub\"\n"), None);
        assert_eq!(Machine::parse("ui = \"tui\"\n"), None);
        assert_eq!(Ui::parse("phone"), None);
        // ADR-0048 Amendment F: the desktop app is a choice that is saved and read back.
        assert_eq!(Ui::parse("desktop"), Some(Ui::Desktop));
        let desktop = Machine {
            ui: Ui::Desktop,
            ..m.clone()
        };
        assert_eq!(Machine::parse(&desktop.to_toml()), Some(desktop));
    }

    #[test]
    fn agents_come_back_unless_the_owner_said_no() {
        // ADR-0062 item 4: a file from before the setting was never asked (no resume by itself); only "auto" is yes; the node command
        // carries it.
        let yes = Machine {
            roles: vec!["hub".into(), "node".into()],
            ui: Ui::Tui,
            hub_listen: "127.0.0.1:7445".into(),
            hub_names: vec!["localhost".into()],
            hub_dir: PathBuf::from("/h"),
            node_projects: vec![],
            resume: Some(true),
        };
        let old = Machine {
            resume: None,
            ..yes.clone()
        };
        assert!(!old.to_toml().contains("resume"), "{}", old.to_toml());
        assert_eq!(Machine::parse(&old.to_toml()), Some(old.clone()));
        assert_eq!(Machine::parse(&yes.to_toml()), Some(yes.clone()));
        let no = Machine {
            resume: Some(false),
            ..yes.clone()
        };
        assert!(no.to_toml().contains("resume = \"ask\""));
        assert_eq!(Machine::parse(&no.to_toml()), Some(no.clone()));
        let odd = yes.to_toml().replace("\"auto\"", "\"always\"");
        assert_eq!(Machine::parse(&odd), Some(no.clone()));

        let args = |m: &Machine, role: Role| -> Vec<String> {
            command(Path::new("/h"), m, role)
                .unwrap()
                .get_args()
                .map(|a| a.to_string_lossy().into_owned())
                .collect()
        };
        assert!(args(&yes, Role::Node).ends_with(&["--resume".into(), "auto".into()]));
        assert!(!args(&no, Role::Node).contains(&"--resume".into()));
        assert!(!args(&old, Role::Node).contains(&"--resume".into()));
        assert!(!args(&yes, Role::Hub).contains(&"--resume".into()));

        // `agora --resume ask|auto` reaches the node's supervisor for this run only.
        let sup = |r: Option<bool>| -> Vec<String> {
            supervisor_command(Path::new("/h"), Role::Node, r)
                .unwrap()
                .get_args()
                .map(|a| a.to_string_lossy().into_owned())
                .collect()
        };
        assert!(!sup(None).contains(&"--resume".into()));
        assert!(sup(Some(false)).ends_with(&["--resume".into(), "ask".into()]));
        assert!(sup(Some(true)).ends_with(&["--resume".into(), "auto".into()]));

        for a in ["", "y", "evet", "maybe"] {
            assert!(wants_resume(a), "{a}");
        }
        for a in ["n", "no", "h", "hayır"] {
            assert!(!wants_resume(a), "{a}");
        }
        // Input that ended is no answer: asked again next time.
        let mut input: &[u8] = b"";
        assert_eq!(ask_resume(&say(), &mut input, &mut Vec::new()), None);
    }

    #[test]
    fn a_joined_machine_is_asked_once_whether_to_start_at_login() {
        use crate::servicecmd::AtLogin;
        let step = |first, answered, terminal, at| login_step(first, answered, terminal, || at);
        // The first run asks as before and does not look.
        assert_eq!(
            login_step(true, true, true, || unreachable!("not looked up")),
            LoginStep::Ask
        );
        // The joined machine's first run in a terminal: asked only where nothing is registered.
        assert_eq!(step(false, true, true, AtLogin::Unset), LoginStep::Ask);
        for at in [AtLogin::Set, AtLogin::Partly] {
            assert_eq!(step(false, true, true, at), LoginStep::NameOthers);
        }
        assert_eq!(
            step(false, true, true, AtLogin::Unknown),
            LoginStep::Nothing
        );
        // The resume question had no answer: both come again next time.
        assert_eq!(step(false, false, true, AtLogin::Unset), LoginStep::Nothing);
        // No terminal: never a question; one line where nothing is registered.
        for answered in [false, true] {
            assert_eq!(
                step(false, answered, false, AtLogin::Unset),
                LoginStep::Later
            );
            for at in [AtLogin::Set, AtLogin::Partly, AtLogin::Unknown] {
                assert_eq!(step(false, answered, false, at), LoginStep::Nothing);
            }
        }
        // A machine that joined has no resume answer yet, and one that answered keeps it: that is what makes it once.
        let mut m = Machine::joined(Path::new("home"));
        assert_eq!(m.resume, None);
        m.resume = Some(false);
        assert_eq!(Machine::parse(&m.to_toml()).unwrap().resume, Some(false));
    }

    #[test]
    fn a_no_to_starting_at_login_says_how_to_change_it() {
        let ask = |answer: &str| {
            let (mut input, mut out) = (answer.as_bytes(), Vec::new());
            let yes = ask_autostart(&say(), &mut input, &mut out);
            (yes, String::from_utf8(out).unwrap())
        };
        for answer in ["\n", "y\n"] {
            let (yes, out) = ask(answer);
            assert!(yes && !out.contains("agora service install"), "{out}");
        }
        for answer in ["n\n", ""] {
            let (yes, out) = ask(answer);
            assert!(!yes && out.contains("agora service install"), "{out}");
        }
    }

    #[test]
    fn a_hostname_becomes_a_valid_node_id() {
        assert_eq!(node_id_from(Some("My Laptop.local\n".into())), "my-laptop");
        assert_eq!(node_id_from(Some("mac.lan".into())), "mac");
        assert_eq!(node_id_from(Some("--Box (2)".into())), "box--2");
        assert_eq!(node_id_from(None), "this-machine");
        assert_eq!(node_id_from(Some("x".repeat(80))).len(), 64);
    }

    /// git in `dir` with a fixed author and no config of the person running the tests.
    fn git(dir: &Path, args: &[&str]) {
        let ok = std::process::Command::new("git")
            .current_dir(dir)
            .args([
                "-c",
                "user.name=t",
                "-c",
                "user.email=t@t",
                "-c",
                "commit.gpgsign=false",
            ])
            .args(args)
            .env("GIT_CONFIG_NOSYSTEM", "1")
            .status()
            .unwrap()
            .success();
        assert!(ok, "git {args:?}");
    }

    #[test]
    fn a_folder_from_git_init_with_no_commit_is_not_offered_as_the_project() {
        // t-3228: the node cannot open a checkout with no root commit and stops at once; the first run must not save it.
        let home = tmp("unborn");
        let repo = home.join("repo");
        std::fs::create_dir_all(&repo).unwrap();
        git(&repo, &["init", "-q"]);
        let mut input: &[u8] = b"2\n";
        let m = ask(
            &say(),
            &mut input,
            &mut Vec::new(),
            &home,
            &repo,
            Ui::None,
            None,
        )
        .unwrap()
        .unwrap();
        assert!(m.node_projects.is_empty(), "{:?}", m.node_projects);

        // The same folder after its first commit is offered.
        git(&repo, &["commit", "-q", "--allow-empty", "-m", "first"]);
        let mut input: &[u8] = b"2\n";
        let m = ask(
            &say(),
            &mut input,
            &mut Vec::new(),
            &home,
            &repo,
            Ui::None,
            None,
        )
        .unwrap()
        .unwrap();
        assert_eq!(m.node_projects, std::slice::from_ref(&repo));
    }

    #[test]
    fn setup_guidance_cancellation_leaves_the_missing_home_absent() {
        let root = tmp("cancel-setup");
        let home = root.join("missing");
        let mut input: &[u8] = b"";
        let mut out = Vec::new();
        let reply = ask(&say(), &mut input, &mut out, &home, &root, Ui::None, None);
        assert!(matches!(reply, Err(code) if code == ExitCode::from(2)));
        assert!(!out.is_empty());
        assert_eq!(std::fs::read_dir(&root).unwrap().count(), 0);
    }

    #[test]
    fn setup_guidance_does_not_ask_for_settings_that_cannot_be_saved() {
        let home = tmp("not-a-folder");
        let file = home.join("not-a-folder");
        std::fs::write(&file, "keep").unwrap();
        for catalog in [Catalog::english(), Catalog::turkish()] {
            let answers = b"2\nn\n";
            let mut input = &answers[..];
            let mut out = Vec::new();
            let result = ask(
                &Say(catalog),
                &mut input,
                &mut out,
                &file,
                &home,
                Ui::None,
                None,
            );
            assert!(matches!(result, Err(code) if code == ExitCode::from(1)));
            assert_eq!(input, answers);
            assert!(out.is_empty());
            assert_eq!(std::fs::read(&file).unwrap(), b"keep");
        }
    }

    #[test]
    fn the_first_run_asks_once_and_join_without_an_address_explains() {
        let home = tmp("ask");
        let repo = home.join("repo");
        std::fs::create_dir_all(&repo).unwrap();
        git(&repo, &["init", "-q"]);
        git(&repo, &["commit", "-q", "--allow-empty", "-m", "first"]);
        let mut out = Vec::new();

        // A wrong answer is asked again; 1 then "y" listens on every address with the machine's names.
        let mut input: &[u8] = b"9\n1\ny\n";
        let m = ask(&say(), &mut input, &mut out, &home, &repo, Ui::Tui, None)
            .unwrap()
            .unwrap();
        assert_eq!(m.roles, ["hub", "node"]);
        assert!(m.hub_listen.starts_with("0.0.0.0:"), "{}", m.hub_listen);
        assert_eq!(m.hub_names[0], "localhost");
        assert_eq!(m.node_projects, std::slice::from_ref(&repo));
        assert_eq!(m.hub_dir, home.join("hub"));
        let text = String::from_utf8_lossy(&out).into_owned();
        assert!(text.contains("Start Agora here"), "{text}");
        assert!(text.contains("other machines"), "{text}");

        // "Just this machine": loopback only, no LAN question; a folder that is not a checkout is not offered.
        let mut input: &[u8] = b"2\n";
        let m = ask(
            &say(),
            &mut input,
            &mut Vec::new(),
            &home,
            &home,
            Ui::None,
            None,
        )
        .unwrap()
        .unwrap();
        assert!(m.hub_listen.starts_with("127.0.0.1:"), "{}", m.hub_listen);
        assert_eq!(m.hub_names, ["localhost"]);
        assert!(m.node_projects.is_empty());
        assert_eq!(m.ui, Ui::None);

        // "Start here" answered no: loopback. Enter at the resume question keeps agents coming back.
        let mut input: &[u8] = b"1\n\n\n";
        let m = ask(
            &say(),
            &mut input,
            &mut Vec::new(),
            &home,
            &home,
            Ui::Tui,
            None,
        )
        .unwrap()
        .unwrap();
        assert!(m.hub_listen.starts_with("127.0.0.1:"));
        assert_eq!(m.resume, Some(true));

        // ADR-0062 item 4: asked once; a no is kept and says how to turn it on again.
        let mut out = Vec::new();
        let mut input: &[u8] = b"2\nn\n";
        let m = ask(&say(), &mut input, &mut out, &home, &home, Ui::Tui, None)
            .unwrap()
            .unwrap();
        assert_eq!(m.resume, Some(false));
        let text = String::from_utf8_lossy(&out).into_owned();
        assert!(text.contains("after a restart"), "{text}");
        assert!(text.contains("agora --resume auto --save"), "{text}");
        // `--resume` already answered: no question.
        let mut out = Vec::new();
        let mut input: &[u8] = b"2\n";
        let m = ask(
            &say(),
            &mut input,
            &mut out,
            &home,
            &home,
            Ui::Tui,
            Some(false),
        )
        .unwrap()
        .unwrap();
        assert_eq!(m.resume, Some(false));
        assert!(!String::from_utf8_lossy(&out).contains("after a restart"));

        // Join with no address: how to get one, nothing saved.
        let mut out = Vec::new();
        let mut input: &[u8] = b"3\n\n";
        assert_eq!(
            ask(&say(), &mut input, &mut out, &home, &home, Ui::Tui, None).unwrap(),
            None
        );
        let text = String::from_utf8_lossy(&out).into_owned();
        assert!(text.contains("agora pair open"), "{text}");
        assert!(text.contains("agora join"), "{text}");

        // Join with an address nobody listens at: said in words, nothing saved, the first run is not completed.
        let free = {
            let l = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
            l.local_addr().unwrap().port()
        };
        let mut out = Vec::new();
        let typed = format!("3\n127.0.0.1:{free}\n");
        let mut input: &[u8] = typed.as_bytes();
        assert!(ask(&say(), &mut input, &mut out, &home, &home, Ui::Tui, None).is_err());
        assert!(!home.join("link").join("node-id").exists());

        // A joined machine runs a node and no hub, and its settings read back.
        let joined = Machine::joined(&home);
        // M7.6: with the browser as its interface, plain `agora` opens the hub's panel there; the terminal client or no interface
        // does not, and a machine with a hub opens its own window.
        assert!(opens_hubs_panel(&joined, Ui::Web));
        assert!(!opens_hubs_panel(&joined, Ui::Tui) && !opens_hubs_panel(&joined, Ui::None));
        let hub_here = Machine {
            roles: vec!["hub".into(), "node".into()],
            ..joined.clone()
        };
        assert!(!opens_hubs_panel(&hub_here, Ui::Web));
        assert_eq!(joined.roles, ["node"]);
        assert_eq!(Machine::parse(&joined.to_toml()), Some(joined));

        // Input ended without an answer.
        let mut input: &[u8] = b"";
        assert!(ask(
            &say(),
            &mut input,
            &mut Vec::new(),
            &home,
            &home,
            Ui::Tui,
            None
        )
        .is_err());
        let _ = std::fs::remove_dir_all(home);
    }

    #[test]
    fn a_busy_port_is_skipped() {
        let taken = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = taken.local_addr().unwrap().port();
        let found = free_port(IpAddr::V4(Ipv4Addr::LOCALHOST), port).unwrap();
        assert_ne!(found, port);
        assert!(found > port);
    }

    #[test]
    fn a_stale_lock_is_replaced_and_a_live_one_is_kept() {
        let dir = tmp("lock");
        let path = dir.join("hub.lock");
        // A pid that ran and ended.
        let mut child = std::process::Command::new(std::env::current_exe().unwrap())
            .arg("--list")
            .stdout(std::process::Stdio::null())
            .spawn()
            .unwrap();
        let pid = child.id();
        child.wait().unwrap();
        std::fs::write(&path, format!("{pid} 12345 0.0.1\n")).unwrap();
        assert!(matches!(claim(&path).unwrap(), Claim::Mine));
        let mine = read_lock(&path).unwrap();
        assert_eq!(mine.pid, std::process::id());
        assert!(mine.alive());
        // Held by a live process (this one): a second claim does not take it.
        assert!(matches!(claim(&path).unwrap(), Claim::Held));
        // This process's pid with another start time is a reused pid: stale.
        std::fs::write(&path, format!("{} 1 0.0.1\n", std::process::id())).unwrap();
        assert!(matches!(claim(&path).unwrap(), Claim::Mine));
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn a_large_log_is_kept_once_as_dot_one() {
        let dir = tmp("rotate");
        let log = dir.join("hub.log");
        std::fs::write(&log, vec![b'x'; (LOG_LIMIT + 1) as usize]).unwrap();
        rotate(&log);
        assert!(!log.exists());
        assert!(dir.join("hub.log.1").exists());
        std::fs::write(&log, "small").unwrap();
        rotate(&log);
        assert!(log.exists());
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn f368_parse_list_requires_comma() {
        assert_eq!(
            parse_list(r#"["hub", "node"]"#),
            Some(vec!["hub".into(), "node".into()])
        );
        assert_eq!(parse_list(r#"["hub" "node"]"#), None);
    }

    #[test]
    fn f394_parse_string_rejects_plus_in_unicode_escape() {
        assert_eq!(parse_string(r#""\u+123""#), None);
        assert_eq!(parse_string(r#""\u0123""#), Some(("\u{0123}".into(), "")));
    }

    #[test]
    fn lost_its_address_checks_this_starts_refusal_code() {
        let rec = |at, kind: &str, code| crate::supervise::Record {
            at,
            kind: kind.to_string(),
            end: crate::supervise::End { code, signal: 0 },
            up_ms: 300,
            count: 0,
        };
        let busy = i32::from(crate::hubcli::EXIT_ADDR_IN_USE);
        assert!(lost_its_address(&[rec(1000, "refused", busy)], 1000));
        assert!(!lost_its_address(&[rec(999, "refused", busy)], 1000));
        assert!(!lost_its_address(&[rec(1000, "refused", 1)], 1000));
        assert!(!lost_its_address(&[], 1000));
    }
}
