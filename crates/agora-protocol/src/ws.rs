//! WebSocket transport for the framed protocol (ADR-0011), shared by the hub and the node's uplink. One binary WebSocket message carries exactly one
//! encoded [`Frame`]; the framing layer itself does not depend on WebSocket (so QUIC and SSH stdio can carry the
//! same frames later). TLS wraps the stream before it gets here: any `AsyncRead + AsyncWrite` works.

use std::fmt;

use crate::frame::DEFAULT_MAX_PAYLOAD;
use crate::{Decoder, Frame};
use futures_util::{SinkExt, StreamExt};
use tokio::io::{AsyncRead, AsyncWrite};
use tokio_tungstenite::tungstenite::protocol::WebSocketConfig;
use tokio_tungstenite::tungstenite::Message;
use tokio_tungstenite::WebSocketStream;

/// Headroom over the payload limit for the frame header.
const HEADER_ROOM: usize = 32;

#[derive(Debug)]
pub enum TransportError {
    /// The WebSocket layer failed (I/O, handshake, oversized message).
    Ws(String),
    /// The peer sent something that is not exactly one valid frame.
    BadFrame,
    /// The peer closed the connection and said why: the close reason, a stable error code (`docs/specs/error-codes.md`).
    Refused(String),
}

impl fmt::Display for TransportError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Ws(e) => write!(f, "websocket: {e}"),
            Self::BadFrame => write!(f, "peer sent a malformed frame"),
            Self::Refused(code) => write!(f, "peer closed the connection: {code}"),
        }
    }
}

impl std::error::Error for TransportError {}

fn ws_err(e: impl fmt::Display) -> TransportError {
    TransportError::Ws(e.to_string())
}

/// Why a read failed. A peer that is gone without a close (its process was killed, or the machine) is said in plain words: the TLS
/// layer's own sentence for it names a page of its manual and reads like a fault in the certificates.
fn cut_off(e: tokio_tungstenite::tungstenite::Error) -> TransportError {
    use tokio_tungstenite::tungstenite::Error;
    match e {
        Error::Io(io) if io.kind() == std::io::ErrorKind::UnexpectedEof => {
            TransportError::Ws("the connection ended without a close".into())
        }
        e => ws_err(e),
    }
}

fn config() -> WebSocketConfig {
    WebSocketConfig {
        max_message_size: Some(DEFAULT_MAX_PAYLOAD + HEADER_ROOM),
        max_frame_size: Some(DEFAULT_MAX_PAYLOAD + HEADER_ROOM),
        ..WebSocketConfig::default()
    }
}

/// A connection carrying frames.
pub struct Conn<S> {
    ws: WebSocketStream<S>,
    /// Between [`Conn::cork`] and [`Conn::uncork`]: frames sent wait in the write buffer instead of each being written at once.
    corked: bool,
    /// Bytes held since the last write while corked; at [`CORK_LIMIT`] they are written without waiting for `uncork`.
    corked_bytes: usize,
    /// See [`Conn::from_browser`].
    browser: bool,
}

/// The most a corked connection holds back before it writes anyway (t-4538): a long run of frames goes out in pieces of this size, so
/// the first of them never waits for the run's end, and the buffer stays small.
const CORK_LIMIT: usize = 64 * 1024;

impl<S> Conn<S> {
    fn wrap(ws: WebSocketStream<S>) -> Self {
        Conn {
            ws,
            corked: false,
            corked_bytes: 0,
            browser: false,
        }
    }
}

/// Server side: perform the WebSocket upgrade on an accepted (and, in production, TLS-wrapped) stream.
pub async fn accept<S>(stream: S) -> Result<Conn<S>, TransportError>
where
    S: AsyncRead + AsyncWrite + Unpin,
{
    let ws = tokio_tungstenite::accept_async_with_config(stream, Some(config()))
        .await
        .map_err(ws_err)?;
    Ok(Conn::wrap(ws))
}

