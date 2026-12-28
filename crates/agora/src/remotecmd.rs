//! `agora remote tailscale|status|off` (ADR-0067 rung 3): reaching the hub from outside this machine, on purpose, and never without
//! the screen password.
//!
//! Three paths exist. The hub listens on loopback only (nothing outside reaches it); on a local network address; or it is reached
//! through the tailnet (its name and addresses are in the hub's certificate, and `tailscale serve` can give it a real HTTPS name) or on
//! a public address. Every path beyond the local network needs the screen password to be set first: `agora remote tailscale` refuses
//! without one, a hub started on a public address refuses without one, and `agora password clear` refuses while such a path is on.
//!
//! What Agora turned on is recorded in the hub's folder, so that `agora remote off` undoes exactly that and nothing of the person's
//! own `tailscale serve` rules:
//! - `<hub dir>/remote-names`: one certificate name per line (the tailnet name and addresses). The running hub reads it again every few
//!   seconds and, when a name is new, issues a new certificate from its own CA (docs/specs/pairing.md section 5b); it is also read at start.
//! - `<hub dir>/remote-serve`: the one `tailscale serve` rule Agora added (`port=`, `target=`, `name=`).

use std::net::{IpAddr, SocketAddr, ToSocketAddrs};
use std::path::Path;
use std::process::ExitCode;

use agora_hub::names::checked_name;
use agora_hub::password::ScreenPassword;
use agora_hub::proxy::{self, ProxyTrust, Stored};
use agora_hub::store::SqliteStore;
use agora_i18n::{key, Arg};
use agora_node::doctor::{Check, Status};
use agora_platform::InterfaceAddr;

use crate::hubcli::{hub_dir, own_hub_addr, LISTEN_FILE};
use crate::tailscale::{self, Problem};
use crate::{Opts, Say};

/// The names Agora added to the hub's certificate (see the module text).
pub(crate) const NAMES_FILE: &str = "remote-names";
const SERVE_FILE: &str = "remote-serve";

/// The HTTPS port `tailscale serve` gets unless `--port` says another: not 443, which a person's own rule is likelier to use.
const DEFAULT_SERVE_PORT: u16 = 8443;

/// At most this many names are read from the names file (the tailnet name and its two addresses, with room for one more).
const MAX_SAVED_NAMES: usize = 4;

/// Where an address is reachable from.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Class {
    /// This machine.
    Loopback,
    /// A private or link-local address: the local network.
    Lan,
    /// A Tailscale address.
    Tailnet,
    /// Anything else: the internet.
    Public,
}

pub(crate) fn class_of(ip: IpAddr) -> Class {
    match ip {
        IpAddr::V4(a) if a.is_loopback() => Class::Loopback,
        IpAddr::V4(_) if tailscale::is_tailnet_ip(ip) => Class::Tailnet,
        IpAddr::V4(a) if a.is_private() || a.is_link_local() => Class::Lan,
        IpAddr::V4(_) => Class::Public,
        IpAddr::V6(a) if a.is_loopback() => Class::Loopback,
        IpAddr::V6(a) => {
            if let Some(v4) = a.to_ipv4_mapped() {
                return class_of(IpAddr::V4(v4));
            }
            if tailscale::is_tailnet_ip(ip) {
                Class::Tailnet
            } else if a.segments()[0] & 0xfe00 == 0xfc00 || a.segments()[0] & 0xffc0 == 0xfe80 {
                Class::Lan
            } else {
                Class::Public
            }
        }
    }
}

/// Which paths reach a listener.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Exposure {
    pub loopback: bool,
    pub lan: bool,
    pub tailnet: bool,
    pub public: bool,
}

/// What a listen address reaches, given the machine's interfaces: a specific address reaches what it is; a wildcard reaches every
/// address of every interface that is up (`0.0.0.0` the IPv4 ones, `::` both).
pub(crate) fn exposure_of(listen: IpAddr, interfaces: &[InterfaceAddr]) -> Exposure {
    let mut e = Exposure::default();
    let mut add = |ip: IpAddr| match class_of(ip) {
        Class::Loopback => e.loopback = true,
        Class::Lan => e.lan = true,
        Class::Tailnet => e.tailnet = true,
        Class::Public => e.public = true,
    };
    if listen.is_unspecified() {
        add(IpAddr::from([127, 0, 0, 1]));
        for i in interfaces
            .iter()
            .filter(|i| i.up && !i.loopback && !i.transient)
        {
            if i.ip.is_ipv4() || listen.is_ipv6() {
                add(i.ip);
            }
        }
    } else {
        add(listen);
    }
    e
}

/// [`exposure_of`] with this machine's interfaces. When the system will not list them, a wildcard is taken to be public: the check
/// that matters (the screen password) must not pass for a reason it could not look at.
pub(crate) fn exposure(listen: IpAddr) -> Exposure {
    exposure_with(listen, agora_platform::interface_addresses())
}

fn exposure_with(listen: IpAddr, interfaces: std::io::Result<Vec<InterfaceAddr>>) -> Exposure {
    match interfaces {
        Ok(v) => exposure_of(listen, &v),
        Err(_) if listen.is_unspecified() => Exposure {
            loopback: true,
            public: true,
            ..Exposure::default()
        },
        Err(_) => exposure_of(listen, &[]),
    }
}

/// The most bytes read from the names file (four names fit many times over).
const MAX_NAMES_FILE: u64 = 4096;

/// The certificate names in the names file: a regular file only (not a link to a device or a pipe), read up to [`MAX_NAMES_FILE`]
/// bytes, every line checked again as a tailnet name or address, at most [`MAX_SAVED_NAMES`], no name twice. A line that does not
/// pass is skipped, so a damaged or hand-edited file never stops the hub or reaches a certificate.
pub(crate) fn saved_names(dir: &Path) -> Vec<String> {
    use std::io::Read;
    let path = dir.join(NAMES_FILE);
    let regular = std::fs::symlink_metadata(&path).is_ok_and(|m| m.file_type().is_file());
    if !regular {
        return Vec::new();
    }
    let mut text = Vec::new();
    let read =
        std::fs::File::open(&path).and_then(|f| f.take(MAX_NAMES_FILE).read_to_end(&mut text));
    if read.is_err() {
        return Vec::new();
    }
    let text = String::from_utf8_lossy(&text);
    let mut out: Vec<String> = Vec::new();
    for line in text.lines().take(64) {
        if let Some(n) = tailscale::saved_name(line) {
            if !out.contains(&n) && out.len() < MAX_SAVED_NAMES {
                out.push(n);
            }
        }
    }
    out
}

/// ADR-0067 Amendment A, A1 (t-6755): the host of `<hub dir>/public-url` (the address notices link to), as a public name: a regular file
/// only, read up to [`MAX_NAMES_FILE`] bytes, an `http(s)://` address whose authority has no user, port-only or path trick, and a host that
/// passes [`agora_hub::proxy::checked_host`]. `None` for anything else, so a hand-edited file adds no name.
pub(crate) fn public_url_host(dir: &Path) -> Option<String> {
    use std::io::Read;
    let path = dir.join("public-url");
    let regular = std::fs::symlink_metadata(&path).is_ok_and(|m| m.file_type().is_file());
    if !regular {
        return None;
    }
    let mut text = Vec::new();
    std::fs::File::open(&path)
        .and_then(|f| f.take(MAX_NAMES_FILE).read_to_end(&mut text))
        .ok()?;
    let text = String::from_utf8(text).ok()?;
    let rest = text
        .trim()
        .strip_prefix("https://")
        .or_else(|| text.trim().strip_prefix("http://"))?;
    let authority = rest.split(['/', '?', '#']).next()?;
    if authority.contains(['@', '[', ' ', '\\']) {
        return None;
    }
    let host = match authority.split_once(':') {
        Some((h, port))
            if !port.is_empty()
                && port.bytes().all(|b| b.is_ascii_digit())
                && port.parse::<u16>().is_ok_and(|p| p != 0) =>
        {
            h
        }
        Some(_) => return None,
        None => authority,
    };
    agora_hub::proxy::checked_host(host)
}

/// The hub's other lists of names, for the proxy's Host and Origin check (A1): the names the certificate carries for `tailscale serve`
/// and the host of `public-url`. One set instead of three, read again with the proxy's file.
pub(crate) fn names_for_the_proxy(dir: &Path) -> Vec<String> {
    let mut names = saved_names(dir);
    if let Some(h) = public_url_host(dir) {
        if !names.contains(&h) {
            names.push(h);
        }
    }
    names
}

/// ADR-0067 Amendment A, A1 (t-6755): the address a notice links to. What the owner wrote in `<hub dir>/public-url` as before; without it
/// the way in that is on: the proxy's first public name (`https://name/`), else the `tailscale serve` rule's name with its port (`443`
/// left out). `None` when no way in is on, as before: a notice then carries no link.
pub(crate) fn notice_link(dir: &Path) -> Option<String> {
    let written = std::fs::read_to_string(dir.join("public-url"))
        .ok()
        .map(|u| u.trim().to_string())
        .filter(|u| u.starts_with("https://") || u.starts_with("http://"));
    if written.is_some() {
        return written;
    }
    if let Stored::On(t) = read_proxy(dir) {
        if let Some(h) = t.hosts().first() {
            return Some(format!("https://{h}/"));
        }
    }
    let rule = read_serve(dir)?;
    let name = agora_hub::proxy::checked_host(&rule.name)?;
    Some(if rule.port == 443 {
        format!("https://{name}/")
    } else {
        format!("https://{name}:{}/", rule.port)
    })
}

/// The `tailscale serve` rule Agora added.
#[derive(Debug, Clone, PartialEq, Eq)]
struct ServeRecord {
    port: u16,
    target: String,
    name: String,
}

fn read_serve(dir: &Path) -> Option<ServeRecord> {
    let text = std::fs::read_to_string(dir.join(SERVE_FILE)).ok()?;
    let value = |k: &str| {
        text.lines()
            .find_map(|l| l.strip_prefix(k)?.strip_prefix('='))
            .map(str::to_string)
    };
    Some(ServeRecord {
        port: value("port")
            .filter(|s| !s.is_empty() && s.bytes().all(|b| b.is_ascii_digit()))?
            .parse()
            .ok()
            .filter(|p| *p != 0)?,
        target: value("target")?,
        name: checked_name(&value("name")?)?,
    })
}

