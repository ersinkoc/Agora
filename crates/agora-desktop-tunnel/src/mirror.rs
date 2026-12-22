//! A loopback mirror of one open preview (ADR-0194). Inside the desktop app a page cannot reach the hub's preview ports itself (the
//! webview trusts the system's certificate store, not the hub's CA), so the shell opens a mirror: `http://127.0.0.1:<port>` on this
//! machine, carried over the same pinned TLS as the tunnel to the preview's port on the hub.
//!
//! Unlike the tunnel, the mirror reads each request's head, for one reason: **it holds the preview's entry credential**. The webview's
//! cookie jar is shared by every loopback port (cookies ignore ports), so a credential kept there would travel to any other loopback
//! server a previewed page makes the webview call. The mirror makes the entry request itself (with the one-use ticket the hub gave
//! the window), keeps the forward's token in memory, and puts it on every request it carries, after removing every `agora_preview_*`
//! cookie the webview sent. The hub answers every final response with `Connection: close`, so a connection carries one request, and it
//! sets the entry cookie only on the entry request: the answers pass unread. The previewed app's own cookies (renamed by the hub into
//! the forward's partition) stay in the webview's jar and pass through unchanged.
//!
//! A mirror answers only requests addressed to itself (`Host`, and an `Origin` when there is one, name its own address: the tunnel's
//! DNS-rebinding check) and, since it adds a credential, refuses a request a page on another loopback port made (`Sec-Fetch-Site`
//! other than none and same-origin, except a navigation into a frame or a document).