/// Subprotocol a browser client offers, next to `agora.bearer.<token>`.
pub const SUBPROTOCOL: &str = "agora.v1";
const BEARER_PREFIX: &str = "agora.bearer.";

/// Server side that also returns the bearer token the peer presented in `Authorization: Bearer <token>`, if any
/// (clients authenticate this way; nodes authenticate with their TLS certificate).
#[allow(clippy::result_large_err)] // the error type of the callback is dictated by tungstenite
pub async fn accept_with_token<S>(stream: S) -> Result<(Conn<S>, Option<String>), TransportError>
where
    S: AsyncRead + AsyncWrite + Unpin,
{
    use tokio_tungstenite::tungstenite::handshake::server::{Request, Response};
    use tokio_tungstenite::tungstenite::http::HeaderValue;
    let mut token = None;
    let mut browser = false;
    let ws = tokio_tungstenite::accept_hdr_async_with_config(
        stream,
        |req: &Request, resp: Response| {
            token = req
                .headers()
                .get("authorization")
                .and_then(|v| v.to_str().ok())
                .and_then(|v| v.strip_prefix("Bearer "))
                .map(str::to_string);
            let mut resp = resp;
            // Browsers cannot set headers on a WebSocket; they offer subprotocols instead:
            // `agora.v1` and `agora.bearer.<token>`. Echo only `agora.v1`, never the token.
            let mut speaks_v1 = false;
            for offered in req
                .headers()
                .get_all("sec-websocket-protocol")
                .iter()
                .filter_map(|v| v.to_str().ok())
            {
                for p in offered.split(',').map(str::trim) {
                    if p == SUBPROTOCOL {
                        speaks_v1 = true;
                    } else if let Some(t) = p.strip_prefix(BEARER_PREFIX) {
                        if token.is_none() {
                            token = Some(t.to_string());
                        }
                    }
                }
            }
            browser = speaks_v1;
            if speaks_v1 {
                resp.headers_mut().insert(
                    "sec-websocket-protocol",
                    HeaderValue::from_static(SUBPROTOCOL),
                );
            }
            Ok(resp)
        },
        Some(config()),
    )
    .await
    .map_err(ws_err)?;
    let mut conn = Conn::wrap(ws);
    conn.browser = browser;
    Ok((conn, token))
}

/// Client side presenting a bearer token (what a client of the hub does after signing in).
pub async fn connect_with_token<S>(
    stream: S,
    url: &str,
    token: &str,
) -> Result<Conn<S>, TransportError>
where
    S: AsyncRead + AsyncWrite + Unpin,
{
    use tokio_tungstenite::tungstenite::client::IntoClientRequest;
    let mut req = url.into_client_request().map_err(ws_err)?;
    req.headers_mut().insert(
        "authorization",
        format!("Bearer {token}").parse().map_err(ws_err)?,
    );
    let (ws, _) = tokio_tungstenite::client_async_with_config(req, stream, Some(config()))
        .await
        .map_err(ws_err)?;
    Ok(Conn::wrap(ws))
}

/// Client side the way a browser does it: the token travels as a subprotocol, not a header.
pub async fn connect_with_subprotocol_token<S>(
    stream: S,
    url: &str,
    token: &str,
) -> Result<Conn<S>, TransportError>
where
    S: AsyncRead + AsyncWrite + Unpin,
{
    use tokio_tungstenite::tungstenite::client::IntoClientRequest;
    let mut req = url.into_client_request().map_err(ws_err)?;
    req.headers_mut().insert(
        "sec-websocket-protocol",
        format!("{SUBPROTOCOL}, {BEARER_PREFIX}{token}")
            .parse()
            .map_err(ws_err)?,
    );
    let (ws, _) = tokio_tungstenite::client_async_with_config(req, stream, Some(config()))
        .await
        .map_err(ws_err)?;
    Ok(Conn::wrap(ws))
}