fn write_serve(dir: &Path, r: &ServeRecord) -> std::io::Result<()> {
    let text = format!("port={}\ntarget={}\nname={}\n", r.port, r.target, r.name);
    agora_platform::write_private(&dir.join(SERVE_FILE), text.as_bytes())
}

/// Whether a screen password is set. A hub folder with no database has none (and none is made by asking).
pub(crate) fn password_set(dir: &Path) -> bool {
    let db = dir.join("hub.db");
    db.is_file()
        && SqliteStore::open_as_it_is(&db)
            .map(|s| ScreenPassword::new(&s).is_set())
            .unwrap_or(false)
}

/// What the running hub listens on, from `<hub dir>/listen`.
fn listening(dir: &Path) -> Option<SocketAddr> {
    std::fs::read_to_string(dir.join(LISTEN_FILE))
        .ok()?
        .trim()
        .parse()
        .ok()
}

/// A refusal: a stable code and its sentence, on standard error.
fn refuse(say: &dyn Report, code: &str, sentence: &'static str, args: &[(&str, Arg)]) -> ExitCode {
    say.refused(code, args);
    let message = say.text(sentence, args);
    say.err(
        key!("cli-error"),
        &[("code", code.into()), ("message", message.into())],
    );
    ExitCode::from(1)
}

fn password_required(say: &dyn Report) -> ExitCode {
    refuse(
        say,
        "remote.password_required",
        key!("remote-password_required"),
        &[],
    )
}

/// The rule for a hub that listens on `listen`: on a public address the screen password must be set first. Run before the hub binds
/// (and by the front door before it starts the hub), so a hub is never open to the internet without it.
pub(crate) fn check_listen(say: &Say, dir: &Path, listen: &str) -> Result<(), ExitCode> {
    let Ok(addrs) = listen.to_socket_addrs() else {
        // Not an address: binding says why.
        return Ok(());
    };
    if addrs.map(|a| exposure(a.ip())).any(|e| e.public) && !password_set(dir) {
        return Err(password_required(say));
    }
    Ok(())
}

fn on(b: bool) -> Arg {
    (if b { "yes" } else { "no" }).into()
}

fn problem_refusal(say: &dyn Report, p: Problem) -> ExitCode {
    let reason: Arg = p.word().into();
    match p {
        Problem::NotInstalled => refuse(
            say,
            "remote.tailscale_missing",
            key!("remote-tailscale_missing"),
            &[],
        ),
        Problem::LoggedOut => refuse(
            say,
            "remote.tailscale_logged_out",
            key!("remote-tailscale_logged_out"),
            &[],
        ),
        Problem::Timeout => refuse(
            say,
            "remote.tailscale_timeout",
            key!("remote-tailscale_timeout"),
            &[],
        ),
        Problem::NotOperator => refuse(
            say,
            "remote.tailscale_not_operator",
            key!("remote-tailscale_not_operator"),
            &[("user", tailscale::this_user().into())],
        ),
        _ => refuse(
            say,
            "remote.tailscale_unreadable",
            key!("remote-tailscale_unreadable"),
            &[("reason", reason)],
        ),
    }
}

fn url(name: &str, port: u16) -> String {
    if port == 443 {
        format!("https://{name}/")
    } else {
        format!("https://{name}:{port}/")
    }
}

pub fn remote(say: &Say, o: &Opts, op: &str) -> ExitCode {
    let dir = hub_dir(o);
    match op {
        "tailscale" => tailscale_on(say, &dir, o.port, o.serve),
        "proxy" => proxy_on(say, o, &dir),
        "status" => status(say, &dir),
        _ => off(say, &dir),
    }
}

/// The proxy file, read without following a link and without waiting on a FIFO (the platform opener).
pub(crate) fn read_proxy(dir: &Path) -> Stored {
    proxy::read_from(&dir.join(proxy::FILE), agora_platform::open_read_no_follow)
}

/// A name the person typed, made safe to print in a sentence: no control characters, at most 80 of them.
fn shown(text: &str) -> Arg {
    text.chars()
        .filter(|c| !c.is_control())
        .take(80)
        .collect::<String>()
        .into()
}

/// `agora remote proxy --trust-header NAME --host PUBLIC.NAME [--host ...] [--proxy-addr IP ...]` (ADR-0067 rung 4): the hub trusts one
/// reverse proxy (a tunnel provider's connector or any proxy the owner runs) for the real client address, and answers only the names
/// given. Off until this is run; `agora remote off` takes it back. The screen password comes first, as for every way in.
fn proxy_on(say: &Say, o: &Opts, dir: &Path) -> ExitCode {
    let Some(header) = o.trust_header.as_deref().filter(|_| !o.hosts.is_empty()) else {
        say.bad_arguments();
        return ExitCode::from(2);
    };
    if !password_set(dir) {
        return password_required(say);
    }
    if !proxy::valid_header(header) {
        return refuse(
            say,
            "remote.proxy_header_invalid",
            key!("remote-proxy_header_invalid"),
            &[("header", shown(header))],
        );
    }
    let mut hosts = Vec::new();
    for h in &o.hosts {
        match proxy::checked_host(h) {
            Some(n) if hosts.len() < proxy::MAX_HOSTS => hosts.push(n),
            _ => {
                return refuse(
                    say,
                    "remote.proxy_host_invalid",
                    key!("remote-proxy_host_invalid"),
                    &[("host", shown(h))],
                )
            }
        }
    }
    let mut addrs = Vec::new();
    for a in &o.proxy_addrs {
        match a.parse::<IpAddr>() {
            Ok(ip)
                if addrs.len() < proxy::MAX_PROXIES
                    && !proxy::canon(ip).is_unspecified()
                    && !proxy::canon(ip).is_multicast() =>
            {
                addrs.push(ip)
            }
            _ => {
                return refuse(
                    say,
                    "remote.proxy_addr_invalid",
                    key!("remote-proxy_addr_invalid"),
                    &[("addr", shown(a))],
                )
            }
        }
    }
    let Some(trust) = ProxyTrust::new(header, &hosts, &addrs) else {
        return refuse(
            say,
            "remote.proxy_host_invalid",
            key!("remote-proxy_host_invalid"),
            &[("host", shown(&o.hosts.join(" ")))],
        );
    };
    if let Err(e) = std::fs::create_dir_all(dir) {
        say.err(key!("cli-hub-failed"), &[("reason", e.to_string().into())]);
        return ExitCode::from(1);
    }
    // One connector: the window's request (ADR-0067 Amendment B) takes the same lock, so the two never interleave.
    let _guard = match hold_proxy_changes(say, dir) {
        Ok(g) => g,
        Err(code) => return code,
    };
    if let Err(e) = held_retry(|| {
        agora_platform::write_private(&dir.join(proxy::FILE), trust.render().as_bytes())
    }) {
        say.err(key!("cli-hub-failed"), &[("reason", e.to_string().into())]);
        return ExitCode::from(1);
    }
    say.out(
        key!("remote-proxy-on"),
        &[
            ("hosts", trust.hosts().join(", ").into()),
            ("header", trust.header().into()),
        ],
    );
    say.out(key!("remote-proxy-access-hint"), &[]);
    if listening(dir).is_some_and(|l| {
        let e = exposure(l.ip());
        e.lan || e.tailnet || e.public
    }) {
        say.out(key!("remote-proxy-listen-hint"), &[]);
    }
    say.out(key!("remote-password-reminder"), &[]);
    ExitCode::SUCCESS
}

/// `agora remote tailscale [--serve] [--port N]`: also what the window's signed request runs (ADR-0067 Amendment A3), through a
/// [`Report`] that records instead of printing.
fn tailscale_on(say: &dyn Report, dir: &Path, port: Option<u16>, serve: bool) -> ExitCode {
    if port == Some(0) {
        say.err(key!("cli-bad-arguments"), &[]);
        return ExitCode::from(2);
    }
    // First of all: nothing reaches the hub from outside without the screen password, and nothing is changed before that is so.
    if !password_set(dir) {
        return password_required(say);
    }
    // The rule must point at the port the hub really bound, never at a guess.
    let local = if serve {
        match own_hub_addr(dir) {
            Some(a) => a,
            None => {
                return refuse(
                    say,
                    "remote.hub_not_running",
                    key!("remote-hub_not_running"),
                    &[("dir", dir.display().to_string().into())],
                )
            }
        }
    } else {
        String::new()
    };
    let net = match tailscale::status() {
        Ok(n) => n,
        Err(p) => return problem_refusal(say, p),
    };
    let fail = |e: std::io::Error| {
        if crate::storagecheck::say_denied(say, dir, &e) {
            return ExitCode::from(1);
        }
        say.err(key!("cli-hub-failed"), &[("reason", e.to_string().into())]);
        ExitCode::from(1)
    };
    // The serve rule is checked before anything is written: a port that is someone else's is left alone.
    let serve = if serve {
        let port = port.unwrap_or(DEFAULT_SERVE_PORT);
        let target = format!("https+insecure://{local}");
        let state = match tailscale::serve_port(port) {
            Ok(s) => s,
            Err(p) => return problem_refusal(say, p),
        };
        // Agora's own rule (recorded, and still exactly as recorded) is updated, also when the hub has moved to another port since.
        let ours = read_serve(dir).is_some_and(|r| {
            r.port == port && state.only_proxy.as_deref() == Some(r.target.as_str())
        });
        if state.used && !ours {
            return refuse(
                say,
                "remote.serve_port_in_use",
                key!("remote-serve_port_in_use"),
                &[("port", i64::from(port).into())],
            );
        }
        Some((port, target))
    } else {
        None
    };
    if let Err(e) = std::fs::create_dir_all(dir) {
        return fail(e);
    }
    let names = net.names();
    if let Err(e) = agora_platform::write_private(
        &dir.join(NAMES_FILE),
        format!("{}\n", names.join("\n")).as_bytes(),
    ) {
        return fail(e);
    }
    say.out(
        key!("remote-names-added"),
        &[("names", names.join(", ").into())],
    );
    if let Some((port, target)) = serve {
        if let Err(p) = tailscale::serve_on(port, &target) {
            // The names stay (harmless: a name is not a way in); `remote off` takes them out.
            return problem_refusal(say, p);
        }
        let record = ServeRecord {
            port,
            target,
            name: net.dns_name.clone(),
        };
        if let Err(e) = write_serve(dir, &record) {
            return fail(e);
        }
        say.out(
            key!("remote-serve-on"),
            &[("url", url(&net.dns_name, port).into())],
        );
    } else if listening(dir).is_some_and(|l| {
        let e = exposure(l.ip());
        !e.tailnet && !e.public
    }) {
        say.out(key!("remote-tailscale-loopback-hint"), &[]);
    }
    say.out(key!("remote-password-reminder"), &[]);
    ExitCode::SUCCESS
}

