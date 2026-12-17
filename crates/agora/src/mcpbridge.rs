//! ADR-0133 decision 4: `agora mcp-bridge --socket <agent's mesh socket> <item> <launch id>`, the node's stdio-to-HTTPS bridge for a
//! shared MCP server at a URL whose headers name a secret. The agent's tool starts it from the MCP file the node wrote (which holds
//! no secret); it asks the node, over the agent's own mesh socket, for the URL and the headers with their secrets filled, and then
//! carries each MCP message from its standard input to that URL (MCP's HTTP transport: a POST answered with JSON or an event stream)
//! and the answers back to its standard output.
//!
//! What it keeps to: the signed HTTPS URL is the only destination; its name is resolved here and every address checked, and the
//! request is pinned to a checked address (no second lookup, no redirect, no proxy); headers reach `curl` on its standard input,
//! never on a command line; at most [`IN_FLIGHT`] requests at once, [`MAX_BODY`] per answer, a connect timeout and a time limit per
//! request. Nothing it learns is written anywhere, and its errors name no header. Like `mcp-launch` it holds the launch for the
//! agent's run: it says its own process id, and ends when the node says so or its connection to the node ends.
use std::io::{BufRead, BufReader, Read, Write};
use std::net::{IpAddr, SocketAddr, ToSocketAddrs};
use std::process::{Command, ExitCode, Stdio};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use serde_json::{json, Value};

use crate::mcplaunch::{ask_with_room, is_close, notice, Answer, Link, MAX_NOTICE};
use crate::{key, Opts, Say};

/// Requests carried at once; the next message waits for room.
const IN_FLIGHT: usize = 8;
/// The most of one answer read (headers and body).
const MAX_BODY: u64 = 8 << 20;
/// The longest message read from the agent's tool.
const MAX_MESSAGE: u64 = 4 << 20;
/// How long a connection may take, and one request in all (an event stream may carry a long tool call).
const CONNECT_SECS: &str = "10";
const REQUEST_SECS: &str = "600";

/// Where the bridge sends: the URL as signed, its host and port, and the checked address the request is pinned to.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Target {
    url: String,
    host: String,
    port: u16,
    pinned: IpAddr,
}

/// Why a URL is not a destination.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Refused {
    /// Not `https://host[:port]/...`, or user information in it.
    Url,
    /// The name does not resolve.
    Unresolved,
    /// Every address it resolves to is one the bridge never sends to.
    Destination,
}

impl Refused {
    fn word(self) -> &'static str {
        match self {
            Refused::Url => "url",
            Refused::Unresolved => "unresolved",
            Refused::Destination => "destination",
        }
    }
}

/// Addresses the bridge never sends to: this machine, private and link-local networks, shared address space, multicast, and ranges
/// that are not on the public internet.
pub(crate) fn prohibited(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(v4) => {
            let o = v4.octets();
            v4.is_loopback()
                || v4.is_private()
                || v4.is_link_local()
                || v4.is_unspecified()
                || v4.is_broadcast()
                || v4.is_multicast()
                || v4.is_documentation()
                || o[0] == 0
                || o[0] >= 240
                || (o[0] == 100 && (64..128).contains(&o[1]))
                || (o[0] == 198 && (o[1] == 18 || o[1] == 19))
                || (o[0] == 192 && o[1] == 0 && o[2] == 0)
        }
        IpAddr::V6(v6) => {
            if let Some(v4) = v6.to_ipv4_mapped() {
                return prohibited(IpAddr::V4(v4));
            }
            let s = v6.segments();
            // `::a.b.c.d` (IPv4-compatible) and 6to4 (`2002:aabb:ccdd::`) carry an IPv4 address: judged as that address.
            if s[..6].iter().all(|x| *x == 0) && !v6.is_loopback() && !v6.is_unspecified() {
                let [a, b] = s[6].to_be_bytes();
                let [c, d] = s[7].to_be_bytes();
                return prohibited(IpAddr::V4(std::net::Ipv4Addr::new(a, b, c, d)));
            }
            if s[0] == 0x2002 {
                let [a, b] = s[1].to_be_bytes();
                let [c, d] = s[2].to_be_bytes();
                if prohibited(IpAddr::V4(std::net::Ipv4Addr::new(a, b, c, d))) {
                    return true;
                }
            }
            v6.is_loopback()
                || v6.is_unspecified()
                || v6.is_multicast()
                || (s[0] & 0xfe00) == 0xfc00
                || (s[0] & 0xffc0) == 0xfe80
                || (s[0] & 0xffc0) == 0xfec0
                || (s[0] == 0x2001 && s[1] == 0x0db8)
                || (s[0] == 0x64 && s[1] == 0xff9b)
        }
    }
}

/// The host and port of an `https://` URL; `None` for anything else or a URL with user information.
pub(crate) fn host_port(url: &str) -> Option<(String, u16)> {
    let rest = url
        .get(..8)
        .filter(|p| p.eq_ignore_ascii_case("https://"))
        .map(|_| &url[8..])?;
    let authority = rest.split(['/', '?', '#']).next().unwrap_or("");
    if authority.is_empty()
        || authority.contains('@')
        || authority
            .chars()
            .any(|c| c.is_whitespace() || c.is_control())
    {
        return None;
    }
    let (host, port) = match authority.strip_prefix('[') {
        Some(v6) => {
            let (h, tail) = v6.split_once(']')?;
            h.parse::<std::net::Ipv6Addr>().ok()?;
            let port = if tail.is_empty() {
                None
            } else {
                Some(tail.strip_prefix(':')?)
            };
            (h.to_string(), port)
        }
        None => match authority.rsplit_once(':') {
            Some((h, p)) => {
                if h.contains(':') {
                    return None;
                }
                (h.to_string(), Some(p))
            }
            None => (authority.to_string(), None),
        },
    };
    if host.is_empty() {
        return None;
    }
    let port = match port {
        None => 443,
        Some(p) => p
            .bytes()
            .all(|b| b.is_ascii_digit())
            .then(|| p.parse::<u16>().ok())
            .flatten()
            .filter(|p| *p != 0)?,
    };
    Some((host, port))
}