use std::net::SocketAddr;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use tokio::io::{copy_bidirectional, AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpListener;
use tokio::task::JoinSet;
use tokio_rustls::TlsConnector;

use super::{
    addressed_to_tunnel, connector, dial, fetch_site, read_head, server_name, TunnelError,
    FORBIDDEN, MAX_HEAD, MISDIRECTED,
};

/// Connections one mirror carries at once, including those still reading a head or connecting to the hub.
pub const MIRROR_CONNECTIONS: usize = 64;
/// Mirrors the shell keeps open at once (it counts them; the crate only names the limit).
pub const MAX_MIRRORS: usize = 16;
/// How long a mirror lives at most; the window opens it again with a new ticket.
pub const MIRROR_LIFETIME: Duration = Duration::from_secs(8 * 3600);
/// A preview's port is one of the 64 after the hub's own.
const POOL_SPAN: u16 = 64;

/// The cookie name's prefix the hub gives a forward's token (`agora_preview_<port>`), which no mirror lets the webview carry.
const CREDENTIAL_PREFIX: &str = "agora_preview_";
/// The path the hub's preview port trades a ticket for the token on.
const ENTER_PATH: &str = "/.agora-preview/enter";

#[derive(Debug, PartialEq, Eq)]
pub enum MirrorError {
    /// The preview's port is not one of the 64 after the hub's own, or the hub's address is not a `host:port`.
    Port,
    /// The ticket is not 64 hexadecimal characters.
    Ticket,
    /// The loopback port could not be bound.
    Listen,
    /// The hub did not trade the ticket for a token: unreachable, not the pinned CA's, or the ticket was used, late or refused.
    Entry,
    /// The pinned CA is not usable.
    Ca,
}

/// A running mirror. Dropping it stops the listener and cancels its connections.
pub struct Mirror {
    /// The loopback address the webview loads (`http://127.0.0.1:<port>/`).
    pub local: SocketAddr,
    token: Arc<Mutex<String>>,
    target: String,
    tls: TlsConnector,
    name: rustls::pki_types::ServerName<'static>,
    preview_port: u16,
    task: tokio::task::JoinHandle<()>,
    record: Option<std::path::PathBuf>,
}

impl Drop for Mirror {
    fn drop(&mut self) {
        self.task.abort();
        if let Some(f) = self.record.take() {
            let _ = std::fs::remove_file(f);
        }
    }
}

impl Mirror {
    /// ADR-0088, as for the tunnel: this mirror's port is named for the node (`<dir>/<port>`) so it never forwards a preview to it.
    pub fn record_in(&mut self, dir: &std::path::Path) {
        let file = dir.join(self.local.port().to_string());
        if std::fs::create_dir_all(dir).is_ok() && agora_platform::write_private(&file, b"").is_ok()
        {
            self.record = Some(file);
        }
    }

    /// The hub's preview port this mirror carries to.
    pub fn preview_port(&self) -> u16 {
        self.preview_port
    }

    /// Trades a new ticket for a new token (the old one ended with its forward's time or its session), keeping the same mirror.
    pub async fn renew(&self, ticket: &str) -> Result<(), MirrorError> {
        let token = enter(
            &self.tls,
            &self.name,
            &self.target,
            self.preview_port,
            ticket,
        )
        .await?;
        if let Ok(mut t) = self.token.lock() {
            *t = token;
        }
        Ok(())
    }
}

/// Opens a mirror on a loopback port for the hub's preview port `preview_port` (the hub is at `hub`, `host:port`; the preview's port
/// must be one of the 64 after the hub's own), trusting only `ca_pem`, entering it with `ticket`. Must be called inside a Tokio runtime.
pub async fn mirror(
    hub: &str,
    ca_pem: &str,
    preview_port: u16,
    ticket: &str,
) -> Result<Mirror, MirrorError> {
    server_name(hub).map_err(|_| MirrorError::Port)?;
    let (host, hub_port) = hub.rsplit_once(':').ok_or(MirrorError::Port)?;
    let hub_port: u16 = hub_port.parse().map_err(|_| MirrorError::Port)?;
    if preview_port <= hub_port
        || u32::from(preview_port) > u32::from(hub_port) + u32::from(POOL_SPAN)
    {
        return Err(MirrorError::Port);
    }
    mirror_to(
        &format!("{host}:{preview_port}"),
        ca_pem,
        preview_port,
        ticket,
        MIRROR_CONNECTIONS,
        MIRROR_LIFETIME,
    )
    .await
}

/// [`mirror`] to the address `target` (`host:preview port`) as it is, with the limits given.
async fn mirror_to(
    target: &str,
    ca_pem: &str,
    preview_port: u16,
    ticket: &str,
    connection_limit: usize,
    lifetime: Duration,
) -> Result<Mirror, MirrorError> {
    let name = server_name(target).map_err(|_| MirrorError::Port)?;
    let tls = connector(ca_pem).map_err(|e| match e {
        TunnelError::BadCa => MirrorError::Ca,
        _ => MirrorError::Entry,
    })?;
    let first = enter(&tls, &name, target, preview_port, ticket).await?;
    let token = Arc::new(Mutex::new(first));
    let listener = agora_platform::bind_loopback_exclusive(0)
        .and_then(|l| {
            l.set_nonblocking(true)?;
            TcpListener::from_std(l)
        })
        .map_err(|_| MirrorError::Listen)?;
    let local = listener.local_addr().map_err(|_| MirrorError::Listen)?;
    // t-11697: the preview's own origin, the one a browser tab on the hub's preview port sends.
    let t_origin = format!("https://{target}");
    let (t_target, t_name, t_tls, t_token) = (
        target.to_string(),
        name.clone(),
        tls.clone(),
        Arc::clone(&token),
    );
    let task = tokio::spawn(async move {
        let serve = async {
            let mut connections = JoinSet::new();
            loop {
                while connections.try_join_next().is_some() {}
                if connections.len() == connection_limit {
                    let _ = connections.join_next().await;
                }
                let mut inbound = match listener.accept().await {
                    Ok((s, _)) => s,
                    Err(_) => {
                        tokio::time::sleep(Duration::from_millis(100)).await;
                        continue;
                    }
                };
                let origin = t_origin.clone();
                let (target, name, tls, token) = (
                    t_target.clone(),
                    t_name.clone(),
                    t_tls.clone(),
                    Arc::clone(&t_token),
                );
                connections.spawn(async move {
                    let Ok(Some((first, head_len))) =
                        tokio::time::timeout(Duration::from_secs(10), read_head(&mut inbound))
                            .await
                    else {
                        return;
                    };
                    let head = &first[..head_len];
                    if !addressed_to_tunnel(head, local.port()) {
                        let _ = inbound.write_all(MISDIRECTED).await;
                        let _ = inbound.shutdown().await;
                        return;
                    }
                    if !fetch_site(head, true, false) {
                        let _ = inbound.write_all(FORBIDDEN).await;
                        let _ = inbound.shutdown().await;
                        return;
                    }
                    let current = token.lock().map(|t| t.clone()).unwrap_or_default();
                    let Some(rewritten) = with_credential(head, preview_port, &current, &origin)
                    else {
                        let _ = inbound.write_all(MISDIRECTED).await;
                        let _ = inbound.shutdown().await;
                        return;
                    };
                    let Ok(Ok(tcp)) =
                        tokio::time::timeout(Duration::from_secs(10), dial(&target)).await
                    else {
                        return;
                    };
                    let Ok(Ok(mut outbound)) =
                        tokio::time::timeout(Duration::from_secs(10), tls.connect(name, tcp)).await
                    else {
                        return;
                    };
                    // The head with the credential, then whatever came after it unchanged; from then on bytes are copied unread.
                    if outbound.write_all(&rewritten).await.is_err()
                        || outbound.write_all(&first[head_len..]).await.is_err()
                    {
                        return;
                    }
                    let _ = copy_bidirectional(&mut inbound, &mut outbound).await;
                });
            }
        };
        let _ = tokio::time::timeout(lifetime, serve).await;
    });
    Ok(Mirror {
        local,
        token,
        target: target.to_string(),
        tls,
        name,
        preview_port,
        task,
        record: None,
    })
}

/// The entry request: trades `ticket` for the forward's token on the hub's preview port, over the pinned TLS. The token is in the
/// `Set-Cookie` of the `302` the hub answers, named `agora_preview_<port>`; nothing else of the answer is used.
async fn enter(
    tls: &TlsConnector,
    name: &rustls::pki_types::ServerName<'static>,
    target: &str,
    preview_port: u16,
    ticket: &str,
) -> Result<String, MirrorError> {
    if ticket.len() != 64 || !ticket.bytes().all(|b| b.is_ascii_hexdigit()) {
        return Err(MirrorError::Ticket);
    }
    let work = async {
        let tcp = dial(target).await.ok()?;
        let mut s = tls.connect(name.clone(), tcp).await.ok()?;
        let request = format!(
            "GET {ENTER_PATH}?t={ticket} HTTP/1.1\r\nHost: {target}\r\nConnection: close\r\n\r\n"
        );
        s.write_all(request.as_bytes()).await.ok()?;
        let mut buf = Vec::with_capacity(512);
        let mut chunk = [0u8; 1024];
        loop {
            if let Some(end) = buf.windows(4).position(|w| w == b"\r\n\r\n") {
                if end + 4 > MAX_HEAD {
                    return None;
                }
                buf.truncate(end);
                break;
            }
            if buf.len() >= MAX_HEAD {
                return None;
            }
            let n = s.read(&mut chunk).await.ok()?;
            if n == 0 {
                return None;
            }
            buf.extend_from_slice(&chunk[..n]);
        }
        token_in(&String::from_utf8(buf).ok()?, preview_port)
    };
    tokio::time::timeout(Duration::from_secs(10), work)
        .await
        .ok()
        .flatten()
        .ok_or(MirrorError::Entry)
}

/// The token a `302` carries for `port`: `Set-Cookie: agora_preview_<port>=<64 hex>; …`; `None` for any other answer.
fn token_in(head: &str, port: u16) -> Option<String> {
    let mut lines = head.split("\r\n");
    if !lines.next()?.starts_with("HTTP/1.1 302 ") {
        return None;
    }
    let want = format!("{CREDENTIAL_PREFIX}{port}=");
    lines.find_map(|l| {
        let (name, value) = l.split_once(':')?;
        if !name.eq_ignore_ascii_case("set-cookie") {
            return None;
        }
        let token = value
            .trim()
            .strip_prefix(want.as_str())?
            .split(';')
            .next()?;
        (token.len() == 64 && token.bytes().all(|b| b.is_ascii_hexdigit()))
            .then(|| token.to_string())
    })
}

/// A request head with this mirror's credential: every `Cookie` field is replaced by one that carries the other cookies as they were,
/// without any `agora_preview_*` (the webview never holds the credential, and nothing it sends may stand in for it), and
/// `agora_preview_<port>=<token>` first. `None` for a head that is not plain (a folded line, a bare CR or LF, not UTF-8).
///
/// t-11697: an `Origin` field becomes `origin`, the preview's own (`https://<hub>:<preview port>`). It can only be this mirror's
/// (`addressed_to_tunnel` refused any other), so the app gets what a browser tab on the preview's port sends, and the hub's gate,
/// which judges a request without `Sec-Fetch-Site` by its `Origin` (a WebView2 WebSocket handshake carries none), lets it through.
fn with_credential(head: &[u8], port: u16, token: &str, origin: &str) -> Option<Vec<u8>> {
    let text = std::str::from_utf8(head).ok()?;
    let body = text.strip_suffix("\r\n\r\n")?;
    if body.split("\r\n").any(|l| l.contains(['\r', '\n'])) {
        return None;
    }
    let mut lines = body.split("\r\n");
    let request_line = lines.next()?;
    let mut kept = Vec::new();
    let mut other: Vec<std::borrow::Cow<'_, str>> = Vec::new();
    for l in lines {
        if l.starts_with([' ', '\t']) {
            return None;
        }
        // t-11697: a field name never holds a space or a tab (RFC 9112 5.1). One that does (`Origin : x`) is no field
        // `addressed_to_tunnel` read, so it must not travel on as one the hub or the app might.
        if l.split_once(':')
            .is_some_and(|(name, _)| name.is_empty() || name.contains([' ', '\t']))
        {
            return None;
        }
        match l.split_once(':') {
            Some((name, value)) if name.eq_ignore_ascii_case("cookie") => {
                for pair in value.split(';') {
                    let pair = pair.trim();
                    let cookie = pair.split_once('=').map_or(pair, |(n, _)| n);
                    if !pair.is_empty() && !cookie.trim().starts_with(CREDENTIAL_PREFIX) {
                        kept.push(pair.to_string());
                    }
                }
            }
            Some((name, _)) if name.eq_ignore_ascii_case("origin") => {
                other.push(format!("Origin: {origin}").into());
            }
            _ => other.push(l.into()),
        }
    }
    let mut cookie = format!("{CREDENTIAL_PREFIX}{port}={token}");
    for k in kept {
        cookie.push_str("; ");
        cookie.push_str(&k);
    }
    let mut out = String::with_capacity(head.len() + cookie.len() + 16);
    out.push_str(request_line);
    out.push_str("\r\n");
    for l in other {
        out.push_str(&l);
        out.push_str("\r\n");
    }
    out.push_str("Cookie: ");
    out.push_str(&cookie);
    out.push_str("\r\n\r\n");
    Some(out.into_bytes())
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests {
    use super::*;

    const TOKEN: &str = "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef";
    const ORIGIN: &str = "https://hub.example:7451";

    fn rewritten(head: &str) -> String {
        String::from_utf8(with_credential(head.as_bytes(), 7451, TOKEN, ORIGIN).unwrap()).unwrap()
    }

    #[test]
    fn the_credential_replaces_whatever_the_webview_sent_of_it_and_the_rest_stays() {
        let got = rewritten(
            "GET /a HTTP/1.1\r\nHost: 127.0.0.1:9\r\nCookie: p7451-f3a_s=1; agora_preview_7451=stolen\r\ncookie: agora_preview_7452=x; plain=2\r\nAccept: */*\r\n\r\n",
        );
        assert_eq!(
            got,
            format!("GET /a HTTP/1.1\r\nHost: 127.0.0.1:9\r\nAccept: */*\r\nCookie: agora_preview_7451={TOKEN}; p7451-f3a_s=1; plain=2\r\n\r\n")
        );
        // None sent: the credential alone.
        assert!(rewritten("GET / HTTP/1.1\r\nHost: h\r\n\r\n")
            .ends_with(&format!("Cookie: agora_preview_7451={TOKEN}\r\n\r\n")));
        // An upgrade's fields are untouched.
        assert!(rewritten("GET /ws HTTP/1.1\r\nHost: h\r\nConnection: Upgrade\r\nUpgrade: websocket\r\nSec-WebSocket-Key: k\r\n\r\n")
            .contains("Connection: Upgrade\r\nUpgrade: websocket\r\nSec-WebSocket-Key: k\r\n"));
    }

    /// t-11697: the mirror's own `Origin` (the only one that reaches here) goes on as the preview's own; nothing else of the head moves.
    #[test]
    fn the_origin_becomes_the_previews_own() {
        let got = rewritten("GET /_next/hmr HTTP/1.1\r\nHost: 127.0.0.1:9\r\nConnection: Upgrade\r\nUpgrade: websocket\r\nOrigin: http://127.0.0.1:9\r\nSec-WebSocket-Key: k\r\n\r\n");
        assert_eq!(
            got,
            format!("GET /_next/hmr HTTP/1.1\r\nHost: 127.0.0.1:9\r\nConnection: Upgrade\r\nUpgrade: websocket\r\nOrigin: {ORIGIN}\r\nSec-WebSocket-Key: k\r\nCookie: agora_preview_7451={TOKEN}\r\n\r\n")
        );
        // Without one, none is added (a navigation, a same-origin GET).
        assert!(!rewritten("GET / HTTP/1.1\r\nHost: h\r\n\r\n").contains("Origin"));
    }

    #[test]
    fn a_head_that_is_not_plain_gets_no_credential() {
        for bad in [
            "GET / HTTP/1.1\r\nHost: h\r\n folded\r\n\r\n",
            "GET / HTTP/1.1\r\nHost: h\rX: y\r\n\r\n",
            "GET / HTTP/1.1\nHost: h\n\n",
        ] {
            assert!(
                with_credential(bad.as_bytes(), 7451, TOKEN, ORIGIN).is_none(),
                "{bad:?}"
            );
        }
        assert!(
            with_credential(b"GET / HTTP/1.1\r\nX: \xff\r\n\r\n", 7451, TOKEN, ORIGIN).is_none()
        );
        // t-11697: a field name with a space or a tab, or none at all, is not passed on.
        for bad in [
            "GET / HTTP/1.1\r\nOrigin : http://evil.example\r\n\r\n",
            "GET / HTTP/1.1\r\nOrigin\t: http://evil.example\r\n\r\n",
            "GET / HTTP/1.1\r\n: x\r\n\r\n",
        ] {
            assert!(
                with_credential(bad.as_bytes(), 7451, TOKEN, ORIGIN).is_none(),
                "{bad:?}"
            );
        }
    }

    #[test]
    fn only_a_302_with_the_ports_own_token_gives_one() {
        let ok = format!("HTTP/1.1 302 Found\r\nLocation: /\r\nSet-Cookie: agora_preview_7451={TOKEN}; HttpOnly; Secure; SameSite=Strict; Path=/\r\nContent-Length: 0");
        assert_eq!(token_in(&ok, 7451).as_deref(), Some(TOKEN));
        assert_eq!(token_in(&ok, 7452), None, "another port's cookie");
        assert_eq!(token_in(&ok.replace("302 Found", "200 OK"), 7451), None);
        assert_eq!(token_in(&ok.replace(TOKEN, "short"), 7451), None);
        assert_eq!(
            token_in(
                &ok.replace("agora_preview_", "p7451-x_agora_preview_"),
                7451
            ),
            None
        );
    }

    use agora_hub::ca::Ca;
    use tokio::net::TcpStream;

    /// A TLS server for `localhost` that records every request head it gets and answers: the entry path with the `302` and a token;
    /// anything else with `ok`. Returns its address and the heads it saw.
    async fn preview_port(ca: &Ca, port_name: u16) -> (SocketAddr, Arc<Mutex<Vec<String>>>) {
        let (cert, key) = ca.issue_server(&["localhost".to_string()]).unwrap();
        let acceptor = agora_hub::tls::acceptor_with(&cert, &key, ca.cert_pem(), true).unwrap();
        let l = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = l.local_addr().unwrap();
        let seen = Arc::new(Mutex::new(Vec::new()));
        let record = Arc::clone(&seen);
        tokio::spawn(async move {
            loop {
                let (s, _) = l.accept().await.unwrap();
                let (a, record) = (acceptor.clone(), Arc::clone(&record));
                tokio::spawn(async move {
                    let Ok(mut s) = a.accept(s).await else { return };
                    let mut buf = vec![0u8; 8192];
                    let mut n = s.read(&mut buf).await.unwrap_or(0);
                    // The rest of what the webview sent can come in a write of its own, a moment later.
                    let rest = Duration::from_millis(100);
                    while let Ok(Ok(more @ 1..)) =
                        tokio::time::timeout(rest, s.read(&mut buf[n..])).await
                    {
                        n += more;
                    }
                    let got = String::from_utf8_lossy(&buf[..n]).to_string();
                    let answer = if got.starts_with(&format!("GET {ENTER_PATH}?t=")) {
                        if got.contains(&"a".repeat(64)) {
                            format!("HTTP/1.1 302 Found\r\nLocation: /\r\nSet-Cookie: agora_preview_{port_name}={TOKEN}; HttpOnly; Secure; SameSite=Strict; Path=/\r\nContent-Length: 0\r\nConnection: close\r\n\r\n")
                        } else {
                            "HTTP/1.1 401 Unauthorized\r\nContent-Length: 0\r\nConnection: close\r\n\r\n".to_string()
                        }
                    } else {
                        "HTTP/1.1 200 OK\r\nContent-Length: 2\r\nConnection: close\r\n\r\nok"
                            .to_string()
                    };
                    record.lock().unwrap().push(got);
                    let _ = s.write_all(answer.as_bytes()).await;
                    let _ = s.shutdown().await;
                });
            }
        });
        (addr, seen)
    }

    async fn through(local: SocketAddr, request: &str) -> String {
        let mut c = TcpStream::connect(local).await.unwrap();
        c.write_all(request.as_bytes()).await.unwrap();
        let mut out = String::new();
        let _ = tokio::time::timeout(Duration::from_secs(5), c.read_to_string(&mut out)).await;
        out
    }

    #[tokio::test]
    async fn a_mirror_enters_with_the_ticket_and_puts_the_token_on_every_request() {
        let ca = Ca::generate("hub CA").unwrap();
        let (addr, seen) = preview_port(&ca, 7451).await;
        let target = format!("localhost:{}", addr.port());
        let ticket = "a".repeat(64);
        let m = mirror_to(
            &target,
            ca.cert_pem(),
            7451,
            &ticket,
            MIRROR_CONNECTIONS,
            MIRROR_LIFETIME,
        )
        .await
        .unwrap();
        assert!(m.local.ip().is_loopback());
        assert!(seen.lock().unwrap()[0]
            .starts_with(&format!("GET {ENTER_PATH}?t={ticket} HTTP/1.1\r\n")));
        let host = m.local.to_string();
        // The webview's request, with a credential of its own that must not stand in for ours, and an app cookie that stays.
        let answer = through(
            m.local,
            &format!("GET /app.js HTTP/1.1\r\nHost: {host}\r\nSec-Fetch-Site: same-origin\r\nCookie: agora_preview_7451=stolen; p7451-f3a_s=1\r\n\r\n"),
        )
        .await;
        assert!(answer.ends_with("ok"), "{answer}");
        let got = seen.lock().unwrap().last().unwrap().clone();
        assert!(
            got.contains(&format!(
                "Cookie: agora_preview_7451={TOKEN}; p7451-f3a_s=1\r\n"
            )),
            "{got}"
        );
        assert!(!got.contains("stolen"));
        // t-11697: a WebSocket handshake as WebView2 sends it (no Sec-Fetch-Site, the page's own Origin) reaches the preview's port with
        // the preview's own origin, which the hub's gate takes for this port.
        let ws = through(
            m.local,
            &format!("GET /_next/hmr HTTP/1.1\r\nHost: {host}\r\nConnection: Upgrade\r\nUpgrade: websocket\r\nSec-WebSocket-Version: 13\r\nSec-WebSocket-Key: dGhlIHNhbXBsZSBub25jZQ==\r\nOrigin: http://{host}\r\n\r\n"),
        )
        .await;
        assert!(ws.ends_with("ok"), "{ws}");
        let got = seen.lock().unwrap().last().unwrap().clone();
        assert!(
            got.contains(&format!("\r\nOrigin: https://{target}\r\n")),
            "{got}"
        );
        assert!(!got.contains("Origin: http://"), "{got}");
        // The webview's request from another origin's page, a rebinding name, another mirror's origin: refused, the hub never asked.
        let before = seen.lock().unwrap().len();
        for request in [
            format!(
                "GET / HTTP/1.1\r\nHost: rebind.example:{}\r\n\r\n",
                m.local.port()
            ),
            format!("GET / HTTP/1.1\r\nHost: {host}\r\nOrigin: http://127.0.0.1:1\r\n\r\n"),
            // t-11697: only an exact own Origin is ever rewritten. Two of them, one with a path, or a name with a trailing dot never are.
            format!("GET /ws HTTP/1.1\r\nHost: {host}\r\nOrigin: http://{host}\r\nOrigin: http://{host}\r\n\r\n"),
            format!("GET /ws HTTP/1.1\r\nHost: {host}\r\nOrigin: http://{host}/x\r\n\r\n"),
            // An own Origin and a second one in other capitals: never two Origin fields on the way out.
            format!("GET /ws HTTP/1.1\r\nHost: {host}\r\nOrigin: http://{host}\r\nORIGIN: http://evil.example\r\n\r\n"),
            // A name with a space before the colon, and a folded line: neither is read as Origin, and neither goes on.
            format!("GET /ws HTTP/1.1\r\nHost: {host}\r\nOrigin : http://evil.example\r\n\r\n"),
            format!("GET /ws HTTP/1.1\r\nHost: {host}\r\nX-A: 1\r\n Origin: http://evil.example\r\n\r\n"),
            format!(
                "GET /ws HTTP/1.1\r\nHost: {host}\r\nOrigin: http://localhost.:{}\r\n\r\n",
                m.local.port()
            ),
        ] {
            assert!(
                through(m.local, &request).await.starts_with("HTTP/1.1 421"),
                "{request}"
            );
        }
        for site in ["cross-site", "same-site", "bogus"] {
            let r = through(m.local, &format!("POST /x HTTP/1.1\r\nHost: {host}\r\nSec-Fetch-Site: {site}\r\nSec-Fetch-Mode: cors\r\nContent-Length: 0\r\n\r\n")).await;
            assert!(r.starts_with("HTTP/1.1 403"), "{site}: {r}");
        }
        // The window's own frame navigation (same-site, from the app's page) goes through.
        let nav = through(m.local, &format!("GET / HTTP/1.1\r\nHost: {host}\r\nSec-Fetch-Site: same-site\r\nSec-Fetch-Mode: navigate\r\nSec-Fetch-Dest: iframe\r\n\r\n")).await;
        assert!(nav.ends_with("ok"), "{nav}");
        assert_eq!(
            seen.lock().unwrap().len(),
            before + 1,
            "only the navigation reached the hub"
        );
    }

    /// The hub promises one request per connection (`Connection: close`), so a second one a client pipelines is not given the credential:
    /// it goes on unchanged and fails closed there.
    #[tokio::test]
    async fn a_second_request_on_a_connection_is_never_given_the_credential() {
        let ca = Ca::generate("hub CA").unwrap();
        let (addr, seen) = preview_port(&ca, 7451).await;
        let target = format!("localhost:{}", addr.port());
        let m = mirror_to(
            &target,
            ca.cert_pem(),
            7451,
            &"a".repeat(64),
            4,
            MIRROR_LIFETIME,
        )
        .await
        .unwrap();
        let host = m.local.to_string();
        let two = format!("GET /a HTTP/1.1\r\nHost: {host}\r\n\r\nGET /b HTTP/1.1\r\nHost: {host}\r\nCookie: plain=1\r\n\r\n");
        let _ = through(m.local, &two).await;
        let got = seen.lock().unwrap().last().unwrap().clone();
        assert!(got.contains("GET /b HTTP/1.1"), "{got}");
        assert_eq!(
            got.matches("agora_preview_7451=").count(),
            1,
            "only the first request carries it: {got}"
        );
    }

    #[tokio::test]
    async fn a_ticket_the_hub_refuses_or_one_that_is_not_hex_opens_no_mirror() {
        let ca = Ca::generate("hub CA").unwrap();
        let (addr, seen) = preview_port(&ca, 7451).await;
        let target = format!("localhost:{}", addr.port());
        let open = |ticket: String| {
            let (target, pem) = (target.clone(), ca.cert_pem().to_string());
            async move {
                mirror_to(&target, &pem, 7451, &ticket, 4, MIRROR_LIFETIME)
                    .await
                    .err()
            }
        };
        assert_eq!(open("b".repeat(64)).await, Some(MirrorError::Entry));
        assert_eq!(open("a".repeat(63)).await, Some(MirrorError::Ticket));
        assert_eq!(
            open(format!("{}\r\nX: y", "a".repeat(40))).await,
            Some(MirrorError::Ticket)
        );
        assert_eq!(
            seen.lock().unwrap().len(),
            1,
            "only the well-formed ticket was sent"
        );
    }

    #[tokio::test]
    async fn only_a_port_in_the_hubs_pool_can_be_mirrored() {
        let ca = Ca::generate("hub CA").unwrap();
        for (hub, port) in [
            ("localhost:7443", 7443),
            ("localhost:7443", 0),
            ("localhost:7443", 7443 + 65),
            ("localhost:7443", 80),
            ("nonsense", 7444),
        ] {
            assert_eq!(
                mirror(hub, ca.cert_pem(), port, &"a".repeat(64))
                    .await
                    .err(),
                Some(MirrorError::Port),
                "{hub} {port}"
            );
        }
    }

    #[tokio::test]
    async fn a_mirror_ends_with_its_lifetime_and_when_dropped() {
        let ca = Ca::generate("hub CA").unwrap();
        let (addr, _) = preview_port(&ca, 7451).await;
        let target = format!("localhost:{}", addr.port());
        let m = mirror_to(
            &target,
            ca.cert_pem(),
            7451,
            &"a".repeat(64),
            4,
            Duration::from_millis(300),
        )
        .await
        .unwrap();
        let local = m.local;
        tokio::time::sleep(Duration::from_millis(600)).await;
        assert!(
            TcpStream::connect(local).await.is_err()
                || through(local, "GET / HTTP/1.1\r\n\r\n").await.is_empty()
        );
        let m2 = mirror_to(
            &target,
            ca.cert_pem(),
            7451,
            &"a".repeat(64),
            4,
            MIRROR_LIFETIME,
        )
        .await
        .unwrap();
        let local2 = m2.local;
        drop(m2);
        tokio::time::sleep(Duration::from_millis(100)).await;
        assert!(TcpStream::connect(local2).await.is_err());
    }

    #[tokio::test]
    async fn a_mirror_renews_its_token_with_a_new_ticket() {
        let ca = Ca::generate("hub CA").unwrap();
        let (addr, seen) = preview_port(&ca, 7451).await;
        let target = format!("localhost:{}", addr.port());
        let m = mirror_to(
            &target,
            ca.cert_pem(),
            7451,
            &"a".repeat(64),
            4,
            MIRROR_LIFETIME,
        )
        .await
        .unwrap();
        assert_eq!(m.renew(&"b".repeat(64)).await, Err(MirrorError::Entry));
        m.renew(&"a".repeat(64)).await.unwrap();
        assert_eq!(seen.lock().unwrap().len(), 3);
    }

    /// The tunnel: a page on a mirror's origin is the same site, so its request to the tunnel is refused; the app's own are not.
    #[tokio::test]
    async fn the_tunnel_refuses_a_request_a_mirrors_page_made() {
        let ca = Ca::generate("hub CA").unwrap();
        let (addr, seen) = preview_port(&ca, 7451).await;
        let t = crate::open(&addr.to_string(), ca.cert_pem(), 0)
            .await
            .unwrap();
        let host = t.local.to_string();
        let r = |fields: &str| format!("GET /api HTTP/1.1\r\nHost: {host}\r\n{fields}\r\n");
        for site in ["same-site", "cross-site"] {
            assert!(through(t.local, &r(&format!("Sec-Fetch-Site: {site}\r\nSec-Fetch-Mode: navigate\r\nSec-Fetch-Dest: iframe\r\n"))).await.starts_with("HTTP/1.1 403"), "{site}");
        }
        assert_eq!(
            seen.lock().unwrap().len(),
            0,
            "refused before the hub is dialed"
        );
        for ok in [
            "",
            "Sec-Fetch-Site: none\r\n",
            "Sec-Fetch-Site: same-origin\r\n",
        ] {
            assert!(through(t.local, &r(ok)).await.ends_with("ok"), "{ok:?}");
        }
    }

    #[tokio::test]
    async fn enter_refuses_response_head_over_max_head_f517141() {
        let ca = Ca::generate("hub CA").unwrap();
        let (cert, key) = ca.issue_server(&["localhost".to_string()]).unwrap();
        let acceptor = agora_hub::tls::acceptor_with(&cert, &key, ca.cert_pem(), true).unwrap();
        let l = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = l.local_addr().unwrap();
        let token = "a".repeat(64);
        let pad_len = MAX_HEAD + 100;
        let head = format!(
            "HTTP/1.1 302 Found\r\nSet-Cookie: agora_preview_7451={token}\r\nX-Pad: {}\r\n\r\n",
            "p".repeat(pad_len)
        );
        tokio::spawn(async move {
            let (s, _) = l.accept().await.unwrap();
            let mut s = acceptor.accept(s).await.unwrap();
            let mut req = [0u8; 1024];
            let _ = s.read(&mut req).await;
            let _ = s.write_all(head.as_bytes()).await;
            let _ = s.shutdown().await;
        });
        let tls = crate::connector(ca.cert_pem()).unwrap();
        let name = rustls::pki_types::ServerName::try_from("localhost".to_string()).unwrap();
        let got = enter(&tls, &name, &addr.to_string(), 7451, &"b".repeat(64)).await;
        assert!(
            matches!(got, Err(MirrorError::Entry)),
            "enter accepted head over MAX_HEAD"
        );
    }
}