/// Client side (used by tests here; the node uplink has its own dialer).
pub async fn connect<S>(stream: S, url: &str) -> Result<Conn<S>, TransportError>
where
    S: AsyncRead + AsyncWrite + Unpin,
{
    let (ws, _) = tokio_tungstenite::client_async_with_config(url, stream, Some(config()))
        .await
        .map_err(ws_err)?;
    Ok(Conn::wrap(ws))
}

impl<S> Conn<S>
where
    S: AsyncRead + AsyncWrite + Unpin,
{
    /// Next frame, or `None` when the peer closed the connection.
    pub async fn recv(&mut self) -> Result<Option<Frame>, TransportError> {
        loop {
            match self.ws.next().await {
                // A close that says why carries a stable error code (see `close_with`); one that does not is an ordinary end.
                Some(Ok(Message::Close(Some(c)))) if !c.reason.is_empty() => {
                    return Err(TransportError::Refused(c.reason.into_owned()))
                }
                None | Some(Ok(Message::Close(_))) => return Ok(None),
                Some(Err(e)) => return Err(cut_off(e)),
                Some(Ok(Message::Binary(bytes))) => {
                    let mut dec = Decoder::new(DEFAULT_MAX_PAYLOAD);
                    dec.push(&bytes);
                    let frame = dec
                        .next_frame()
                        .map_err(|_| TransportError::BadFrame)?
                        .ok_or(TransportError::BadFrame)?;
                    if dec.buffered() != 0 {
                        return Err(TransportError::BadFrame); // trailing bytes: not exactly one frame
                    }
                    return Ok(Some(frame));
                }
                // Text is not part of the protocol; ping/pong are answered by the library.
                Some(Ok(Message::Text(_))) => return Err(TransportError::BadFrame),
                Some(Ok(_)) => {}
            }
        }
    }

    pub async fn send(&mut self, frame: &Frame) -> Result<(), TransportError> {
        let bytes = frame
            .encode(DEFAULT_MAX_PAYLOAD)
            .map_err(|_| TransportError::BadFrame)?;
        self.send_bytes(bytes).await
    }

    /// Sends a frame that [`Frame::encode`] already made, so one encoding can go to many connections (t-5298: a hub's board refresh,
    /// 114–256 KiB, was encoded again for each window). The bytes are taken as they are: only a caller that encoded them sends them.
    pub async fn send_encoded(&mut self, frame: &[u8]) -> Result<(), TransportError> {
        self.send_bytes(frame.to_vec()).await
    }

    async fn send_bytes(&mut self, bytes: Vec<u8>) -> Result<(), TransportError> {
        if self.corked {
            // Waits only when the write buffer is full: then what it holds is written first (the peer's pace still holds back).
            self.corked_bytes += bytes.len();
            self.ws.feed(Message::Binary(bytes)).await.map_err(ws_err)?;
            if self.corked_bytes >= CORK_LIMIT {
                self.corked_bytes = 0;
                self.ws.flush().await.map_err(ws_err)?;
            }
            Ok(())
        } else {
            self.ws.send(Message::Binary(bytes)).await.map_err(ws_err)
        }
    }

    /// Whether the peer of an accepted connection asked for it as a browser does, with [`SUBPROTOCOL`] (a browser can set no header).
    pub fn from_browser(&self) -> bool {
        self.browser
    }

    /// Sends a WebSocket ping. The peer's browser or library answers it by itself ([`Conn::recv`] passes over the answer), so it needs
    /// nothing of the peer's version.
    pub async fn ping(&mut self) -> Result<(), TransportError> {
        self.ws
            .send(Message::Ping(Vec::new()))
            .await
            .map_err(ws_err)
    }

    /// From here on, frames sent are held in the write buffer (written at [`CORK_LIMIT`]) until [`Conn::uncork`] writes them together:
    /// one write and as few TLS records as the bytes need for a run of frames, instead of one each (t-4538: a hub sending every
    /// window each event in its own write spent its two cores on that at 50 windows).
    pub fn cork(&mut self) {
        self.corked = true;
    }

    /// Writes whatever [`Conn::cork`] held, and sends each frame at once again.
    pub async fn uncork(&mut self) -> Result<(), TransportError> {
        self.corked = false;
        self.corked_bytes = 0;
        self.ws.flush().await.map_err(ws_err)
    }

    pub async fn close(&mut self) {
        let _ = self.ws.close(None).await;
    }

    /// Ends the connection saying why: a WebSocket close (1008, policy violation) whose reason is the stable error `code`, so the
    /// peer's [`recv`](Self::recv) returns [`TransportError::Refused`] instead of a bare reset. Then waits (at most 5 s) for the
    /// peer's side of the close, reading and dropping whatever it still sends: closing with unread data would reset the
    /// connection and the peer could lose the reason.
    pub async fn close_with(&mut self, code: &str) {
        use tokio_tungstenite::tungstenite::protocol::frame::coding::CloseCode;
        use tokio_tungstenite::tungstenite::protocol::CloseFrame;
        // A close reason is at most 123 bytes; error codes are short ASCII, but never send a frame the peer must reject.
        let reason: String = code.chars().filter(char::is_ascii).take(123).collect();
        let frame = CloseFrame {
            code: CloseCode::Policy,
            reason: reason.into(),
        };
        if self.ws.close(Some(frame)).await.is_err() {
            return;
        }
        let _ = tokio::time::timeout(std::time::Duration::from_secs(5), async {
            while let Some(Ok(_)) = self.ws.next().await {}
        })
        .await;
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests {
    use super::*;
    use tokio::net::{TcpListener, TcpStream};

    async fn pair() -> (Conn<TcpStream>, Conn<TcpStream>) {
        let l = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = l.local_addr().unwrap();
        let server = tokio::spawn(async move {
            let (s, _) = l.accept().await.unwrap();
            accept(s).await.unwrap()
        });
        let c = TcpStream::connect(addr).await.unwrap();
        let client = connect(c, &format!("ws://{addr}/")).await.unwrap();
        (server.await.unwrap(), client)
    }

    fn frame(stream_id: u32, payload: &[u8]) -> Frame {
        Frame {
            stream_id,
            kind: 0,
            seq: Some(9),
            payload: payload.to_vec(),
        }
    }

    #[tokio::test]
    async fn a_close_with_a_code_reaches_the_peer_even_while_it_is_still_sending() {
        let (mut s, mut c) = pair().await;
        // The peer has sent frames the closing side never reads. 64 KiB: enough to leave data unread when the close is
        // sent, and little enough that every send completes on this one-thread runtime before anything reads (Windows
        // loopback holds about 188 KiB, so 50 frames hung there, #1094).
        for i in 0..16 {
            // A loopback that buffers less than the burst would block here for ever; fail with a reason instead.
            tokio::time::timeout(
                std::time::Duration::from_secs(10),
                c.send(&frame(2, &[7; 4096])),
            )
            .await
            .unwrap_or_else(|_| {
                panic!("send {i} waited 10 s: this loopback buffers less than 64 KiB")
            })
            .unwrap();
        }
        let closing = tokio::spawn(async move { s.close_with("protocol.producer_mismatch").await });
        let mut got = None;
        for _ in 0..100 {
            match c.recv().await {
                Err(TransportError::Refused(code)) => {
                    got = Some(code);
                    break;
                }
                Ok(Some(_)) => {}
                other => panic!("expected the close reason, got {other:?}"),
            }
        }
        assert_eq!(got.as_deref(), Some("protocol.producer_mismatch"));
        drop(c);
        closing.await.unwrap();
    }

    #[tokio::test]
    async fn frames_round_trip_in_both_directions() {
        let (mut s, mut c) = pair().await;
        c.send(&frame(2, b"up")).await.unwrap();
        assert_eq!(s.recv().await.unwrap().unwrap(), frame(2, b"up"));
        s.send(&frame(0, b"down")).await.unwrap();
        assert_eq!(c.recv().await.unwrap().unwrap(), frame(0, b"down"));
    }

    #[tokio::test]
    async fn a_browser_style_client_passes_its_token_as_a_subprotocol() {
        let l = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = l.local_addr().unwrap();
        let server = tokio::spawn(async move {
            let (s, _) = l.accept().await.unwrap();
            accept_with_token(s).await.unwrap()
        });
        let c = TcpStream::connect(addr).await.unwrap();
        let mut client = connect_with_subprotocol_token(c, &format!("ws://{addr}/"), "s3cret")
            .await
            .unwrap();
        let (mut conn, token) = server.await.unwrap();
        assert_eq!(token.as_deref(), Some("s3cret"));
        assert!(conn.from_browser());
        client.send(&frame(2, b"hi")).await.unwrap();
        assert_eq!(conn.recv().await.unwrap().unwrap(), frame(2, b"hi"));
    }

    #[tokio::test]
    async fn a_client_with_its_token_in_a_header_is_no_browser() {
        let l = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = l.local_addr().unwrap();
        let server = tokio::spawn(async move {
            let (s, _) = l.accept().await.unwrap();
            accept_with_token(s).await.unwrap()
        });
        let c = TcpStream::connect(addr).await.unwrap();
        let _client = connect_with_token(c, &format!("ws://{addr}/"), "s3cret")
            .await
            .unwrap();
        let (conn, token) = server.await.unwrap();
        assert_eq!(token.as_deref(), Some("s3cret"));
        assert!(!conn.from_browser());
    }

    #[tokio::test]
    async fn order_is_preserved() {
        let (mut s, mut c) = pair().await;
        for i in 0..50u8 {
            c.send(&frame(2, &[i])).await.unwrap();
        }
        for i in 0..50u8 {
            assert_eq!(s.recv().await.unwrap().unwrap().payload, [i]);
        }
    }

    /// t-4538: corked frames wait in the write buffer until `uncork`, then arrive whole and in order; after it each send goes out at once.
    #[tokio::test]
    async fn corked_frames_are_written_together_at_uncork() {
        let (mut s, mut c) = pair().await;
        s.cork();
        for i in 0..20u8 {
            s.send(&frame(2, &[i])).await.unwrap();
        }
        let early = tokio::time::timeout(std::time::Duration::from_millis(200), c.recv()).await;
        assert!(early.is_err(), "a corked frame was written before uncork");
        s.uncork().await.unwrap();
        for i in 0..20u8 {
            assert_eq!(c.recv().await.unwrap().unwrap(), frame(2, &[i]));
        }
        s.send(&frame(0, b"after")).await.unwrap();
        let after = tokio::time::timeout(std::time::Duration::from_secs(10), c.recv()).await;
        assert_eq!(after.unwrap().unwrap().unwrap(), frame(0, b"after"));
    }

    /// t-4538: a corked run longer than `CORK_LIMIT` is written as it goes: its first frames arrive before `uncork`.
    #[tokio::test]
    async fn a_long_corked_run_is_written_at_the_limit_without_waiting_for_uncork() {
        let (mut s, mut c) = pair().await;
        let chunk = vec![7u8; 16 * 1024];
        s.cork();
        for i in 0..6u8 {
            s.send(&frame(2, &[&[i][..], &chunk[..]].concat()))
                .await
                .unwrap();
        }
        // Four frames pass the limit: those four are written; the last two wait for uncork.
        for i in 0..4u8 {
            let got = tokio::time::timeout(std::time::Duration::from_secs(10), c.recv()).await;
            let got = got
                .expect("a frame past the limit waited for uncork")
                .unwrap()
                .unwrap();
            assert_eq!(got, frame(2, &[&[i][..], &chunk[..]].concat()));
        }
        let early = tokio::time::timeout(std::time::Duration::from_millis(200), c.recv()).await;
        assert!(
            early.is_err(),
            "a frame under the limit was written before uncork"
        );
        s.uncork().await.unwrap();
        for i in 4..6u8 {
            assert_eq!(
                c.recv().await.unwrap().unwrap(),
                frame(2, &[&[i][..], &chunk[..]].concat())
            );
        }
    }

    #[test]
    fn a_connection_that_ended_without_a_close_is_said_in_plain_words() {
        use std::io::{Error as Io, ErrorKind};
        let says = |kind, text: &str| cut_off(Io::new(kind, text.to_string()).into()).to_string();
        let tls =
            "peer closed connection without sending TLS close_notify: https://docs.rs/rustls/";
        assert_eq!(
            says(ErrorKind::UnexpectedEof, tls),
            "websocket: the connection ended without a close"
        );
        // Any other end keeps its own words.
        let reset = says(ErrorKind::ConnectionReset, "reset by peer");
        assert!(reset.contains("reset by peer"), "{reset}");
    }

    #[tokio::test]
    async fn close_ends_the_stream() {
        let (mut s, mut c) = pair().await;
        c.close().await;
        assert!(s.recv().await.unwrap().is_none());
    }

    #[tokio::test]
    async fn a_message_with_two_frames_or_garbage_is_rejected() {
        let (mut s, mut c) = pair().await;
        let mut two = frame(1, b"a").encode(1024).unwrap();
        two.extend(frame(1, b"b").encode(1024).unwrap());
        c.ws.send(Message::Binary(two)).await.unwrap();
        assert!(matches!(s.recv().await, Err(TransportError::BadFrame)));
        c.ws.send(Message::Binary(vec![0xff; 4])).await.unwrap();
        assert!(matches!(s.recv().await, Err(TransportError::BadFrame)));
        c.ws.send(Message::Text("hi".into())).await.unwrap();
        assert!(matches!(s.recv().await, Err(TransportError::BadFrame)));
    }

    #[tokio::test]
    async fn oversized_message_is_refused_before_buffering_it() {
        let (mut s, mut c) = pair().await;
        // The sender and the refusing receiver must run together: a receiver that stops reading while the sender
        // is still writing a megabyte blocks the sender once the socket buffers fill (small on macOS). Dropping
        // the receiver after the error is what a real server does when it closes the connection.
        let send = async {
            let _ =
                c.ws.send(Message::Binary(vec![0; DEFAULT_MAX_PAYLOAD + 1024]))
                    .await;
        };
        let recv = async {
            let r = s.recv().await;
            drop(s);
            r
        };
        let (_, r) = tokio::time::timeout(std::time::Duration::from_secs(10), async {
            tokio::join!(send, recv)
        })
        .await
        .expect("must not hang");
        assert!(r.is_err());
    }

    /// Replay of the shared-folder pile: a client may offer its subprotocols in more than one `Sec-WebSocket-Protocol` header (a proxy or a
    /// library splits them); the server answers `agora.v1` if any header offers it, and never echoes the token. A raw request is sent because a
    /// WebSocket client library checks the answer against the first header only.
    #[tokio::test]
    async fn the_subprotocol_is_found_in_a_later_header_too() {
        use tokio::io::{AsyncReadExt, AsyncWriteExt};
        let l = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = l.local_addr().unwrap();
        let server = tokio::spawn(async move {
            let (s, _) = l.accept().await.unwrap();
            accept_with_token(s).await.unwrap().1
        });
        let mut c = TcpStream::connect(addr).await.unwrap();
        let request = format!(
            "GET / HTTP/1.1\r\nHost: {addr}\r\nConnection: Upgrade\r\nUpgrade: websocket\r\nSec-WebSocket-Version: 13\r\n\
             Sec-WebSocket-Key: dGhlIHNhbXBsZSBub25jZQ==\r\nSec-WebSocket-Protocol: agora.bearer.s3cret\r\n\
             Sec-WebSocket-Protocol: agora.v1\r\n\r\n"
        );
        c.write_all(request.as_bytes()).await.unwrap();
        let mut answer = Vec::new();
        let mut buf = [0u8; 512];
        while !answer.windows(4).any(|w| w == b"\r\n\r\n") {
            let n = c.read(&mut buf).await.unwrap();
            assert!(n > 0, "the server closed before answering");
            answer.extend_from_slice(&buf[..n]);
        }
        let text = String::from_utf8_lossy(&answer).to_lowercase();
        assert!(text.starts_with("http/1.1 101"), "{text}");
        assert!(text.contains("sec-websocket-protocol: agora.v1"), "{text}");
        assert!(
            !text.contains("s3cret"),
            "the token is never echoed: {text}"
        );
        assert_eq!(server.await.unwrap().as_deref(), Some("s3cret"));
    }

    #[tokio::test]
    async fn empty_binary_message_is_bad_frame_and_ping_is_transparent() {
        let (mut s, mut c) = pair().await;
        c.ws.send(Message::Binary(Vec::new())).await.unwrap();
        assert!(matches!(s.recv().await, Err(TransportError::BadFrame)));

        c.ws.send(Message::Ping(b"keepalive".as_slice().into()))
            .await
            .unwrap();
        let expected = frame(2, b"after-ping");
        c.send(&expected).await.unwrap();
        assert_eq!(s.recv().await.unwrap(), Some(expected));
    }

    #[tokio::test]
    async fn close_with_sanitizes_long_non_ascii_reason_and_empty_reason_is_ordinary_close() {
        let (mut s, mut c) = pair().await;
        let long_reason = format!("err.{}🦀", "x".repeat(200));
        let srv = tokio::spawn(async move {
            s.close_with(&long_reason).await;
        });
        match c.recv().await {
            Err(TransportError::Refused(reason)) => {
                assert_eq!(reason.len(), 123);
                assert!(reason.is_ascii());
                assert!(reason.starts_with("err."));
            }
            other => panic!("expected Refused, got {other:?}"),
        }
        c.close().await;
        srv.await.unwrap();

        let (mut s2, mut c2) = pair().await;
        let srv2 = tokio::spawn(async move {
            s2.close_with("").await;
        });
        assert_eq!(c2.recv().await.unwrap(), None);
        c2.close().await;
        srv2.await.unwrap();
    }

    #[tokio::test]
    async fn authorization_header_takes_precedence_over_subprotocol_token() {
        use tokio::io::AsyncWriteExt;
        let l = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = l.local_addr().unwrap();
        let server = tokio::spawn(async move {
            let (s, _) = l.accept().await.unwrap();
            accept_with_token(s).await.unwrap().1
        });
        let mut c = TcpStream::connect(addr).await.unwrap();
        let request = format!(
            "GET / HTTP/1.1\r\nHost: {addr}\r\nConnection: Upgrade\r\nUpgrade: websocket\r\nSec-WebSocket-Version: 13\r\n\
             Sec-WebSocket-Key: dGhlIHNhbXBsZSBub25jZQ==\r\nAuthorization: Bearer header-tok\r\n\
             Sec-WebSocket-Protocol: agora.v1, agora.bearer.sub-tok\r\n\r\n"
        );
        c.write_all(request.as_bytes()).await.unwrap();
        assert_eq!(server.await.unwrap().as_deref(), Some("header-tok"));
    }

    #[tokio::test]
    async fn cork_flushes_immediately_when_single_frame_exceeds_cork_limit() {
        let (mut s, mut c) = pair().await;
        s.cork();
        let big = frame(3, &vec![0x5A; CORK_LIMIT + 128]);
        s.send(&big).await.unwrap();
        let got = tokio::time::timeout(std::time::Duration::from_secs(2), c.recv())
            .await
            .expect("a single frame >= CORK_LIMIT must flush without uncork")
            .unwrap();
        assert_eq!(got, Some(big));
        s.uncork().await.unwrap();
    }
}
