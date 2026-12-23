//! Serves the web app over plain HTTP on the same port as the WebSocket service.
//!
//! The first request head of every connection is read before anything else. A WebSocket upgrade is replayed
//! to the WebSocket handshake unchanged (`Rewind`); any other `GET` is answered from `Assets`.

use std::future::Future;
use std::io;
use std::path::{Component, Path, PathBuf};
use std::pin::Pin;
use std::sync::Arc;
use std::task::{Context, Poll};
use tokio::io::{AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt, ReadBuf};

pub use crate::password::Client;

/// A sign-in: the one-time code, the screen password when the client gave one (ADR-0067), and who is asking.
pub struct SignInRequest<'a> {
    pub code: &'a str,
    pub password: Option<&'a str>,
    pub client: &'a Client,
}

pub type SessionReply<'a, T> = Pin<Box<dyn Future<Output = T> + Send + 'a>>;

/// What the sign-in routes need from the hub: `POST /api/session` trades a one-time code (and, from another machine, the screen
/// password) for a session token; `GET /api/session` says whether the password is needed; `DELETE /api/session` signs out.
/// What a browser asks of the pairing path (pairing.md section 6). The poll token is the capability: it is in a header, never in the
/// URL, and is sent only to poll or give up the request it was made for.
#[derive(Debug, Clone, Copy)]
pub enum BrowserPairOp<'a> {
    /// `POST /api/pair/browser`: `name` is what the owner's card says; `device` is the request's optional `device` as it came
    /// (proto3 JSON of `DeviceRegister`, ADR-0067 Amendment A5.2), checked by the pairing path.
    Ask {
        name: &'a str,
        device: Option<&'a serde_json::Value>,
    },
    /// `GET /api/pair/browser/<id>`
    Poll { id: &'a str, token: &'a str },
    /// `DELETE /api/pair/browser/<id>`
    Cancel { id: &'a str, token: &'a str },
}

/// The answer to a [`BrowserPairOp`]. `session` is a freshly made session token, sent once in the `x-agora-session` header of the
/// one poll that proves the request's token, and never anywhere else.
pub struct BrowserPairReply {
    pub status: u16,
    pub body: String,
    pub session: Option<String>,
    pub retry_after: Option<u64>,
}

impl BrowserPairReply {
    pub fn status(status: u16) -> Self {
        Self {
            status,
            body: String::new(),
            session: None,
            retry_after: None,
        }
    }
}

impl std::fmt::Debug for BrowserPairReply {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        // The body holds the poll token and the session its token: neither prints.
        f.debug_struct("BrowserPairReply")
            .field("status", &self.status)
            .finish_non_exhaustive()
    }
}

pub trait SessionApi: Send + Sync {
    fn sign_in<'a>(&'a self, req: &'a SignInRequest<'a>) -> SessionReply<'a, SignInReply>;

    /// `GET /api/session`: what the sign-in screen needs to know before it asks (`passwordRequired`, `passwordSet`). Additive JSON.
    fn info(&self, _client: &Client) -> serde_json::Value {
        serde_json::json!({})
    }

    /// ADR-0067 rung 4: the proxy trust source, consulted for every request.
    fn proxy(&self) -> Option<&crate::proxy::ProxyHandle> {
        None
    }

    /// ADR-0067 rung 5 (t-6753): whether `client` may open another WebSocket now. `Err` says how long it should wait and whether the
    /// hub's own bucket (not the address's) was empty. Hubs without sessions do not limit.
    fn upgrade(&self, _client: &Client) -> Result<(), crate::upgrade_limit::Refused> {
        Ok(())
    }

    /// `DELETE /api/session`: ends the session `bearer` (sign out, "Lock"). Returns the status.
    fn end(&self, _bearer: &str) -> u16 {
        404
    }

    /// `GET /api/sessions` (ADR-0067 rung 5): where the holder of `bearer` is signed in, their own sessions only. Hubs without
    /// sessions answer 404.
    fn sessions(&self, _bearer: Option<&str>) -> (u16, String) {
        (404, String::new())
    }

    /// `GET /api/reach` (ADR-0067 Amendment A, A2): how this hub can be reached, to a signed-in owner only; every other caller gets an
    /// empty 401 or 403, decided before anything is computed. Hubs without sessions answer 404.
    fn reach<'a>(&'a self, _bearer: Option<&'a str>) -> SessionReply<'a, (u16, String)> {
        Box::pin(async { (404, String::new()) })
    }

    /// ADR-0067 Amendment A, A5.1 (pairing.md section 6): a browser asking to sign in by the owner's approval, polling for the answer or
    /// giving the request up. Hubs without pairing answer 404.
    fn pair_browser(&self, _op: BrowserPairOp<'_>, _client: &Client) -> BrowserPairReply {
        BrowserPairReply::status(404)
    }

    /// `DELETE /api/sessions/<id>` (ADR-0067 rung 5): ends one of the holder's own sessions. 404 for an id that names none of
    /// theirs.
    fn end_session(&self, _bearer: Option<&str>, _id: &str) -> (u16, String) {
        (404, String::new())
    }

    /// Completes a successful HTTP revocation before sending its response.
    fn complete_revocation(&self, _action: &'static str) -> SessionReply<'_, ()> {
        Box::pin(async {})
    }

    /// `POST /api/password` (`op` = `password`: set or change the screen password). Returns the status and the JSON body.
    fn account<'a>(
        &'a self,
        _op: &'a str,
        _bearer: Option<&'a str>,
        _client: &'a Client,
        _body: &'a serde_json::Value,
    ) -> SessionReply<'a, (u16, String)> {
        Box::pin(async { (404, String::new()) })
    }

    /// `POST /api/passkey/<op>` (WebAuthn, ADR-0015): `bearer` is the session token of the request, `host` its `Host`
    /// header. Returns the status and the JSON body. Hubs without passkeys answer 404.
    fn passkey<'a>(
        &'a self,
        _op: &'a str,
        _bearer: Option<&'a str>,
        _host: &'a str,
        _client: &'a Client,
        _body: &'a serde_json::Value,
    ) -> SessionReply<'a, (u16, String)> {
        Box::pin(async { (404, String::new()) })
    }

    /// `GET /api/audit?since=<ms>&who=<id>&limit=<n>` (ADR-0049): the audit trail as a JSON array, for the owner only. Hubs without
    /// sessions answer 404. `who` is percent-encoded: a person's id keeps the letters of their name (F519062).
    fn audit(&self, _bearer: Option<&str>, _query: &str) -> (u16, String) {
        (404, String::new())
    }

    /// `GET /api/metrics` (architecture review R8): the hub's own numbers in the Prometheus text format, for the owner or for a
    /// metrics token (ADR-0076), and only when the hub was started with `--metrics`; 404 otherwise. A bearer that is neither counts
    /// toward the address's lockout; a locked-out address gets 429.
    fn metrics(&self, _bearer: Option<&str>, _client: &Client) -> (u16, String) {
        (404, String::new())
    }

    /// Whether `GET /api/metrics` is on (`agora hub run --metrics`). Off, the path is answered as any unknown path.
    /// ADR-0086 step 3: `GET /.well-known/agora/hub-record/<nonce>/<tag>` from `peer`: the record in force, or `None` (a plain 404,
    /// as for a path that does not exist).
    fn hub_record(&self, _path: &str, _peer: Option<std::net::IpAddr>) -> Option<Vec<u8>> {
        None
    }

    fn metrics_on(&self) -> bool {
        false
    }

    /// `POST /api/preview/enter` (ADR-0088 Amendment A, point 2): `{"node", "forward"}` from the session `bearer`, asked through a
    /// request whose `Host` header was `host`; `{"port", "ticket"}` for the forward's opener, else a stable code. Hubs without
    /// previews answer 404.
    fn preview_enter(
        &self,
        _bearer: Option<&str>,
        _host: &str,
        _body: &serde_json::Value,
    ) -> (u16, String) {
        (404, String::new())
    }

    /// The window page's extra frame sources for previews (the pool's ports on the host it was reached by, ADR-0088 Amendment A);
    /// `None` when previews are off or unreachable from there.
    fn preview_frame_src(&self, _host: &str) -> Option<String> {
        None
    }
}

pub enum SignInReply {
    Token(String),
    /// A wrong, expired or used code, or a wrong or missing password: one answer on purpose.
    Refused,
    /// Too many wrong tries from here (or from everywhere); try again in this many milliseconds (t-6158: said as `Retry-After`).
    TooMany(u64),
    /// All screen-password workers for this client are occupied.
    Busy,
    /// The hub could not do it (its store failed).
    Failed,
}

/// How long a refused sign-in waits before it is answered: a fixed cost for every wrong guess, the same for each kind.
pub const FAILURE_DELAY: std::time::Duration = std::time::Duration::from_millis(250);

/// The stable code a WebSocket upgrade refused by [`crate::upgrade_limit`] carries (`429`, with `Retry-After`).
pub const UPGRADE_RATE_LIMITED: &str = "ws.rate_limited";

/// Largest body of the sign-in request.
const MAX_BODY: usize = 8 * 1024;

/// Largest request head accepted before the connection is dropped.
const MAX_HEAD: usize = 16 * 1024;

/// One file the hub can serve.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Asset {
    pub content_type: &'static str,
    pub body: Vec<u8>,
}

/// Where the web app comes from.
pub trait Assets: Send + Sync {
    /// `path` is the request path without the query, starting with `/`.
    fn get(&self, path: &str) -> Option<Asset>;

    /// The file at exactly `path`, gzip-encoded (RFC 1952), when this source holds it compressed and so needs no compressing at
    /// request time (t-6524: the packed web app's deflated files). `None` serves [`Assets::get`]'s bytes as they are.
    fn get_gzip(&self, _path: &str) -> Option<Asset> {
        None
    }
}

/// Assets read from a built web app on disk (`apps/web/dist`).
pub struct DirAssets {
    root: PathBuf,
}

impl DirAssets {
    pub fn new(root: impl Into<PathBuf>) -> Self {
        Self { root: root.into() }
    }

    fn read(&self, rel: &Path) -> Option<Asset> {
        let root = std::fs::canonicalize(&self.root).ok()?;
        let path = std::fs::canonicalize(self.root.join(rel)).ok()?;
        if !path.starts_with(&root) {
            return None;
        }
        let body = std::fs::read(path).ok()?;
        Some(Asset {
            content_type: content_type(rel),
            body,
        })
    }
}

impl Assets for DirAssets {
    fn get(&self, path: &str) -> Option<Asset> {
        resolve(path, |rel| self.read(rel))
    }
}

/// The page's install manifest (ADR-0046): installable to a phone's home screen, no service worker. The name is the locale's
/// product string; both colours are Nightfall's dark `ground` (ADR-0113 amendment of 2026-12-20), the page's own `theme-color`, so
/// a launcher's splash and bar match the window's frame (a manifest has one value, so not the light one). Besides the mark as SVG,
/// PNG sizes for launchers that need them, and a maskable one with the mark inside the safe zone (ADR-0067 rung 2); the files are
/// the web app's own.
pub fn manifest(name: &str) -> Vec<u8> {
    serde_json::json!({
        "id": "/",
        "name": name,
        "short_name": name,
        "start_url": "/",
        "scope": "/",
        "display": "standalone",
        "background_color": "#06070c",
        "theme_color": "#06070c",
        "icons": [
            { "src": "/icon.svg", "sizes": "any", "type": "image/svg+xml", "purpose": "any" },
            { "src": "/icon-192.png", "sizes": "192x192", "type": "image/png", "purpose": "any" },
            { "src": "/icon-512.png", "sizes": "512x512", "type": "image/png", "purpose": "any" },
            { "src": "/icon-maskable-512.png", "sizes": "512x512", "type": "image/png", "purpose": "maskable" },
        ],
    })
    .to_string()
    .into_bytes()
}

/// `inner` plus `/manifest.webmanifest`, which is answered here and never read from the folder.
pub struct Installable {
    pub inner: Arc<dyn Assets>,
    pub manifest: Vec<u8>,
}

impl Assets for Installable {
    fn get(&self, path: &str) -> Option<Asset> {
        if path == "/manifest.webmanifest" {
            return Some(Asset {
                content_type: content_type(Path::new("manifest.webmanifest")),
                body: self.manifest.clone(),
            });
        }
        self.inner.get(path)
    }

    fn get_gzip(&self, path: &str) -> Option<Asset> {
        if path == "/manifest.webmanifest" {
            return None;
        }
        self.inner.get_gzip(path)
    }
}

/// Assets compiled into the binary: `(path relative to the web root, bytes)`.
pub struct EmbeddedAssets(pub &'static [(&'static str, &'static [u8])]);

impl Assets for EmbeddedAssets {
    fn get(&self, path: &str) -> Option<Asset> {
        resolve(path, |rel| {
            let want = rel.to_str()?.replace('\\', "/");
            let (_, body) = self.0.iter().find(|(name, _)| *name == want)?;
            Some(Asset {
                content_type: content_type(rel),
                body: body.to_vec(),
            })
        })
    }
}

/// One file of the web app compiled into the binary (t-4458): its bytes raw deflate (RFC 1951) when that made them smaller, with
/// the length they inflate to, else as they are.
#[derive(Debug)]
pub struct PackedFile {
    /// The path relative to the web root, with `/` separators.
    pub name: &'static str,
    pub deflated: bool,
    /// The file's length as served.
    pub len: usize,
    pub bytes: &'static [u8],
}

/// Assets compiled into the binary stored deflated where that saves room (t-4458: the web app is about 5.5 MB raw and 1.4 MB
/// deflated, which keeps the binary under ADR-0022's 40 MB). Each deflated file is inflated once, on its first request, and kept;
/// what is served is byte for byte the built file. A file that does not inflate to its recorded length is served as missing.
/// A browser that accepts gzip gets a deflated file as it is stored, in a gzip frame (t-6524), from [`Assets::get_gzip`].
pub struct PackedAssets {
    files: &'static [PackedFile],
    inflated: Box<[std::sync::OnceLock<Option<Vec<u8>>>]>,
    /// The CRC-32 of each deflated file as served, for its gzip trailer: taken once, from the inflated bytes.
    crc: Box<[std::sync::OnceLock<Option<u32>>]>,
}

impl PackedAssets {
    pub fn new(files: &'static [PackedFile]) -> Self {
        Self {
            files,
            inflated: files.iter().map(|_| std::sync::OnceLock::new()).collect(),
            crc: files.iter().map(|_| std::sync::OnceLock::new()).collect(),
        }
    }

    /// The index of the file named exactly `rel`.
    fn at(&self, rel: &Path) -> Option<usize> {
        let want = rel.to_str()?.replace('\\', "/");
        self.files.iter().position(|f| f.name == want)
    }

    /// A deflated file's bytes as served, inflated once and kept; `None` when it does not inflate to its recorded length.
    fn inflated(&self, at: usize) -> Option<&Vec<u8>> {
        let file = self.files.get(at)?;
        self.inflated
            .get(at)?
            .get_or_init(|| inflate(file.bytes, file.len))
            .as_ref()
    }
}

/// A gzip member's header (RFC 1952): deflate, no flags, no time, best compression, unknown system.
const GZIP_HEADER: [u8; 10] = [0x1f, 0x8b, 8, 0, 0, 0, 0, 0, 2, 0xff];

fn inflate(bytes: &[u8], len: usize) -> Option<Vec<u8>> {
    use std::io::Read as _;
    let mut out = Vec::with_capacity(len);
    // One byte more than expected is enough to tell a longer stream from the right one.
    flate2::read::DeflateDecoder::new(bytes)
        .take(len as u64 + 1)
        .read_to_end(&mut out)
        .ok()?;
    (out.len() == len).then_some(out)
}

impl Assets for PackedAssets {
    fn get(&self, path: &str) -> Option<Asset> {
        resolve(path, |rel| {
            let at = self.at(rel)?;
            let file = self.files.get(at)?;
            let body = if file.deflated {
                self.inflated(at)?.clone()
            } else {
                file.bytes.to_vec()
            };
            Some(Asset {
                content_type: content_type(rel),
                body,
            })
        })
    }

    /// The stored deflate stream between a gzip header and its trailer (CRC-32 and length of the bytes as served). Only a file
    /// stored deflated, and only one that inflates to its recorded length: a torn one is missing here as in [`Assets::get`].
    fn get_gzip(&self, path: &str) -> Option<Asset> {
        let rel = safe_relative(path)?;
        let at = self.at(&rel)?;
        let file = self.files.get(at)?;
        if !file.deflated {
            return None;
        }
        let crc = (*self.crc.get(at)?.get_or_init(|| {
            let raw = self.inflated(at)?;
            let mut crc = flate2::Crc::new();
            crc.update(raw);
            Some(crc.sum())
        }))?;
        let len = u32::try_from(file.len).ok()?;
        let mut body = Vec::with_capacity(GZIP_HEADER.len() + file.bytes.len() + 8);
        body.extend_from_slice(&GZIP_HEADER);
        body.extend_from_slice(file.bytes);
        body.extend_from_slice(&crc.to_le_bytes());
        body.extend_from_slice(&len.to_le_bytes());
        Some(Asset {
            content_type: content_type(&rel),
            body,
        })
    }
}

/// The lookup rule both sources share: `/` is the app shell, a missing path without an extension is a client-side
/// route and also gets the shell, and a missing file does not.
fn resolve(path: &str, read: impl Fn(&Path) -> Option<Asset>) -> Option<Asset> {
    let rel = safe_relative(path)?;
    if rel.as_os_str().is_empty() {
        return read(Path::new("index.html"));
    }
    match read(&rel) {
        Some(a) => Some(a),
        None if rel.extension().is_none() => read(Path::new("index.html")),
        None => None,
    }
}

/// Turns a request path into a relative path that cannot leave the root: only plain components survive.
pub fn safe_relative(path: &str) -> Option<PathBuf> {
    let mut out = PathBuf::new();
    for part in path.split('/') {
        if part.is_empty() || part == "." {
            continue;
        }
        if part.contains('\\') || part.contains('\0') || part.contains(':') {
            return None;
        }
        let comp = Path::new(part).components().next()?;
        match comp {
            Component::Normal(c) => out.push(c),
            _ => return None,
        }
    }
    Some(out)
}

fn content_type(p: &Path) -> &'static str {
    match p.extension().and_then(|e| e.to_str()) {
        Some("html") => "text/html; charset=utf-8",
        Some("js") | Some("mjs") => "text/javascript; charset=utf-8",
        Some("css") => "text/css; charset=utf-8",
        Some("json") => "application/json",
        Some("webmanifest") => "application/manifest+json",
        Some("svg") => "image/svg+xml",
        Some("png") => "image/png",
        Some("woff2") => "font/woff2",
        Some("ico") => "image/x-icon",
        _ => "application/octet-stream",
    }
}