/// Where the lines of `agora remote tailscale` and `agora remote off` go: the terminal ([`Say`]) or a recording ([`Capture`], for a
/// request signed in the window, ADR-0067 Amendment A3).
pub(crate) trait Report {
    fn text(&self, id: &str, args: &[(&str, Arg)]) -> String;
    fn out(&self, id: &str, args: &[(&str, Arg)]);
    fn err(&self, id: &str, args: &[(&str, Arg)]);
    /// A refusal with its machine-local code and parameters, before its sentence is said.
    fn refused(&self, _code: &str, _args: &[(&str, Arg)]) {}
}

impl Report for Say {
    fn text(&self, id: &str, args: &[(&str, Arg)]) -> String {
        Say::text(self, id, args)
    }
    fn out(&self, id: &str, args: &[(&str, Arg)]) {
        Say::out(self, id, args);
    }
    fn err(&self, id: &str, args: &[(&str, Arg)]) {
        Say::err(self, id, args);
    }
}

/// What a run of `agora remote tailscale` or `off` did, recorded: the first refusal's code and its one parameter, and the https address
/// of the serve rule when one was added. No text is made.
#[derive(Default)]
pub(crate) struct Capture {
    refusal: std::cell::RefCell<Option<(String, String)>>,
    address: std::cell::RefCell<Option<String>>,
}

impl Report for Capture {
    fn text(&self, id: &str, _args: &[(&str, Arg)]) -> String {
        id.to_string()
    }
    fn out(&self, id: &str, args: &[(&str, Arg)]) {
        if id == key!("remote-serve-on") {
            if let Some((_, Arg::Str(url))) = args.iter().find(|(k, _)| *k == "url") {
                *self.address.borrow_mut() = Some(url.clone());
            }
        }
    }
    fn err(&self, _id: &str, _args: &[(&str, Arg)]) {}
    fn refused(&self, code: &str, args: &[(&str, Arg)]) {
        let mut slot = self.refusal.borrow_mut();
        if slot.is_none() {
            let param = args.first().map_or_else(String::new, |(_, a)| match a {
                Arg::Str(s) => s.clone(),
                Arg::Num(n) => n.to_string(),
            });
            *slot = Some((code.to_string(), param));
        }
    }
}

/// The word `RemoteAccessResult.refusal` carries when the operation failed for a reason that is no rung 3 refusal (a file the hub's folder
/// would not take): the details stay in the machine's own log, never on the wire.
const FAILED: &str = "remote.failed";

/// The window's signed request, run on the hub's own machine (ADR-0067 Amendment A3): the same code as the command line.
pub(crate) struct WindowRunner {
    pub(crate) dir: std::path::PathBuf,
}

impl agora_node::remote_access::Runner for WindowRunner {
    fn run(&self, ask: agora_node::remote_access::Ask) -> agora_protocol::v1::RemoteAccessResult {
        use agora_protocol::v1::RemoteAccessOp;
        let say = Capture::default();
        let code = match ask.operation {
            RemoteAccessOp::TailscaleOn => {
                tailscale_on(&say, &self.dir, (ask.port != 0).then_some(ask.port), true)
            }
            _ => off(&say, &self.dir),
        };
        let mut result = agora_protocol::v1::RemoteAccessResult::default();
        if code == ExitCode::SUCCESS {
            if let Some(a) = say.address.take() {
                result.address = a;
                result.port = u32::from(if ask.port == 0 {
                    DEFAULT_SERVE_PORT
                } else {
                    ask.port
                });
            }
        } else if let Some((c, param)) = say.refusal.take() {
            result.refusal = c;
            result.refusal_param = param;
        } else {
            result.refusal = FAILED.to_string();
        }
        result
    }
}

/// `<hub dir>/remote-proxy.lock`: held while the proxy record is checked and changed, by `agora remote proxy`, the proxy part of
/// `agora remote off` and the window's request (ADR-0067 Amendment B), so they are one connector and two at once never interleave.
pub(crate) const PROXY_LOCK: &str = "remote-proxy.lock";
/// How long a change waits for another one to end (each holds it for the moment of one check and write).
const PROXY_LOCK_WAIT: std::time::Duration = std::time::Duration::from_secs(10);
/// The refusal when another change held the lock for the whole wait: nothing was changed.
const PROXY_BUSY: &str = "remote.proxy_busy";
/// A `proxy-on` from the window refused because there is a record already (any, also one that cannot be read): the window adds a
/// proxy only where there is none, and a changed one is the command line's.
const PROXY_PRESENT: &str = "remote.proxy_present";
/// A `proxy-off` from the window refused because the record is not exactly the signed header and name alone (another name, a proxy
/// address, damaged, not a plain file): left as it is, for the command line.
const PROXY_CHANGED: &str = "remote.proxy_changed";

/// Why [`proxy_lock`] did not get the lock.
#[derive(Debug)]
pub(crate) enum LockMiss {
    /// Another change held it for the whole wait: say so, change nothing.
    Busy,
    /// The lock file cannot be opened or locked here at all (a full or read-only disk, a folder or another user's file in its place).
    /// Closing goes on without it, so a way in is never kept open by a lock file; opening refuses with the real reason.
    Unavailable(std::io::Error),
}

/// Holds [`PROXY_LOCK`] (an OS file lock, released when the file is dropped or the process ends), waiting at most [`PROXY_LOCK_WAIT`]
/// for another holder. A lock whose owner died is free at once: the operating system lets it go with the process.
pub(crate) fn proxy_lock(dir: &Path) -> Result<std::fs::File, LockMiss> {
    let end = std::time::Instant::now() + PROXY_LOCK_WAIT;
    loop {
        let late = std::time::Instant::now() >= end;
        match agora_platform::open_lock_private(&dir.join(PROXY_LOCK)) {
            // On Windows a file another program holds for a moment refuses the open: tried again within the wait.
            Err(e) if agora_platform::file_held(&e) && !late => {}
            Err(e) => return Err(LockMiss::Unavailable(e)),
            Ok(f) => match f.try_lock() {
                Ok(()) => return Ok(f),
                Err(std::fs::TryLockError::WouldBlock) if !late => {}
                Err(std::fs::TryLockError::WouldBlock) => return Err(LockMiss::Busy),
                Err(std::fs::TryLockError::Error(e)) => return Err(LockMiss::Unavailable(e)),
            },
        }
        std::thread::sleep(std::time::Duration::from_millis(20));
    }
}

/// `agora password clear` (and the like) checks "is a way in on" and changes the password under [`PROXY_LOCK`], so a window's
/// `proxy-on` cannot slip in between and leave a public name with no password. Refused, changing nothing, when the lock is not had.
pub(crate) fn hold_proxy_changes(say: &dyn Report, dir: &Path) -> Result<std::fs::File, ExitCode> {
    match proxy_lock(dir) {
        Ok(f) => Ok(f),
        Err(LockMiss::Busy) => Err(refuse(say, PROXY_BUSY, key!("remote-proxy_busy"), &[])),
        Err(LockMiss::Unavailable(e)) => {
            say.err(key!("cli-hub-failed"), &[("reason", e.to_string().into())]);
            Err(ExitCode::from(1))
        }
    }
}

/// Runs `op` again while it failed only because another program holds the file open for a moment (the running hub reads the record
/// every 2 seconds; on Windows a virus scanner may hold it), within [`PROXY_LOCK_WAIT`].
fn held_retry(mut op: impl FnMut() -> std::io::Result<()>) -> std::io::Result<()> {
    let end = std::time::Instant::now() + PROXY_LOCK_WAIT;
    loop {
        match op() {
            Err(e) if agora_platform::file_held(&e) && std::time::Instant::now() < end => {
                std::thread::sleep(std::time::Duration::from_millis(20))
            }
            done => return done,
        }
    }
}

/// The window's signed request for the public name of a proxy, run on the hub's own machine (ADR-0067 Amendment B). Under
/// [`PROXY_LOCK`]: `proxy-on` writes exactly that header and that one name where there is no record and a screen password is set;
/// `proxy-off` removes the record only when it is exactly that header and that name alone, and is done when there is none. Neither
/// touches Tailscale, tailnet names or anything but `remote-proxy`.
pub(crate) struct ProxyRunner {
    pub(crate) dir: std::path::PathBuf,
}