/// Checks `url` and resolves its host with `resolve`, keeping the first address the bridge may send to.
pub(crate) fn target(
    url: &str,
    resolve: impl Fn(&str, u16) -> std::io::Result<Vec<SocketAddr>>,
) -> Result<Target, Refused> {
    let (host, port) = host_port(url).ok_or(Refused::Url)?;
    let addrs = match host.parse::<IpAddr>() {
        Ok(ip) => vec![SocketAddr::new(ip, port)],
        Err(_) => resolve(&host, port).map_err(|_| Refused::Unresolved)?,
    };
    if addrs.is_empty() {
        return Err(Refused::Unresolved);
    }
    let pinned = addrs
        .iter()
        .map(SocketAddr::ip)
        .find(|ip| !prohibited(*ip))
        .ok_or(Refused::Destination)?;
    Ok(Target {
        url: url.to_string(),
        host,
        port,
        pinned,
    })
}

fn system_resolve(host: &str, port: u16) -> std::io::Result<Vec<SocketAddr>> {
    Ok((host, port).to_socket_addrs()?.collect())
}

/// `s` as a double-quoted `curl` config value: backslash, quote and line breaks escaped.
pub(crate) fn config_quote(s: &str) -> String {
    let mut out = String::with_capacity(s.len() + 2);
    out.push('"');
    for c in s.chars() {
        match c {
            '\\' => out.push_str("\\\\"),
            '"' => out.push_str("\\\""),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c => out.push(c),
        }
    }
    out.push('"');
    out
}

/// A header name as HTTP allows it (a token), and a value with no line break: anything else is left out, never sent.
fn header_ok(name: &str, value: &str) -> bool {
    !name.is_empty()
        && name.len() <= 256
        && name
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"!#$%&'*+-.^_`|~".contains(&b))
        && !value.contains(['\r', '\n', '\0'])
}

/// The three requests of MCP's HTTP transport the bridge makes: a message (POST), the server's own event stream for messages it starts
/// (GET), and the end of the session (DELETE).
pub(crate) enum Ask<'a> {
    Post(&'a str),
    Listen,
    End,
}

/// What `curl` reads on its standard input for one request: the URL, the method, the headers (the item's, with their secrets, only
/// here) and, for a POST, the message.
pub(crate) fn config(
    t: &Target,
    headers: &[(String, String)],
    session: Option<&str>,
    ask: &Ask<'_>,
) -> String {
    let method = match ask {
        Ask::Post(_) => "POST",
        Ask::Listen => "GET",
        Ask::End => "DELETE",
    };
    let mut c = format!("url = {}\nrequest = \"{method}\"\n", config_quote(&t.url));
    let mut header = |line: String| {
        c.push_str("header = ");
        c.push_str(&config_quote(&line));
        c.push('\n');
    };
    match ask {
        Ask::Post(_) => {
            header("Content-Type: application/json".into());
            header("Accept: application/json, text/event-stream".into());
        }
        Ask::Listen => header("Accept: text/event-stream".into()),
        Ask::End => {}
    }
    if let Some(s) = session {
        header(format!("Mcp-Session-Id: {s}"));
    }
    for (k, v) in headers.iter().filter(|(k, v)| header_ok(k, v)) {
        header(format!("{k}: {v}"));
    }
    if let Ask::Post(message) = ask {
        c.push_str("data-binary = ");
        c.push_str(&config_quote(message));
        c.push('\n');
    }
    c
}

/// `curl`'s command line for `t`: no configuration file of the person's (`-q`), no proxy, no redirect, HTTPS only, the request
/// pinned to the checked address, everything else from standard input.
pub(crate) fn curl_args(t: &Target) -> Vec<String> {
    let pinned = match t.pinned {
        IpAddr::V4(ip) => ip.to_string(),
        IpAddr::V6(ip) => format!("[{ip}]"),
    };
    [
        "-q",
        "-sS",
        "-i",
        "--no-buffer",
        "--noproxy",
        "*",
        "--proto",
        "=https",
        "--max-redirs",
        "0",
        "--connect-timeout",
        CONNECT_SECS,
        "--max-time",
        REQUEST_SECS,
    ]
    .iter()
    .map(|s| s.to_string())
    // A name is pinned to the address checked here; an address in the URL is that address already (curl resolves nothing).
    .chain(
        t.host
            .parse::<IpAddr>()
            .is_err()
            .then(|| {
                [
                    "--resolve".to_string(),
                    format!("{}:{}:{pinned}", t.host, t.port),
                ]
            })
            .into_iter()
            .flatten(),
    )
    .chain(["--config".into(), "-".into()])
    .collect()
}

/// The final status of an answer and its headers (lower-case names), read past any `1xx` block; `None` when it is not HTTP.
pub(crate) fn read_head(r: &mut impl BufRead) -> Option<(u16, Vec<(String, String)>)> {
    loop {
        let mut status = String::new();
        if r.read_line(&mut status).ok()? == 0 {
            return None;
        }
        let code: u16 = status
            .trim_end()
            .strip_prefix("HTTP/")?
            .split_whitespace()
            .nth(1)?
            .parse()
            .ok()?;
        let mut headers = Vec::new();
        loop {
            let mut line = String::new();
            if r.read_line(&mut line).ok()? == 0 {
                break;
            }
            let line = line.trim_end_matches(['\r', '\n']);
            if line.is_empty() {
                break;
            }
            if let Some((k, v)) = line.split_once(':') {
                headers.push((k.trim().to_ascii_lowercase(), v.trim().to_string()));
            }
        }
        if !(100..200).contains(&code) {
            return Some((code, headers));
        }
    }
}