/// A stream that first yields bytes already read, then the rest of the underlying stream.
pub struct Rewind<S> {
    prefix: io::Cursor<Vec<u8>>,
    inner: S,
}

impl<S> Rewind<S> {
    pub fn new(prefix: Vec<u8>, inner: S) -> Self {
        Self {
            prefix: io::Cursor::new(prefix),
            inner,
        }
    }
}

impl<S: AsyncRead + Unpin> AsyncRead for Rewind<S> {
    fn poll_read(
        mut self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        buf: &mut ReadBuf<'_>,
    ) -> Poll<io::Result<()>> {
        let pos = self.prefix.position() as usize;
        let data = self.prefix.get_ref();
        if pos < data.len() {
            let n = (data.len() - pos).min(buf.remaining());
            buf.put_slice(&data[pos..pos + n]);
            self.prefix.set_position((pos + n) as u64);
            return Poll::Ready(Ok(()));
        }
        Pin::new(&mut self.inner).poll_read(cx, buf)
    }
}

impl<S: AsyncWrite + Unpin> AsyncWrite for Rewind<S> {
    fn poll_write(
        mut self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        buf: &[u8],
    ) -> Poll<io::Result<usize>> {
        Pin::new(&mut self.inner).poll_write(cx, buf)
    }
    fn poll_flush(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<io::Result<()>> {
        Pin::new(&mut self.inner).poll_flush(cx)
    }
    fn poll_shutdown(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<io::Result<()>> {
        Pin::new(&mut self.inner).poll_shutdown(cx)
    }
}

/// What the first request on a connection turned out to be.
pub enum First<S> {
    /// A WebSocket upgrade; the stream replays the bytes already read.
    WebSocket(Rewind<S>),
    /// Anything else was answered (or refused); the connection is done.
    Answered,
}

/// Header names (lower case) that a proxy adds and a browser on the hub's own machine never sends, as whole names and as prefixes.
const FORWARDED_NAMES: [&str; 5] = [
    "forwarded",
    "via",
    "x-real-ip",
    "x-client-ip",
    "true-client-ip",
];
const FORWARDED_PREFIXES: [&str; 7] = [
    "x-forwarded-",
    "x-original-forwarded-",
    "x-envoy-",
    "tailscale-",
    "cf-",
    "fastly-",
    "x-real-",
];

/// True when the request head has a header that only a proxy adds. Any value counts, an empty one and a repeated one too: the
/// name is the evidence.
fn forwarded(head: &str) -> bool {
    head.split("\r\n")
        .skip(1)
        .filter_map(|l| l.split_once(':'))
        .map(|(k, _)| k.trim().to_ascii_lowercase())
        .any(|k| {
            FORWARDED_NAMES.contains(&k.as_str())
                || FORWARDED_PREFIXES.iter().any(|p| k.starts_with(p))
        })
}

/// One valid, consistent decimal Content-Length. Repeated and comma-joined copies are allowed only when every value agrees.
fn request_content_length(head: &str) -> Result<Option<usize>, ()> {
    let mut declared = None;
    for line in head.split("\r\n").skip(1).take_while(|l| !l.is_empty()) {
        let Some((name, value)) = line.split_once(':') else {
            continue;
        };
        if !name.eq_ignore_ascii_case("content-length") {
            continue;
        }
        for item in value.split(',').map(str::trim) {
            if item.is_empty() || !item.bytes().all(|b| b.is_ascii_digit()) {
                return Err(());
            }
            let value = item.parse::<usize>().map_err(|_| ())?;
            if declared.is_some_and(|earlier| earlier != value) {
                return Err(());
            }
            declared = Some(value);
        }
    }
    Ok(declared)
}

fn token_byte(byte: u8) -> bool {
    byte.is_ascii_alphanumeric()
        || matches!(
            byte,
            b'!' | b'#'
                | b'$'
                | b'%'
                | b'&'
                | b'\''
                | b'*'
                | b'+'
                | b'-'
                | b'.'
                | b'^'
                | b'_'
                | b'`'
                | b'|'
                | b'~'
        )
}

/// An HTTP/1 request line with exactly one method, target and supported version.
fn request_parts(head: &str) -> Option<(&str, &str)> {
    let line = head.split("\r\n").next()?;
    let mut parts = line.split(' ');
    let (method, target, version) = (parts.next()?, parts.next()?, parts.next()?);
    (parts.next().is_none()
        && !method.is_empty()
        && method.bytes().all(token_byte)
        && !target.is_empty()
        && matches!(version, "HTTP/1.0" | "HTTP/1.1"))
    .then_some((method, target))
}

/// Field lines this small server can parse without normalizing an invalid name or accepting an obsolete continuation.
fn valid_request_fields(head: &str) -> bool {
    head.split("\r\n")
        .skip(1)
        .take_while(|line| !line.is_empty())
        .all(|line| {
            line.split_once(':').is_some_and(|(name, value)| {
                !name.is_empty()
                    && name.bytes().all(token_byte)
                    && !value.bytes().any(|b| (b < b' ' && b != b'\t') || b == 0x7f)
            })
        })
}

fn header_values<'a>(head: &'a str, wanted: &'a str) -> impl Iterator<Item = &'a str> {
    head.split("\r\n")
        .skip(1)
        .take_while(|line| !line.is_empty())
        .filter_map(|line| line.split_once(':'))
        .filter(move |(name, _)| name.eq_ignore_ascii_case(wanted))
        .map(|(_, value)| value.trim())
}

fn single_header(head: &str, wanted: &str) -> Result<Option<String>, ()> {
    let mut values = header_values(head, wanted);
    let value = values.next().map(str::to_string);
    if values.next().is_some() {
        return Err(());
    }
    Ok(value)
}

/// Sends a browser pairing answer: JSON, never stored, a session token only in its own header and only when there is one.
async fn respond_browser_pair<S>(stream: &mut S, reply: BrowserPairReply) -> io::Result<()>
where
    S: AsyncRead + AsyncWrite + Unpin,
{
    let mut extra = String::new();
    if let Some(s) = reply.retry_after {
        extra.push_str(&format!("Retry-After: {s}\r\n"));
    }
    if let Some(token) = &reply.session {
        extra.push_str(&format!("x-agora-session: {token}\r\n"));
    }
    respond_extra(
        stream,
        reply.status,
        "application/json",
        reply.body.as_bytes(),
        false,
        Page::Private,
        &extra,
    )
    .await
}

/// Reads the request head. A WebSocket upgrade is handed back untouched; other requests are answered here.
pub async fn route<S>(
    stream: S,
    peer: Option<std::net::IpAddr>,
    assets: Option<&dyn Assets>,
    sessions: Option<&dyn SessionApi>,
) -> io::Result<First<S>>
where
    S: AsyncRead + AsyncWrite + Unpin,
{
    route_within(stream, peer, assets, sessions, crate::server::NODE_SILENCE).await
}

/// [`route`] where the request (its head, and the body of a POST) must have arrived within `read` of the first byte asked for;
/// a peer that is slower, or says nothing, is dropped unanswered (audit F880). Only reading is timed: an answer is written at the
/// pace the peer takes it.
pub async fn route_within<S>(
    mut stream: S,
    peer: Option<std::net::IpAddr>,
    assets: Option<&dyn Assets>,
    sessions: Option<&dyn SessionApi>,
    read: std::time::Duration,
) -> io::Result<First<S>>
where
    S: AsyncRead + AsyncWrite + Unpin,
{
    let start = tokio::time::Instant::now();
    let mut head = Vec::with_capacity(1024);
    let mut chunk = [0u8; 1024];
    let end = loop {
        if let Some(i) = find(&head, b"\r\n\r\n") {
            let end = i + 4;
            if end > MAX_HEAD {
                respond(&mut stream, 431, "text/plain", b"", false).await?;
                return Ok(First::Answered);
            }
            break end;
        }
        if head.len() > MAX_HEAD {
            respond(&mut stream, 431, "text/plain", b"", false).await?;
            return Ok(First::Answered);
        }
        let left = read.saturating_sub(start.elapsed());
        if left.is_zero() {
            return Ok(First::Answered);
        }
        let Ok(n) = tokio::time::timeout(left, stream.read(&mut chunk)).await else {
            return Ok(First::Answered);
        };
        let n = n?;
        if n == 0 {
            return Ok(First::Answered);
        }
        head.extend_from_slice(&chunk[..n]);
    };
    let text = String::from_utf8_lossy(&head[..end]).to_string();
    // ADR-0067 rung 4: a request from a trusted proxy (loopback, or an address the owner named) is judged before anything else, a
    // WebSocket upgrade included: its Host and Origin must be ours, and its client address is the one the owner's header carries
    // (or unknown). A peer that is not the proxy is an ordinary client: no header it sends counts.
    let mut peer = peer;
    let (trust, ways_in) = match sessions.and_then(SessionApi::proxy) {
        Some(proxy) => proxy.ways().await?,
        None => (None, Default::default()),
    };
    if let (Some(ip), Some(trust)) = (peer, trust.clone()) {
        if trust.trusts_peer(ip) {
            match trust.judge(&text) {
                crate::proxy::Verdict::Refuse { status, code } => {
                    let body = format!(r#"{{"error":"{code}"}}"#);
                    respond(
                        &mut stream,
                        status,
                        "application/json",
                        body.as_bytes(),
                        false,
                    )
                    .await?;
                    return Ok(First::Answered);
                }
                crate::proxy::Verdict::Proxied(real) => peer = real,
                crate::proxy::Verdict::Direct => {}
            }
        }
    } else if let (Some(ip), None) = (peer, &trust) {
        // ADR-0067 Amendment A, A1: while a way in is on (the names the certificate carries for `tailscale serve`, or `public-url`)
        // but no `remote-proxy` is, a request from this machine that carries a proxy's headers has come through it, and its Host and
        // Origin must be one of the hub's names as well. A request with none of those headers (the window on this machine, the CLI, the
        // node's own connection, curl) is untouched, and nothing it says is believed.
        if crate::proxy::is_loopback(ip) && forwarded(&text) {
            if let Some(guard) = crate::proxy::ProxyTrust::for_ways_in(&ways_in) {
                if let crate::proxy::Verdict::Refuse { status, code } = guard.judge(&text) {
                    let body = format!(r#"{{"error":"{code}"}}"#);
                    respond(
                        &mut stream,
                        status,
                        "application/json",
                        body.as_bytes(),
                        false,
                    )
                    .await?;
                    return Ok(First::Answered);
                }
            }
        }
    }
    let Some((method, target)) = request_parts(&text) else {
        respond(&mut stream, 400, "text/plain", b"", false).await?;
        return Ok(First::Answered);
    };
    if !valid_request_fields(&text) || header_values(&text, "transfer-encoding").next().is_some() {
        respond(&mut stream, 400, "text/plain", b"", false).await?;
        return Ok(First::Answered);
    }
    let authorization = match single_header(&text, "authorization") {
        Ok(value) => value,
        Err(()) => {
            respond(&mut stream, 400, "text/plain", b"", false).await?;
            return Ok(First::Answered);
        }
    };
    // A reverse proxy on this machine (`tailscale serve`, a tunnel) connects from loopback for visitors from anywhere. A request that
    // says it was forwarded is never "the owner at the hub's own machine": its address is unknown, so the screen password applies,
    // and the limit on upgrades counts it as an address of its own, not as the hub's machine.
    let peer = if peer.is_some_and(|p| Client::new(Some(p), "").is_local()) && forwarded(&text) {
        None
    } else {
        peer
    };
    let upgrade = text.split("\r\n").skip(1).any(|l| {
        l.split_once(':').is_some_and(|(k, v)| {
            k.eq_ignore_ascii_case("upgrade") && v.trim().eq_ignore_ascii_case("websocket")
        })
    });
    if upgrade {
        // ADR-0067 rung 5: per-address and hub-wide limits, before the hub does any more work for this connection.
        if let Some(refused) = sessions.and_then(|api| api.upgrade(&Client::new(peer, "")).err()) {
            let body = format!(r#"{{"error":"{}"}}"#, UPGRADE_RATE_LIMITED);
            let extra = format!("Retry-After: {}\r\n", refused.wait_ms.div_ceil(1000).max(1));
            respond_extra(
                &mut stream,
                429,
                "application/json",
                body.as_bytes(),
                false,
                Page::Private,
                &extra,
            )
            .await?;
            return Ok(First::Answered);
        }
        return Ok(First::WebSocket(Rewind::new(head, stream)));
    }
    let path = target.split(['?', '#']).next().unwrap_or("/");
    let head_only = method == "HEAD";
    let header = |name: &str| {
        text.split("\r\n")
            .skip(1)
            .filter_map(|l| l.split_once(':'))
            .find(|(k, _)| k.eq_ignore_ascii_case(name))
            .map(|(_, v)| v.trim().to_string())
    };
    let bearer = || {
        authorization.as_deref().and_then(|value| {
            let (scheme, token) = value.split_once(' ')?;
            scheme
                .eq_ignore_ascii_case("bearer")
                .then(|| token.trim().to_string())
        })
    };
    let client = Client::new(peer, &header("user-agent").unwrap_or_default());
    // ADR-0067 rung 5: the person's own list of where they are signed in, and ending one of them. A bearer, never a cookie.
    let session_id = path.strip_prefix("/api/sessions/");
    if (path == "/api/sessions" && method == "GET") || (session_id.is_some() && method == "DELETE")
    {
        let (status, out) = match (sessions, session_id) {
            (None, _) => (404, String::new()),
            (Some(api), None) => {
                let (status, out) = api.sessions(bearer().as_deref());
                // Rung 4: while a public name is turned on, the signed-in window says so (only to a session, never before sign-in).
                let public = match api.proxy() {
                    Some(p) if status == 200 => p.current().await.ok().flatten(),
                    _ => None,
                };
                match (public, serde_json::from_str::<serde_json::Value>(&out)) {
                    (Some(trust), Ok(mut v)) => {
                        v["publicNames"] = serde_json::json!(trust.hosts());
                        (status, v.to_string())
                    }
                    _ => (status, out),
                }
            }
            (Some(api), Some(id)) => {
                let reply = api.end_session(bearer().as_deref(), id);
                if reply.0 == 200 {
                    api.complete_revocation("session_end").await;
                }
                reply
            }
        };
        respond_as(
            &mut stream,
            status,
            "application/json",
            out.as_bytes(),
            false,
            Page::Private,
        )
        .await?;
        return Ok(First::Answered);
    }
    // ADR-0067 Amendment A, A5.1: a browser signing in by the owner's approval (pairing.md section 6). The poll token is a header.
    if let Some(id) = path.strip_prefix("/api/pair/browser/") {
        if method == "GET" || method == "DELETE" {
            let token = header("x-agora-poll").unwrap_or_default();
            let reply = match sessions {
                None => BrowserPairReply::status(404),
                Some(api) => {
                    let op = if method == "GET" {
                        BrowserPairOp::Poll { id, token: &token }
                    } else {
                        BrowserPairOp::Cancel { id, token: &token }
                    };
                    api.pair_browser(op, &client)
                }
            };
            respond_browser_pair(&mut stream, reply).await?;
            return Ok(First::Answered);
        }
    }
    if path == "/api/session" && (method == "GET" || method == "DELETE") {
        let (status, out) = match (sessions, method) {
            (None, _) => (404, String::new()),
            (Some(api), "GET") => (200, api.info(&client).to_string()),
            (Some(api), _) => match bearer() {
                Some(t) => {
                    let status = api.end(&t);
                    if status == 200 {
                        api.complete_revocation("sign_out").await;
                    }
                    (status, "{}".to_string())
                }
                None => (401, String::new()),
            },
        };
        respond(
            &mut stream,
            status,
            "application/json",
            out.as_bytes(),
            false,
        )
        .await?;
        return Ok(First::Answered);
    }
    let passkey_op = path.strip_prefix("/api/passkey/");
    let account_op = match path {
        "/api/password" => Some("password"),
        _ => None,
    };
    if method == "POST"
        && (path == "/api/session"
            || path == "/api/pair/browser"
            || path == "/api/preview/enter"
            || passkey_op.is_some()
            || account_op.is_some())
    {
        let length = match request_content_length(&text) {
            Ok(Some(length)) => length,
            Ok(None) => usize::MAX,
            Err(()) => {
                respond_as(&mut stream, 400, "text/plain", b"", false, Page::Private).await?;
                return Ok(First::Answered);
            }
        };
        if length > MAX_BODY {
            respond_as(&mut stream, 413, "text/plain", b"", false, Page::Private).await?;
            return Ok(First::Answered);
        }
        let mut body = head[end..].to_vec();
        while body.len() < length {
            let left = read.saturating_sub(start.elapsed());
            if left.is_zero() {
                return Ok(First::Answered);
            }
            let Ok(n) = tokio::time::timeout(left, stream.read(&mut chunk)).await else {
                return Ok(First::Answered);
            };
            let n = n?;
            if n == 0 {
                return Ok(First::Answered);
            }
            body.extend_from_slice(&chunk[..n]);
        }
        body.truncate(length);
        let json = serde_json::from_slice::<serde_json::Value>(&body).ok();
        // t-6158: how long a locked-out code sign-in waits, said as `Retry-After` (whole seconds, rounded up).
        let mut retry_after: Option<u64> = None;
        if path == "/api/pair/browser" {
            let name = json
                .as_ref()
                .and_then(|v| v.get("name"))
                .and_then(|n| n.as_str());
            let device = json.as_ref().and_then(|v| v.get("device"));
            let reply = match (sessions, name) {
                (None, _) => BrowserPairReply::status(404),
                (Some(api), Some(name)) => {
                    api.pair_browser(BrowserPairOp::Ask { name, device }, &client)
                }
                _ => BrowserPairReply::status(400),
            };
            respond_browser_pair(&mut stream, reply).await?;
            return Ok(First::Answered);
        }
        let (status, out) = if path == "/api/preview/enter" {
            match (sessions, json) {
                (Some(api), Some(j)) => {
                    api.preview_enter(bearer().as_deref(), &header("host").unwrap_or_default(), &j)
                }
                (None, _) => (404, String::new()),
                _ => (400, String::new()),
            }
        } else if let Some(op) = passkey_op.or(account_op) {
            match (sessions, json) {
                (Some(api), Some(j)) if account_op.is_some() => {
                    let reply = api.account(op, bearer().as_deref(), &client, &j).await;
                    if op == "password" && reply.0 == 200 {
                        api.complete_revocation("password_set").await;
                    }
                    reply
                }
                (Some(api), Some(j)) => {
                    let host = header("host").unwrap_or_default();
                    api.passkey(op, bearer().as_deref(), &host, &client, &j)
                        .await
                }
                (None, _) => (404, String::new()),
                _ => (400, String::new()),
            }
        } else {
            let field = |k: &str| {
                json.as_ref()
                    .and_then(|v| v.get(k))
                    .and_then(|c| c.as_str())
            };
            match (sessions, field("code")) {
                (Some(api), Some(code)) => {
                    let req = SignInRequest {
                        code,
                        password: field("password"),
                        client: &client,
                    };
                    match api.sign_in(&req).await {
                        SignInReply::Token(t) => {
                            (200, serde_json::json!({ "token": t }).to_string())
                        }
                        SignInReply::Refused => (401, String::new()),
                        SignInReply::TooMany(ms) => {
                            retry_after = Some(ms.div_ceil(1000).max(1));
                            (429, String::new())
                        }
                        SignInReply::Busy => (503, String::new()),
                        SignInReply::Failed => (500, String::new()),
                    }
                }
                (None, _) => (404, String::new()),
                _ => (400, String::new()),
            }
        };
        // Every authentication refusal costs the same short wait, whatever was wrong.
        if status == 401 || status == 429 {
            tokio::time::sleep(FAILURE_DELAY).await;
        }
        // A session token, a preview ticket or a passkey's answer: never stored by a browser or a cache on the way (review of t-576).
        let extra = retry_after.map_or_else(String::new, |s| format!("Retry-After: {s}\r\n"));
        respond_extra(
            &mut stream,
            status,
            "application/json",
            out.as_bytes(),
            false,
            Page::Private,
            &extra,
        )
        .await?;
        return Ok(First::Answered);
    }
    // Only while the hub was started with `--metrics`; otherwise the path is answered as any unknown one (#562 review: an answer of
    // its own would say that it exists).
    if (method == "GET" || head_only)
        && path == "/api/metrics"
        && sessions.is_some_and(|api| api.metrics_on())
    {
        let (status, out) = sessions.map_or((404, String::new()), |api| {
            api.metrics(bearer().as_deref(), &client)
        });
        // As for a wrong sign-in: a refusal costs the same short wait, whatever was wrong.
        if status == 401 || status == 429 {
            tokio::time::sleep(FAILURE_DELAY).await;
        }
        respond(
            &mut stream,
            status,
            "text/plain; version=0.0.4",
            out.as_bytes(),
            head_only,
        )
        .await?;
        return Ok(First::Answered);
    }
    // ADR-0086 step 3: the record, to someone who holds the group id (the tag proves it). Anything else under that path goes on as
    // any other path does, so it is answered exactly as a path that does not exist.
    if method == "GET" && path.starts_with(agora_protocol::hub_record::RECORD_PATH) {
        if let Some(record) = sessions.and_then(|api| api.hub_record(path, peer)) {
            respond_as(
                &mut stream,
                200,
                "application/x-protobuf",
                &record,
                false,
                Page::Private,
            )
            .await?;
            return Ok(First::Answered);
        }
    }
    if method == "GET" && path == "/api/reach" {
        let bearer = bearer();
        let (status, out) = match sessions {
            Some(api) => api.reach(bearer.as_deref()).await,
            None => (404, String::new()),
        };
        respond_as(
            &mut stream,
            status,
            "application/json",
            out.as_bytes(),
            false,
            Page::Private,
        )
        .await?;
        return Ok(First::Answered);
    }
    if method == "GET" && path == "/api/audit" {
        let bearer = bearer();
        let query = target
            .split_once('?')
            .map_or("", |(_, q)| q.split('#').next().unwrap_or(""));
        let (status, out) = sessions.map_or((404, String::new()), |api| {
            api.audit(bearer.as_deref(), query)
        });
        respond_as(
            &mut stream,
            status,
            "application/json",
            out.as_bytes(),
            false,
            Page::Private,
        )
        .await?;
        return Ok(First::Answered);
    }
    if method != "GET" && !head_only {
        respond(&mut stream, 405, "text/plain", b"", false).await?;
        return Ok(First::Answered);
    }
    match assets.and_then(|a| a.get(path)) {
        Some(a) => {
            // A plugin's frame page (ADR-0114 Amendment A) is the one file framed, by this hub's own window only, under its own
            // policy; every other file keeps the window's headers.
            let page = if path == PLUGIN_FRAME_PATH {
                Page::PluginFrame
            } else {
                Page::App
            };
            // ADR-0088 Amendment A: the window's page may frame previews, each on a port of this same host.
            let host = header("host").unwrap_or_default();
            match (page, sessions.and_then(|api| api.preview_frame_src(&host))) {
                (Page::App, Some(src)) if a.content_type.starts_with("text/html") => {
                    let csp = app_csp(&host, &format!("'self' {src}"));
                    respond_with(
                        &mut stream,
                        200,
                        a.content_type,
                        &a.body,
                        head_only,
                        "DENY",
                        &csp,
                    )
                    .await?
                }
                // The frame page names its own origin beside 'self' when the Host parses (see `plugin_frame_csp`), in its header and
                // in its own `<meta>` (`plugin_frame_page`, t-2295).
                (Page::PluginFrame, _) => {
                    respond_with(
                        &mut stream,
                        200,
                        a.content_type,
                        &plugin_frame_page(&a.body, &host),
                        head_only,
                        "SAMEORIGIN",
                        &plugin_frame_csp(&host),
                    )
                    .await?
                }
                // The window's page connects only to its own WebSocket origin when the Host says it (`app_csp`, W002).
                (Page::App, None) if a.content_type.starts_with("text/html") => {
                    respond_with(
                        &mut stream,
                        200,
                        a.content_type,
                        &a.body,
                        head_only,
                        "DENY",
                        &app_csp(&host, "'self'"),
                    )
                    .await?
                }
                // A file under `assets/` is named by its content's hash (vite), so a browser keeps it for good and asks again only
                // for a new name, which a new index.html brings; anything else is asked for again each time (t-6524). A file stored
                // deflated goes out in a gzip frame to a browser that accepts it, and any other file's answer names the header too,
                // so a cache never hands one browser's form to another.
                _ => {
                    let page = if hashed_asset(path) {
                        Page::Hashed
                    } else {
                        Page::App
                    };
                    let gzip = if accepts_gzip(header_values(&text, "accept-encoding")) {
                        assets.and_then(|a| a.get_gzip(path))
                    } else {
                        None
                    };
                    let (body, extra) = match &gzip {
                        Some(g) => (
                            &g.body,
                            "Content-Encoding: gzip\r\nVary: Accept-Encoding\r\n",
                        ),
                        None => (&a.body, "Vary: Accept-Encoding\r\n"),
                    };
                    respond_extra(
                        &mut stream,
                        200,
                        a.content_type,
                        body,
                        head_only,
                        page,
                        extra,
                    )
                    .await?
                }
            }
        }
        None => respond(&mut stream, 404, "text/plain", b"not found", head_only).await?,
    }
    Ok(First::Answered)
}

/// The frame page's own origin, for its policy's `script-src` and `style-src`: `https://H[:P] http://H[:P]` from the request's `Host`,
/// or `None` when it does not parse strictly. A sandboxed frame's origin is opaque, and an engine may then match `'self'` to nothing
/// (WebKitGTK 2.52 does: the frame's own loader is refused and no plugin runs, t-318); the origin written out matches the page's address
/// in every engine. The hub cannot tell the scheme (a browser comes over https, the desktop app's page is http on its loopback tunnel),
/// so both are named; mixed-content rules keep the http one from loading into an https page. Only the strict host name of
/// `preview_gate::host_name_of` (letters, digits and `.-[]:`, at most 253 bytes; a `:` only inside an IPv6 literal's brackets) and a
/// port of 1 to 65535 in plain digits pass, so nothing from `Host` reaches the header unchecked (no `;`, space, quote or `*`).
fn frame_origins(host: &str) -> Option<String> {
    host_authority(host).map(|a| format!("https://{a} http://{a}"))
}

/// `H[:P]` from a request's `Host`, checked as [`frame_origins`] says (the strict name and a port of 1 to 65535), or `None`.
fn host_authority(host: &str) -> Option<String> {
    let host = host.trim();
    let name = crate::preview_gate::host_name_of(host)?;
    let bracketed = name.len() > 2 && name.starts_with('[') && name.ends_with(']');
    if bracketed {
        let inner = &name[1..name.len() - 1];
        if !inner.contains(':')
            || !inner
                .bytes()
                .all(|b| b.is_ascii_hexdigit() || matches!(b, b':' | b'.'))
        {
            return None;
        }
    } else if name.bytes().any(|b| matches!(b, b':' | b'[' | b']')) {
        return None;
    }
    // `host_name_of` takes the name from the front of the trimmed value, so what follows it is the port, if any.
    let port = match host.get(name.len()..)? {
        "" => String::new(),
        rest => {
            let digits = rest.strip_prefix(':')?;
            if digits.is_empty() || digits.len() > 5 || !digits.bytes().all(|b| b.is_ascii_digit())
            {
                return None;
            }
            match digits.parse::<u16>() {
                Ok(p) if p > 0 => format!(":{p}"),
                _ => return None,
            }
        }
    };
    Some(format!("{name}{port}"))
}

/// t-583 W002: the window page's policy for a request with `host`: [`APP_CSP`] whose `connect-src` names the page's own WebSocket
/// origins, `'self' wss://A ws://A` ([`host_authority`]), instead of any `ws:` and `wss:` host, and whose `frame-src` is `frames`. The
/// hub cannot tell the scheme, so both are named (mixed-content rules keep `ws:` from an https page). A Host that does not parse, or that
/// is a loopback name, keeps `ws: wss:`: behind a proxy that kept the target's Host (`localhost:7443`, nginx's default) the browser's
/// address is another one, and the desktop app's tunnel and a browser on the hub's own machine are loopback anyway.
fn app_csp(host: &str, frames: &str) -> String {
    let connect = host_authority(host)
        .filter(|a| {
            let name = a
                .rsplit_once(':')
                .filter(|(_, p)| p.bytes().all(|b| b.is_ascii_digit()))
                .map_or(a.as_str(), |(n, _)| n);
            !crate::proxy::loopback_name(name.trim_start_matches('[').trim_end_matches(']'))
        })
        .map_or_else(
            || "connect-src 'self' ws: wss:".to_string(),
            |a| format!("connect-src 'self' wss://{a} ws://{a}"),
        );
    APP_CSP
        .replacen("connect-src 'self' ws: wss:", &connect, 1)
        .replacen("frame-src 'self';", &format!("frame-src {frames};"), 1)
}

/// The frame page's policy for a request with `host`: [`PLUGIN_FRAME_CSP`] with the page's own origin ([`frame_origins`]) beside `'self'`
/// in `script-src` and `style-src`, every other directive as it is; exactly [`PLUGIN_FRAME_CSP`] when the host does not parse.
fn plugin_frame_csp(host: &str) -> String {
    match frame_origins(host) {
        Some(o) => PLUGIN_FRAME_CSP
            .replacen(
                "script-src 'self' blob:",
                &format!("script-src 'self' {o} blob:"),
                1,
            )
            .replacen(
                "style-src 'self' blob:",
                &format!("style-src 'self' {o} blob:"),
                1,
            ),
        None => PLUGIN_FRAME_CSP.to_string(),
    }
}

/// The start of the frame page's own policy (`apps/web/public/plugin-frame.html`), up to its value.
const META_CSP: &str = "<meta http-equiv=\"Content-Security-Policy\" content=\"";

/// t-2295: the frame page as served to a request with `host`. A browser applies the page's `<meta>` policy as well as the header's,
/// so the `<meta>` is written from the same source: [`plugin_frame_csp`] without `sandbox` and `frame-ancestors`, which only a header
/// can say. Before, the `<meta>` named only `'self'`, which WebKitGTK 2.52 matches to nothing in an opaque frame, and it refused the
/// frame's loader that the header allowed. The value holds no `"`, `&` or `<` ([`frame_origins`] lets none through), so it stays one
/// attribute. Only the first such `<meta>` is written; a page without one, or with one not closed, is served as it is (the header
/// still holds).
fn plugin_frame_page<'a>(body: &'a [u8], host: &str) -> std::borrow::Cow<'a, [u8]> {
    let marker = META_CSP.as_bytes();
    let Some(start) = body
        .windows(marker.len())
        .position(|w| w == marker)
        .map(|i| i + marker.len())
    else {
        return std::borrow::Cow::Borrowed(body);
    };
    let Some(len) = body[start..].iter().position(|&b| b == b'"') else {
        return std::borrow::Cow::Borrowed(body);
    };
    let csp = plugin_frame_csp(host);
    let meta: Vec<&str> = csp
        .split("; ")
        .filter(|d| !d.starts_with("sandbox ") && !d.starts_with("frame-ancestors "))
        .collect();
    let meta = meta.join("; ");
    let mut out = Vec::with_capacity(body.len() + meta.len());
    out.extend_from_slice(&body[..start]);
    out.extend_from_slice(meta.as_bytes());
    out.extend_from_slice(&body[start + len..]);
    std::borrow::Cow::Owned(out)
}

/// The page a plugin's sandboxed frame shows (ADR-0114 decision 2 and Amendment A), from the web app's files.
pub const PLUGIN_FRAME_PATH: &str = "/plugin-frame.html";

/// The window's page policy. The only frame it shows is its own plugin frame page (`frame-src 'self'`): every other page of the hub
/// refuses to be framed (`X-Frame-Options: DENY`, `frame-ancestors 'none'`). t-5245: the window uses no `<object>` or `<embed>`, no
/// `<base>` and no form that submits (each `<form>` handles its own submit), so markup that ever reached the page could neither load a
/// plugin, move the page's relative addresses nor post a form elsewhere; `base-uri` and `form-action` do not fall back on `default-src`.
const APP_CSP: &str = "default-src 'self'; connect-src 'self' ws: wss:; style-src 'self' 'unsafe-inline'; img-src 'self' data:; \
                       frame-src 'self'; frame-ancestors 'none'; object-src 'none'; base-uri 'none'; form-action 'none'";

/// The plugin frame page's own policy: opaque even when opened on its own (`sandbox allow-scripts`), the window's loader and the
/// blobs it makes inside the frame, no connection to anywhere (WebSocket included; WebRTC too where the engine enforces `webrtc`,
/// and the loader takes it away everywhere), no frames, forms or base, and framed only by this hub's own pages. `apps/web/src/plugins/panel.test.tsx` holds `frameDoc.ts` `FRAME_POLICY` equal to it.
const PLUGIN_FRAME_CSP: &str = "sandbox allow-scripts; default-src 'none'; script-src 'self' blob:; \
                                style-src 'self' blob: 'unsafe-inline'; img-src blob: data:; font-src blob:; connect-src 'none'; \
                                frame-src 'none'; form-action 'none'; base-uri 'none'; webrtc 'block'; frame-ancestors 'self'";

/// Which headers an answer carries.
#[derive(Clone, Copy)]
enum Page {
    App,
    /// A file of the window under `assets/`, named by its content's hash: as `App`, and kept by a browser for good (t-6524).
    Hashed,
    PluginFrame,
    /// An answer that names the person's sessions or the audit trail, or carries a credential (a session token, a preview ticket, a
    /// passkey's or the password's answer): as `App`, and never stored by a browser or a proxy cache.
    Private,
}

/// A path under the web app's `assets/` folder, where vite writes every file under a name carrying its content's hash. Read through
/// [`safe_relative`], as the file itself is: `//assets/x.js` is that file, and nothing outside the folder counts.
fn hashed_asset(path: &str) -> bool {
    safe_relative(path).is_some_and(|rel| {
        let mut parts = rel.components();
        parts.next() == Some(Component::Normal("assets".as_ref())) && parts.next().is_some()
    })
}

/// Whether `Accept-Encoding` lists gzip (or `x-gzip`) with a weight above zero (RFC 9110 §12.5.3). `*` is not taken for it: a
/// browser that wants gzip names it.
fn accepts_gzip<'a>(values: impl Iterator<Item = &'a str>) -> bool {
    values.flat_map(|v| v.split(',')).any(|item| {
        let mut parts = item.split(';');
        let coding = parts.next().unwrap_or_default().trim();
        if !coding.eq_ignore_ascii_case("gzip") && !coding.eq_ignore_ascii_case("x-gzip") {
            return false;
        }
        // A weight of zero (`q=0`, `q=0.000`) refuses it; any other weight, or none, accepts it.
        !parts.any(|p| {
            p.trim().split_once('=').is_some_and(|(k, v)| {
                k.trim().eq_ignore_ascii_case("q")
                    && v.trim().parse::<f32>().is_ok_and(|q| q <= 0.0)
            })
        })
    })
}

fn find(hay: &[u8], needle: &[u8]) -> Option<usize> {
    hay.windows(needle.len()).position(|w| w == needle)
}

async fn respond<S: AsyncWrite + Unpin>(
    stream: &mut S,
    status: u16,
    content_type: &str,
    body: &[u8],
    head_only: bool,
) -> io::Result<()> {
    respond_as(stream, status, content_type, body, head_only, Page::App).await
}

async fn respond_with<S: AsyncWrite + Unpin>(
    stream: &mut S,
    status: u16,
    content_type: &str,
    body: &[u8],
    head_only: bool,
    frame_options: &str,
    csp: &str,
) -> io::Result<()> {
    let head = format!(
        "HTTP/1.1 {status} OK\r\nContent-Type: {content_type}\r\nContent-Length: {}\r\n\
         X-Content-Type-Options: nosniff\r\nX-Frame-Options: {frame_options}\r\nReferrer-Policy: no-referrer\r\n\
         Content-Security-Policy: {csp}\r\nCache-Control: no-cache\r\nConnection: close\r\n\r\n",
        body.len()
    );
    stream.write_all(head.as_bytes()).await?;
    if !head_only {
        stream.write_all(body).await?;
    }
    stream.shutdown().await
}

async fn respond_as<S: AsyncWrite + Unpin>(
    stream: &mut S,
    status: u16,
    content_type: &str,
    body: &[u8],
    head_only: bool,
    page: Page,
) -> io::Result<()> {
    respond_extra(stream, status, content_type, body, head_only, page, "").await
}

/// [`respond_as`] with `extra` header lines (each ending in CR LF) after the fixed ones.
async fn respond_extra<S: AsyncWrite + Unpin>(
    stream: &mut S,
    status: u16,
    content_type: &str,
    body: &[u8],
    head_only: bool,
    page: Page,
    extra: &str,
) -> io::Result<()> {
    let reason = match status {
        200 => "OK",
        400 => "Bad Request",
        401 => "Unauthorized",
        403 => "Forbidden",
        409 => "Conflict",
        500 => "Internal Server Error",
        503 => "Service Unavailable",
        404 => "Not Found",
        405 => "Method Not Allowed",
        421 => "Misdirected Request",
        413 => "Payload Too Large",
        429 => "Too Many Requests",
        _ => "Request Header Fields Too Large",
    };
    // The app talks only to its own origin; nothing is sniffed or loaded from elsewhere, and nothing is framed but the plugin frame
    // page, by this hub's own window (ADR-0114 Amendment A).
    let (frame_options, csp) = match page {
        Page::App | Page::Hashed | Page::Private => ("DENY", APP_CSP),
        Page::PluginFrame => ("SAMEORIGIN", PLUGIN_FRAME_CSP),
    };
    let cache = match page {
        Page::Private => "private, no-store",
        Page::Hashed => "public, max-age=31536000, immutable",
        Page::App | Page::PluginFrame => "no-cache",
    };
    let head = format!(
        "HTTP/1.1 {status} {reason}\r\nContent-Type: {content_type}\r\nContent-Length: {}\r\n\
         X-Content-Type-Options: nosniff\r\nX-Frame-Options: {frame_options}\r\nReferrer-Policy: no-referrer\r\n\
         Content-Security-Policy: {csp}\r\nCache-Control: {cache}\r\n{extra}Connection: close\r\n\r\n",
        body.len()
    );
    stream.write_all(head.as_bytes()).await?;
    if !head_only {
        stream.write_all(body).await?;
    }
    stream.shutdown().await
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests {
    use super::*;

    /// N2d: the install manifest's two colours are Nightfall's dark `ground`, read from the web's own vectors file (never a copy),
    /// the same value the page names as its `theme-color`.
    #[test]
    fn the_manifest_colours_are_the_dark_ground() {
        let vectors: serde_json::Value = serde_json::from_str(include_str!(
            "../../../apps/web/src/themes/derived.vectors.json"
        ))
        .unwrap();
        let ground = vectors
            .as_array()
            .unwrap()
            .iter()
            .find(|r| r["name"] == "nightfall" && r["scheme"] == "dark")
            .unwrap()["derived"]["ground"]
            .clone();
        let m: serde_json::Value = serde_json::from_slice(&manifest("Name")).unwrap();
        assert_eq!(m["background_color"], ground);
        assert_eq!(m["theme_color"], ground);
        let page = include_str!("../../../apps/web/index.html");
        let g = ground.as_str().unwrap();
        assert!(
            page.contains(&format!(r#"<meta name="theme-color" content="{g}" />"#)),
            "{g}"
        );
    }

    struct EmptySessions;

    impl SessionApi for EmptySessions {
        fn sign_in<'a>(&'a self, _req: &'a SignInRequest<'a>) -> SessionReply<'a, SignInReply> {
            Box::pin(async { SignInReply::Failed })
        }
    }

    struct EndSessions;

    impl SessionApi for EndSessions {
        fn sign_in<'a>(&'a self, _req: &'a SignInRequest<'a>) -> SessionReply<'a, SignInReply> {
            Box::pin(async { SignInReply::Failed })
        }

        fn end(&self, bearer: &str) -> u16 {
            if bearer == "good" {
                200
            } else {
                401
            }
        }
    }

    struct SignInSessions;

    impl SessionApi for SignInSessions {
        fn sign_in<'a>(&'a self, _req: &'a SignInRequest<'a>) -> SessionReply<'a, SignInReply> {
            Box::pin(async { SignInReply::Token("token".to_string()) })
        }
    }

    /// ADR-0067 Amendment A, A5.1: the browser pairing routes. The poll token is read from `x-agora-poll` (never the URL), the session
    /// token goes out in `x-agora-session` on the one answer that carries it, and no answer is stored.
    #[tokio::test]
    async fn the_browser_pairing_routes_read_the_token_from_a_header_and_send_the_session_in_its_own_one(
    ) {
        use std::sync::Mutex;
        struct Pairs(Mutex<Vec<String>>);
        impl SessionApi for Pairs {
            fn sign_in<'a>(&'a self, _req: &'a SignInRequest<'a>) -> SessionReply<'a, SignInReply> {
                Box::pin(async { SignInReply::Failed })
            }
            fn pair_browser(&self, op: BrowserPairOp<'_>, client: &Client) -> BrowserPairReply {
                let line = match op {
                    BrowserPairOp::Ask { name, device } => match device {
                        None => format!("ask {name} {:?}", client.addr),
                        Some(d) => format!("ask {name} {:?} device {d}", client.addr),
                    },
                    BrowserPairOp::Poll { id, token } => format!("poll {id} {token}"),
                    BrowserPairOp::Cancel { id, token } => format!("cancel {id} {token}"),
                };
                self.0.lock().unwrap().push(line);
                match op {
                    BrowserPairOp::Poll {
                        token: "approved", ..
                    } => BrowserPairReply {
                        status: 200,
                        body: r#"{"pending":false,"outcome":"approved"}"#.into(),
                        session: Some("SESSIONTOKEN".into()),
                        retry_after: None,
                    },
                    BrowserPairOp::Poll { token: "slow", .. } => BrowserPairReply {
                        status: 429,
                        body: r#"{"error":"pair.limit"}"#.into(),
                        session: None,
                        retry_after: Some(2),
                    },
                    _ => BrowserPairReply {
                        status: 200,
                        body: r#"{"pending":true}"#.into(),
                        session: None,
                        retry_after: None,
                    },
                }
            }
        }
        async fn run(api: &Pairs, request: &str) -> String {
            let (mut c, s) = tokio::io::duplex(1 << 16);
            c.write_all(request.as_bytes()).await.unwrap();
            route(s, Some("203.0.113.9".parse().unwrap()), None, Some(api))
                .await
                .unwrap();
            let mut out = Vec::new();
            c.shutdown().await.unwrap();
            c.read_to_end(&mut out).await.unwrap();
            String::from_utf8_lossy(&out).to_string()
        }
        let api = Pairs(Mutex::new(Vec::new()));
        let body = r#"{"name":"Chrome on Mac"}"#;
        let ask = format!(
            "POST /api/pair/browser HTTP/1.1\r\nHost: h\r\nContent-Type: application/json\r\nContent-Length: {}\r\n\r\n{body}",
            body.len()
        );
        let out = run(&api, &ask).await;
        assert!(out.starts_with("HTTP/1.1 200"), "{out}");
        assert!(out.contains("no-store"), "never stored: {out}");
        assert!(
            !out.to_ascii_lowercase().contains("x-agora-session"),
            "{out}"
        );
        // A name that is not text: refused before the API sees it.
        let bad = "POST /api/pair/browser HTTP/1.1\r\nHost: h\r\nContent-Length: 2\r\n\r\n{}";
        assert!(run(&api, bad).await.starts_with("HTTP/1.1 400"));
        let id = "0123456789abcdef0123456789abcdef";
        let poll = |token: &str| {
            format!(
                "GET /api/pair/browser/{id} HTTP/1.1\r\nHost: h\r\nx-agora-poll: {token}\r\n\r\n"
            )
        };
        let out = run(&api, &poll("approved")).await;
        assert!(out.starts_with("HTTP/1.1 200"), "{out}");
        assert!(out.contains("x-agora-session: SESSIONTOKEN\r\n"), "{out}");
        assert!(out.contains("no-store"), "{out}");
        assert!(
            !out.split("\r\n\r\n")
                .nth(1)
                .unwrap_or("")
                .contains("SESSIONTOKEN"),
            "not in the body: {out}"
        );
        let out = run(&api, &poll("pending")).await;
        assert!(
            !out.to_ascii_lowercase().contains("x-agora-session"),
            "{out}"
        );
        let out = run(&api, &poll("slow")).await;
        assert!(
            out.starts_with("HTTP/1.1 429") && out.contains("Retry-After: 2"),
            "{out}"
        );
        // A token in the URL is not a token: the API is asked with an empty one.
        let in_url =
            format!("GET /api/pair/browser/{id}?token=approved HTTP/1.1\r\nHost: h\r\n\r\n");
        let out = run(&api, &in_url).await;
        assert!(
            !out.to_ascii_lowercase().contains("x-agora-session"),
            "{out}"
        );
        let cancel =
            format!("DELETE /api/pair/browser/{id} HTTP/1.1\r\nHost: h\r\nx-agora-poll: t\r\n\r\n");
        assert!(run(&api, &cancel).await.starts_with("HTTP/1.1 200"));
        let seen = api.0.lock().unwrap().clone();
        assert_eq!(seen[0], "ask Chrome on Mac Some(203.0.113.9)");
        // ADR-0067 Amendment A5.2: the request's `device` goes to the API as it came, for the pairing path to check.
        let with_device = r#"{"name":"Edge","device":{"deviceId":"web-1"}}"#;
        let ask = format!(
            "POST /api/pair/browser HTTP/1.1\r\nHost: h\r\nContent-Type: application/json\r\nContent-Length: {}\r\n\r\n{with_device}",
            with_device.len()
        );
        assert!(run(&api, &ask).await.starts_with("HTTP/1.1 200"));
        let seen_now = api.0.lock().unwrap().clone();
        assert!(
            seen_now.contains(
                &"ask Edge Some(203.0.113.9) device {\"deviceId\":\"web-1\"}".to_string()
            ),
            "{seen_now:?}"
        );
        assert!(seen.contains(&format!("poll {id} approved")), "{seen:?}");
        assert!(
            seen.contains(&format!("poll {id} ")),
            "empty token when only in the URL: {seen:?}"
        );
        assert!(seen.contains(&format!("cancel {id} t")), "{seen:?}");
        // Without sessions the routes are 404.
        let (mut c, s) = tokio::io::duplex(1 << 16);
        c.write_all(poll("x").as_bytes()).await.unwrap();
        route(s, None, None, None).await.unwrap();
        c.shutdown().await.unwrap();
        let mut out = Vec::new();
        c.read_to_end(&mut out).await.unwrap();
        assert!(String::from_utf8_lossy(&out).starts_with("HTTP/1.1 404"));
    }

    #[test]
    fn paths_cannot_leave_the_root() {
        assert_eq!(safe_relative("/a/b.js"), Some(PathBuf::from("a/b.js")));
        assert_eq!(safe_relative("/"), Some(PathBuf::new()));
        for bad in [
            "/../etc/passwd",
            "/a/../../x",
            "/a\\b",
            "/C:/x",
            "/%2e%2e/x",
        ] {
            let r = safe_relative(bad);
            assert!(
                r.as_ref()
                    .is_none_or(|p| p.components().all(|c| matches!(c, Component::Normal(_)))),
                "{bad}"
            );
        }
        assert_eq!(safe_relative("/../etc/passwd"), None);
        assert_eq!(safe_relative("/a/../../x"), None);
    }

    #[test]
    fn a_directory_serves_files_and_falls_back_to_the_shell_for_routes() {
        let dir = std::env::temp_dir().join(format!("agora-web-{}", std::process::id()));
        std::fs::create_dir_all(dir.join("assets")).unwrap();
        std::fs::write(dir.join("index.html"), "shell").unwrap();
        std::fs::write(dir.join("assets/app.js"), "js").unwrap();
        let a = DirAssets::new(&dir);
        assert_eq!(a.get("/").unwrap().body, b"shell");
        assert_eq!(
            a.get("/assets/app.js").unwrap().content_type,
            "text/javascript; charset=utf-8"
        );
        assert_eq!(a.get("/agents/42").unwrap().body, b"shell");
        assert!(a.get("/assets/missing.js").is_none());
        assert!(a.get("/../x").is_none());
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn embedded_assets_follow_the_same_rules() {
        static FILES: &[(&str, &[u8])] = &[("index.html", b"shell"), ("assets/app.js", b"js")];
        let a = EmbeddedAssets(FILES);
        assert_eq!(a.get("/").unwrap().body, b"shell");
        assert_eq!(a.get("/assets/app.js").unwrap().body, b"js");
        assert_eq!(a.get("/agents/7").unwrap().body, b"shell");
        assert!(a.get("/assets/nope.js").is_none());
        assert!(a.get("/../index.html").is_none());
    }

    fn deflate(raw: &[u8]) -> Vec<u8> {
        use std::io::Write as _;
        let mut e = flate2::write::DeflateEncoder::new(Vec::new(), flate2::Compression::best());
        e.write_all(raw).unwrap();
        e.finish().unwrap()
    }

    fn packed(name: &'static str, raw: &[u8], len: usize) -> PackedFile {
        PackedFile {
            name,
            deflated: true,
            len,
            bytes: Box::leak(deflate(raw).into_boxed_slice()),
        }
    }

    #[test]
    fn packed_assets_serve_the_built_bytes_whether_stored_deflated_or_raw() {
        // t-4458: the web app is stored deflated; what is served must be the built file byte for byte, every time.
        let js: Vec<u8> = (0..200_000u32)
            .flat_map(|i| (i % 251).to_le_bytes())
            .collect();
        let files: &'static [PackedFile] = Box::leak(Box::new([
            packed("index.html", b"<!doctype html>shell", 20),
            packed("assets/app.js", &js, js.len()),
            PackedFile {
                name: "icon.png",
                deflated: false,
                len: 3,
                bytes: b"png",
            },
        ]));
        let a = PackedAssets::new(files);
        assert_eq!(a.get("/").unwrap().body, b"<!doctype html>shell");
        for _ in 0..2 {
            let got = a.get("/assets/app.js").unwrap();
            assert_eq!(got.body, js);
            assert_eq!(got.content_type, "text/javascript; charset=utf-8");
        }
        assert_eq!(a.get("/icon.png").unwrap().body, b"png");
        assert_eq!(a.get("/agents/7").unwrap().body, b"<!doctype html>shell");
        assert!(a.get("/assets/nope.js").is_none());
        assert!(a.get("/../index.html").is_none());
    }

    fn gunzip(bytes: &[u8]) -> std::io::Result<Vec<u8>> {
        use std::io::Read as _;
        let mut out = Vec::new();
        flate2::read::GzDecoder::new(bytes).read_to_end(&mut out)?;
        Ok(out)
    }

    /// A packed app as the binary holds it: the shell, a hashed script and an icon stored deflated, a picture stored raw.
    fn packed_app(js: &[u8]) -> PackedAssets {
        let files: &'static [PackedFile] = Box::leak(Box::new([
            packed("index.html", b"<!doctype html>shell", 20),
            packed("assets/app-AbC123.js", js, js.len()),
            packed("icon.svg", b"<svg><svg><svg><svg></svg>", 26),
            PackedFile {
                name: "assets/oak-Xy9.png",
                deflated: false,
                len: 3,
                bytes: b"png",
            },
            PackedFile {
                name: "assets/torn-1.js",
                deflated: true,
                len: 4,
                bytes: b"\xff\x00",
            },
        ]));
        PackedAssets::new(files)
    }

    fn script() -> Vec<u8> {
        (0..200_000u32)
            .flat_map(|i| (i % 251).to_le_bytes())
            .collect()
    }

    #[test]
    fn a_deflated_file_is_given_as_gzip_that_decodes_to_the_built_bytes() {
        // t-6524: the stored deflate stream in a gzip frame; a browser checks the trailer's CRC-32 and length.
        let js = script();
        let a = packed_app(&js);
        for _ in 0..2 {
            let gz = a.get_gzip("/assets/app-AbC123.js").unwrap();
            assert_eq!(gz.content_type, "text/javascript; charset=utf-8");
            assert!(gz.body.len() < js.len() / 4, "{}", gz.body.len());
            assert_eq!(gunzip(&gz.body).unwrap(), js);
        }
        assert_eq!(
            gunzip(&a.get_gzip("//icon.svg").unwrap().body).unwrap(),
            b"<svg><svg><svg><svg></svg>"
        );
        // Stored raw, torn, missing, the shell's fallback and a path that leaves the root: no gzip form.
        for path in [
            "/assets/oak-Xy9.png",
            "/assets/torn-1.js",
            "/assets/nope.js",
            "/",
            "/route",
            "/assets/../index.html",
        ] {
            assert!(a.get_gzip(path).is_none(), "{path}");
        }
        assert!(a.get("/assets/torn-1.js").is_none());
        // The manifest is the hub's own answer, never a folder's file.
        let i = Installable {
            inner: Arc::new(packed_app(&js)),
            manifest: manifest("Name"),
        };
        assert!(i.get_gzip("/manifest.webmanifest").is_none());
        assert_eq!(
            gunzip(&i.get_gzip("/assets/app-AbC123.js").unwrap().body).unwrap(),
            js
        );
    }

    #[test]
    fn gzip_is_taken_only_when_accept_encoding_names_it_with_a_weight() {
        for yes in [
            "gzip",
            "gzip, deflate, br, zstd",
            "br;q=1.0, GZIP;q=0.5",
            "x-gzip",
            "deflate,gzip",
            "gzip;q=1",
        ] {
            assert!(accepts_gzip(std::iter::once(yes)), "{yes}");
        }
        assert!(accepts_gzip(["br", "gzip"].into_iter()));
        for no in [
            "",
            "identity",
            "br, deflate",
            "*",
            "gzip;q=0",
            "gzip; q=0.000",
            "gzipx",
            "br;q=0.5,gzip;Q=0",
        ] {
            assert!(!accepts_gzip(std::iter::once(no)), "{no}");
        }
    }

    async fn ask_bytes(req: &str, assets: &dyn Assets) -> (String, Vec<u8>) {
        let (mut c, s) = tokio::io::duplex(1 << 20);
        c.write_all(req.as_bytes()).await.unwrap();
        route(s, None, Some(assets), None).await.unwrap();
        let mut out = Vec::new();
        c.read_to_end(&mut out).await.unwrap();
        let at = find(&out, b"\r\n\r\n").unwrap();
        (
            String::from_utf8_lossy(&out[..at + 2]).into_owned(),
            out[at + 4..].to_vec(),
        )
    }

    const HASHED_CACHE: &str = "public, max-age=31536000, immutable";

    #[tokio::test]
    async fn hashed_files_are_kept_for_good_and_go_gzip_to_a_browser_that_asks() {
        // t-6524: the window's 4.5 MB script was sent raw and no-cache on every load. A file under `assets/` is now kept for good, and
        // a file stored deflated goes out gzip when the browser accepts it.
        let js = script();
        let a = packed_app(&js);
        let get = |path: &str, accept: Option<&str>| {
            let accept = accept
                .map(|v| format!("Accept-Encoding: {v}\r\n"))
                .unwrap_or_default();
            format!("GET {path} HTTP/1.1\r\nHost: h\r\n{accept}\r\n")
        };
        let (head, body) =
            ask_bytes(&get("/assets/app-AbC123.js", Some("gzip, deflate, br")), &a).await;
        assert!(head.starts_with("HTTP/1.1 200 OK\r\n"), "{head}");
        assert!(
            head.contains(&APP_HEADERS.replace("no-cache", HASHED_CACHE)),
            "{head}"
        );
        assert!(
            head.contains("Content-Encoding: gzip\r\nVary: Accept-Encoding\r\n"),
            "{head}"
        );
        assert!(
            head.contains(&format!("Content-Length: {}\r\n", body.len())),
            "{head}"
        );
        assert_eq!(gunzip(&body).unwrap(), js);
        // HEAD: the same headers, no body.
        let (head2, body2) = ask_bytes(
            &get("/assets/app-AbC123.js", Some("gzip")).replacen("GET", "HEAD", 1),
            &a,
        )
        .await;
        assert_eq!(head2, head);
        assert!(body2.is_empty());
        // No gzip asked for, or refused: the bytes as built, still kept for good, still naming the header.
        for accept in [None, Some("identity"), Some("gzip;q=0, br")] {
            let (head, body) = ask_bytes(&get("/assets/app-AbC123.js", accept), &a).await;
            assert!(!head.contains("Content-Encoding"), "{accept:?}: {head}");
            assert!(
                head.contains("Vary: Accept-Encoding\r\n"),
                "{accept:?}: {head}"
            );
            assert!(head.contains(HASHED_CACHE), "{accept:?}: {head}");
            assert_eq!(body, js, "{accept:?}");
        }
        // Stored raw (a picture deflate did not shrink): kept for good, never gzip.
        let (head, body) = ask_bytes(&get("/assets/oak-Xy9.png", Some("gzip")), &a).await;
        assert!(
            head.contains(HASHED_CACHE) && !head.contains("Content-Encoding"),
            "{head}"
        );
        assert_eq!(body, b"png");
        // Not hashed: asked for again each time, whether gzip or not.
        let (head, body) = ask_bytes(&get("/icon.svg", Some("gzip")), &a).await;
        assert!(
            head.contains("Cache-Control: no-cache\r\n") && head.contains("Content-Encoding: gzip"),
            "{head}"
        );
        assert_eq!(gunzip(&body).unwrap(), b"<svg><svg><svg><svg></svg>");
        // The shell, wherever it is answered (a route, a missing name under `assets/` without an extension), is never kept nor gzip,
        // and a missing hashed name is a plain 404.
        for path in [
            "/",
            "/index.html",
            "/route",
            "/assets/missing",
            "/assets",
            "//assets",
        ] {
            let (head, body) = ask_bytes(&get(path, Some("gzip")), &a).await;
            assert!(
                head.contains("Cache-Control: no-cache\r\n"),
                "{path}: {head}"
            );
            assert!(
                !head.contains("immutable") && !head.contains("Content-Encoding"),
                "{path}: {head}"
            );
            assert_eq!(body, b"<!doctype html>shell", "{path}");
        }
        for path in ["/assets/nope.js", "/assets/torn-1.js"] {
            let (head, _) = ask_bytes(&get(path, Some("gzip")), &a).await;
            assert!(
                head.starts_with("HTTP/1.1 404") && head.contains("Cache-Control: no-cache\r\n"),
                "{path}: {head}"
            );
            assert!(!head.contains("immutable"), "{path}: {head}");
        }
        // A folder on disk (`--web DIR`) has no stored gzip: raw, still kept for good under `assets/`.
        let dir = std::env::temp_dir().join(format!("agora-web-gz-{}", std::process::id()));
        std::fs::create_dir_all(dir.join("assets")).unwrap();
        std::fs::write(dir.join("index.html"), b"shell").unwrap();
        std::fs::write(dir.join("assets/x-1.js"), b"js").unwrap();
        let (head, body) =
            ask_bytes(&get("/assets/x-1.js", Some("gzip")), &DirAssets::new(&dir)).await;
        assert!(
            head.contains(HASHED_CACHE) && !head.contains("Content-Encoding"),
            "{head}"
        );
        assert_eq!(body, b"js");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn hashed_means_a_file_inside_the_assets_folder() {
        for yes in [
            "/assets/a.js",
            "//assets/a.js",
            "/./assets/a-1.css",
            "/assets/x/y.js",
        ] {
            assert!(hashed_asset(yes), "{yes}");
        }
        for no in [
            "/",
            "/assets",
            "/assets/",
            "/index.html",
            "/icon.svg",
            "/a/assets/x.js",
            "/assets/../x.js",
            "/Assets/x.js",
        ] {
            assert!(!hashed_asset(no), "{no}");
        }
    }

    #[test]
    fn a_packed_file_that_does_not_inflate_to_its_length_is_missing() {
        let files: &'static [PackedFile] = Box::leak(Box::new([
            packed("short.js", b"0123456789", 11),
            packed("long.js", b"0123456789", 9),
            PackedFile {
                name: "torn.js",
                deflated: true,
                len: 4,
                bytes: b"\xff\x00",
            },
        ]));
        let a = PackedAssets::new(files);
        assert!(a.get("/short.js").is_none());
        assert!(a.get("/long.js").is_none());
        assert!(a.get("/torn.js").is_none());
    }

    #[test]
    fn the_manifest_is_answered_by_the_hub_and_everything_else_by_the_folder() {
        static FILES: &[(&str, &[u8])] = &[("index.html", b"shell")];
        let a = Installable {
            inner: Arc::new(EmbeddedAssets(FILES)),
            manifest: manifest("Name"),
        };
        let m = a.get("/manifest.webmanifest").unwrap();
        assert_eq!(m.content_type, "application/manifest+json");
        let v: serde_json::Value = serde_json::from_slice(&m.body).unwrap();
        assert_eq!(
            (v["name"].as_str(), v["display"].as_str()),
            (Some("Name"), Some("standalone"))
        );
        // ADR-0067 rung 2: launchers that cannot use the SVG get PNGs, one of them maskable.
        let icons = v["icons"].as_array().unwrap();
        for (src, sizes, purpose) in [
            ("/icon-192.png", "192x192", "any"),
            ("/icon-512.png", "512x512", "any"),
            ("/icon-maskable-512.png", "512x512", "maskable"),
        ] {
            assert!(
                icons
                    .iter()
                    .any(|i| i["src"] == src && i["sizes"] == sizes && i["purpose"] == purpose),
                "{src}"
            );
        }
        assert_eq!(a.get("/").unwrap().body, b"shell");
    }

    // The window's headers, exactly: framed by no one, framing only the hub's own plugin frame page (ADR-0114 Amendment A).
    const APP_HEADERS: &str = "X-Content-Type-Options: nosniff\r\nX-Frame-Options: DENY\r\nReferrer-Policy: no-referrer\r\n\
        Content-Security-Policy: default-src 'self'; connect-src 'self' ws: wss:; style-src 'self' 'unsafe-inline'; \
        img-src 'self' data:; frame-src 'self'; frame-ancestors 'none'; object-src 'none'; base-uri 'none'; form-action 'none'\r\n\
        Cache-Control: no-cache\r\n";
    // The plugin frame page's headers, exactly: opaque even on its own, no network, framed only by the hub's own pages.
    const FRAME_HEADERS: &str = "X-Content-Type-Options: nosniff\r\nX-Frame-Options: SAMEORIGIN\r\nReferrer-Policy: no-referrer\r\n\
        Content-Security-Policy: sandbox allow-scripts; default-src 'none'; script-src 'self' blob:; \
        style-src 'self' blob: 'unsafe-inline'; img-src blob: data:; font-src blob:; connect-src 'none'; frame-src 'none'; \
        form-action 'none'; base-uri 'none'; webrtc 'block'; frame-ancestors 'self'\r\nCache-Control: no-cache\r\n";

    async fn get(path: &str, assets: &dyn Assets) -> String {
        get_from(path, "h", assets).await
    }

    /// The window's headers an answer to Host `h` carries: its HTML page names its own WebSocket origin (W002), every other file has
    /// [`APP_HEADERS`].
    fn app_headers_for_h(out: &str) -> String {
        if out.contains("Content-Type: text/html") {
            APP_HEADERS.replacen(
                "connect-src 'self' ws: wss:",
                "connect-src 'self' wss://h ws://h",
                1,
            )
        } else {
            APP_HEADERS.to_string()
        }
    }

    async fn get_from(path: &str, host: &str, assets: &dyn Assets) -> String {
        let (mut c, s) = tokio::io::duplex(1 << 16);
        let req = format!("GET {path} HTTP/1.1\r\nHost: {host}\r\n\r\n");
        c.write_all(req.as_bytes()).await.unwrap();
        route(s, None, Some(assets), None).await.unwrap();
        let mut out = String::new();
        c.read_to_string(&mut out).await.unwrap();
        out
    }

    /// ADR-0086 step 3: the gated record path answers the record when the hub's sessions give one; any other request under it (no
    /// sessions, a wrong tag) is answered exactly as a path that does not exist: the same bytes.
    #[tokio::test]
    async fn the_record_path_answers_the_record_or_exactly_what_a_missing_path_does() {
        struct Gate;
        impl SessionApi for Gate {
            fn sign_in<'a>(&'a self, _req: &'a SignInRequest<'a>) -> SessionReply<'a, SignInReply> {
                Box::pin(async { SignInReply::Failed })
            }
            fn hub_record(&self, path: &str, _peer: Option<std::net::IpAddr>) -> Option<Vec<u8>> {
                path.ends_with("/good").then(|| b"record".to_vec())
            }
        }
        async fn ask(path: &str, sessions: Option<&dyn SessionApi>) -> Vec<u8> {
            let (mut c, s) = tokio::io::duplex(1 << 16);
            let req = format!("GET {path} HTTP/1.1\r\nHost: h\r\n\r\n");
            c.write_all(req.as_bytes()).await.unwrap();
            route(s, None, None, sessions).await.unwrap();
            let mut out = Vec::new();
            c.read_to_end(&mut out).await.unwrap();
            out
        }
        let good = ask("/.well-known/agora/hub-record/n/good", Some(&Gate)).await;
        let text = String::from_utf8_lossy(&good);
        assert!(text.starts_with("HTTP/1.1 200 OK"), "{text}");
        assert!(
            text.contains("Content-Type: application/x-protobuf"),
            "{text}"
        );
        assert!(good.ends_with(b"record"));
        let missing = ask("/no/such/path", Some(&Gate)).await;
        assert!(String::from_utf8_lossy(&missing).starts_with("HTTP/1.1 404"));
        assert_eq!(
            ask("/.well-known/agora/hub-record/n/bad", Some(&Gate)).await,
            missing
        );
        assert_eq!(
            ask("/.well-known/agora/hub-record/n/good", None).await,
            missing
        );
    }

    #[tokio::test]
    async fn only_the_plugin_frame_page_has_headers_of_its_own() {
        static FILES: &[(&str, &[u8])] = &[
            ("index.html", b"shell"),
            ("plugin-frame.html", b"frame"),
            ("plugin-frame.js", b"loader"),
            ("assets/app.js", b"js"),
        ];
        let a = EmbeddedAssets(FILES);
        // A Host that does not parse: exactly the plain policy.
        let frame = get_from("/plugin-frame.html", "bad host", &a).await;
        assert!(frame.starts_with("HTTP/1.1 200 OK"), "{frame}");
        assert!(frame.contains(FRAME_HEADERS), "{frame}");
        assert!(frame.ends_with("frame"));
        // A Host that parses: the same, with the page's origin beside 'self' in script-src and style-src (t-318).
        let with_origin = FRAME_HEADERS
            .replacen(
                "script-src 'self' blob:",
                "script-src 'self' https://h http://h blob:",
                1,
            )
            .replacen(
                "style-src 'self' blob:",
                "style-src 'self' https://h http://h blob:",
                1,
            );
        assert!(get("/plugin-frame.html", &a).await.contains(&with_origin));
        // A query does not change the path.
        assert!(get("/plugin-frame.html?x=1", &a)
            .await
            .contains(&with_origin));
        for path in [
            "/",
            "/index.html",
            "/plugin-frame.js",
            "/assets/app.js",
            "/plugin-frame.html/",
            "//plugin-frame.html",
            "/a/../plugin-frame.html",
            "/route",
            "/missing.js",
        ] {
            let out = get(path, &a).await;
            // A hashed file under `assets/` is kept for good (t-6524); its other headers are the window's.
            let want = if path.starts_with("/assets/") {
                APP_HEADERS.replace("no-cache", HASHED_CACHE)
            } else {
                app_headers_for_h(&out)
            };
            assert!(out.contains(&want), "{path}: {out}");
            assert!(!out.contains("SAMEORIGIN"), "{path}");
        }
        // Without a frame page among the files, the path is a 404 with the window's headers.
        static NONE: &[(&str, &[u8])] = &[("index.html", b"shell")];
        let out = get("/plugin-frame.html", &EmbeddedAssets(NONE)).await;
        assert!(out.starts_with("HTTP/1.1 404"), "{out}");
        assert!(out.contains(APP_HEADERS), "{out}");
    }

    /// t-2295: the frame page's own `<meta>` policy is written from the header's source. A browser applies both policies, and
    /// WebKitGTK 2.52 matches `'self'` in an opaque frame to nothing, so a `<meta>` naming only `'self'` refused the frame's loader
    /// although the header allowed it (the Linux desktop app drew no plugin). Served, the `<meta>` is the header's policy without what
    /// only a header can say (`sandbox`, `frame-ancestors`); the file itself holds that policy for a Host that does not parse, so the
    /// development server's copy and the hub's never drift apart.
    #[tokio::test]
    async fn the_frame_page_s_own_policy_names_its_origin_as_the_header_does() {
        static PAGE: &str = include_str!("../../../apps/web/public/plugin-frame.html");
        let meta_of = |page: &str| {
            let start = page.find(META_CSP).map(|i| i + META_CSP.len());
            start
                .and_then(|s| page[s..].find('"').map(|n| page[s..s + n].to_string()))
                .unwrap_or_default()
        };
        // The file's own policy is the header's for a Host that does not parse, less what a `<meta>` cannot carry.
        let plain: Vec<&str> = PLUGIN_FRAME_CSP
            .split("; ")
            .filter(|d| !d.starts_with("sandbox ") && !d.starts_with("frame-ancestors "))
            .collect();
        assert_eq!(meta_of(PAGE), plain.join("; "));
        static FILES: &[(&str, &[u8])] = &[
            ("index.html", b"shell"),
            ("plugin-frame.html", PAGE.as_bytes()),
        ];
        let a = EmbeddedAssets(FILES);
        for host in ["127.0.0.1:44879", "hub.example:7443", "[::1]:7443"] {
            let out = get_from("/plugin-frame.html", host, &a).await;
            let (head, body) = out.split_once("\r\n\r\n").unwrap();
            let header = head
                .lines()
                .find_map(|l| l.strip_prefix("Content-Security-Policy: "))
                .unwrap();
            let meta = meta_of(body);
            let want: Vec<&str> = header
                .split("; ")
                .filter(|d| !d.starts_with("sandbox ") && !d.starts_with("frame-ancestors "))
                .collect();
            assert_eq!(meta, want.join("; "), "{host}");
            let origin = frame_origins(host).unwrap();
            assert!(
                meta.contains(&format!("script-src 'self' {origin} blob:")),
                "{host}: {meta}"
            );
            assert!(
                meta.contains(&format!("style-src 'self' {origin} blob:")),
                "{host}: {meta}"
            );
            // Only the policy's value changed; the length the answer states is the page's as served.
            assert_eq!(body.replacen(&meta, &meta_of(PAGE), 1), PAGE, "{host}");
            assert!(
                head.contains(&format!("Content-Length: {}", body.len())),
                "{host}"
            );
        }
        // A Host that does not parse leaves the page exactly as the file is.
        for hostile in ["bad host", "x; script-src *", "x\"", ""] {
            let out = get_from("/plugin-frame.html", hostile, &a).await;
            assert!(out.ends_with(PAGE), "{hostile:?}");
        }
        // A page without that `<meta>` is served as it is.
        assert_eq!(&*plugin_frame_page(b"frame", "h"), b"frame");
        assert_eq!(
            &*plugin_frame_page(
                b"<meta http-equiv=\"Content-Security-Policy\" content=\"x",
                "h"
            ),
            b"<meta http-equiv=\"Content-Security-Policy\" content=\"x"
        );
    }

    /// t-318: the frame page's own origin comes only from a Host that parses strictly; anything else keeps the plain policy, never a
    /// looser one, and nothing of a hostile Host reaches the header.
    #[test]
    fn the_frame_origin_is_taken_only_from_a_strict_host() {
        for (host, want) in [
            ("h", Some("https://h http://h")),
            (
                "hub.example:7443",
                Some("https://hub.example:7443 http://hub.example:7443"),
            ),
            (
                "127.0.0.1:61234",
                Some("https://127.0.0.1:61234 http://127.0.0.1:61234"),
            ),
            ("[::1]:7443", Some("https://[::1]:7443 http://[::1]:7443")),
            (
                "  Hub-1.local  ",
                Some("https://Hub-1.local http://Hub-1.local"),
            ),
        ] {
            assert_eq!(frame_origins(host).as_deref(), want, "{host}");
        }
        let long = "a".repeat(254);
        for hostile in [
            "",
            "x; script-src *",
            "x script-src",
            "x'",
            "x\"",
            "*",
            "x:*",
            "x\r\nX-Evil: 1",
            "x\nscript-src *",
            "x:0",
            "x:65536",
            "x:080000",
            "x:",
            "x:12a",
            "a:b:443",
            "[]:80",
            "[x::1]:80",
            "[::1",
            "x]:80",
            "x/y",
            "x,y",
            long.as_str(),
        ] {
            assert_eq!(frame_origins(hostile), None, "{hostile:?}");
            assert_eq!(plugin_frame_csp(hostile), PLUGIN_FRAME_CSP, "{hostile:?}");
        }
        // With an origin, only script-src and style-src change; every other directive is the plain policy's.
        let csp = plugin_frame_csp("hub:7443");
        let plain: Vec<&str> = PLUGIN_FRAME_CSP.split("; ").collect();
        let with: Vec<&str> = csp.split("; ").collect();
        assert_eq!(plain.len(), with.len());
        for (p, w) in plain.iter().zip(&with) {
            if p.starts_with("script-src") || p.starts_with("style-src") {
                assert!(
                    w.contains("'self' https://hub:7443 http://hub:7443 blob:"),
                    "{w}"
                );
            } else {
                assert_eq!(p, w);
            }
        }
        assert!(csp.starts_with("sandbox allow-scripts; ") && !csp.contains("allow-same-origin"));
    }

    /// t-583 W002: the window's page may open WebSockets to its own origin only: `connect-src 'self' wss://A ws://A` with `A` the
    /// request's Host when it parses strictly (as for the frame page) and is not a loopback name. A loopback Host (a proxy that kept
    /// the target's Host, the desktop app's tunnel) or one that does not parse keeps the plain policy, never a looser one, and nothing of
    /// a hostile Host reaches the header. Only the HTML page changes; every other file keeps the plain policy.
    #[tokio::test]
    async fn the_window_page_connects_only_to_its_own_websocket_origin() {
        static FILES: &[(&str, &[u8])] = &[("index.html", b"shell"), ("assets/app.js", b"js")];
        let a = EmbeddedAssets(FILES);
        let csp_of = |out: &str| {
            out.lines()
                .find_map(|l| l.strip_prefix("Content-Security-Policy: "))
                .unwrap_or_default()
                .to_string()
        };
        for (host, origin) in [
            (
                "hub.example:7443",
                "wss://hub.example:7443 ws://hub.example:7443",
            ),
            ("hub.example", "wss://hub.example ws://hub.example"),
            (
                "100.64.1.2:7443",
                "wss://100.64.1.2:7443 ws://100.64.1.2:7443",
            ),
            (
                "[2001:db8::1]:7443",
                "wss://[2001:db8::1]:7443 ws://[2001:db8::1]:7443",
            ),
        ] {
            for path in ["/", "/index.html", "/route"] {
                let csp = csp_of(&get_from(path, host, &a).await);
                assert_eq!(
                    csp,
                    APP_CSP.replacen(
                        "connect-src 'self' ws: wss:",
                        &format!("connect-src 'self' {origin}"),
                        1
                    ),
                    "{host} {path}"
                );
                assert!(!csp.contains("ws: wss:"), "{host} {path}: {csp}");
            }
            // Not the page: the plain policy.
            assert_eq!(
                csp_of(&get_from("/assets/app.js", host, &a).await),
                APP_CSP,
                "{host}"
            );
        }
        let long = "a".repeat(254);
        for plain in [
            "localhost:7443",
            "localhost",
            "127.0.0.1:61234",
            "127.1.2.3",
            "[::1]:7443",
            "",
            "x; connect-src *",
            "x connect-src",
            "x'",
            "*",
            "x:*",
            "x:0",
            "x:65536",
            "a:b:443",
            "[x::1]:80",
            "x/y",
            "x,y",
            long.as_str(),
        ] {
            assert_eq!(
                csp_of(&get_from("/", plain, &a).await),
                APP_CSP,
                "{plain:?}"
            );
        }
        // The page that frames previews (ADR-0088 Amendment A) changes its frame-src as before, and its connect-src the same way.
        let framed = app_csp("hub.example:7443", "'self' https://hub.example:41000");
        assert!(
            framed.contains("connect-src 'self' wss://hub.example:7443 ws://hub.example:7443;"),
            "{framed}"
        );
        assert!(
            framed.contains("frame-src 'self' https://hub.example:41000; frame-ancestors 'none'"),
            "{framed}"
        );
        assert_eq!(app_csp("localhost:7443", "'self'"), APP_CSP);
    }

    #[tokio::test]
    async fn a_plain_get_is_answered_and_an_upgrade_is_handed_on() {
        struct One;
        impl Assets for One {
            fn get(&self, p: &str) -> Option<Asset> {
                (p == "/").then(|| Asset {
                    content_type: "text/html; charset=utf-8",
                    body: b"hello".to_vec(),
                })
            }
        }
        let (mut c, s) = tokio::io::duplex(4096);
        let task = tokio::spawn(async move {
            route(s, None, Some(&One), None)
                .await
                .map(|f| matches!(f, First::Answered))
        });
        c.write_all(b"GET /?x=1 HTTP/1.1\r\nHost: h\r\n\r\n")
            .await
            .unwrap();
        let mut out = String::new();
        c.read_to_string(&mut out).await.unwrap();
        assert!(out.starts_with("HTTP/1.1 200 OK"), "{out}");
        assert!(out.contains(&app_headers_for_h(&out)), "{out}");
        assert!(out.ends_with("hello"));
        assert!(task.await.unwrap().unwrap());

        let (mut c, s) = tokio::io::duplex(4096);
        let task = tokio::spawn(async move {
            match route(s, None, None, None).await.unwrap() {
                First::WebSocket(mut r) => {
                    let mut buf = vec![0u8; 22];
                    r.read_exact(&mut buf).await.unwrap();
                    Some(buf)
                }
                First::Answered => None,
            }
        });
        c.write_all(b"GET / HTTP/1.1\r\nUpgrade: WebSocket\r\n\r\n")
            .await
            .unwrap();
        assert_eq!(task.await.unwrap().unwrap(), b"GET / HTTP/1.1\r\nUpgrad");
    }

    /// ADR-0067 rung 5 (t-6753): WebSocket upgrades are limited per address and for the hub. An address past its burst gets `429`
    /// with `Retry-After` and `ws.rate_limited`; another address, a plain request from the flooding one and the hub's own machine
    /// are not refused; a request a proxy on this machine forwarded counts as the address it is, not as the hub's own machine.
    #[tokio::test]
    async fn upgrades_are_limited_per_address_and_a_refusal_is_a_429_with_a_code() {
        use crate::upgrade_limit::{ADDRESS_BURST, GLOBAL_BURST};
        let hub = Arc::new(
            crate::hub::Hub::open(crate::store::SqliteStore::open_in_memory().unwrap()).unwrap(),
        );
        let api = crate::signin::HubSessions::new(hub);
        let upgrade = |extra: &str| {
            format!("GET /ws HTTP/1.1\r\nHost: hub.example\r\nUpgrade: websocket\r\nConnection: Upgrade\r\n{extra}\r\n")
        };
        // An upgrade that goes through is handed on, so nothing is written to the peer; a refused one is answered.
        for i in 0..ADDRESS_BURST {
            let (out, _) = ask(&api, "203.0.113.5", upgrade("")).await;
            assert_eq!(out, "", "upgrade {i} is handed on");
        }
        let (out, took) = ask(&api, "203.0.113.5", upgrade("")).await;
        assert!(out.starts_with("HTTP/1.1 429 Too Many Requests"), "{out}");
        assert!(out.contains("Retry-After: 2\r\n"), "{out}");
        assert!(out.ends_with(r#"{"error":"ws.rate_limited"}"#), "{out}");
        assert!(
            took < std::time::Duration::from_millis(200),
            "refused at once, not after the failure delay: {took:?}"
        );
        // The flooding address's other requests are not touched, and another address is not affected.
        let (out, _) = ask(
            &api,
            "203.0.113.5",
            "GET /api/session HTTP/1.1\r\nHost: hub.example\r\n\r\n".into(),
        )
        .await;
        assert!(!out.contains(" 429 "), "{out}");
        let (out, _) = ask(&api, "203.0.113.6", upgrade("")).await;
        assert_eq!(out, "");
        // The hub's own machine: never limited.
        for _ in 0..(ADDRESS_BURST * 3) {
            let (out, _) = ask(&api, "127.0.0.1", upgrade("")).await;
            assert_eq!(out, "");
        }
        // A request a proxy on this machine forwarded is not the owner at the hub's machine: it has a bucket, shared by the visitors
        // whose address the request does not carry.
        for _ in 0..ADDRESS_BURST {
            let (out, _) = ask(
                &api,
                "127.0.0.1",
                upgrade("X-Forwarded-For: 198.51.100.9\r\n"),
            )
            .await;
            assert_eq!(out, "");
        }
        let (out, _) = ask(
            &api,
            "127.0.0.1",
            upgrade("X-Forwarded-For: 198.51.100.9\r\n"),
        )
        .await;
        assert!(out.starts_with("HTTP/1.1 429 "), "{out}");
        let (out, _) = ask(&api, "127.0.0.1", upgrade("")).await;
        assert_eq!(
            out, "",
            "the hub's own machine, not forwarded, still goes through"
        );
        // Many addresses: the hub's own bucket is what refuses the one that is far from its limit (the forwarded visitors above and
        // the two addresses so far spent tokens too).
        let used = ADDRESS_BURST + 2 + ADDRESS_BURST;
        let mut refused = None;
        for i in 0..(GLOBAL_BURST - used + 5) {
            let peer = format!("198.51.{}.{}", 1 + i / 250, 1 + i % 250);
            let (out, _) = ask(&api, &peer, upgrade("")).await;
            if out.starts_with("HTTP/1.1 429 ") {
                refused = Some(i);
                break;
            }
        }
        let i = refused.expect("the hub's bucket ran out");
        assert!(
            i + used >= GLOBAL_BURST - 3 && i + used <= GLOBAL_BURST + 3,
            "{i}"
        );
    }

    async fn ask(
        api: &dyn SessionApi,
        peer: &str,
        request: String,
    ) -> (String, std::time::Duration) {
        let (mut c, s) = tokio::io::duplex(64 * 1024);
        c.write_all(request.as_bytes()).await.unwrap();
        let started = std::time::Instant::now();
        route(s, Some(peer.parse().unwrap()), None, Some(api))
            .await
            .unwrap();
        let mut out = String::new();
        c.read_to_string(&mut out).await.unwrap();
        (out, started.elapsed())
    }

    #[derive(Clone, Copy)]
    enum RevocationRequest {
        CurrentSession,
        OtherSession,
        ScreenPassword,
    }

    async fn assert_revocation_waits(request: RevocationRequest) {
        use crate::enroll::Lockout;
        use crate::server::Held;
        use crate::signin::{HubSessions, SignIn};

        let hub = Arc::new(
            crate::hub::Hub::open(crate::store::SqliteStore::open_in_memory().unwrap()).unwrap(),
        );
        let api = HubSessions::new(Arc::clone(&hub)).with_password_rounds(1_000);
        let now = crate::server::now_ms();
        let signin = SignIn::new(hub.store(), Arc::new(Lockout::new()));
        let current = signin.start_session(now).unwrap();
        let other = signin.start_session(now).unwrap();
        let (http, ended, audit_action) = match request {
            RevocationRequest::CurrentSession => (
                format!("DELETE /api/session HTTP/1.1\r\nAuthorization: Bearer {current}\r\n\r\n"),
                current.as_str(),
                "sign_out",
            ),
            RevocationRequest::OtherSession => {
                let sessions = signin.own_sessions(&current, now).unwrap().unwrap();
                let id = &sessions.iter().find(|row| !row.current).unwrap().handle;
                (
                    format!("DELETE /api/sessions/{id} HTTP/1.1\r\nAuthorization: Bearer {current}\r\n\r\n"),
                    other.as_str(),
                    "session_end",
                )
            }
            RevocationRequest::ScreenPassword => {
                hub.store().lock().unwrap().execute(
                    "INSERT INTO passkeys (id, public_key, sign_count, created_ms) VALUES ('fixture-unvouched', x'01', 0, 1)",
                    [],
                ).unwrap();
                let body =
                    serde_json::json!({ "password": "a fixture screening password" }).to_string();
                (
                    format!("POST /api/password HTTP/1.1\r\nHost: h\r\nAuthorization: Bearer {current}\r\nContent-Type: application/json\r\nContent-Length: {}\r\n\r\n{body}", body.len()),
                    other.as_str(),
                    "password_set",
                )
            }
        };
        hub.replication()
            .hold_for_test("copy", Some(Held::default()));
        let response = tokio::spawn(async move { ask(&api, "127.0.0.1", http).await.0 });

        // Wait for the write and its success audit, before checking the HTTP response.
        tokio::time::timeout(std::time::Duration::from_secs(1), async {
            loop {
                let committed = crate::audit::Audit::new(hub.store())
                    .list(0, None, 100)
                    .unwrap()
                    .iter()
                    .any(|row| row.action == audit_action && row.outcome == "ok");
                if committed {
                    break;
                }
                tokio::time::sleep(std::time::Duration::from_millis(5)).await;
            }
        })
        .await
        .unwrap();
        assert!(signin.access(ended, now).is_none());
        if matches!(request, RevocationRequest::ScreenPassword) {
            assert!(crate::passkey::ids(hub.store()).unwrap().is_empty());
        }
        assert!(signin
            .access(if ended == current { &other } else { &current }, now)
            .is_some());
        let mut response = response;
        assert!(
            tokio::time::timeout(std::time::Duration::from_millis(30), &mut response)
                .await
                .is_err()
        );
        hub.replication().hold_for_test(
            "copy",
            Some(Held {
                pos: u64::MAX,
                flushed: u64::MAX,
            }),
        );
        let answer = tokio::time::timeout(std::time::Duration::from_secs(1), response)
            .await
            .unwrap()
            .unwrap();
        assert!(answer.starts_with("HTTP/1.1 200"), "{answer}");
    }

    #[tokio::test]
    async fn sign_out_waits_for_standby_completion() {
        assert_revocation_waits(RevocationRequest::CurrentSession).await;
    }

    #[tokio::test]
    async fn ending_a_session_waits_for_standby_completion() {
        assert_revocation_waits(RevocationRequest::OtherSession).await;
    }

    #[tokio::test]
    async fn changing_the_screen_password_waits_for_standby_completion() {
        assert_revocation_waits(RevocationRequest::ScreenPassword).await;
    }

    fn post(path: &str, body: &serde_json::Value) -> String {
        let body = body.to_string();
        format!(
            "POST {path} HTTP/1.1\r\nHost: h\r\nUser-Agent: curl/8.5\r\nContent-Length: {}\r\n\r\n{body}",
            body.len()
        )
    }

    #[tokio::test]
    async fn private_post_body_refusals_keep_the_no_store_policy() {
        const PRIVATE: &str = "Cache-Control: private, no-store\r\n";
        let (control, _) = ask(
            &SignInSessions,
            "127.0.0.1",
            post("/api/session", &serde_json::json!({"code": "ok"})),
        )
        .await;
        assert!(control.starts_with("HTTP/1.1 200"), "{control}");
        assert!(control.contains(PRIVATE), "{control}");

        for path in [
            "/api/preview/enter",
            "/api/password",
            "/api/passkey/register-begin",
        ] {
            for (length, status) in [
                ("invalid".to_string(), 400),
                ((MAX_BODY + 1).to_string(), 413),
            ] {
                let request =
                    format!("POST {path} HTTP/1.1\r\nHost: h\r\nContent-Length: {length}\r\n\r\n");
                let (response, _) = ask(&SignInSessions, "127.0.0.1", request).await;
                assert!(
                    response.starts_with(&format!("HTTP/1.1 {status}")),
                    "{response}"
                );
                assert!(response.contains(PRIVATE), "{path}: {response}");
            }
        }
    }

    #[tokio::test]
    async fn f427_conflicting_content_lengths_are_refused_before_sign_in() {
        let hub = Arc::new(
            crate::hub::Hub::open(crate::store::SqliteStore::open_in_memory().unwrap()).unwrap(),
        );
        let api = crate::signin::HubSessions::new(Arc::clone(&hub));
        let code = crate::signin::SignIn::new(hub.store(), Arc::new(crate::enroll::Lockout::new()))
            .create_code(crate::server::now_ms())
            .unwrap();
        let body = serde_json::json!({ "code": code }).to_string();
        let control = format!(
            "POST /api/session HTTP/1.1\r\nHost: h\r\nContent-Length: {}\r\n\r\n{body}",
            body.len()
        );
        let (control, _) = ask(&api, "127.0.0.1", control).await;
        assert!(control.starts_with("HTTP/1.1 200"), "{control}");
        println!("CONTROL OK");

        let code = crate::signin::SignIn::new(hub.store(), Arc::new(crate::enroll::Lockout::new()))
            .create_code(crate::server::now_ms())
            .unwrap();
        let body = serde_json::json!({ "code": code }).to_string();
        let request = format!(
            "POST /api/session HTTP/1.1\r\nHost: h\r\nContent-Length: {}\r\nContent-Length: {}\r\n\r\n{body}",
            body.len(),
            body.len() + 1
        );
        let (actual, _) = ask(&api, "127.0.0.1", request).await;
        println!("EXPECTED: HTTP/1.1 400");
        println!("ACTUAL: {}", actual.lines().next().unwrap_or(""));
        if actual.starts_with("HTTP/1.1 400") {
            println!("PROBLEM NOT REPRODUCED");
        } else {
            println!("PROBLEM CONFIRMED");
        }
        assert!(actual.starts_with("HTTP/1.1 400"), "{actual}");
    }

    #[tokio::test]
    async fn verifies_f427_content_length_boundaries() {
        let hub = Arc::new(
            crate::hub::Hub::open(crate::store::SqliteStore::open_in_memory().unwrap()).unwrap(),
        );
        let api = crate::signin::HubSessions::new(hub);
        let body = r#"{"code":"bad"}"#;
        for fields in [
            format!("Content-Length: {}", body.len()),
            format!("Content-Length: {0}\r\nContent-Length: {0}", body.len()),
            format!("Content-Length: {0}, {0}", body.len()),
        ] {
            let request =
                format!("POST /api/session HTTP/1.1\r\nHost: h\r\n{fields}\r\n\r\n{body}");
            let (out, _) = ask(&api, "127.0.0.1", request).await;
            assert!(!out.starts_with("HTTP/1.1 400"), "{fields}: {out}");
        }
        for fields in [
            format!("Content-Length: +{}", body.len()),
            format!(
                "Content-Length: {}\r\nContent-Length: {}",
                body.len() + 1,
                body.len()
            ),
            "Content-Length: 1x".to_string(),
        ] {
            let request =
                format!("POST /api/session HTTP/1.1\r\nHost: h\r\n{fields}\r\n\r\n{body}");
            let (out, _) = ask(&api, "127.0.0.1", request).await;
            assert!(out.starts_with("HTTP/1.1 400"), "{fields}: {out}");
        }
        println!("FIX VERIFIED");
    }

    #[tokio::test]
    async fn f428_a_request_head_over_the_limit_is_refused() {
        let at_limit_prefix = "GET / HTTP/1.1\r\nX-Pad: ";
        let suffix = "\r\n\r\n";
        let at_limit = format!(
            "{at_limit_prefix}{}{suffix}",
            "a".repeat(MAX_HEAD - at_limit_prefix.len() - suffix.len())
        );
        let (control, _) = ask(&EmptySessions, "127.0.0.1", at_limit).await;
        assert!(!control.starts_with("HTTP/1.1 431"), "{control}");
        println!("CONTROL OK");

        let over = format!(
            "{at_limit_prefix}{}{suffix}",
            "a".repeat(MAX_HEAD + 1 - at_limit_prefix.len() - suffix.len())
        );
        let (actual, _) = ask(&EmptySessions, "127.0.0.1", over).await;
        println!("EXPECTED: HTTP/1.1 431");
        println!("ACTUAL: {}", actual.lines().next().unwrap_or(""));
        if actual.starts_with("HTTP/1.1 431") {
            println!("PROBLEM NOT REPRODUCED");
        } else {
            println!("PROBLEM CONFIRMED");
        }
        assert!(actual.starts_with("HTTP/1.1 431"), "{actual}");
    }

    #[tokio::test]
    async fn verifies_f428_request_head_size_boundaries() {
        let prefix = "GET / HTTP/1.1\r\nX-Pad: ";
        let suffix = "\r\n\r\n";
        for size in [MAX_HEAD - 1, MAX_HEAD] {
            let request = format!(
                "{prefix}{}{suffix}",
                "a".repeat(size - prefix.len() - suffix.len())
            );
            let (out, _) = ask(&EmptySessions, "127.0.0.1", request).await;
            assert!(!out.starts_with("HTTP/1.1 431"), "{size}");
        }
        for size in [MAX_HEAD + 1, MAX_HEAD + 512, MAX_HEAD + 1024] {
            let request = format!(
                "{prefix}{}{suffix}",
                "a".repeat(size - prefix.len() - suffix.len())
            );
            let (out, _) = ask(&EmptySessions, "127.0.0.1", request).await;
            assert!(out.starts_with("HTTP/1.1 431"), "{size}: {out}");
        }
        println!("FIX VERIFIED");
    }

    #[tokio::test]
    async fn the_screen_password_is_asked_of_another_machine_over_http_and_not_of_this_one() {
        let hub = Arc::new(
            crate::hub::Hub::open(crate::store::SqliteStore::open_in_memory().unwrap()).unwrap(),
        );
        let api = crate::signin::HubSessions::new(Arc::clone(&hub)).with_password_rounds(1_000);
        crate::password::ScreenPassword::with_iterations(hub.store(), 1_000)
            .set("long enough")
            .unwrap();
        let code = || {
            crate::signin::SignIn::new(hub.store(), Arc::new(crate::enroll::Lockout::new()))
                .create_code(crate::server::now_ms())
                .unwrap()
        };
        let info = "GET /api/session HTTP/1.1\r\nHost: h\r\n\r\n".to_string();
        let (out, _) = ask(&api, "192.0.2.8", info.clone()).await;
        assert!(
            out.ends_with(r#"{"passwordRequired":true,"passwordSet":true}"#),
            "{out}"
        );
        let (out, _) = ask(&api, "127.0.0.1", info).await;
        assert!(out.contains(r#""passwordRequired":false"#), "{out}");

        let c = code();
        let (out, took) = ask(
            &api,
            "192.0.2.8",
            post("/api/session", &serde_json::json!({ "code": c })),
        )
        .await;
        assert!(out.starts_with("HTTP/1.1 401"), "{out}");
        assert!(took >= FAILURE_DELAY, "a refusal waits");
        let (out, _) = ask(
            &api,
            "192.0.2.8",
            post(
                "/api/session",
                &serde_json::json!({ "code": c, "password": "long enough" }),
            ),
        )
        .await;
        assert!(out.starts_with("HTTP/1.1 200"), "{out}");
        // An answer that carries a credential is never stored by a browser or a cache on the way (review of t-576, A001).
        assert!(
            out.contains("Cache-Control: private, no-store\r\n"),
            "{out}"
        );
        let token =
            serde_json::from_str::<serde_json::Value>(out.split("\r\n\r\n").nth(1).unwrap())
                .unwrap()["token"]
                .as_str()
                .unwrap()
                .to_string();
        let (out, _) = ask(
            &api,
            "127.0.0.1",
            post("/api/session", &serde_json::json!({ "code": code() })),
        )
        .await;
        assert!(
            out.starts_with("HTTP/1.1 200"),
            "the hub's own machine: {out}"
        );

        let end = format!("DELETE /api/session HTTP/1.1\r\nAuthorization: Bearer {token}\r\n\r\n");
        let (out, _) = ask(&api, "192.0.2.8", end.clone()).await;
        assert!(out.starts_with("HTTP/1.1 200"), "{out}");
        let (out, _) = ask(&api, "192.0.2.8", end).await;
        assert!(out.starts_with("HTTP/1.1 401"), "{out}");
    }

    /// A reverse proxy on the hub's machine (`tailscale serve`, a tunnel) connects from loopback: a request that says it was forwarded
    /// is not the owner at the hub's own machine, so the screen password applies to it (ADR-0067).
    #[tokio::test]
    async fn a_forwarded_request_from_loopback_is_asked_for_the_password() {
        let hub = Arc::new(
            crate::hub::Hub::open(crate::store::SqliteStore::open_in_memory().unwrap()).unwrap(),
        );
        let api = crate::signin::HubSessions::new(Arc::clone(&hub)).with_password_rounds(1_000);
        crate::password::ScreenPassword::with_iterations(hub.store(), 1_000)
            .set("long enough")
            .unwrap();
        // Every header name on its own (one iteration each, so a name dropped from the list fails here), in mixed case, with an
        // empty value, and repeated; and one name per prefix.
        for name in [
            "X-Forwarded-For",
            "X-Forwarded-Host",
            "X-Forwarded-Proto",
            "X-Forwarded-Port",
            "X-Forwarded-Server",
            "X-Forwarded-Scheme",
            "X-Original-Forwarded-For",
            "X-Real-IP",
            "Forwarded",
            "Via",
            "X-Client-IP",
            "True-Client-IP",
            "Tailscale-User-Login",
            "Tailscale-User-Name",
            "CF-Connecting-IP",
            "CF-Connecting-IPv6",
            "CF-Ray",
            "Fastly-Client-IP",
            "X-Envoy-External-Address",
            "x-forwarded-anything-new",
            "cf-anything-new",
            "tailscale-anything-new",
            "fastly-anything-new",
            "x-envoy-anything-new",
            "x-original-forwarded-anything",
        ] {
            for header in [
                format!("{name}: 203.0.113.9"),
                format!("{}: ", name.to_ascii_lowercase()),
                format!("{name}: a\r\n{name}: b"),
            ] {
                let info = format!("GET /api/session HTTP/1.1\r\nHost: h\r\n{header}\r\n\r\n");
                let (out, _) = ask(&api, "127.0.0.1", info).await;
                assert!(
                    out.contains(r#""passwordRequired":true"#),
                    "{header:?}: {out}"
                );
            }
        }
        // Names that only look alike are not proxy headers: a browser on this machine still is the owner.
        for header in [
            "Accept: */*",
            "X-Requested-With: x",
            "Cache-Control: no-cache",
            "Referer: http://localhost/",
        ] {
            let info = format!("GET /api/session HTTP/1.1\r\nHost: h\r\n{header}\r\n\r\n");
            let (out, _) = ask(&api, "127.0.0.1", info).await;
            assert!(
                out.contains(r#""passwordRequired":false"#),
                "{header}: {out}"
            );
        }
        let info = "GET /api/session HTTP/1.1\r\nHost: h\r\n\r\n".to_string();
        let (out, _) = ask(&api, "::1", info).await;
        assert!(out.contains(r#""passwordRequired":false"#), "{out}");
    }

    // ---- ADR-0067 rung 4: a trusted reverse proxy ----

    const PUBLIC: &str = "agora.example.com";

    /// A hub with a screen password and the proxy trusted as the owner would turn it on (`None`: never turned on).
    fn proxied(on: bool) -> (Arc<crate::hub::Hub>, crate::signin::HubSessions) {
        let hub = Arc::new(
            crate::hub::Hub::open(crate::store::SqliteStore::open_in_memory().unwrap()).unwrap(),
        );
        crate::password::ScreenPassword::with_iterations(hub.store(), 1_000)
            .set("long enough")
            .unwrap();
        let mut api = crate::signin::HubSessions::new(Arc::clone(&hub)).with_password_rounds(1_000);
        if on {
            let trust = crate::proxy::ProxyTrust::new(
                "CF-Connecting-IP",
                &[PUBLIC.to_string()],
                &["10.1.2.3".parse().unwrap()],
            )
            .unwrap();
            api = api.with_proxy(Arc::new(crate::proxy::ProxyHandle::fixed(Some(trust))));
        }
        (hub, api)
    }

    fn info(headers: &[&str]) -> String {
        format!(
            "GET /api/session HTTP/1.1\r\n{}\r\n\r\n",
            headers.join("\r\n")
        )
    }

    fn required(out: &str) -> bool {
        assert!(out.starts_with("HTTP/1.1 200"), "{out}");
        out.contains(r#""passwordRequired":true"#)
    }

    /// Sign-in with a wrong password; true when the answer is the lockout (429) and not an ordinary refusal (401).
    async fn locked(api: &dyn SessionApi, peer: &str, headers: &[&str]) -> bool {
        let body = serde_json::json!({ "code": "AAAA-AAAA", "password": "wrong one!" }).to_string();
        let request = format!(
            "POST /api/session HTTP/1.1\r\n{}\r\nContent-Length: {}\r\n\r\n{body}",
            headers.join("\r\n"),
            body.len()
        );
        let (out, _) = ask(api, peer, request).await;
        assert!(
            out.starts_with("HTTP/1.1 401") || out.starts_with("HTTP/1.1 429"),
            "{out}"
        );
        // t-6158: the lockout says how long it lasts, in whole seconds (the first lockout is a minute); a refusal says no wait.
        let wait = out
            .lines()
            .find_map(|l| l.strip_prefix("Retry-After: "))
            .map(|s| s.trim().parse::<u64>().unwrap());
        if out.starts_with("HTTP/1.1 429") {
            assert!(
                wait.is_some_and(|s| (1..=crate::password::MAX_LOCKOUT_MS / 1000).contains(&s)),
                "{out}"
            );
        } else {
            assert_eq!(wait, None, "{out}");
        }
        out.starts_with("HTTP/1.1 429")
    }

    #[tokio::test]
    async fn off_by_default_a_header_and_a_host_change_nothing() {
        let (_hub, api) = proxied(false);
        // The same request that is judged with the proxy on: from loopback, a foreign Host and an Origin, no proxy header. Nothing is
        // refused and the owner at the machine stays the owner.
        let (out, _) = ask(
            &api,
            "127.0.0.1",
            info(&["Host: evil.example.org", "Origin: https://evil.example.org"]),
        )
        .await;
        assert!(!required(&out), "{out}");
        // A forged header from a remote peer is no address.
        let (out, _) = ask(
            &api,
            "192.0.2.8",
            info(&[&format!("Host: {PUBLIC}"), "CF-Connecting-IP: 127.0.0.1"]),
        )
        .await;
        assert!(required(&out), "{out}");
    }

    /// A hub with a screen password, `tailscale serve` on (the names its certificate carries) and no `remote-proxy`.
    fn served(names: &[&str]) -> (Arc<crate::hub::Hub>, crate::signin::HubSessions) {
        let hub = Arc::new(
            crate::hub::Hub::open(crate::store::SqliteStore::open_in_memory().unwrap()).unwrap(),
        );
        crate::password::ScreenPassword::with_iterations(hub.store(), 1_000)
            .set("long enough")
            .unwrap();
        let api = crate::signin::HubSessions::new(Arc::clone(&hub))
            .with_password_rounds(1_000)
            .with_proxy(Arc::new(
                crate::proxy::ProxyHandle::fixed(None).fixed_names(names),
            ));
        (hub, api)
    }

    /// ADR-0067 Amendment A, A1 (t-6755): with `tailscale serve` on and no `remote-proxy`, a request from this machine that carries a
    /// proxy's headers has come through the way in: its Host and Origin must be the hub's names (421 and 403, the proxy path's codes),
    /// for each family of header; the look-alikes of the name are refused.
    #[tokio::test]
    async fn serve_alone_judges_a_forwarded_loopback_request_by_the_hubs_names() {
        let (_hub, api) = served(&["laptop.tail1234.ts.net", "100.64.0.7"]);
        for header in [
            "Tailscale-User-Login: someone@example.com",
            "X-Forwarded-For: 203.0.113.9",
            "X-Forwarded-Host: laptop.tail1234.ts.net",
            "Via: 1.1 tailscale",
        ] {
            for host in [
                "laptop.tail1234.ts.net:8443",
                "laptop.tail1234.ts.net",
                "100.64.0.7:8443",
            ] {
                let (out, _) =
                    ask(&api, "127.0.0.1", info(&[&format!("Host: {host}"), header])).await;
                assert!(required(&out), "{host} {header}: {out}");
            }
            let (out, _) = ask(
                &api,
                "127.0.0.1",
                info(&[
                    "Host: laptop.tail1234.ts.net:8443",
                    header,
                    "Origin: https://laptop.tail1234.ts.net:8443",
                ]),
            )
            .await;
            assert!(required(&out), "{header}: {out}");
            for host in [
                "evil.example",
                "laptop.tail1234.ts.net.evil.example",
                "evil.laptop.tail1234.ts.net",
                "100.64.0.8",
                "attacker@laptop.tail1234.ts.net",
            ] {
                let (out, _) =
                    ask(&api, "127.0.0.1", info(&[&format!("Host: {host}"), header])).await;
                assert!(out.starts_with("HTTP/1.1 421"), "{host} {header}: {out}");
                assert!(out.contains("proxy.host_not_allowed"), "{out}");
            }
            for origin in [
                "https://evil.example",
                "null",
                "https://laptop.tail1234.ts.net.evil.example",
            ] {
                let (out, _) = ask(
                    &api,
                    "127.0.0.1",
                    info(&[
                        "Host: laptop.tail1234.ts.net:8443",
                        header,
                        &format!("Origin: {origin}"),
                    ]),
                )
                .await;
                assert!(out.starts_with("HTTP/1.1 403"), "{origin} {header}: {out}");
                assert!(out.contains("proxy.origin_not_allowed"), "{out}");
            }
        }
    }

    /// A1: what does not come through a way in is untouched. A request with none of a proxy's headers (the window on this machine, the
    /// CLI, the node's own connection, curl) passes whatever its Host and Origin say, and is still the owner at the machine; a peer that
    /// is not this machine is an ordinary client as before; with no names there is no way in, so nothing is judged.
    #[tokio::test]
    async fn serve_alone_leaves_everything_else_as_it_was() {
        let (_hub, api) = served(&["laptop.tail1234.ts.net"]);
        let (out, _) = ask(
            &api,
            "127.0.0.1",
            info(&["Host: evil.example.org", "Origin: https://evil.example.org"]),
        )
        .await;
        assert!(
            !required(&out),
            "a plain loopback request stays the owner's: {out}"
        );
        let (out, _) = ask(
            &api,
            "127.0.0.1",
            info(&["Host: localhost:7444", "Accept: */*"]),
        )
        .await;
        assert!(!required(&out), "{out}");
        for peer in ["192.0.2.8", "10.1.2.3"] {
            let (out, _) = ask(
                &api,
                peer,
                info(&["Host: evil.example.org", "X-Forwarded-For: 203.0.113.9"]),
            )
            .await;
            assert!(required(&out), "{peer} is an ordinary client: {out}");
        }
        let (_hub, none) = served(&[]);
        let (out, _) = ask(
            &none,
            "127.0.0.1",
            info(&["Host: evil.example.org", "X-Forwarded-For: 203.0.113.9"]),
        )
        .await;
        assert!(
            required(&out),
            "no names, nothing judged, but a proxied visitor is never the owner: {out}"
        );
    }

    #[tokio::test]
    async fn a_proxied_request_is_never_the_owner_at_the_machine() {
        let (_hub, api) = proxied(true);
        let host = format!("Host: {PUBLIC}");
        for header in [
            "CF-Connecting-IP: 203.0.113.9",
            "CF-Connecting-IP: 127.0.0.1",
            "CF-Connecting-IP: ::1",
            "CF-Connecting-IP: ::ffff:127.0.0.1",
            "CF-Connecting-IP: ",
            "CF-Connecting-IP: 203.0.113.9, 127.0.0.1",
            "CF-Connecting-IP: 1.1.1.1\r\ncf-connecting-ip: 127.0.0.1",
            "X-Forwarded-For: 203.0.113.9",
            "Accept: */*",
        ] {
            let (out, _) = ask(&api, "127.0.0.1", info(&[&host, header])).await;
            assert!(required(&out), "{header:?}: {out}");
        }
        // The configured proxy address (not loopback) is the same.
        let (out, _) = ask(
            &api,
            "10.1.2.3",
            info(&[&host, "CF-Connecting-IP: 203.0.113.9"]),
        )
        .await;
        assert!(required(&out), "{out}");
        // The owner's own browser by a loopback name is still the owner.
        for h in [
            "Host: 127.0.0.1:7443",
            "Host: localhost",
            "Host: [::1]:7443",
        ] {
            let (out, _) = ask(&api, "127.0.0.1", info(&[h])).await;
            assert!(!required(&out), "{h}: {out}");
        }
    }

    /// The guard that matters most: a header counts only from the proxy. A remote peer that sends the header (or one with a
    /// loopback address in it) is not believed, so it cannot pick its own rate-limit bucket or become the owner.
    #[tokio::test]
    async fn the_header_counts_only_from_the_proxy_and_not_from_anyone_else() {
        let (_hub, api) = proxied(true);
        // From a stranger, a header naming loopback does not make it local, and different values do not make different buckets: it
        // stays one address, so five wrong tries lock it whatever it claims.
        let (out, _) = ask(
            &api,
            "192.0.2.8",
            info(&[&format!("Host: {PUBLIC}"), "CF-Connecting-IP: 127.0.0.1"]),
        )
        .await;
        assert!(required(&out), "{out}");
        let mut tripped = false;
        for i in 0..8 {
            let claim = format!("CF-Connecting-IP: 198.51.100.{i}");
            tripped |= locked(&api, "192.0.2.8", &["Host: h", &claim]).await;
        }
        assert!(tripped, "a remote peer picked a new bucket with a header");
        // Its own address is what the lockout holds; a different remote peer is untouched.
        assert!(!locked(&api, "192.0.2.77", &["Host: h"]).await);
        // And a stranger's Host is not checked (only the proxy path is): the LAN keeps working by its own address.
        let (out, _) = ask(&api, "192.0.2.9", info(&["Host: 192.0.2.1:7443"])).await;
        assert!(required(&out), "{out}");
    }

    /// A proxy that forwards to loopback with the default `Host` of its target and forgot the address header: with no other sign of a
    /// proxy the request is the owner's own browser (the one case the hub cannot tell apart, stated in T40); with any other proxy
    /// header it is not.
    #[tokio::test]
    async fn a_forgotten_address_header_with_other_proxy_headers_is_never_the_owner() {
        let (_hub, api) = proxied(true);
        for header in [
            "X-Forwarded-For: 203.0.113.9",
            "X-Forwarded-Proto: https",
            "Via: 1.1 proxy",
            "Forwarded: for=203.0.113.9",
            "X-Real-IP: 203.0.113.9",
            "CF-Ray: abc",
        ] {
            let (out, _) = ask(&api, "127.0.0.1", info(&["Host: 127.0.0.1:7443", header])).await;
            assert!(required(&out), "{header}: {out}");
        }
        let (out, _) = ask(&api, "127.0.0.1", info(&["Host: 127.0.0.1:7443"])).await;
        assert!(!required(&out), "the owner's own browser: {out}");
    }

    /// A header name that the generic proxy-header list (T36) does not know: only the configured guard stands between a loopback
    /// "client address" and the owner's rights.
    #[tokio::test]
    async fn a_loopback_client_address_in_a_custom_header_is_never_the_owner() {
        let hub = Arc::new(
            crate::hub::Hub::open(crate::store::SqliteStore::open_in_memory().unwrap()).unwrap(),
        );
        crate::password::ScreenPassword::with_iterations(hub.store(), 1_000)
            .set("long enough")
            .unwrap();
        let trust =
            crate::proxy::ProxyTrust::new("X-Edge-Addr", &[PUBLIC.to_string()], &[]).unwrap();
        let api = crate::signin::HubSessions::new(Arc::clone(&hub))
            .with_proxy(Arc::new(crate::proxy::ProxyHandle::fixed(Some(trust))));
        for value in ["127.0.0.1", "::1", "::ffff:127.0.0.1", "203.0.113.9", ""] {
            let (out, _) = ask(
                &api,
                "127.0.0.1",
                info(&[&format!("Host: {PUBLIC}"), &format!("X-Edge-Addr: {value}")]),
            )
            .await;
            assert!(required(&out), "{value:?}: {out}");
        }
    }

    /// ADR-0067 rungs 4 and 5: a signed-in window learns its sessions and, while a public name is on, that name; nothing before
    /// sign-in.
    #[tokio::test]
    async fn the_sessions_answer_names_the_public_address_only_to_a_session() {
        for on in [true, false] {
            let (hub, api) = proxied(on);
            api.listening_on("127.0.0.1:7443".parse().unwrap());
            let now = crate::server::now_ms();
            let signin =
                crate::signin::SignIn::new(hub.store(), Arc::new(crate::enroll::Lockout::new()));
            let tok = signin
                .redeem(&signin.create_code(now).unwrap(), now)
                .unwrap();
            let get = |bearer: Option<&str>| {
                let auth =
                    bearer.map_or(String::new(), |t| format!("Authorization: Bearer {t}\r\n"));
                format!("GET /api/sessions HTTP/1.1\r\nHost: {PUBLIC}\r\nCF-Connecting-IP: 203.0.113.5\r\n{auth}\r\n")
            };
            let (out, _) = ask(&api, "127.0.0.1", get(Some(&tok))).await;
            assert!(out.starts_with("HTTP/1.1 200"), "{out}");
            assert!(
                out.contains("Cache-Control: private, no-store\r\n"),
                "{out}"
            );
            assert!(out.contains(r#""current":true"#), "{out}");
            assert!(out.contains(r#""loopbackOnly":true"#), "{out}");
            assert_eq!(
                out.contains(&format!(r#""publicNames":["{PUBLIC}"]"#)),
                on,
                "{out}"
            );
            let (out, _) = ask(&api, "127.0.0.1", get(None)).await;
            assert!(
                out.starts_with("HTTP/1.1 401")
                    && !out.contains("publicNames")
                    && !out.contains("loopbackOnly"),
                "{out}"
            );
            let (out, _) = ask(&api, "127.0.0.1", get(Some("not-a-token"))).await;
            assert!(
                out.starts_with("HTTP/1.1 401")
                    && !out.contains("publicNames")
                    && !out.contains("loopbackOnly"),
                "{out}"
            );
            // The audit trail is the person's too: never stored by a browser or a cache on the way.
            let audit = format!("GET /api/audit HTTP/1.1\r\nHost: {PUBLIC}\r\nCF-Connecting-IP: 203.0.113.5\r\nAuthorization: Bearer {tok}\r\n\r\n");
            let (out, _) = ask(&api, "127.0.0.1", audit).await;
            assert!(out.starts_with("HTTP/1.1 200"), "{out}");
            assert!(
                out.contains("Cache-Control: private, no-store\r\n"),
                "{out}"
            );
        }
    }

    #[tokio::test]
    async fn each_real_client_address_has_its_own_rate_limit_bucket() {
        let (_hub, api) = proxied(true);
        let host = format!("Host: {PUBLIC}");
        let from = |ip: &str| format!("CF-Connecting-IP: {ip}");
        let mut tripped = false;
        for _ in 0..8 {
            tripped |= locked(&api, "127.0.0.1", &[&host, &from("203.0.113.1")]).await;
        }
        assert!(tripped, "five wrong passwords lock an address");
        assert!(locked(&api, "127.0.0.1", &[&host, &from("203.0.113.1")]).await);
        // Another visitor of the same proxy is not locked by it (the T36 limit is gone for a configured header).
        assert!(!locked(&api, "127.0.0.1", &[&host, &from("203.0.113.2")]).await);
        // Visitors whose address is unknown still share one bucket.
        let mut shared = false;
        for _ in 0..8 {
            shared |= locked(&api, "127.0.0.1", &[&host]).await;
        }
        assert!(shared);
        assert!(locked(&api, "127.0.0.1", &[&host, "CF-Connecting-IP: junk"]).await);
    }

    #[tokio::test]
    async fn a_foreign_host_or_origin_is_refused_with_a_code() {
        let (_hub, api) = proxied(true);
        let ip = "CF-Connecting-IP: 203.0.113.9";
        for peer in ["127.0.0.1", "10.1.2.3"] {
            let (out, _) = ask(&api, peer, info(&["Host: evil.example.org", ip])).await;
            assert!(out.starts_with("HTTP/1.1 421"), "{out}");
            assert!(
                out.ends_with(r#"{"error":"proxy.host_not_allowed"}"#),
                "{out}"
            );
            let (out, _) = ask(&api, peer, info(&["Accept: */*", ip])).await;
            assert!(out.starts_with("HTTP/1.1 421"), "no Host: {out}");
            let (out, _) = ask(
                &api,
                peer,
                info(&[
                    &format!("Host: {PUBLIC}"),
                    "Origin: https://evil.example.org",
                    ip,
                ]),
            )
            .await;
            assert!(out.starts_with("HTTP/1.1 403"), "{out}");
            assert!(
                out.ends_with(r#"{"error":"proxy.origin_not_allowed"}"#),
                "{out}"
            );
        }
        // A POST is judged before its body is read: nothing is signed in by a rebinding page.
        let (hub, api) = proxied(true);
        let c = crate::signin::SignIn::new(hub.store(), Arc::new(crate::enroll::Lockout::new()))
            .create_code(crate::server::now_ms())
            .unwrap();
        let body = serde_json::json!({ "code": c, "password": "long enough" }).to_string();
        let request = format!(
            "POST /api/session HTTP/1.1\r\nHost: evil.example.org\r\n{ip}\r\nContent-Length: {}\r\n\r\n{body}",
            body.len()
        );
        let (out, _) = ask(&api, "127.0.0.1", request).await;
        assert!(out.starts_with("HTTP/1.1 421"), "{out}");
        // The right names pass, with an Origin of the public name too.
        let good = info(&[
            &format!("Host: {PUBLIC}"),
            &format!("Origin: https://{PUBLIC}"),
            ip,
        ]);
        let (out, _) = ask(&api, "127.0.0.1", good).await;
        assert!(required(&out), "{out}");
    }

    #[tokio::test]
    async fn a_websocket_upgrade_through_the_proxy_has_its_host_and_origin_checked() {
        let (_hub, api) = proxied(true);
        let upgrade = |headers: &[&str]| {
            format!(
                "GET /ws HTTP/1.1\r\nUpgrade: websocket\r\nConnection: Upgrade\r\n{}\r\n\r\n",
                headers.join("\r\n")
            )
        };
        let run = |request: String| {
            let api = &api;
            async move {
                let (mut c, s) = tokio::io::duplex(4096);
                c.write_all(request.as_bytes()).await.unwrap();
                match route(s, Some("127.0.0.1".parse().unwrap()), None, Some(api))
                    .await
                    .unwrap()
                {
                    First::WebSocket(_) => "upgrade".to_string(),
                    First::Answered => {
                        let mut out = String::new();
                        c.read_to_string(&mut out).await.unwrap();
                        out
                    }
                }
            }
        };
        let ip = "CF-Connecting-IP: 203.0.113.9";
        assert_eq!(
            run(upgrade(&[
                &format!("Host: {PUBLIC}"),
                &format!("Origin: https://{PUBLIC}"),
                ip
            ]))
            .await,
            "upgrade"
        );
        let out = run(upgrade(&["Host: evil.example.org", ip])).await;
        assert!(out.starts_with("HTTP/1.1 421"), "{out}");
        let out = run(upgrade(&[
            &format!("Host: {PUBLIC}"),
            "Origin: https://evil.example.org",
            ip,
        ]))
        .await;
        assert!(out.starts_with("HTTP/1.1 403"), "{out}");
        // A page of another site opening a socket to the hub by its loopback name from the owner's own browser is refused too.
        let out = run(upgrade(&[
            "Host: 127.0.0.1:7443",
            "Origin: https://evil.example.org",
        ]))
        .await;
        assert!(out.starts_with("HTTP/1.1 403"), "{out}");
    }

    #[tokio::test]
    async fn proof_f435_transfer_coding_cannot_reframe_a_sign_in_body() {
        let body = r#"{"code":"ok"}"#;
        let request = |extra: &str| {
            format!(
                "POST /api/session HTTP/1.1\r\nHost: h\r\n{extra}Content-Length: {}\r\n\r\n{body}",
                body.len()
            )
        };
        let (control, _) = ask(&SignInSessions, "127.0.0.1", request("")).await;
        assert!(control.starts_with("HTTP/1.1 200"), "{control}");
        println!("CONTROL OK");

        let (actual, _) = ask(
            &SignInSessions,
            "127.0.0.1",
            request("Transfer-Encoding: chunked\r\n"),
        )
        .await;
        println!("EXPECTED: HTTP/1.1 400 before sign-in");
        println!("ACTUAL: {}", actual.lines().next().unwrap_or(""));
        if actual.starts_with("HTTP/1.1 400") {
            println!("PROBLEM NOT REPRODUCED");
        } else {
            println!("PROBLEM CONFIRMED");
        }
        assert!(actual.starts_with("HTTP/1.1 400"), "{actual}");
    }

    #[tokio::test]
    async fn proof_f436_invalid_http_versions_cannot_reach_sign_in() {
        let body = r#"{"code":"ok"}"#;
        let request = |version: &str| {
            format!(
                "POST /api/session {version}\r\nHost: h\r\nContent-Length: {}\r\n\r\n{body}",
                body.len()
            )
        };
        let (control, _) = ask(&SignInSessions, "127.0.0.1", request("HTTP/1.1")).await;
        assert!(control.starts_with("HTTP/1.1 200"), "{control}");
        println!("CONTROL OK");

        let (actual, _) = ask(&SignInSessions, "127.0.0.1", request("HTTP/9.9")).await;
        println!("EXPECTED: HTTP/1.1 400 before sign-in");
        println!("ACTUAL: {}", actual.lines().next().unwrap_or(""));
        if actual.starts_with("HTTP/1.1 400") {
            println!("PROBLEM NOT REPRODUCED");
        } else {
            println!("PROBLEM CONFIRMED");
        }
        assert!(actual.starts_with("HTTP/1.1 400"), "{actual}");
    }

    #[tokio::test]
    async fn proof_f437_whitespace_cannot_normalize_an_authorization_field_name() {
        let control =
            "DELETE /api/session HTTP/1.1\r\nHost: h\r\nAuthorization: Bearer good\r\n\r\n";
        let (control, _) = ask(&EndSessions, "127.0.0.1", control.to_string()).await;
        assert!(control.starts_with("HTTP/1.1 200"), "{control}");
        println!("CONTROL OK");

        let malformed =
            "DELETE /api/session HTTP/1.1\r\nHost: h\r\nAuthorization : Bearer good\r\n\r\n";
        let (actual, _) = ask(&EndSessions, "127.0.0.1", malformed.to_string()).await;
        println!("EXPECTED: HTTP/1.1 400 before sign-out");
        println!("ACTUAL: {}", actual.lines().next().unwrap_or(""));
        if actual.starts_with("HTTP/1.1 400") {
            println!("PROBLEM NOT REPRODUCED");
        } else {
            println!("PROBLEM CONFIRMED");
        }
        assert!(actual.starts_with("HTTP/1.1 400"), "{actual}");
    }

    #[tokio::test]
    async fn proof_f438_conflicting_authorization_fields_are_not_first_wins() {
        let control =
            "DELETE /api/session HTTP/1.1\r\nHost: h\r\nAuthorization: Bearer good\r\n\r\n";
        let (control, _) = ask(&EndSessions, "127.0.0.1", control.to_string()).await;
        assert!(control.starts_with("HTTP/1.1 200"), "{control}");
        println!("CONTROL OK");

        let repeated = "DELETE /api/session HTTP/1.1\r\nHost: h\r\nAuthorization: Bearer good\r\nAuthorization: Bearer bad\r\n\r\n";
        let (actual, _) = ask(&EndSessions, "127.0.0.1", repeated.to_string()).await;
        println!("EXPECTED: HTTP/1.1 400 before sign-out");
        println!("ACTUAL: {}", actual.lines().next().unwrap_or(""));
        if actual.starts_with("HTTP/1.1 400") {
            println!("PROBLEM NOT REPRODUCED");
        } else {
            println!("PROBLEM CONFIRMED");
        }
        assert!(actual.starts_with("HTTP/1.1 400"), "{actual}");
    }

    #[tokio::test]
    async fn proof_f439_bearer_auth_scheme_is_ascii_case_insensitive() {
        let control =
            "DELETE /api/session HTTP/1.1\r\nHost: h\r\nAuthorization: Bearer good\r\n\r\n";
        let (control, _) = ask(&EndSessions, "127.0.0.1", control.to_string()).await;
        assert!(control.starts_with("HTTP/1.1 200"), "{control}");
        println!("CONTROL OK");

        let lower = "DELETE /api/session HTTP/1.1\r\nHost: h\r\nAuthorization: bearer good\r\n\r\n";
        let (actual, _) = ask(&EndSessions, "127.0.0.1", lower.to_string()).await;
        println!("EXPECTED: HTTP/1.1 200 with a case-insensitive auth scheme");
        println!("ACTUAL: {}", actual.lines().next().unwrap_or(""));
        if actual.starts_with("HTTP/1.1 200") {
            println!("PROBLEM NOT REPRODUCED");
        } else {
            println!("PROBLEM CONFIRMED");
        }
        assert!(actual.starts_with("HTTP/1.1 200"), "{actual}");
    }

    #[tokio::test]
    async fn verify_f435_transfer_codings_are_refused_before_authentication() {
        let body = r#"{"code":"ok"}"#;
        for field in [
            "Transfer-Encoding: gzip",
            "transfer-encoding: chunked",
            "Transfer-Encoding: gzip, chunked",
        ] {
            let request = format!(
                "POST /api/session HTTP/1.1\r\nHost: h\r\n{field}\r\nContent-Length: {}\r\n\r\n{body}",
                body.len()
            );
            let (out, _) = ask(&SignInSessions, "127.0.0.1", request).await;
            assert!(out.starts_with("HTTP/1.1 400"), "{field}: {out}");
        }
        let (out, _) = ask(
            &SignInSessions,
            "127.0.0.1",
            post("/api/session", &serde_json::json!({ "code": "ok" })),
        )
        .await;
        assert!(out.starts_with("HTTP/1.1 200"), "{out}");
        println!("FIX VERIFIED: F435 unsupported transfer coding is refused before auth");
    }

    #[tokio::test]
    async fn verify_f436_request_lines_across_version_spacing_and_arity() {
        let body = r#"{"code":"ok"}"#;
        for line in [
            "POST /api/session HTTP/0.9",
            "POST  /api/session HTTP/1.1",
            "POST /api/session HTTP/1.1 extra",
        ] {
            let request = format!(
                "{line}\r\nHost: h\r\nContent-Length: {}\r\n\r\n{body}",
                body.len()
            );
            let (out, _) = ask(&SignInSessions, "127.0.0.1", request).await;
            assert!(out.starts_with("HTTP/1.1 400"), "{line:?}: {out}");
        }
        for version in ["HTTP/1.0", "HTTP/1.1"] {
            let request = format!(
                "POST /api/session {version}\r\nHost: h\r\nContent-Length: {}\r\n\r\n{body}",
                body.len()
            );
            let (out, _) = ask(&SignInSessions, "127.0.0.1", request).await;
            assert!(out.starts_with("HTTP/1.1 200"), "{version}: {out}");
        }
        println!("FIX VERIFIED: F436 only exact supported HTTP/1 request lines reach auth");
    }

    #[tokio::test]
    async fn verify_f437_field_names_across_leading_internal_and_precolon_whitespace() {
        for field in [
            " Authorization: Bearer good",
            "Authori zation: Bearer good",
            "Authorization\t: Bearer good",
        ] {
            let request = format!("DELETE /api/session HTTP/1.1\r\nHost: h\r\n{field}\r\n\r\n");
            let (out, _) = ask(&EndSessions, "127.0.0.1", request).await;
            assert!(out.starts_with("HTTP/1.1 400"), "{field:?}: {out}");
        }
        let valid = "DELETE /api/session HTTP/1.1\r\nHost: h\r\nauthorization: Bearer good\r\n\r\n";
        let (out, _) = ask(&EndSessions, "127.0.0.1", valid.to_string()).await;
        assert!(out.starts_with("HTTP/1.1 200"), "{out}");
        println!("FIX VERIFIED: F437 invalid field names are never normalized into auth");
    }

    #[tokio::test]
    async fn verify_f438_authorization_is_single_across_order_and_equal_values() {
        for fields in [
            "Authorization: Bearer good\r\nAuthorization: Bearer bad",
            "Authorization: Bearer bad\r\nAuthorization: Bearer good",
            "Authorization: Bearer good\r\nAuthorization: Bearer good",
        ] {
            let request = format!("DELETE /api/session HTTP/1.1\r\nHost: h\r\n{fields}\r\n\r\n");
            let (out, _) = ask(&EndSessions, "127.0.0.1", request).await;
            assert!(out.starts_with("HTTP/1.1 400"), "{fields:?}: {out}");
        }
        let single =
            "DELETE /api/session HTTP/1.1\r\nHost: h\r\nAuthorization: Bearer good\r\n\r\n";
        let (out, _) = ask(&EndSessions, "127.0.0.1", single.to_string()).await;
        assert!(out.starts_with("HTTP/1.1 200"), "{out}");
        println!("FIX VERIFIED: F438 Authorization is never resolved first-wins");
    }

    #[tokio::test]
    async fn verify_f439_bearer_scheme_case_boundaries_and_other_scheme() {
        for scheme in ["bearer", "BEARER", "BeArEr"] {
            let request = format!(
                "DELETE /api/session HTTP/1.1\r\nHost: h\r\nAuthorization: {scheme} good\r\n\r\n"
            );
            let (out, _) = ask(&EndSessions, "127.0.0.1", request).await;
            assert!(out.starts_with("HTTP/1.1 200"), "{scheme}: {out}");
        }
        let other = "DELETE /api/session HTTP/1.1\r\nHost: h\r\nAuthorization: Basic good\r\n\r\n";
        let (out, _) = ask(&EndSessions, "127.0.0.1", other.to_string()).await;
        assert!(out.starts_with("HTTP/1.1 401"), "{out}");
        println!("FIX VERIFIED: F439 Bearer is case-insensitive without accepting other schemes");
    }
}