impl ProxyRunner {
    fn decide(&self, ask: &agora_node::remote_proxy::Ask) -> Result<(), (&'static str, String)> {
        use agora_protocol::v1::RemoteProxyOp;
        let file = self.dir.join(proxy::FILE);
        let failed = |_: std::io::Error| (FAILED, String::new());
        let held = proxy_lock(&self.dir);
        match ask.operation {
            RemoteProxyOp::On => {
                match &held {
                    Err(LockMiss::Busy) => return Err((PROXY_BUSY, String::new())),
                    Err(LockMiss::Unavailable(_)) => return Err((FAILED, String::new())),
                    Ok(_) => {}
                }
                if !proxy::valid_header(&ask.header)
                    || ask.header.to_ascii_lowercase() != ask.header
                {
                    return Err(("remote.proxy_header_invalid", ask.header.clone()));
                }
                if proxy::checked_host(&ask.host).as_deref() != Some(ask.host.as_str()) {
                    return Err(("remote.proxy_host_invalid", ask.host.clone()));
                }
                if !password_set(&self.dir) {
                    return Err(("remote.password_required", String::new()));
                }
                if std::fs::symlink_metadata(&file).is_ok() {
                    return Err((PROXY_PRESENT, String::new()));
                }
                let trust = ProxyTrust::new(&ask.header, std::slice::from_ref(&ask.host), &[])
                    .ok_or_else(|| ("remote.proxy_host_invalid", ask.host.clone()))?;
                std::fs::create_dir_all(&self.dir).map_err(failed)?;
                held_retry(|| agora_platform::write_private(&file, trust.render().as_bytes()))
                    .map_err(failed)
            }
            _ => {
                // Closing waits only for a change that really holds the lock, never on a lock file that cannot be made here.
                if matches!(held, Err(LockMiss::Busy)) {
                    return Err((PROXY_BUSY, String::new()));
                }
                if std::fs::symlink_metadata(&file).is_err() {
                    return Ok(());
                }
                let signed = ProxyTrust::new(&ask.header, std::slice::from_ref(&ask.host), &[]);
                match read_proxy(&self.dir) {
                    Stored::On(t) if Some(&t) == signed.as_ref() => {
                        match held_retry(|| std::fs::remove_file(&file)) {
                            Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(failed(e)),
                            _ => Ok(()),
                        }
                    }
                    _ => Err((PROXY_CHANGED, String::new())),
                }
            }
        }
    }
}

impl agora_node::remote_proxy::Runner for ProxyRunner {
    fn run(&self, ask: &agora_node::remote_proxy::Ask) -> agora_protocol::v1::RemoteProxyResult {
        let mut result = agora_protocol::v1::RemoteProxyResult::default();
        if let Err((code, param)) = self.decide(ask) {
            result.refusal = code.to_string();
            result.refusal_param = param;
        }
        result
    }
}

/// What Agora knows about how this hub is reached.
struct Reach {
    /// Tailscale Funnel is on for something of this machine (asked only when Agora has a tailnet record).
    funnel: bool,
    listen: Option<SocketAddr>,
    exposure: Exposure,
    names: Vec<String>,
    serve: Option<ServeRecord>,
    password: bool,
    /// ADR-0067 rung 4: a trusted reverse proxy is on (or its file is damaged).
    proxy: Stored,
}

impl Reach {
    fn read(dir: &Path) -> Self {
        let listen = listening(dir);
        let (names, serve) = (saved_names(dir), read_serve(dir));
        let funnel =
            (serve.is_some() || !names.is_empty()) && tailscale::funnel_on().unwrap_or(false);
        Reach {
            funnel,
            listen,
            exposure: listen.map(|l| exposure(l.ip())).unwrap_or_default(),
            names,
            serve,
            password: password_set(dir),
            proxy: read_proxy(dir),
        }
    }

    fn proxy_on(&self) -> bool {
        matches!(self.proxy, Stored::On(_))
    }

    /// The hub listens on more than this machine, so the proxy is not the only way to reach it.
    fn listens_beyond_loopback(&self) -> bool {
        self.listen.is_some_and(|l| {
            let e = exposure(l.ip());
            e.lan || e.tailnet || e.public
        })
    }

    fn tailnet(&self) -> bool {
        self.exposure.tailnet || self.serve.is_some() || !self.names.is_empty()
    }

    /// A path from outside this machine's own network is on (the hub listens on a tailnet or public address, or Agora set one up).
    fn remote(&self) -> bool {
        self.tailnet() || self.public() || self.proxy_on()
    }

    /// Open to the whole internet: a public listen address, or Tailscale Funnel.
    fn public(&self) -> bool {
        self.exposure.public || self.funnel
    }

    /// A way in that Agora or the owner turned on on purpose: a recorded name or serve rule, or a hub bound to a public address. A hub
    /// that only happens to listen on every address of a machine that has a tailnet interface is a warning, not one of these.
    fn explicit(&self) -> bool {
        self.serve.is_some() || !self.names.is_empty() || self.public() || self.proxy_on()
    }
}

/// ADR-0067 Amendment A, A2 (t-6759): `GET /api/reach`'s body, to the owner's window: the facts of `agora remote status` and of the
/// Tailscale probes, as fixed words, numbers and the names this machine already checked (never a program's own text). The hub calls it
/// off its async threads, at most once per few seconds. "HTTPS certificates on" is not asked: only `tailscale serve` finds that out,
/// and it can wait for a person in a browser.
pub(crate) fn reach_json(dir: &Path) -> serde_json::Value {
    let r = Reach::read(dir);
    let net = tailscale::status();
    let (state, name) = match &net {
        Ok(t) => ("ok", t.dns_name.clone()),
        Err(p) => (
            match p {
                Problem::NotInstalled => "not_installed",
                Problem::LoggedOut => "logged_out",
                Problem::NoName | Problem::BadName => "no_name",
                _ => "error",
            },
            String::new(),
        ),
    };
    // A rule on the port the hub's serve uses (the recorded one, else the default) that is not the one Agora recorded.
    let foreign = net.is_ok() && {
        let port = r.serve.as_ref().map_or(DEFAULT_SERVE_PORT, |s| s.port);
        tailscale::serve_port(port).is_ok_and(|p| {
            p.used
                && match &r.serve {
                    Some(s) => p.only_proxy.as_deref() != Some(s.target.as_str()),
                    None => true,
                }
        })
    };
    let (proxy_state, hosts, header) = match &r.proxy {
        Stored::On(t) => ("on", t.hosts().to_vec(), t.header().to_string()),
        Stored::Damaged => ("damaged", Vec::new(), String::new()),
        Stored::Off => ("off", Vec::new(), String::new()),
    };
    serde_json::json!({
        "passwordSet": r.password,
        "listen": r.listen.map(|l| serde_json::json!({
            "addr": l.to_string(),
            "beyondLoopback": r.listens_beyond_loopback(),
            "lan": r.exposure.lan,
            "tailnet": r.exposure.tailnet,
            "public": r.exposure.public,
        })),
        "tailscale": { "state": state, "name": name },
        "serve": r.serve.as_ref().map(|s| serde_json::json!({ "name": s.name, "port": s.port })),
        "foreignServe": foreign,
        "funnel": r.funnel,
        "proxy": { "state": proxy_state, "hosts": hosts, "header": header },
        "names": r.names,
        "publicUrlHost": public_url_host(dir).unwrap_or_default(),
    })
}

fn status(say: &Say, dir: &Path) -> ExitCode {
    let r = Reach::read(dir);
    match r.listen {
        Some(l) => say.out(
            key!("remote-status-listen"),
            &[("addr", l.to_string().into())],
        ),
        None => say.out(
            key!("remote-status-not-running"),
            &[("dir", dir.display().to_string().into())],
        ),
    }
    say.out(key!("remote-status-this-machine"), &[]);
    say.out(key!("remote-status-lan"), &[("on", on(r.exposure.lan))]);
    say.out(key!("remote-status-tailnet"), &[("on", on(r.tailnet()))]);
    if !r.names.is_empty() {
        say.out(
            key!("remote-status-names"),
            &[("names", r.names.join(", ").into())],
        );
    }
    if let Some(s) = &r.serve {
        say.out(
            key!("remote-status-serve"),
            &[("url", url(&s.name, s.port).into())],
        );
    }
    if r.funnel {
        say.out(key!("remote-status-public-funnel"), &[]);
    } else {
        say.out(
            key!("remote-status-public"),
            &[("on", on(r.exposure.public))],
        );
    }
    say.out(
        if r.password {
            key!("remote-status-password-set")
        } else {
            key!("remote-status-password-not-set")
        },
        &[],
    );
    match &r.proxy {
        Stored::On(t) => {
            say.out(
                key!("remote-status-proxy"),
                &[
                    ("hosts", t.hosts().join(", ").into()),
                    ("header", t.header().into()),
                ],
            );
            say.out(key!("remote-proxy-warning"), &[]);
        }
        Stored::Damaged => say.err(key!("remote-status-proxy-damaged"), &[]),
        Stored::Off => {}
    }
    if r.remote() && !r.password {
        say.err(key!("remote-status-no-password"), &[]);
    }
    if r.public() {
        let cause = if r.funnel && !r.exposure.public {
            "funnel"
        } else {
            "listen"
        };
        say.out(key!("remote-public-warning"), &[("cause", cause.into())]);
    }
    ExitCode::SUCCESS
}