/// The JSON-RPC messages of an event stream, each passed to `out` as its event ends (`data:` lines joined, other fields ignored).
pub(crate) fn read_events(r: &mut impl BufRead, mut out: impl FnMut(Value)) {
    let mut data = String::new();
    loop {
        let mut line = String::new();
        match r.read_line(&mut line) {
            Ok(0) | Err(_) => break,
            Ok(_) => {}
        }
        let line = line.trim_end_matches(['\r', '\n']);
        if line.is_empty() {
            if let Ok(v) = serde_json::from_str::<Value>(&data) {
                out(v);
            }
            data.clear();
        } else if let Some(d) = line.strip_prefix("data:") {
            if !data.is_empty() {
                data.push('\n');
            }
            data.push_str(d.strip_prefix(' ').unwrap_or(d));
        }
    }
    if let Ok(v) = serde_json::from_str::<Value>(&data) {
        out(v);
    }
}

/// The JSON-RPC error said for a request the bridge could not carry (no header and no detail of the answer in it).
fn failed(id: &Value, status: u16) -> Value {
    json!({"jsonrpc": "2.0", "id": id, "error": {"code": -32603, "message": "share.bridge_failed", "data": {"code": "share.bridge_failed", "status": status}}})
}

/// Starts `curl` for one request and hands its answer, at most [`MAX_BODY`] of it, to be read.
fn request(
    program: &std::path::Path,
    t: &Target,
    headers: &[(String, String)],
    session: Option<&str>,
    ask: &Ask<'_>,
) -> Option<(
    std::process::Child,
    BufReader<std::io::Take<std::process::ChildStdout>>,
)> {
    let mut cmd = Command::new(program);
    // Nothing of the agent's environment reaches the process that holds the secret: no loader variables, no key log, no trust store
    // or proxy of its choosing.
    cmd.args(curl_args(t))
        .env_clear()
        .envs(agora_platform::system_env())
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null());
    let mut child = cmd.spawn().ok()?;
    if let Some(mut stdin) = child.stdin.take() {
        let _ = stdin.write_all(config(t, headers, session, ask).as_bytes());
    }
    let Some(stdout) = child.stdout.take() else {
        let _ = child.kill();
        let _ = child.wait();
        return None;
    };
    Some((child, BufReader::new(stdout.take(MAX_BODY))))
}

/// How the server's own event stream went: it gave one until it ended (listen again), or it offers none (never ask again).
#[derive(Debug, PartialEq, Eq)]
pub(crate) enum Listened {
    Ended,
    NoStream,
}

/// One GET of the server's own event stream (MCP: messages the server starts, a notification or a request of its own), each message a
/// line through `say`. A server that answers 405 (or 404, or anything but an event stream) offers none.
/// `current` holds the listening `curl` while its stream lasts, so the bridge's end can stop it at once ([`stop_listening`]): it read the
/// item's secret headers, and a quiet stream would keep it alive until its time limit.
fn listen_once(
    program: &std::path::Path,
    t: &Target,
    headers: &[(String, String)],
    session: &str,
    say: &(dyn Fn(&Value) + Sync),
    current: &Mutex<Option<std::process::Child>>,
) -> Listened {
    let Some((child, mut r)) = request(program, t, headers, Some(session), &Ask::Listen) else {
        return Listened::Ended;
    };
    *current.lock().unwrap_or_else(|e| e.into_inner()) = Some(child);
    let outcome = match read_head(&mut r) {
        Some((status, h)) if (200..300).contains(&status) => {
            if h.iter()
                .any(|(k, v)| k == "content-type" && v.starts_with("text/event-stream"))
            {
                read_events(&mut r, |v| say(&v));
                Listened::Ended
            } else {
                Listened::NoStream
            }
        }
        Some((405 | 404 | 400 | 501, _)) => Listened::NoStream,
        _ => Listened::Ended,
    };
    stop_listening(current);
    outcome
}

/// Ends the listening `curl`, if one runs, and waits for it.
fn stop_listening(current: &Mutex<Option<std::process::Child>>) {
    if let Some(mut child) = current.lock().unwrap_or_else(|e| e.into_inner()).take() {
        let _ = child.kill();
        let _ = child.wait();
    }
}

/// The end of the session (MCP: DELETE with its id); the answer is not looked at (a server may refuse it with 405).
fn end_session(program: &std::path::Path, t: &Target, headers: &[(String, String)], session: &str) {
    if let Some((mut child, mut r)) = request(program, t, headers, Some(session), &Ask::End) {
        let _ = read_head(&mut r);
        let _ = child.kill();
        let _ = child.wait();
    }
}

/// How long the bridge waits before it listens again after the server's stream ended: from [`LISTEN_FIRST`], doubling to [`LISTEN_MAX`].
const LISTEN_FIRST: Duration = Duration::from_secs(1);
const LISTEN_MAX: Duration = Duration::from_secs(30);

