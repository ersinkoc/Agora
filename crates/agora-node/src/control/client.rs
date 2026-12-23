//! The control socket's client, as the CLI and the TUI use it.

use super::*;

pub struct Client {
    pub(super) stream: LocalStream,
    pub(super) decoder: Decoder,
    pub(super) next_request: u64,
    /// Frames that arrived while waiting for a response (terminal output).
    pub pending: VecDeque<Frame>,
}

impl Client {
    /// Opens the node's control socket. When the token file beside the socket holds a token (a node that confines agents on Linux
    /// requires it, ADR-0082) it is presented first, so every caller keeps its own contract; a node that does not know the command (an
    /// older one) or does not require the token carries on. `PermissionDenied` when the node refuses the token.
    pub fn connect(path: &Path) -> io::Result<Self> {
        let mut c = Self::open(path)?;
        let mut tried = None;
        loop {
            let Some(token) =
                crate::control_token::read_token(&crate::control_token::token_path(path))
            else {
                return Ok(c);
            };
            if tried.as_ref() == Some(&token) {
                return Err(io::Error::new(
                    io::ErrorKind::PermissionDenied,
                    "the node refused the control token",
                ));
            }
            match c.call(Cmd::ControlAuth(v1::ControlAuth {
                token: token.clone(),
            }))? {
                Ok(_) => return Ok(c),
                Err(e) if e.code == ErrorCode::AuthUnauthenticated.as_str() => {
                    // A node starting at this moment may not have replaced the file yet: once more, on a new connection, if the
                    // file changed since.
                    tried = Some(token);
                    c = Self::open(path)?;
                }
                // A node that does not know the command: no token needed.
                Err(_) => return Ok(c),
            }
        }
    }

    /// Like [`connect`](Self::connect), for a command that a person waits for: `TimedOut` when the node does not answer within `limit`.
    /// The system takes a connection for a node that never looks at it (it hangs, or can open no more files), so an open connection says
    /// nothing; the node is asked `ControlAuth` even without a token, which it answers at once and which does nothing (F518977). No command
    /// was sent when this fails. Only for the node's own socket, not for an agent's mesh endpoint.
    pub fn connect_within(path: &Path, limit: Duration) -> io::Result<Self> {
        let until = Instant::now() + limit;
        let mut tried = None;
        loop {
            let mut c = Self::open(path)?;
            let token = crate::control_token::read_token(&crate::control_token::token_path(path));
            if token.is_some() && tried == token {
                return Err(io::Error::new(
                    io::ErrorKind::PermissionDenied,
                    "the node refused the control token",
                ));
            }
            let ask = v1::CommandRequest {
                request_id: "connect".into(),
                command: Some(Cmd::ControlAuth(v1::ControlAuth {
                    token: token.clone().unwrap_or_default(),
                })),
                ..Default::default()
            };
            let left = until.saturating_duration_since(Instant::now());
            match c.request(&ask, left)?.result {
                Some(Res::Err(e)) if e.code == ErrorCode::AuthUnauthenticated.as_str() => {
                    if token.is_none() {
                        // It asks for a token this process cannot read, and ended the connection: the caller's own command says so.
                        return Self::open(path);
                    }
                    // As in `connect`: once more if the file changed since.
                    tried = token;
                }
                _ => return Ok(c),
            }
        }
    }

    /// Opens the socket and presents no token, as a client that does not know the token (an old one, a script, a confined agent) does. A
    /// node that requires the token answers every command but `ControlAuth` with `auth.unauthenticated`; tests use this to prove it.
    pub fn connect_unauthenticated(path: &Path) -> io::Result<Self> {
        Self::open(path)
    }

    pub(super) fn open(path: &Path) -> io::Result<Self> {
        let stream = local_connect(path)?;
        Ok(Self {
            stream,
            decoder: Decoder::new(DEFAULT_MAX_PAYLOAD),
            next_request: 1,
            pending: VecDeque::new(),
        })
    }

    /// The connection itself, for a caller that carries its bytes on (`agora node stdio`). Whatever was proved at connect stays proved.
    pub fn into_stream(self) -> LocalStream {
        self.stream
    }