fn off(say: &dyn Report, dir: &Path) -> ExitCode {
    let mut did = false;
    let mut code = ExitCode::SUCCESS;
    if std::fs::symlink_metadata(dir.join(NAMES_FILE)).is_ok() {
        did = true;
        match std::fs::remove_file(dir.join(NAMES_FILE)) {
            Ok(()) => say.out(key!("remote-off-names"), &[]),
            Err(e) => {
                say.err(key!("cli-hub-failed"), &[("reason", e.to_string().into())]);
                code = ExitCode::from(1);
            }
        }
    }
    if let Some(rec) = read_serve(dir) {
        did = true;
        match tailscale::serve_port(rec.port) {
            // Gone already (the person removed it): nothing to undo.
            Ok(s) if !s.used => {
                let _ = std::fs::remove_file(dir.join(SERVE_FILE));
                say.out(key!("remote-off-serve-gone"), &[]);
            }
            // The one rule Agora added, still as it was: remove that rule and no other.
            Ok(s) if s.only_proxy.as_deref() == Some(rec.target.as_str()) => {
                match tailscale::serve_off(rec.port) {
                    Ok(()) => {
                        let _ = std::fs::remove_file(dir.join(SERVE_FILE));
                        say.out(
                            key!("remote-off-serve"),
                            &[("port", i64::from(rec.port).into())],
                        );
                    }
                    Err(p) => {
                        problem_refusal(say, p);
                        code = ExitCode::from(1);
                    }
                }
            }
            // Someone changed the rule on that port: it is not Agora's any more, so it stays exactly as it is.
            Ok(_) => {
                let _ = std::fs::remove_file(dir.join(SERVE_FILE));
                say.out(
                    key!("remote-off-serve-foreign"),
                    &[("port", i64::from(rec.port).into())],
                );
            }
            Err(p) => {
                // The record stays, so the next `remote off` can finish.
                problem_refusal(say, p);
                code = ExitCode::from(1);
            }
        }
    } else if std::fs::symlink_metadata(dir.join(SERVE_FILE)).is_ok() {
        did = true;
        match std::fs::remove_file(dir.join(SERVE_FILE)) {
            // The record could not be read, so which port Agora served is unknown: the rule may still be there.
            Ok(()) => say.err(key!("remote-off-serve-damaged"), &[]),
            Err(e) => {
                say.err(key!("cli-hub-failed"), &[("reason", e.to_string().into())]);
                code = ExitCode::from(1);
            }
        }
    }
    if std::fs::symlink_metadata(dir.join(proxy::FILE)).is_ok() {
        did = true;
        match proxy_lock(dir) {
            Err(LockMiss::Busy) => {
                // What came before (tailnet names, the Serve rule) is closed already: only the proxy part is named as not done.
                say.err(key!("remote-off-proxy-busy"), &[]);
                code = ExitCode::from(1);
            }
            // Held, or a lock file that cannot be made here: closing goes on either way.
            held => {
                let _guard = held.ok();
                match held_retry(|| std::fs::remove_file(dir.join(proxy::FILE))) {
                    Ok(()) => say.out(key!("remote-off-proxy"), &[]),
                    // The window's `proxy-off` removed it while this waited for the lock.
                    Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
                        say.out(key!("remote-off-proxy"), &[])
                    }
                    Err(e) => {
                        say.err(key!("cli-hub-failed"), &[("reason", e.to_string().into())]);
                        code = ExitCode::from(1);
                    }
                }
            }
        }
    }
    if !did {
        say.out(key!("remote-off-nothing"), &[]);
    }
    code
}

/// The checks of `agora doctor` for remote access. A machine that never used any of it gets none (and `tailscale` is not run).
pub(crate) fn checks(o: &Opts) -> Vec<Check> {
    let dir = hub_dir(o);
    let r = Reach::read(&dir);
    let mut out = Vec::new();
    let check = |id: &'static str, status: Status, args: Vec<(&'static str, String)>| Check {
        id,
        status,
        detail: String::new(),
        args,
    };
    if r.remote() {
        // A remote path without the password is never fine; a hub that only happens to listen on a tailnet address is a warning.
        out.push(match (r.password, r.explicit()) {
            (true, _) => check("remote-password-set", Status::Ok, vec![]),
            (false, true) => check("remote-password-missing", Status::Fail, vec![]),
            (false, false) => check("remote-password-missing-tailnet", Status::Warn, vec![]),
        });
    }
    if r.exposure.public {
        out.push(check("remote-public-listen", Status::Warn, vec![]));
    }
    match &r.proxy {
        Stored::On(t) => {
            // Every time: the hub is reachable from the internet through the proxy, and the proxy is what decides who gets that far.
            out.push(check(
                "remote-proxy-on",
                Status::Warn,
                vec![
                    ("hosts", t.hosts().join(", ")),
                    ("header", t.header().to_string()),
                ],
            ));
            if let (true, Some(l)) = (r.listens_beyond_loopback(), r.listen) {
                out.push(check(
                    "remote-proxy-listen",
                    Status::Warn,
                    vec![("addr", l.to_string())],
                ));
            }
        }
        Stored::Damaged => out.push(check("remote-proxy-damaged", Status::Warn, vec![])),
        Stored::Off => {}
    }
    if r.funnel {
        out.push(check("remote-funnel", Status::Warn, vec![]));
    }
    if r.serve.is_some() || !r.names.is_empty() {
        match tailscale::status() {
            Ok(net) => out.push(check(
                "remote-tailnet",
                Status::Ok,
                vec![("name", net.dns_name)],
            )),
            Err(p) => out.push(check(
                "remote-tailnet-unreachable",
                Status::Warn,
                vec![("reason", p.word().to_string())],
            )),
        }
        let have = std::fs::read_to_string(dir.join("server-cert.pem"))
            .ok()
            .and_then(|pem| agora_hub::ca::cert_names(&pem).ok());
        if let Some(have) = have {
            let missing: Vec<String> = r
                .names
                .iter()
                .filter(|n| !have.contains(n))
                .cloned()
                .collect();
            if !missing.is_empty() {
                out.push(check(
                    "remote-names-missing",
                    Status::Warn,
                    vec![("names", missing.join(", "))],
                ));
            }
        }
    }
    // A hub reached only over Tailscale goes through the VPN's own firewall rule, which no per-program rule changes: nothing to say.
    if let Some(l) = r.listen.filter(|l| {
        let e = exposure(l.ip());
        e.lan || e.public
    }) {
        out.extend(firewall_check(l.port()));
    }
    out
}

/// Windows (t-816): whether Windows Firewall's stored rules let other machines reach the hub's program on its port and the discovery
/// port. Clicking Cancel, or allowing only public networks, on the first-start prompt leaves the hub unreachable and Windows does
/// not ask again. The running hub's program, or this one when none runs. Nothing on other systems, or when the rules cannot be read.
///
/// Limits: it reads the stored rules, not which profile the network is on now, so an allow for private networks reads as allowed
/// on a network Windows marked public. Rules from other stores (service hardening, the dynamic store) and other firewalls are not
/// seen.
fn firewall_check(port: u16) -> Option<Check> {
    use agora_platform::firewall::{Profile, Verdict};
    let pid = crate::frontdoor::holder(&crate::home(), crate::frontdoor::Role::Hub).map(|l| l.pid);
    let (program, reach) = agora_platform::firewall_reach(
        pid,
        &[(6, port), (17, agora_hub::discovery::DISCOVERY_PORT)],
    )?;
    // Private networks decide (a home or office network); public ones are only mentioned when they let the hub in as well.
    let (id, status) = match reach.on(Profile::Private) {
        Verdict::Allowed => ("firewall-allowed", Status::Ok),
        Verdict::Blocked => ("firewall-blocked", Status::Warn),
        Verdict::NotAllowed => ("firewall-not-allowed", Status::Warn),
    };
    let public = if reach.on(Profile::Public) == Verdict::Allowed {
        "yes"
    } else {
        "no"
    };
    Some(Check {
        id,
        status,
        detail: String::new(),
        args: vec![
            ("program", program.display().to_string()),
            ("public", public.to_string()),
        ],
    })
}