/// Carries one message and writes what comes back, each message a line, through `say`.
fn carry(
    program: &std::path::Path,
    t: &Target,
    headers: &[(String, String)],
    session: &Mutex<Option<String>>,
    message: &str,
    say: &(dyn Fn(&Value) + Sync),
) {
    let id = serde_json::from_str::<Value>(message)
        .ok()
        .filter(|v| v.get("method").is_some())
        .and_then(|v| v.get("id").cloned());
    let fail = |status: u16| {
        if let Some(id) = &id {
            say(&failed(id, status));
        }
    };
    let held = session.lock().unwrap_or_else(|e| e.into_inner()).clone();
    let Some((mut child, mut r)) =
        request(program, t, headers, held.as_deref(), &Ask::Post(message))
    else {
        return fail(0);
    };
    match read_head(&mut r) {
        Some((status, h)) if (200..300).contains(&status) => {
            let header = |n: &str| h.iter().find(|(k, _)| k == n).map(|(_, v)| v.as_str());
            if let Some(s) = header("mcp-session-id").filter(|s| {
                !s.is_empty() && s.len() <= 256 && s.bytes().all(|b| b.is_ascii_graphic())
            }) {
                *session.lock().unwrap_or_else(|e| e.into_inner()) = Some(s.to_string());
            }
            if header("content-type").is_some_and(|c| c.starts_with("text/event-stream")) {
                read_events(&mut r, |v| say(&v));
            } else if status != 202 {
                let mut body = Vec::new();
                let _ = r.read_to_end(&mut body);
                match serde_json::from_slice::<Value>(&body) {
                    Ok(Value::Array(items)) => items.iter().for_each(say),
                    Ok(v) if v.is_object() => say(&v),
                    _ => fail(status),
                }
            }
        }
        Some((status, _)) => fail(status),
        None => fail(0),
    }
    let _ = child.kill();
    let _ = child.wait();
}

/// What one read of the agent's tool gave.
#[derive(Debug, PartialEq, Eq)]
enum Got {
    /// Its side is closed (or cannot be read): the bridge ends once every request is answered.
    End,
    /// A line that is not a message the bridge can carry (longer than the limit, or not UTF-8): skipped, the next line is read.
    Skip,
    /// A line, with its newline when it had one.
    Line(String),
}

/// Reads the next line, of at most `max` bytes (its newline counted), from the agent's tool. A longer line is read to its end without
/// being kept, so it never makes the bridge hold more than `max` bytes, and its tail is not taken for a message of its own.
fn read_line_max(lines: &mut impl BufRead, max: u64) -> Got {
    let max = usize::try_from(max).unwrap_or(usize::MAX);
    let mut kept = Vec::new();
    let mut too_long = false;
    let mut any = false;
    loop {
        let chunk = match lines.fill_buf() {
            Ok(chunk) => chunk,
            Err(e) if e.kind() == std::io::ErrorKind::Interrupted => continue,
            Err(_) => return Got::End,
        };
        if chunk.is_empty() {
            break;
        }
        any = true;
        let newline = chunk.iter().position(|b| *b == b'\n');
        let take = newline.map_or(chunk.len(), |i| i + 1);
        if !too_long {
            if kept.len() + take > max {
                too_long = true;
                kept.clear();
            } else {
                kept.extend_from_slice(&chunk[..take]);
            }
        }
        lines.consume(take);
        if newline.is_some() {
            break;
        }
    }
    match (any, too_long) {
        (false, _) => Got::End,
        (true, true) => Got::Skip,
        (true, false) => String::from_utf8(kept).map_or(Got::Skip, Got::Line),
    }
}