    /// A second handle for writing from another thread (for example forwarding keystrokes).
    pub fn writer(&self) -> io::Result<RequestWriter> {
        Ok(RequestWriter {
            stream: Arc::new(Mutex::new(self.stream.try_clone()?)),
            next_request: Arc::new(AtomicU64::new(1_000_000)),
        })
    }

    /// Send a command on the commands stream and wait for its response.
    pub fn call(&mut self, cmd: Cmd) -> io::Result<Result<v1::CommandOk, v1::ErrorInfo>> {
        self.call_on(STREAM_COMMANDS, cmd)
    }

    /// Like [`call`](Self::call), sending the request on `stream_id` (opens a terminal stream for
    /// `TerminalSubscribe`).
    pub fn call_on(
        &mut self,
        stream_id: u32,
        cmd: Cmd,
    ) -> io::Result<Result<v1::CommandOk, v1::ErrorInfo>> {
        self.call_full(stream_id, "", cmd)
    }

    /// Like [`call`](Self::call) with an idempotency key: a retry with the same key gets the first response
    /// and does not repeat the effect.
    pub fn call_with_key(
        &mut self,
        key: &str,
        cmd: Cmd,
    ) -> io::Result<Result<v1::CommandOk, v1::ErrorInfo>> {
        self.call_full(STREAM_COMMANDS, key, cmd)
    }

    pub(super) fn call_full(
        &mut self,
        stream_id: u32,
        key: &str,
        cmd: Cmd,
    ) -> io::Result<Result<v1::CommandOk, v1::ErrorInfo>> {
        let id = self.next_request;
        self.next_request += 1;
        let req = v1::CommandRequest {
            request_id: id.to_string(),
            idempotency_key: key.to_string(),
            command: Some(cmd),
            target_node: String::new(),
        };
        self.send_request(stream_id, &req)?;
        loop {
            // From the wire, not `pending`: frames set aside below must not be read back in this loop.
            let frame = self.read_wire_frame(None)?.ok_or_else(|| {
                io::Error::new(io::ErrorKind::UnexpectedEof, "node closed the connection")
            })?;
            if frame.stream_id == STREAM_COMMANDS && frame.kind == KIND_RESPONSE {
                let resp = v1::CommandResponse::decode(frame.payload.as_slice())
                    .map_err(|e| io::Error::new(io::ErrorKind::InvalidData, e.to_string()))?;
                if resp.request_id == id.to_string() {
                    return match resp.result {
                        Some(Res::Ok(ok)) => Ok(Ok(ok)),
                        Some(Res::Err(e)) => Ok(Err(e)),
                        None => Err(io::Error::new(io::ErrorKind::InvalidData, "empty response")),
                    };
                }
            } else {
                self.pending.push_back(frame);
            }
        }
    }

    /// Sends a request as it is (keeping its request id and idempotency key) and waits for its answer, up to `limit`.
    pub fn request(
        &mut self,
        req: &v1::CommandRequest,
        limit: Duration,
    ) -> io::Result<v1::CommandResponse> {
        self.request_on(STREAM_COMMANDS, req, limit)
    }

    /// Like [`request`](Self::request), sending on `stream_id` (a dynamic stream for `TerminalSubscribe`). Frames that
    /// arrive before the answer are kept in `pending`.
    pub fn request_on(
        &mut self,
        stream_id: u32,
        req: &v1::CommandRequest,
        limit: Duration,
    ) -> io::Result<v1::CommandResponse> {
        self.send_request(stream_id, req)?;
        let start = std::time::Instant::now();
        loop {
            let left = limit.saturating_sub(start.elapsed());
            if left.is_zero() {
                return Err(io::Error::new(io::ErrorKind::TimedOut, "no answer in time"));
            }
            let Some(frame) = self.read_wire_frame(Some(left))? else {
                continue;
            };
            if frame.stream_id == STREAM_COMMANDS && frame.kind == KIND_RESPONSE {
                let resp = v1::CommandResponse::decode(frame.payload.as_slice())
                    .map_err(|e| io::Error::new(io::ErrorKind::InvalidData, e.to_string()))?;
                if resp.request_id == req.request_id {
                    return Ok(resp);
                }
            } else {
                self.pending.push_back(frame);
            }
        }
    }