/// `agora password clear` while a way in that was turned on on purpose is on: the password is what protects it, so it stays until that
/// is off. A hub that merely listens on every address of a machine that has a tailnet interface is warned about (`status`, `doctor`)
/// and does not stop the owner from clearing: nothing Agora set up depends on the password there.
pub(crate) fn clear_refused(say: &Say, dir: &Path) -> Option<ExitCode> {
    let r = Reach::read(dir);
    if !r.explicit() {
        return None;
    }
    // Which way out depends on the cause: Agora's own records are undone by `remote off`; a listen address only by restarting the hub.
    let recorded = r.serve.is_some() || !r.names.is_empty() || r.proxy_on();
    Some(if recorded {
        refuse(
            say,
            "remote.password_in_use",
            key!("remote-password_in_use"),
            &[],
        )
    } else {
        refuse(
            say,
            "remote.password_in_use",
            key!("remote-password_in_use_listen"),
            &[],
        )
    })
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    /// ADR-0067 Amendment A3: the window's request runs the command line's code and answers with a recording, never with text.
    mod window {
        use super::*;
        use agora_node::remote_access::{Ask, Runner};
        use agora_protocol::v1::RemoteAccessOp;

        fn dir(name: &str) -> std::path::PathBuf {
            let d = std::env::temp_dir()
                .join(format!("agora-window-run-{}-{name}", std::process::id()));
            let _ = std::fs::remove_dir_all(&d);
            std::fs::create_dir_all(&d).unwrap();
            d
        }

        fn on(port: u16) -> Ask {
            Ask {
                operation: RemoteAccessOp::TailscaleOn,
                port,
            }
        }

        #[test]
        fn without_a_screen_password_nothing_is_turned_on_and_the_code_comes_back() {
            let d = dir("nopw");
            std::fs::write(d.join("listen"), "127.0.0.1:7443").unwrap();
            let r = WindowRunner { dir: d.clone() }.run(on(0));
            assert_eq!(r.refusal, "remote.password_required");
            assert_eq!(r.refusal_param, "");
            assert!(r.address.is_empty());
            assert!(!d.join(NAMES_FILE).exists() && !d.join(SERVE_FILE).exists());
            let _ = std::fs::remove_dir_all(&d);
        }

        #[test]
        fn off_on_a_machine_with_nothing_on_is_not_a_refusal() {
            let d = dir("off");
            let r = WindowRunner { dir: d.clone() }.run(Ask {
                operation: RemoteAccessOp::Off,
                port: 0,
            });
            assert_eq!((r.refusal.as_str(), r.address.as_str()), ("", ""));
            let _ = std::fs::remove_dir_all(&d);
        }

        /// The whole way, with a fake `tailscale` first on its own child process's path (the real one is never run). No sibling test's
        /// environment is changed, including when the child panics.
        #[cfg(unix)]
        #[test]
        fn a_tailnet_machine_gets_its_serve_rule_and_the_address_comes_back_and_off_takes_it_away()
        {
            use std::os::unix::fs::PermissionsExt;
            let d = dir("tailnet");
            let fake = d.join("fake");
            std::fs::create_dir_all(fake.join("bin")).unwrap();
            std::fs::create_dir_all(fake.join("rules")).unwrap();
            std::fs::write(
                fake.join("status.json"),
                r#"{"BackendState":"Running","Self":{"DNSName":"Box.tail1234.ts.net.","TailscaleIPs":["100.101.102.103"]},"Peer":{}}"#,
            )
            .unwrap();
            let script = format!(
                "#!/bin/sh\nD={d}\necho \"$@\" >> \"$D/calls\"\ncase \"$1\" in\n  status) cat \"$D/status.json\"; exit 0 ;;\n  serve) case \"$2\" in\n    status) printf '{{\"TCP\":{{'; first=1; for f in \"$D\"/rules/*; do [ -e \"$f\" ] || continue; [ $first = 1 ] || printf ','; first=0; printf '\"%s\":{{\"HTTPS\":true}}' \"$(basename \"$f\")\"; done; printf '}},\"Web\":{{'; first=1; for f in \"$D\"/rules/*; do [ -e \"$f\" ] || continue; [ $first = 1 ] || printf ','; first=0; printf '\"box.tail1234.ts.net:%s\":{{\"Handlers\":{{\"/\":{{\"Proxy\":\"%s\"}}}}}}' \"$(basename \"$f\")\" \"$(cat \"$f\")\"; done; printf '}}}}\\n'; exit 0 ;;\n    --bg) port=${{3#--https=}}; printf '%s' \"$4\" > \"$D/rules/$port\"; exit 0 ;;\n    --https=*) port=${{2#--https=}}; [ \"$3\" = off ] && rm -f \"$D/rules/$port\"; exit 0 ;;\n  esac ;;\nesac\nexit 1\n",
                d = fake.display()
            );
            let exe = fake.join("bin").join("tailscale");
            std::fs::write(&exe, script).unwrap();
            std::fs::set_permissions(&exe, std::fs::Permissions::from_mode(0o755)).unwrap();
            // A hub folder with a running hub on loopback and a screen password.
            let hub = d.join("hub");
            std::fs::create_dir_all(&hub).unwrap();
            std::fs::write(hub.join("listen"), "127.0.0.1:7443").unwrap();
            let store = SqliteStore::open(&hub.join("hub.db")).unwrap();
            ScreenPassword::with_iterations(&store, 1_000)
                .set("long enough pw")
                .unwrap();
            drop(store);
            let old = std::env::var_os("PATH");
            let path = std::env::join_paths([
                fake.join("bin"),
                std::path::PathBuf::from("/usr/bin"),
                std::path::PathBuf::from("/bin"),
            ])
            .unwrap();
            let out = std::process::Command::new(std::env::current_exe().unwrap())
                .args([
                    "--ignored",
                    "--exact",
                    "remotecmd::tests::window::tailnet_child",
                    "--nocapture",
                ])
                .env("AGORA_TEST_TAILNET_CHILD", &d)
                .env("PATH", path)
                .output()
                .unwrap();
            let _ = std::fs::remove_dir_all(&d);
            assert_eq!(
                std::env::var_os("PATH"),
                old,
                "the fixture changed its parent's PATH"
            );
            assert!(
                out.status.success()
                    && String::from_utf8_lossy(&out.stdout)
                        .lines()
                        .any(|line| line
                            .starts_with("test result: ok. 1 passed; 0 failed; 0 ignored;")),
                "{}{}",
                String::from_utf8_lossy(&out.stdout),
                String::from_utf8_lossy(&out.stderr)
            );
        }

        #[cfg(unix)]
        #[test]
        #[ignore = "started by the window runner test with a private PATH"]
        fn tailnet_child() {
            let Some(d) =
                std::env::var_os("AGORA_TEST_TAILNET_CHILD").map(std::path::PathBuf::from)
            else {
                return;
            };
            let fake = d.join("fake");
            let hub = d.join("hub");
            let runner = WindowRunner { dir: hub.clone() };
            let on_result = runner.run(on(0));
            let again = runner.run(on(9443));
            let off_result = runner.run(Ask {
                operation: RemoteAccessOp::Off,
                port: 0,
            });
            assert_eq!(on_result.refusal, "", "{on_result:?}");
            assert_eq!(on_result.address, "https://box.tail1234.ts.net:8443/");
            assert_eq!(on_result.port, 8443);
            assert_eq!(again.address, "https://box.tail1234.ts.net:9443/");
            assert_eq!(again.port, 9443);
            assert_eq!(off_result.refusal, "", "{off_result:?}");
            assert!(!hub.join(SERVE_FILE).exists() && !hub.join(NAMES_FILE).exists());
            let calls = std::fs::read_to_string(fake.join("calls")).unwrap();
            assert!(
                calls.contains("serve --bg --https=8443 https+insecure://127.0.0.1:7443"),
                "{calls}"
            );
        }
    }

    fn ip(s: &str) -> IpAddr {
        s.parse().unwrap()
    }

    fn iface(s: &str) -> InterfaceAddr {
        InterfaceAddr {
            name: "x".into(),
            ip: ip(s),
            prefix_len: 24,
            up: true,
            loopback: false,
            transient: false,
            index: 0,
        }
    }

    #[test]
    fn addresses_are_classed_by_who_can_reach_them() {
        for (a, c) in [
            ("127.0.0.1", Class::Loopback),
            ("::1", Class::Loopback),
            ("::ffff:127.0.0.1", Class::Loopback),
            ("192.168.1.20", Class::Lan),
            ("10.1.2.3", Class::Lan),
            ("172.20.0.1", Class::Lan),
            ("169.254.1.1", Class::Lan),
            ("fe80::1", Class::Lan),
            ("fd12::1", Class::Lan),
            ("100.64.0.1", Class::Tailnet),
            ("100.127.1.1", Class::Tailnet),
            ("fd7a:115c:a1e0::5", Class::Tailnet),
            ("100.128.0.1", Class::Public),
            ("203.0.113.7", Class::Public),
            ("172.32.0.1", Class::Public),
            ("2001:db8::1", Class::Public),
            ("0.0.0.0", Class::Public),
        ] {
            assert_eq!(class_of(ip(a)), c, "{a}");
        }
    }

    #[test]
    fn a_wildcard_reaches_what_the_machines_interfaces_are() {
        let vps = [
            iface("203.0.113.7"),
            iface("100.64.0.9"),
            iface("2001:db8::7"),
        ];
        let e = exposure_of(ip("0.0.0.0"), &vps);
        assert_eq!(
            (e.loopback, e.lan, e.tailnet, e.public),
            (true, false, true, true)
        );
        let laptop = [iface("192.168.1.20")];
        let e = exposure_of(ip("0.0.0.0"), &laptop);
        assert_eq!((e.lan, e.tailnet, e.public), (true, false, false));
        // `0.0.0.0` is IPv4 only: an IPv6 public address is reached by `::` alone.
        let v6 = [iface("2001:db8::7")];
        assert!(!exposure_of(ip("0.0.0.0"), &v6).public);
        assert!(exposure_of(ip("::"), &v6).public);
        let e = exposure_of(ip("127.0.0.1"), &vps);
        assert_eq!(
            (e.loopback, e.lan, e.tailnet, e.public),
            (true, false, false, false)
        );
        assert!(exposure_of(ip("203.0.113.7"), &[]).public);
    }

    #[test]
    fn a_machine_that_will_not_list_its_interfaces_is_taken_to_be_public_for_a_wildcard() {
        let refused = || Err(std::io::Error::from(std::io::ErrorKind::PermissionDenied));
        for wildcard in ["0.0.0.0", "::"] {
            let e = exposure_with(ip(wildcard), refused());
            assert!(e.public, "{wildcard}: fails closed");
        }
        // A specific address needs no listing: it is what it is.
        let e = exposure_with(ip("127.0.0.1"), refused());
        assert_eq!((e.loopback, e.public), (true, false));
        let e = exposure_with(ip("192.168.1.5"), refused());
        assert_eq!((e.lan, e.public), (true, false));
        assert!(exposure_with(ip("203.0.113.7"), refused()).public);
    }

    /// A test's folder, removed when the test ends (before, every run left `agora-remote-{names,serve}-*`).
    struct Tmp(std::path::PathBuf);

    impl Tmp {
        fn new(name: String) -> Self {
            let d = std::env::temp_dir().join(name);
            let _ = std::fs::remove_dir_all(&d);
            std::fs::create_dir_all(&d).unwrap();
            Self(d)
        }
    }

    impl std::ops::Deref for Tmp {
        type Target = std::path::PathBuf;
        fn deref(&self) -> &std::path::PathBuf {
            &self.0
        }
    }

    impl Drop for Tmp {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn the_names_file_gives_only_plain_names() {
        let d = Tmp::new(format!("agora-remote-names-{}", std::process::id()));
        std::fs::write(
            d.join(NAMES_FILE),
            "Box.tail1.ts.net\n*.ts.net\nbo\u{202e}x.ts.net\n100.64.0.7\nbox.tail1.ts.net\n\nfd7a:115c:a1e0::7\na.ts.net..\nexample.com\n8.8.8.8\nc.tail1.ts.net\ne.tail1.ts.net\n",
        )
        .unwrap();
        assert_eq!(
            saved_names(&d),
            [
                "box.tail1.ts.net",
                "100.64.0.7",
                "fd7a:115c:a1e0::7",
                "c.tail1.ts.net"
            ]
        );
        std::fs::write(d.join(NAMES_FILE), [0xff, 0xfe, 0x00]).unwrap();
        assert!(saved_names(&d).is_empty());
        // Only the first 4 KiB is read: a name after a huge first line is never seen, and the file is never read whole.
        let big = format!("{}\nbox.tail1.ts.net\n", "a".repeat(10_000));
        std::fs::write(d.join(NAMES_FILE), big).unwrap();
        assert!(saved_names(&d).is_empty());
        // A link (here to a folder, elsewhere to a device or a pipe) is not a names file.
        #[cfg(unix)]
        {
            let _ = std::fs::remove_file(d.join(NAMES_FILE));
            std::fs::write(d.join("real"), "box.tail1.ts.net\n").unwrap();
            std::os::unix::fs::symlink(d.join("real"), d.join(NAMES_FILE)).unwrap();
            assert!(saved_names(&d).is_empty());
        }
    }

    /// ADR-0067 Amendment A, A1 (t-6755): `public-url` gives its host and nothing else, and the proxy's Host and Origin check gets one
    /// list from it and the certificate's names; a hand-edited file adds nothing it should not.
    #[test]
    fn the_public_url_gives_only_its_plain_host_and_the_proxy_gets_one_list() {
        let d = Tmp::new(format!("agora-public-url-{}", std::process::id()));
        let url = |text: &str| {
            std::fs::write(d.join("public-url"), text).unwrap();
            public_url_host(&d)
        };
        assert_eq!(
            url("https://Hub.Example.com/\n").as_deref(),
            Some("hub.example.com")
        );
        assert_eq!(
            url("http://hub.example.com:8443/app?x=1#y").as_deref(),
            Some("hub.example.com")
        );
        assert_eq!(
            url("https://box.tail1.ts.net:8443").as_deref(),
            Some("box.tail1.ts.net")
        );
        for bad in [
            "",
            "hub.example.com",
            "ftp://hub.example.com",
            "https://user@hub.example.com/",
            "https://hub.example.com@evil.example/",
            "https://hub.example.com:/",
            "https://hub.example.com:0/",
            "https://hub.example.com:65536/",
            "https://hub.example.com:12x/",
            "https://[::1]/",
            "https://127.0.0.1/",
            "https://localhost/",
            "https://203.0.113.9/",
            "https://bad_name.example/",
            "https:///path",
            "https://hub.example.com\\@evil.example/",
        ] {
            assert_eq!(url(bad), None, "{bad:?}");
        }
        std::fs::write(d.join("public-url"), [0xff, 0xfe, 0x00]).unwrap();
        assert_eq!(public_url_host(&d), None);
        std::fs::write(
            d.join("public-url"),
            format!("https://{}.example.com/", "a".repeat(5000)),
        )
        .unwrap();
        assert_eq!(
            public_url_host(&d),
            None,
            "only the first 4 KiB is read, and no host is that long"
        );
        #[cfg(unix)]
        {
            let _ = std::fs::remove_file(d.join("public-url"));
            std::fs::write(d.join("real"), "https://hub.example.com/\n").unwrap();
            std::os::unix::fs::symlink(d.join("real"), d.join("public-url")).unwrap();
            assert_eq!(public_url_host(&d), None, "a link is not the file");
        }
        let _ = std::fs::remove_file(d.join("public-url"));
        // One list: the certificate's names first, then the public URL's host, no name twice.
        std::fs::write(d.join(NAMES_FILE), "Box.tail1.ts.net\n100.64.0.7\n").unwrap();
        std::fs::write(d.join("public-url"), "https://hub.example.com/\n").unwrap();
        assert_eq!(
            names_for_the_proxy(&d),
            ["box.tail1.ts.net", "100.64.0.7", "hub.example.com"]
        );
        std::fs::write(d.join("public-url"), "https://box.tail1.ts.net:8443/\n").unwrap();
        assert_eq!(names_for_the_proxy(&d), ["box.tail1.ts.net", "100.64.0.7"]);
    }

    /// A1: a notice links to what `public-url` says; without it, to the way in that is on (the proxy's first name, else the serve rule's
    /// name and port); with none, to nothing.
    #[test]
    fn a_notice_links_to_the_way_in_that_is_on() {
        let d = Tmp::new(format!("agora-notice-link-{}", std::process::id()));
        assert_eq!(notice_link(&d), None);
        std::fs::write(
            d.join(SERVE_FILE),
            "port=8443\ntarget=https+insecure://127.0.0.1:7444\nname=laptop.tail1234.ts.net\n",
        )
        .unwrap();
        assert_eq!(
            notice_link(&d).as_deref(),
            Some("https://laptop.tail1234.ts.net:8443/")
        );
        std::fs::write(
            d.join(SERVE_FILE),
            "port=443\ntarget=x\nname=laptop.tail1234.ts.net\n",
        )
        .unwrap();
        assert_eq!(
            notice_link(&d).as_deref(),
            Some("https://laptop.tail1234.ts.net/")
        );
        std::fs::write(d.join(SERVE_FILE), "port=8443\ntarget=x\nname=bad_name\n").unwrap();
        assert_eq!(
            notice_link(&d),
            None,
            "a name that is not a public name makes no link"
        );
        std::fs::write(
            d.join(SERVE_FILE),
            "port=8443\ntarget=x\nname=laptop.tail1234.ts.net\n",
        )
        .unwrap();
        std::fs::write(
            d.join(proxy::FILE),
            "header=CF-Connecting-IP\nhost=hub.example.com\nhost=other.example.com\n",
        )
        .unwrap();
        assert_eq!(
            notice_link(&d).as_deref(),
            Some("https://hub.example.com/"),
            "the proxy's first name beats the serve rule"
        );
        std::fs::write(d.join("public-url"), "https://written.example.org/app\n").unwrap();
        assert_eq!(
            notice_link(&d).as_deref(),
            Some("https://written.example.org/app"),
            "what is written wins"
        );
        std::fs::write(d.join("public-url"), "ftp://nope\n").unwrap();
        assert_eq!(
            notice_link(&d).as_deref(),
            Some("https://hub.example.com/"),
            "an unusable public-url is no word"
        );
    }

    #[test]
    fn a_serve_record_round_trips_and_a_damaged_one_is_nothing() {
        let d = Tmp::new(format!("agora-remote-serve-{}", std::process::id()));
        let r = ServeRecord {
            port: 8443,
            target: "https+insecure://127.0.0.1:7443".into(),
            name: "box.tail1.ts.net".into(),
        };
        write_serve(&d, &r).unwrap();
        assert_eq!(read_serve(&d), Some(r));
        std::fs::write(d.join(SERVE_FILE), "port=0\ntarget=x\nname=a.ts.net\n").unwrap();
        assert_eq!(read_serve(&d), None);
        std::fs::write(d.join(SERVE_FILE), "port=1\ntarget=x\nname=*.ts.net\n").unwrap();
        assert_eq!(read_serve(&d), None);
    }

    /// ADR-0067 Amendment A, A2 (t-6759): the owner's window reads these keys and nothing else, as fixed words, flags and checked names.
    /// A folder with nothing set up: no listener, no rule, no proxy, no password; whatever this machine's Tailscale says is one word.
    #[test]
    fn the_reach_answer_has_fixed_keys_and_says_nothing_for_a_folder_with_nothing_set_up() {
        let d = Tmp::new(format!("agora-remote-reach-{}", std::process::id()));
        let v = reach_json(&d);
        let mut keys: Vec<&str> = v.as_object().unwrap().keys().map(String::as_str).collect();
        keys.sort_unstable();
        assert_eq!(
            keys,
            [
                "foreignServe",
                "funnel",
                "listen",
                "names",
                "passwordSet",
                "proxy",
                "publicUrlHost",
                "serve",
                "tailscale"
            ]
        );
        assert_eq!(v["passwordSet"], false);
        assert!(v["listen"].is_null() && v["serve"].is_null());
        assert_eq!(v["funnel"], false);
        assert_eq!(v["names"], serde_json::json!([]));
        assert_eq!(v["publicUrlHost"], "");
        assert_eq!(
            v["proxy"],
            serde_json::json!({ "state": "off", "hosts": [], "header": "" })
        );
        let state = v["tailscale"]["state"].as_str().unwrap();
        assert!(
            ["ok", "not_installed", "logged_out", "no_name", "error"].contains(&state),
            "{state}"
        );
        assert_eq!(
            v["tailscale"]["name"].as_str().unwrap().is_empty(),
            state != "ok"
        );
        // A recorded rule and a saved name show as themselves, and the proxy file's damage is one word.
        write_serve(
            &d,
            &ServeRecord {
                port: 8443,
                target: "https+insecure://127.0.0.1:7443".into(),
                name: "box.tail1.ts.net".into(),
            },
        )
        .unwrap();
        std::fs::write(d.join(proxy::FILE), "not a proxy file").unwrap();
        let v = reach_json(&d);
        assert_eq!(
            v["serve"],
            serde_json::json!({ "name": "box.tail1.ts.net", "port": 8443 })
        );
        assert_eq!(v["proxy"]["state"], "damaged");
    }

    /// ADR-0067 Amendment B (t-15510): the window's signed request for the proxy's public name, on the hub's machine.
    mod proxy_window {
        use super::super::*;
        use agora_node::remote_proxy::{Ask, Runner};
        use agora_protocol::v1::RemoteProxyOp;

        const HEADER: &str = "cf-connecting-ip";

        fn dir(name: &str, password: bool) -> std::path::PathBuf {
            let d = std::env::temp_dir()
                .join(format!("agora-proxy-window-{}-{name}", std::process::id()));
            let _ = std::fs::remove_dir_all(&d);
            std::fs::create_dir_all(&d).unwrap();
            if password {
                let store = SqliteStore::open(&d.join("hub.db")).unwrap();
                ScreenPassword::with_iterations(&store, 1_000)
                    .set("long enough pw")
                    .unwrap();
            }
            d
        }

        fn ask(op: RemoteProxyOp, host: &str) -> Ask {
            Ask {
                operation: op,
                header: HEADER.into(),
                host: host.into(),
            }
        }

        fn record(d: &Path) -> Option<String> {
            std::fs::read_to_string(d.join(proxy::FILE)).ok()
        }

        #[test]
        fn on_writes_exactly_the_signed_header_and_name_where_there_is_none() {
            let d = dir("on", true);
            let r = ProxyRunner { dir: d.clone() }.run(&ask(RemoteProxyOp::On, "hub.example.com"));
            assert_eq!(r.refusal, "", "{r:?}");
            assert_eq!(
                record(&d).as_deref(),
                Some("header=cf-connecting-ip\nhost=hub.example.com\n")
            );
            // Another on, even for the same name, finds a record: the window adds one only where there is none.
            let again =
                ProxyRunner { dir: d.clone() }.run(&ask(RemoteProxyOp::On, "other.example.com"));
            assert_eq!(again.refusal, PROXY_PRESENT);
            assert_eq!(
                record(&d).as_deref(),
                Some("header=cf-connecting-ip\nhost=hub.example.com\n")
            );
            let _ = std::fs::remove_dir_all(&d);
        }

        #[test]
        fn on_needs_the_screen_password_and_a_name_and_header_as_the_command_line_takes_them() {
            let d = dir("onrefused", false);
            let runner = ProxyRunner { dir: d.clone() };
            let r = runner.run(&ask(RemoteProxyOp::On, "hub.example.com"));
            assert_eq!(r.refusal, "remote.password_required");
            for (host, header) in [
                ("localhost.localdomain.localhost", HEADER),
                ("10.0.0.1", HEADER),
                ("hub.example.com.", HEADER),
                ("hub.example.com", "host"),
                ("hub.example.com", "cookie"),
            ] {
                let r = runner.run(&Ask {
                    operation: RemoteProxyOp::On,
                    header: header.into(),
                    host: host.into(),
                });
                assert!(
                    r.refusal == "remote.proxy_host_invalid"
                        || r.refusal == "remote.proxy_header_invalid",
                    "{host} {header}: {r:?}"
                );
            }
            // A damaged record also counts as one, and stays as it is.
            let d2 = dir("ondamaged", true);
            std::fs::write(d2.join(proxy::FILE), "not a proxy file").unwrap();
            let r = ProxyRunner { dir: d2.clone() }.run(&ask(RemoteProxyOp::On, "hub.example.com"));
            assert_eq!(r.refusal, PROXY_PRESENT);
            assert_eq!(record(&d2).as_deref(), Some("not a proxy file"));
            assert!(record(&d).is_none());
            let _ = std::fs::remove_dir_all(&d);
            let _ = std::fs::remove_dir_all(&d2);
        }

        #[test]
        fn off_removes_only_the_exact_record_and_leaves_any_other() {
            // No record: done.
            let d = dir("offnone", false);
            let runner = ProxyRunner { dir: d.clone() };
            assert_eq!(
                runner
                    .run(&ask(RemoteProxyOp::Off, "hub.example.com"))
                    .refusal,
                ""
            );
            // The exact one, with no password asked: removed, and nothing else in the folder.
            std::fs::write(
                d.join(proxy::FILE),
                "header=cf-connecting-ip\nhost=hub.example.com\n",
            )
            .unwrap();
            std::fs::write(d.join(NAMES_FILE), "box.tail1.ts.net\n").unwrap();
            assert_eq!(
                runner
                    .run(&ask(RemoteProxyOp::Off, "hub.example.com"))
                    .refusal,
                ""
            );
            assert!(record(&d).is_none());
            assert!(
                d.join(NAMES_FILE).exists(),
                "off of the proxy touched the tailnet names"
            );
            // Another name, a second name, a proxy address, another header, damaged: left as they are.
            for text in [
                "header=cf-connecting-ip\nhost=other.example.com\n",
                "header=cf-connecting-ip\nhost=hub.example.com\nhost=two.example.com\n",
                "header=cf-connecting-ip\nhost=hub.example.com\nproxy=192.0.2.1\n",
                "header=x-real-ip\nhost=hub.example.com\n",
                "not a proxy file",
            ] {
                std::fs::write(d.join(proxy::FILE), text).unwrap();
                let r = runner.run(&ask(RemoteProxyOp::Off, "hub.example.com"));
                assert_eq!(r.refusal, PROXY_CHANGED, "{text}");
                assert_eq!(record(&d).as_deref(), Some(text));
            }
            let _ = std::fs::remove_dir_all(&d);
        }

        #[test]
        fn two_windows_at_once_one_wins_and_the_record_is_its_own() {
            for round in 0..8 {
                let d = dir(&format!("race{round}"), true);
                let gate = std::sync::Arc::new(std::sync::Barrier::new(2));
                let run = |host: &'static str| {
                    let (d, gate) = (d.clone(), gate.clone());
                    std::thread::spawn(move || {
                        gate.wait();
                        (
                            host,
                            ProxyRunner { dir: d }.run(&ask(RemoteProxyOp::On, host)),
                        )
                    })
                };
                let (a, b) = (run("one.example.com"), run("two.example.com"));
                let results = [a.join().unwrap(), b.join().unwrap()];
                let won: Vec<_> = results
                    .iter()
                    .filter(|(_, r)| r.refusal.is_empty())
                    .collect();
                assert_eq!(won.len(), 1, "{results:?}");
                let lost = results.iter().find(|(_, r)| !r.refusal.is_empty()).unwrap();
                assert_eq!(lost.1.refusal, PROXY_PRESENT, "{results:?}");
                assert_eq!(
                    record(&d),
                    Some(format!("header=cf-connecting-ip\nhost={}\n", won[0].0))
                );
                let _ = std::fs::remove_dir_all(&d);
            }
        }

        #[test]
        fn remote_off_closes_the_rest_while_the_proxy_lock_is_busy_and_names_only_the_proxy() {
            let d = dir("offbusy", false);
            std::fs::write(d.join(NAMES_FILE), "box.tail1.ts.net\n").unwrap();
            std::fs::write(
                d.join(proxy::FILE),
                "header=cf-connecting-ip\nhost=hub.example.com\n",
            )
            .unwrap();
            let held = proxy_lock(&d).unwrap();
            let code = off(&Capture::default(), &d);
            assert_eq!(code, ExitCode::from(1));
            assert!(
                !d.join(NAMES_FILE).exists(),
                "the tailnet names waited on the proxy lock"
            );
            assert!(record(&d).is_some());
            drop(held);
            assert_eq!(off(&Capture::default(), &d), ExitCode::SUCCESS);
            assert!(record(&d).is_none());
            let _ = std::fs::remove_dir_all(&d);
        }

        /// The child half of the next test: holds the lock until it is killed.
        #[test]
        fn a_lock_whose_owner_died_frees_itself() {
            if let Some(held_in) = std::env::var_os("AGORA_TEST_PROXY_LOCK_HOLD") {
                let d = std::path::PathBuf::from(held_in);
                let _guard = proxy_lock(&d).unwrap();
                std::fs::write(d.join("held"), "").unwrap();
                std::thread::sleep(std::time::Duration::from_secs(120));
                return;
            }
            let d = dir("dead", true);
            let mut child = std::process::Command::new(std::env::current_exe().unwrap())
                .args([
                    "remotecmd::tests::proxy_window::a_lock_whose_owner_died_frees_itself",
                    "--exact",
                    "--test-threads=1",
                ])
                .env("AGORA_TEST_PROXY_LOCK_HOLD", &d)
                .stdout(std::process::Stdio::null())
                .stderr(std::process::Stdio::null())
                .spawn()
                .unwrap();
            let end = std::time::Instant::now() + std::time::Duration::from_secs(60);
            while !d.join("held").exists() {
                assert!(
                    std::time::Instant::now() < end,
                    "the child never held the lock"
                );
                std::thread::sleep(std::time::Duration::from_millis(20));
            }
            let other = agora_platform::open_lock_private(&d.join(PROXY_LOCK)).unwrap();
            assert!(matches!(
                other.try_lock(),
                Err(std::fs::TryLockError::WouldBlock)
            ));
            drop(other);
            child.kill().unwrap();
            child.wait().unwrap();
            // The file is left behind with no lock on it: not busy.
            assert!(d.join(PROXY_LOCK).exists());
            let started = std::time::Instant::now();
            let r = ProxyRunner { dir: d.clone() }.run(&ask(RemoteProxyOp::On, "hub.example.com"));
            assert_eq!(r.refusal, "", "{r:?}");
            assert!(started.elapsed() < PROXY_LOCK_WAIT);
            let _ = std::fs::remove_dir_all(&d);
        }

        /// A lock file that cannot be made here (a folder in its place) never keeps a way in open: `proxy-off` from the window and
        /// `agora remote off` close all the same, and are not told "busy"; `proxy-on` changes nothing and says it failed.
        #[test]
        fn a_lock_file_that_cannot_be_made_never_keeps_the_proxy_open() {
            let d = dir("nolockfile", true);
            std::fs::create_dir(d.join(PROXY_LOCK)).unwrap();
            assert!(matches!(proxy_lock(&d), Err(LockMiss::Unavailable(_))));
            let exact = "header=cf-connecting-ip\nhost=hub.example.com\n";
            std::fs::write(d.join(proxy::FILE), exact).unwrap();
            let runner = ProxyRunner { dir: d.clone() };
            let r = runner.run(&ask(RemoteProxyOp::Off, "hub.example.com"));
            assert_eq!(r.refusal, "", "{r:?}");
            assert!(record(&d).is_none());
            // Even so, only the exact record: another one stays.
            std::fs::write(
                d.join(proxy::FILE),
                "header=x-real-ip\nhost=hub.example.com\n",
            )
            .unwrap();
            let r = runner.run(&ask(RemoteProxyOp::Off, "hub.example.com"));
            assert_eq!(r.refusal, PROXY_CHANGED);
            std::fs::remove_file(d.join(proxy::FILE)).unwrap();
            // Opening refuses with its own word, never "busy", and writes nothing.
            let r = runner.run(&ask(RemoteProxyOp::On, "hub.example.com"));
            assert_eq!(r.refusal, FAILED);
            assert!(record(&d).is_none());
            // The command line's off closes it too, with success.
            std::fs::write(d.join(proxy::FILE), exact).unwrap();
            assert_eq!(off(&Capture::default(), &d), ExitCode::SUCCESS);
            assert!(record(&d).is_none());
            let _ = std::fs::remove_dir_all(&d);
        }

        #[test]
        fn a_change_waits_for_the_lock_and_gives_up_after_its_wait() {
            let d = dir("busy", true);
            let held = proxy_lock(&d).unwrap();
            let started = std::time::Instant::now();
            let r = ProxyRunner { dir: d.clone() }.run(&ask(RemoteProxyOp::On, "hub.example.com"));
            assert_eq!(r.refusal, PROXY_BUSY);
            assert!(started.elapsed() >= PROXY_LOCK_WAIT);
            assert!(record(&d).is_none());
            drop(held);
            let r = ProxyRunner { dir: d.clone() }.run(&ask(RemoteProxyOp::On, "hub.example.com"));
            assert_eq!(r.refusal, "");
            let _ = std::fs::remove_dir_all(&d);
        }
    }
}