pub(crate) fn mcp_bridge(say: &Say, o: &Opts) -> ExitCode {
    let (Some(socket), [item, launch_id]) = (&o.socket, o.positional.as_slice()) else {
        say.bad_arguments();
        return ExitCode::from(2);
    };
    let refuse = |reason: &str| {
        say.err(
            key!("cli-mcp-launch-refused"),
            &[
                ("item", item.as_str().into()),
                ("reason", reason.to_string().into()),
            ],
        );
        ExitCode::from(1)
    };
    let (answer, link) = match ask_with_room(socket, item, launch_id) {
        Ok(a) => a,
        Err(e) => return refuse(&e.kind().to_string()),
    };
    let (url, headers) = match answer {
        Answer::Bridge { url, headers } => (url, headers),
        Answer::Refused(reason) if reason == "unknown_launch" => {
            say.err(
                key!("cli-mcp-launch-spent"),
                &[("item", item.as_str().into())],
            );
            return ExitCode::from(1);
        }
        Answer::Refused(reason) => return refuse(&reason),
        Answer::Run { .. } => return refuse("unreadable"),
    };
    let Link {
        mut reader,
        writer: mut conn,
    } = link;
    // The system's own curl, at a fixed place: never one an agent's PATH would find first.
    let Some(curl) = agora_platform::system_curl() else {
        notice(
            &mut conn,
            "agora/shared_launch_ended",
            json!({"item": item, "launch_id": launch_id, "code": 1}),
        );
        return refuse("no_curl");
    };
    let t = match target(&url, system_resolve) {
        Ok(t) => t,
        Err(r) => {
            notice(
                &mut conn,
                "agora/shared_launch_ended",
                json!({"item": item, "launch_id": launch_id, "code": 1}),
            );
            return refuse(r.word());
        }
    };
    notice(
        &mut conn,
        "agora/shared_launch_started",
        json!({"item": item, "launch_id": launch_id, "pid": std::process::id()}),
    );
    // The node's word to stop: a close notice, or the connection ending (the agent ended, or the node stopped).
    let close = Arc::new(AtomicBool::new(false));
    {
        let close = Arc::clone(&close);
        let _ = std::thread::Builder::new()
            .name("mcp-bridge-close".into())
            .spawn(move || loop {
                let mut line = String::new();
                match (&mut reader).take(MAX_NOTICE).read_line(&mut line) {
                    Ok(n) if n > 0 && !is_close(&line) => {}
                    _ => {
                        close.store(true, Ordering::Release);
                        return;
                    }
                }
            });
    }
    let input_done = Arc::new(AtomicBool::new(false));
    let in_flight = Arc::new(AtomicUsize::new(0));
    let session = Arc::new(Mutex::new(None::<String>));
    let headers = Arc::new(headers);
    let curl = Arc::new(curl);
    let out = Arc::new(Mutex::new(std::io::stdout()));
    let listening = Arc::new(Mutex::new(None::<std::process::Child>));
    // The server's own event stream, once it named a session: one listener, again after it ends (with backoff), never again after the
    // server said it offers none, never once the bridge is ending.
    {
        let (t, headers, session, out, curl, close, input_done, listening) = (
            t.clone(),
            Arc::clone(&headers),
            Arc::clone(&session),
            Arc::clone(&out),
            Arc::clone(&curl),
            Arc::clone(&close),
            Arc::clone(&input_done),
            Arc::clone(&listening),
        );
        let _ = std::thread::Builder::new()
            .name("mcp-bridge-listen".into())
            .spawn(move || {
                let mut wait = LISTEN_FIRST;
                let ending = || close.load(Ordering::Acquire) || input_done.load(Ordering::Acquire);
                while !ending() {
                    let held = session.lock().unwrap_or_else(|e| e.into_inner()).clone();
                    let Some(held) = held else {
                        std::thread::sleep(Duration::from_millis(100));
                        continue;
                    };
                    let say = |v: &Value| {
                        let mut o = out.lock().unwrap_or_else(|e| e.into_inner());
                        let _ = writeln!(o, "{v}");
                        let _ = o.flush();
                    };
                    let started = std::time::Instant::now();
                    if listen_once(&curl, &t, &headers, &held, &say, &listening)
                        == Listened::NoStream
                    {
                        return;
                    }
                    // A stream that held for a while starts the backoff again.
                    if started.elapsed() > LISTEN_MAX {
                        wait = LISTEN_FIRST;
                    }
                    let until = std::time::Instant::now() + wait;
                    while !ending() && std::time::Instant::now() < until {
                        std::thread::sleep(Duration::from_millis(100));
                    }
                    wait = (wait * 2).min(LISTEN_MAX);
                }
            });
    }
    {
        let (t, headers, input_done, in_flight, curl) = (
            t.clone(),
            Arc::clone(&headers),
            Arc::clone(&input_done),
            Arc::clone(&in_flight),
            Arc::clone(&curl),
        );
        let session = Arc::clone(&session);
        let out = Arc::clone(&out);
        let _ = std::thread::Builder::new()
            .name("mcp-bridge-in".into())
            .spawn(move || {
                let stdin = std::io::stdin();
                let mut lines = BufReader::new(stdin.lock());
                loop {
                    let line = match read_line_max(&mut lines, MAX_MESSAGE) {
                        Got::End => break,
                        Got::Skip => continue,
                        Got::Line(line) => line,
                    };
                    let message = line.trim().to_string();
                    if message.is_empty() {
                        continue;
                    }
                    while in_flight.load(Ordering::Acquire) >= IN_FLIGHT {
                        std::thread::sleep(Duration::from_millis(10));
                    }
                    in_flight.fetch_add(1, Ordering::AcqRel);
                    let (t, headers, session, out, counter, curl) = (
                        t.clone(),
                        Arc::clone(&headers),
                        Arc::clone(&session),
                        Arc::clone(&out),
                        Arc::clone(&in_flight),
                        Arc::clone(&curl),
                    );
                    let spawned = std::thread::Builder::new()
                        .name("mcp-bridge-request".into())
                        .spawn(move || {
                            let say = |v: &Value| {
                                let mut o = out.lock().unwrap_or_else(|e| e.into_inner());
                                let _ = writeln!(o, "{v}");
                                let _ = o.flush();
                            };
                            carry(&curl, &t, &headers, &session, &message, &say);
                            counter.fetch_sub(1, Ordering::AcqRel);
                        });
                    if spawned.is_err() {
                        in_flight.fetch_sub(1, Ordering::AcqRel);
                    }
                }
                input_done.store(true, Ordering::Release);
            });
    }
    // Until the node says stop, or the agent's tool closed its side and every request is answered.
    while !close.load(Ordering::Acquire)
        && !(input_done.load(Ordering::Acquire) && in_flight.load(Ordering::Acquire) == 0)
    {
        std::thread::sleep(Duration::from_millis(50));
    }
    // The listening curl ends with the bridge (it holds the secret headers); then the session ends, as MCP asks of a client that is done.
    stop_listening(&listening);
    let held = session.lock().unwrap_or_else(|e| e.into_inner()).clone();
    if let Some(held) = held {
        end_session(&curl, &t, &headers, &held);
    }
    notice(
        &mut conn,
        "agora/shared_launch_ended",
        json!({"item": item, "launch_id": launch_id, "code": 0}),
    );
    ExitCode::SUCCESS
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests {
    use super::*;
    use std::net::{Ipv4Addr, Ipv6Addr};

    fn resolves(
        ips: &'static [&'static str],
    ) -> impl Fn(&str, u16) -> std::io::Result<Vec<SocketAddr>> {
        move |_, port| {
            Ok(ips
                .iter()
                .map(|ip| SocketAddr::new(ip.parse().unwrap(), port))
                .collect())
        }
    }

    /// Writes the stand-in `curl` through a shell, never through this process (as `hold`'s test does, #1150): a program another test
    /// thread starts holds a copy of each of this process's descriptors from its fork until it runs its program, and while a copy open
    /// for writing is left, starting the script fails with "Text file busy" (Linux), which the bridge reports as no answer at all.
    #[cfg(unix)]
    fn write_script(path: &std::path::Path, script: &str) {
        use std::io::Write;
        use std::os::unix::fs::PermissionsExt;
        let mut sh = std::process::Command::new("sh")
            .arg("-c")
            .arg("cat > \"$1\"")
            .arg("sh")
            .arg(path)
            .stdin(std::process::Stdio::piped())
            .spawn()
            .unwrap();
        sh.stdin
            .take()
            .unwrap()
            .write_all(script.as_bytes())
            .unwrap();
        assert!(sh.wait().unwrap().success());
        std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o755)).unwrap();
    }

    /// The agent's tool can send a message of any size and any bytes: the bridge reads at most the limit of a line, skips a line it
    /// cannot carry and goes on with the next, instead of ending the agent's tool (F2722). The limit counts the newline.
    #[test]
    fn a_line_the_bridge_cannot_carry_is_skipped_and_the_next_one_is_read() {
        let line = |s: &str| Got::Line(s.to_string());
        let mut cut = vec![b'a'; 7];
        cut.extend_from_slice("é\nnext\n".as_bytes());
        let cases: Vec<(&str, Vec<u8>, Vec<Got>)> = vec![
            (
                "at the limit",
                b"1234567\nnext\n".to_vec(),
                vec![line("1234567\n"), line("next\n")],
            ),
            (
                "one byte over",
                b"12345678\nnext\n".to_vec(),
                vec![Got::Skip, line("next\n")],
            ),
            (
                "a long line",
                b"xxxxxxxxxxxxxxxxxxxx\nnext\n".to_vec(),
                vec![Got::Skip, line("next\n")],
            ),
            (
                "cut in the middle of a character",
                cut,
                vec![Got::Skip, line("next\n")],
            ),
            (
                "not UTF-8",
                b"\xff\xfe\nnext\n".to_vec(),
                vec![Got::Skip, line("next\n")],
            ),
            (
                "no newline at the end",
                b"next".to_vec(),
                vec![line("next")],
            ),
            (
                "a long last line",
                b"next\nxxxxxxxxxxxxxxxxxxxx".to_vec(),
                vec![line("next\n"), Got::Skip],
            ),
        ];
        let mut wrong = Vec::new();
        for (what, bytes, expected) in cases {
            let mut r = BufReader::new(bytes.as_slice());
            let got = std::iter::from_fn(|| match read_line_max(&mut r, 8) {
                Got::End => None,
                other => Some(other),
            })
            .collect::<Vec<_>>();
            if got != expected {
                wrong.push(format!("{what}: {got:?}, not {expected:?}"));
            }
        }
        assert!(wrong.is_empty(), "{wrong:#?}");
    }

    #[test]
    fn only_public_addresses_of_an_https_url_are_destinations() {
        for ip in [
            "127.0.0.1",
            "10.1.2.3",
            "172.16.0.1",
            "192.168.1.1",
            "169.254.169.254",
            "100.64.0.1",
            "0.0.0.0",
            "224.0.0.1",
            "240.0.0.1",
            "198.18.0.1",
            "192.0.2.1",
            "192.0.0.8",
            "::1",
            "::",
            "fc00::1",
            "fd12::1",
            "fe80::1",
            "ff02::1",
            "2001:db8::1",
            "fec0::1",
            "::10.0.0.1",
            "2002:7f00:1::1",
            "2002:a00:1::1",
            "::ffff:127.0.0.1",
            "::ffff:10.0.0.1",
            "64:ff9b::a00:1",
        ] {
            assert!(prohibited(ip.parse().unwrap()), "{ip}");
        }
        for ip in ["93.184.216.34", "1.1.1.1", "2606:4700:4700::1111"] {
            assert!(!prohibited(ip.parse().unwrap()), "{ip}");
        }
        let t = target(
            "https://mcp.example.com/mcp",
            resolves(&["10.0.0.5", "93.184.216.34"]),
        )
        .unwrap();
        assert_eq!(
            (t.host.as_str(), t.port, t.pinned),
            (
                "mcp.example.com",
                443,
                IpAddr::V4(Ipv4Addr::new(93, 184, 216, 34))
            )
        );
        assert_eq!(
            target("https://mcp.example.com/mcp", resolves(&["127.0.0.1"])),
            Err(Refused::Destination)
        );
        assert_eq!(
            target("https://169.254.169.254/latest", resolves(&[])),
            Err(Refused::Destination)
        );
        assert_eq!(
            target("https://x.example/", resolves(&[])),
            Err(Refused::Unresolved)
        );
        for bad in [
            "http://mcp.example.com/",
            "https://user:pw@mcp.example.com/",
            "https:///x",
            "https://a b/",
            "ftp://x",
        ] {
            assert_eq!(
                target(bad, resolves(&["93.184.216.34"])),
                Err(Refused::Url),
                "{bad}"
            );
        }
        let t = target("https://[2606:4700:4700::1111]:8443/mcp", resolves(&[])).unwrap();
        assert_eq!(
            (t.port, t.pinned),
            (
                8443,
                IpAddr::V6("2606:4700:4700::1111".parse::<Ipv6Addr>().unwrap())
            )
        );
        assert!(!curl_args(&t).iter().any(|a| a == "--resolve"));
    }

    #[test]
    fn headers_and_the_message_go_to_curl_on_its_input_and_never_on_its_command_line() {
        let t = target("https://mcp.example.com/mcp", resolves(&["93.184.216.34"])).unwrap();
        let args = curl_args(&t);
        assert_eq!(args[0], "-q", "the person's .curlrc is not read");
        for want in [
            "--noproxy",
            "=https",
            "--max-redirs",
            "--resolve",
            "--config",
        ] {
            assert!(args.iter().any(|a| a == want), "{want}");
        }
        assert!(args.contains(&"mcp.example.com:443:93.184.216.34".to_string()));
        assert!(!args
            .iter()
            .any(|a| a.contains("s3cret") || a.contains("Authorization")));
        let c = config(
            &t,
            &[
                ("Authorization".into(), "Bearer s3cret".into()),
                ("Bad Name".into(), "x".into()),
                ("X-Split".into(), "a\r\nInjected: 1".into()),
            ],
            Some("sess-1"),
            &Ask::Post(
                r#"{"jsonrpc":"2.0","id":1,"method":"tools/list","params":{"q":"a \"b\" \\ c"}}"#,
            ),
        );
        assert!(c.contains("header = \"Authorization: Bearer s3cret\"\n"));
        assert!(c.contains("header = \"Mcp-Session-Id: sess-1\"\n"));
        assert!(!c.contains("Bad Name") && !c.contains("Injected"));
        assert!(c.contains(r#"data-binary = "{\"jsonrpc\":\"2.0\",\"id\":1,\"method\":\"tools/list\",\"params\":{\"q\":\"a \\\"b\\\" \\\\ c\"}}""#), "{c}");
        assert_eq!(config_quote("a\nb\t\"c\\"), "\"a\\nb\\t\\\"c\\\\\"");
    }

    #[test]
    fn an_answer_is_read_past_its_interim_heads_as_json_or_as_an_event_stream() {
        let raw = "HTTP/1.1 100 Continue\r\n\r\nHTTP/2 200 \r\nContent-Type: text/event-stream\r\nMcp-Session-Id: abc\r\n\r\n\
                   event: message\r\ndata: {\"jsonrpc\":\"2.0\",\"id\":1,\r\ndata: \"result\":{}}\r\n\r\n: comment\r\ndata: {\"jsonrpc\":\"2.0\",\"method\":\"n\"}\r\n\r\n";
        let mut r = BufReader::new(raw.as_bytes());
        let (status, headers) = read_head(&mut r).unwrap();
        assert_eq!(status, 200);
        assert!(headers.contains(&("mcp-session-id".into(), "abc".into())));
        let mut got = Vec::new();
        read_events(&mut r, |v| got.push(v));
        assert_eq!(
            got,
            [
                json!({"jsonrpc":"2.0","id":1,"result":{}}),
                json!({"jsonrpc":"2.0","method":"n"})
            ]
        );
        assert_eq!(
            read_head(&mut BufReader::new("not http\r\n".as_bytes())),
            None
        );
        let moved = "HTTP/1.1 302 Found\r\nLocation: https://elsewhere/\r\n\r\n";
        assert_eq!(
            read_head(&mut BufReader::new(moved.as_bytes())).map(|h| h.0),
            Some(302)
        );
        assert_eq!(failed(&json!(7), 302)["error"]["data"]["status"], 302);
    }

    /// ADR-0133: the server's own event stream is a GET with the session and no body; the session's end a DELETE with nothing else.
    #[test]
    fn the_listen_and_end_requests_carry_the_session_and_no_body() {
        let t = target("https://mcp.example.com/mcp", resolves(&["93.184.216.34"])).unwrap();
        let h = [("Authorization".to_string(), "Bearer s3cret".to_string())];
        let get = config(&t, &h, Some("sess-1"), &Ask::Listen);
        assert!(get.contains("request = \"GET\"\n"));
        assert!(get.contains("header = \"Accept: text/event-stream\"\n"));
        assert!(get.contains("header = \"Mcp-Session-Id: sess-1\"\n"));
        assert!(get.contains("Authorization: Bearer s3cret"));
        assert!(!get.contains("data-binary") && !get.contains("Content-Type"));
        let end = config(&t, &h, Some("sess-1"), &Ask::End);
        assert!(end.contains("request = \"DELETE\"\n"));
        assert!(
            end.contains("Mcp-Session-Id: sess-1")
                && !end.contains("data-binary")
                && !end.contains("Accept")
        );
    }

    /// ADR-0133: a server that offers no stream of its own (405) is never asked again; one that does has each of its messages carried
    /// out; the session's end goes as a DELETE.
    #[cfg(unix)]
    #[test]
    fn the_servers_own_stream_is_carried_or_left_and_the_session_ends_with_a_delete() {
        let dir = std::env::temp_dir().join(format!("agora-bridge-listen-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let fake = dir.join("curl");
        let input = dir.join("input");
        let t = target("https://mcp.example.com/mcp", resolves(&["93.184.216.34"])).unwrap();
        let write = |answer: &str| {
            write_script(
                &fake,
                &format!(
                    "#!/bin/sh\ncat > '{}'\nprintf '{answer}'\n",
                    input.display()
                ),
            );
        };
        let got = Mutex::new(Vec::new());
        let say = |v: &Value| got.lock().unwrap().push(v.clone());
        write("HTTP/1.1 405 Method Not Allowed\\r\\n\\r\\n");
        assert_eq!(
            listen_once(&fake, &t, &[], "s-1", &say, &Mutex::new(None)),
            Listened::NoStream
        );
        assert!(std::fs::read_to_string(&input)
            .unwrap()
            .contains("request = \"GET\""));
        write("HTTP/1.1 200 OK\\r\\nContent-Type: text/event-stream\\r\\n\\r\\ndata: {\"jsonrpc\":\"2.0\",\"method\":\"notifications/tools/list_changed\"}\\r\\n\\r\\n");
        assert_eq!(
            listen_once(&fake, &t, &[], "s-1", &say, &Mutex::new(None)),
            Listened::Ended
        );
        assert_eq!(
            got.lock().unwrap().clone(),
            [json!({"jsonrpc":"2.0","method":"notifications/tools/list_changed"})]
        );
        write("HTTP/1.1 200 OK\\r\\nContent-Type: application/json\\r\\n\\r\\n{}");
        assert_eq!(
            listen_once(&fake, &t, &[], "s-1", &say, &Mutex::new(None)),
            Listened::NoStream,
            "not a stream: none offered"
        );
        // A stream that never ends: the bridge's end stops its curl at once. The fake starts late (`sleep 0.5`), as on a loaded machine.
        write_script(
            &fake,
            &format!("#!/bin/sh\ncat > '{}'\nsleep 0.5\necho $$ > '{}'\nprintf 'HTTP/1.1 200 OK\\r\\nContent-Type: text/event-stream\\r\\n\\r\\n'\nexec sleep 30\n", input.display(), dir.join("pid").display()),
        );
        let current = Arc::new(Mutex::new(None));
        let listener = {
            let (fake, t, current) = (fake.clone(), t.clone(), Arc::clone(&current));
            std::thread::spawn(move || {
                listen_once(&fake, &t, &[], "s-1", &|_: &Value| {}, &current)
            })
        };
        let started = std::time::Instant::now();
        while current.lock().unwrap().is_none() {
            assert!(
                started.elapsed() < Duration::from_secs(10),
                "the listener never started"
            );
            std::thread::sleep(Duration::from_millis(10));
        }
        // The fake curl runs once it wrote its pid (a fixed pause let a loaded machine stop it before that: load-flake pass).
        let pid = loop {
            let pid = std::fs::read_to_string(dir.join("pid")).unwrap_or_default();
            if pid.ends_with('\n') {
                break pid;
            }
            assert!(
                started.elapsed() < Duration::from_secs(10),
                "the fake curl never ran"
            );
            std::thread::sleep(Duration::from_millis(10));
        };
        let stopping = std::time::Instant::now();
        stop_listening(&current);
        assert_eq!(listener.join().unwrap(), Listened::Ended);
        assert!(
            stopping.elapsed() < Duration::from_secs(10),
            "the quiet stream was stopped at once"
        );
        assert!(
            !std::path::Path::new(&format!("/proc/{}", pid.trim())).exists()
                || cfg!(not(target_os = "linux")),
            "curl is gone"
        );
        write("HTTP/1.1 204 No Content\\r\\n\\r\\n");
        end_session(&fake, &t, &[], "s-1");
        let sent = std::fs::read_to_string(&input).unwrap();
        assert!(
            sent.contains("request = \"DELETE\"") && sent.contains("Mcp-Session-Id: s-1"),
            "{sent}"
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// The whole of one request through a stand-in for `curl` (Unix: a shell script) that records what it was given and answers.
    #[cfg(unix)]
    #[test]
    fn one_request_goes_through_curl_with_its_headers_on_input_and_the_answer_comes_back() {
        let dir = std::env::temp_dir().join(format!("agora-bridge-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let fake = dir.join("curl");
        let (args_file, input_file, env_file) =
            (dir.join("args"), dir.join("input"), dir.join("env"));
        write_script(
            &fake,
            &format!(
                "#!/bin/sh\nset > '{}'\nprintf '%s\\n' \"$@\" > '{}'\ncat > '{}'\nprintf 'HTTP/1.1 200 OK\\r\\nContent-Type: application/json\\r\\nMcp-Session-Id: s-9\\r\\n\\r\\n{{\"jsonrpc\":\"2.0\",\"id\":1,\"result\":{{\"tools\":[]}}}}'\n",
                env_file.display(),
                args_file.display(),
                input_file.display()
            ),
        );
        let t = target("https://mcp.example.com/mcp", resolves(&["93.184.216.34"])).unwrap();
        let session = Mutex::new(None);
        let got = Mutex::new(Vec::new());
        carry(
            &fake,
            &t,
            &[("Authorization".into(), "Bearer s3cret".into())],
            &session,
            r#"{"jsonrpc":"2.0","id":1,"method":"tools/list"}"#,
            &|v: &Value| got.lock().unwrap().push(v.clone()),
        );
        assert_eq!(
            got.into_inner().unwrap(),
            [json!({"jsonrpc":"2.0","id":1,"result":{"tools":[]}})]
        );
        assert_eq!(session.into_inner().unwrap().as_deref(), Some("s-9"));
        let args = std::fs::read_to_string(&args_file).unwrap();
        assert!(!args.contains("s3cret"), "{args}");
        // None of this process's environment reached curl (the test's own HOME, CARGO and RUST variables included).
        let env = std::fs::read_to_string(&env_file).unwrap();
        assert!(!env.contains("CARGO") && !env.contains("HOME=/"), "{env}");
        assert!(std::fs::read_to_string(&input_file)
            .unwrap()
            .contains("Authorization: Bearer s3cret"));
        // A refusal by the server comes back as the request's error, naming no header.
        write_script(
            &fake,
            "#!/bin/sh\ncat > /dev/null\nprintf 'HTTP/1.1 401 Unauthorized\\r\\n\\r\\n'\n",
        );
        let got = Mutex::new(Vec::new());
        carry(
            &fake,
            &t,
            &[],
            &Mutex::new(None),
            r#"{"jsonrpc":"2.0","id":2,"method":"x"}"#,
            &|v: &Value| got.lock().unwrap().push(v.clone()),
        );
        let got = got.into_inner().unwrap();
        assert_eq!(
            (
                got[0]["id"].clone(),
                got[0]["error"]["data"]["status"].clone()
            ),
            (json!(2), json!(401))
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn f393_host_port_rejects_trailing_garbage_after_ipv6() {
        assert_eq!(
            host_port("https://[2001:db8::1]/path"),
            Some(("2001:db8::1".into(), 443))
        );
        assert_eq!(
            host_port("https://[2001:db8::1]:8443/path"),
            Some(("2001:db8::1".into(), 8443))
        );
        assert_eq!(host_port("https://[2001:db8::1]evil/path"), None);
    }

    #[test]
    fn f420_host_port_rejects_plus_in_port() {
        assert_eq!(host_port("https://example.com:+443/"), None);
        assert_eq!(
            host_port("https://example.com:443/"),
            Some(("example.com".into(), 443))
        );
    }

    #[test]
    fn f501_host_port_validates_ipv6_brackets() {
        assert_eq!(host_port("https://[example.com]/"), None);
        assert_eq!(host_port("https://[127.0.0.1]/"), None);
        assert_eq!(host_port("https://2001:db8::1/"), None);
        assert_eq!(host_port("https://[::1]:8443/"), Some(("::1".into(), 8443)));
    }
}