    /// A second handle on this connection for writing frames from another thread while this one reads (ADR-0088: the hub link's
    /// preview bridge writes what the hub sends while it reads what the node sends).
    pub fn frame_writer(&self) -> io::Result<FrameWriter> {
        Ok(FrameWriter(self.stream.try_clone()?))
    }

    /// Sends one frame that is not a request on `stream_id`: the data, credit and end of a relayed preview connection (ADR-0088).
    pub fn send_frame(&mut self, stream_id: u32, kind: u8, payload: Vec<u8>) -> io::Result<()> {
        let bytes = Frame {
            stream_id,
            kind,
            seq: None,
            payload,
        }
        .encode(DEFAULT_MAX_PAYLOAD)
        .map_err(|_| io::Error::new(io::ErrorKind::InvalidData, "frame too large"))?;
        self.stream.write_all(&bytes)
    }

    pub(super) fn send_request(
        &mut self,
        stream_id: u32,
        req: &v1::CommandRequest,
    ) -> io::Result<()> {
        let bytes = Frame {
            stream_id,
            kind: KIND_REQUEST,
            seq: None,
            payload: req.encode_to_vec(),
        }
        .encode(DEFAULT_MAX_PAYLOAD)
        .map_err(|_| io::Error::new(io::ErrorKind::InvalidData, "request too large"))?;
        self.stream.write_all(&bytes)
    }

    /// Next frame: from the pending queue, else from the socket. `Ok(None)` when the timeout passed;
    /// `Err(UnexpectedEof)` when the node closed the connection.
    pub fn read_frame(&mut self, timeout: Option<Duration>) -> io::Result<Option<Frame>> {
        if let Some(f) = self.pending.pop_front() {
            return Ok(Some(f));
        }
        self.read_wire_frame(timeout)
    }

    /// Next frame from the socket only (never from `pending`).
    pub(super) fn read_wire_frame(
        &mut self,
        timeout: Option<Duration>,
    ) -> io::Result<Option<Frame>> {
        // A node that answered and closed: its last frames are still read (macOS refuses the timeout then).
        self.stream.set_read_timeout_or_closed(timeout)?;
        let mut buf = vec![0u8; 16 * 1024];
        loop {
            match self.decoder.next_frame() {
                Ok(Some(f)) => return Ok(Some(f)),
                Ok(None) => {}
                Err(e) => return Err(io::Error::new(io::ErrorKind::InvalidData, e.to_string())),
            }
            match self.stream.read(&mut buf) {
                Ok(0) => {
                    return Err(io::Error::new(
                        io::ErrorKind::UnexpectedEof,
                        "node closed the connection",
                    ))
                }
                Ok(n) => self.decoder.push(&buf[..n]),
                Err(e)
                    if matches!(
                        e.kind(),
                        io::ErrorKind::WouldBlock
                            | io::ErrorKind::TimedOut
                            | io::ErrorKind::Interrupted
                    ) =>
                {
                    return Ok(None)
                }
                Err(e) => return Err(e),
            }
        }
    }
}

/// Fire-and-forget request sender for a [`Client`] connection (responses are read by the client).
pub struct RequestWriter {
    pub(super) stream: Arc<Mutex<LocalStream>>,
    pub(super) next_request: Arc<AtomicU64>,
}

impl RequestWriter {
    pub fn send(&self, cmd: Cmd) -> io::Result<()> {
        let id = self.next_request.fetch_add(1, Ordering::SeqCst);
        let req = v1::CommandRequest {
            request_id: id.to_string(),
            idempotency_key: String::new(),
            command: Some(cmd),
            target_node: String::new(),
        };
        let bytes = Frame {
            stream_id: STREAM_COMMANDS,
            kind: KIND_REQUEST,
            seq: None,
            payload: req.encode_to_vec(),
        }
        .encode(DEFAULT_MAX_PAYLOAD)
        .map_err(|_| io::Error::new(io::ErrorKind::InvalidData, "request too large"))?;
        let mut g = self.stream.lock().unwrap_or_else(|e| e.into_inner());
        g.write_all(&bytes)
    }
}
