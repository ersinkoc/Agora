//! The control socket's server: connections, requests, subscriptions and the pumps that stream terminals and chat.

use super::*;

#[cfg(test)]
use super::tests::accept_tests::observed_listen as local_listen;

/// How long one wait for a client lasts; nothing needs a look in between.
const ACCEPT_LOOK: Duration = Duration::from_secs(60);

/// A running control server. Dropping it stops accepting and removes the socket file.
pub struct ControlServer {
    pub(super) stop: Arc<AtomicBool>,
    pub(super) thread: Option<JoinHandle<()>>,
    /// Ends the accept wait at once; `None` where it could not be had (no descriptors left).
    pub(super) accept_stop: Option<agora_platform::LocalAcceptStop>,
    pub(super) path: PathBuf,
    /// ADR-0082: the control token file this server wrote, removed when it stops.
    pub(super) token_file: Option<PathBuf>,
}

impl ControlServer {
    pub fn start(path: &Path, ctx: Arc<ControlContext>) -> io::Result<Self> {
        let listener = local_listen(path)?;
        // Non-blocking so the accept after the readiness wait below never waits (a client that left in between).
        listener.set_nonblocking(true)?;
        // After the bind, which holds the node's lock: a second node on the same home fails there and never replaces the token of the
        // running one. Before the accept loop, so every connection that is answered is checked against the token in the file.
        let token_file = match &ctx.control_token {
            Some((token, file)) => {
                token.write(file)?;
                Some(file.clone())
            }
            None => None,
        };
        let stop = Arc::new(AtomicBool::new(false));
        let stop2 = Arc::clone(&stop);
        let accept_stop = listener.accept_stop()?;
        let signal = accept_stop.clone();
        let thread = std::thread::Builder::new()
            .name("agora-control".into())
            .spawn(move || {
                while !stop2.load(Ordering::Acquire) {
                    // A readiness wait, not a sleep between tries (#958): the hub's routed subscriptions each open a connection, and
                    // a fixed poll made every one of them wait up to `POLL` before it was read. `Drop` ends the wait at once, so it is
                    // long (t-13912); without the signal the stop is seen within `POLL`.
                    let next = match &signal {
                        Some(signal) => listener.accept_until_stop(ACCEPT_LOOK, signal),
                        None => listener.accept_timeout(POLL),
                    };
                    match next {
                        // A client that came as the server stops: not served.
                        Ok(Some(_)) if stop2.load(Ordering::Acquire) => break,
                        Ok(Some(stream)) => {
                            let (ctx, stop) = (Arc::clone(&ctx), Arc::clone(&stop2));
                            let _ = std::thread::Builder::new()
                                .name("agora-control-conn".into())
                                .spawn(move || handle_connection(stream, &ctx, &stop));
                        }
                        Ok(None) => {}
                        // A failing accept (no descriptors left) must not spin: back off before the next try.
                        Err(_) => std::thread::sleep(POLL),
                    }
                }
            })?;
        Ok(Self {
            stop,
            thread: Some(thread),
            accept_stop,
            path: path.to_path_buf(),
            token_file,
        })
    }

    pub fn path(&self) -> &Path {
        &self.path
    }
}

impl Drop for ControlServer {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Release);
        if let Some(t) = self.thread.take() {
            if let Some(signal) = &self.accept_stop {
                signal.signal();
            }
            let _ = t.join();
        }
        if let Some(f) = &self.token_file {
            let _ = std::fs::remove_file(f);
        }
    }
}

pub(super) type SharedWriter = Arc<Mutex<LocalStream>>;

pub(super) fn send(w: &SharedWriter, stream_id: u32, kind: u8, payload: Vec<u8>) -> io::Result<()> {
    let frame = Frame {
        stream_id,
        kind,
        seq: None,
        payload,
    };
    let bytes = frame
        .encode(DEFAULT_MAX_PAYLOAD)
        .map_err(|_| io::Error::new(io::ErrorKind::InvalidData, "frame too large"))?;
    let mut g = w.lock().unwrap_or_else(|e| e.into_inner());
    g.write_all(&bytes)
}

/// What one connection carries on its dynamic streams, by stream, for the frames the client sends on them.
#[derive(Default)]
pub(super) struct Streams {
    /// ADR-0088: the relayed preview connections.
    previews: HashMap<u32, Arc<crate::preview_relay::Inbox>>,
    /// ADR-0100 Amendment A: the terminal subscriptions, for the screens the client asks for on them.
    repainters: HashMap<u32, crate::terminal::Repainter>,
}

pub(super) fn handle_connection(
    stream: LocalStream,
    ctx: &Arc<ControlContext>,
    stop: &Arc<AtomicBool>,
) {
    let Ok(reader_side) = stream.try_clone() else {
        return;
    };
    let _ = reader_side.set_read_timeout(Some(POLL));
    let mut reader = reader_side;
    let writer: SharedWriter = Arc::new(Mutex::new(stream));
    let alive = Arc::new(AtomicBool::new(true));
    let mut decoder = Decoder::new(DEFAULT_MAX_PAYLOAD);
    let mut buf = vec![0u8; 16 * 1024];
    // ADR-0082: a node that requires the token answers nothing but `ControlAuth` until it succeeded on this connection.
    let mut authed = ctx.control_token.is_none();
    // ADR-0088 and ADR-0100 Amendment A: this connection's preview connections and terminal subscriptions, by stream.
    let mut streams = Streams::default();
    'conn: while !stop.load(Ordering::Acquire) {
        match reader.read(&mut buf) {
            Ok(0) => break,
            Ok(n) => decoder.push(&buf[..n]),
            Err(e)
                if matches!(
                    e.kind(),
                    io::ErrorKind::WouldBlock
                        | io::ErrorKind::TimedOut
                        | io::ErrorKind::Interrupted
                ) =>
            {
                continue
            }
            Err(_) => break,
        }
        loop {
            match decoder.next_frame() {
                Ok(Some(frame)) => {
                    if frame.kind == KIND_REQUEST {
                        if !handle_request(
                            &frame,
                            ctx,
                            &writer,
                            &alive,
                            stop,
                            &mut authed,
                            &mut streams,
                        ) {
                            break 'conn;
                        }
                    } else if authed
                        && frame.stream_id >= agora_protocol::frame::FIRST_DYNAMIC_STREAM
                    {
                        if frame.kind == agora_protocol::frame::kinds::TERMINAL_REPAINT {
                            // ADR-0100 Amendment A: a fresh screen queued behind what the subscription on this stream holds. A
                            // stream with no terminal subscription, or a payload that is not a `TerminalRepaint`, changes nothing.
                            if v1::TerminalRepaint::decode(frame.payload.as_slice()).is_ok() {
                                if let Some(r) = streams.repainters.get(&frame.stream_id) {
                                    r.request();
                                }
                            }
                        } else if let Some(inbox) = streams.previews.get(&frame.stream_id) {
                            // ADR-0088: data, credit and the end of a relayed preview connection.
                            // The inbox stays registered until its connection is over (a new connection on the stream seals it first).
                            inbox.push(frame.kind, &frame.payload);
                        }
                    }
                }
                Ok(None) => break,
                Err(_) => break 'conn,
            }
        }
    }
    alive.store(false, Ordering::Release);
    for inbox in streams.previews.values() {
        inbox.gone();
    }
    let _ = writer.lock().map(|w| w.shutdown());
}

/// Whether `cmd` may arrive on a dynamic stream (3+): the commands that open one (protocol.md, "Terminal relay", "Chat transcript
/// stream", `PreviewConnect`). Every other command belongs on stream 1, where the hub's commands pass the node's routed checks.
pub(crate) fn opens_stream(cmd: &Cmd) -> bool {
    matches!(
        cmd,
        Cmd::TerminalSubscribe(_) | Cmd::ChatSubscribe(_) | Cmd::PreviewConnect(_)
    )
}

pub(super) fn handle_request(
    frame: &Frame,
    ctx: &Arc<ControlContext>,
    writer: &SharedWriter,
    alive: &Arc<AtomicBool>,
    stop: &Arc<AtomicBool>,
    authed: &mut bool,
    streams: &mut Streams,
) -> bool {
    let received = Instant::now();
    let Ok(req) = v1::CommandRequest::decode(frame.payload.as_slice()) else {
        return true;
    };
    // ADR-0082. Before anything else, so not even a stored answer (`idempotency_key`) reaches a connection that has not proved itself.
    if let Some(Cmd::ControlAuth(a)) = &req.command {
        let ok = ctx
            .control_token
            .as_ref()
            .is_none_or(|(t, _)| t.verify(&a.token));
        let result = if ok {
            Ok(ok_empty())
        } else {
            Err(Error::new(ErrorCode::AuthUnauthenticated))
        };
        let resp = response(&req.request_id, result);
        let _ = send(writer, STREAM_COMMANDS, KIND_RESPONSE, resp.encode_to_vec());
        *authed = ok;
        // A wrong token ends the connection: no second guess on it.
        return ok;
    }
    if !*authed {
        let resp = response(
            &req.request_id,
            Err(Error::new(ErrorCode::AuthUnauthenticated)),
        );
        let _ = send(writer, STREAM_COMMANDS, KIND_RESPONSE, resp.encode_to_vec());
        return true;
    }
    // A dynamic stream carries only a command that opens one, and such a command needs a stream of its own (protocol.md, terminal
    // relay). Before the idempotency claim, so a refused request stores nothing.
    let dynamic = frame.stream_id >= agora_protocol::frame::FIRST_DYNAMIC_STREAM;
    let misplaced = match &req.command {
        Some(c) if opens_stream(c) => !dynamic,
        Some(_) => dynamic,
        None => dynamic,
    };
    if misplaced {
        let resp = response(&req.request_id, Err(invalid("stream_id")));
        let _ = send(writer, STREAM_COMMANDS, KIND_RESPONSE, resp.encode_to_vec());
        return true;
    }
    // ADR-0190 Amendment C decision 5: a decision on a version 3 host's open card waits for the host's reply (at most a few seconds),
    // so it runs on a worker thread of its own: the commands behind it on this connection, other devices' and a person's keys among
    // them, never wait for a host. One card takes at most one such wait (a second decision finds it answering and is answered at once,
    // here). The idempotency key is claimed and kept on the worker, as here.
    if let Some(Cmd::ApprovalResolve(r)) = &req.command {
        if ctx
            .host_asks
            .as_ref()
            .is_some_and(|a| a.would_wait(&r.approval_id))
        {
            let (worker_ctx, worker_writer, cmd, request_id, key) = (
                Arc::clone(ctx),
                Arc::clone(writer),
                Cmd::ApprovalResolve(r.clone()),
                req.request_id.clone(),
                req.idempotency_key.clone(),
            );
            let spawned = std::thread::Builder::new()
                .name("agora-host-answer".into())
                .spawn(move || {
                    let claim = if key.is_empty() {
                        None
                    } else {
                        match worker_ctx.claim(&key) {
                            Ok(claim) => Some(claim),
                            Err(mut prev) => {
                                prev.request_id.clone_from(&request_id);
                                let _ = send(
                                    &worker_writer,
                                    STREAM_COMMANDS,
                                    KIND_RESPONSE,
                                    prev.encode_to_vec(),
                                );
                                return;
                            }
                        }
                    };
                    let resp = response(&request_id, execute(&worker_ctx, &cmd));
                    if claim.is_some() {
                        worker_ctx.remember(&key, &resp);
                    }
                    drop(claim);
                    let _ = send(
                        &worker_writer,
                        STREAM_COMMANDS,
                        KIND_RESPONSE,
                        resp.encode_to_vec(),
                    );
                });
            if spawned.is_err() {
                let resp = response(
                    &req.request_id,
                    Err(Error::new(ErrorCode::Internal).with("incident_id", "host.answer.thread")),
                );
                let _ = send(writer, STREAM_COMMANDS, KIND_RESPONSE, resp.encode_to_vec());
            }
            return true;
        }
    }
    // t-17908: the answer to a prompt typed into a terminal waits up to a few seconds for its box to let the text go.
    if let Some(Cmd::AgentPrompt(a)) = &req.command {
        prompt_beside(ctx, writer, &req, a);
        return true;
    }
    // Signed actions with their own retry contract always verify at execute, even when the caller supplied a shared cache key.
    // ADR-0154: so do a kind's earlier conversations and a start that picked one, so no cached answer stands in for their signature.
    let before_idempotency = match &req.command {
        Some(
            cmd @ (Cmd::AgentDefaultLogin(_)
            | Cmd::AgentAttach(_)
            | Cmd::AgentPromptBound(_)
            | Cmd::AgentPromptBoundStatus(_)
            | Cmd::AgentRestart(_)
            | Cmd::AgentPromptLaunch(_)
            | Cmd::AgentPromptReview(_)
            | Cmd::AgentSessions(_)),
        ) => Some(cmd),
        Some(cmd @ Cmd::AgentLaunch(a)) if !a.resume_session_id.is_empty() => Some(cmd),
        // Schema-only ADR-0155: refuse before a generic idempotency key can match a different command.
        Some(cmd @ (Cmd::TeamRoleSet(_) | Cmd::TeamUnbind(_) | Cmd::SpecialistRequest(_))) => {
            Some(cmd)
        }
        // ADR-0155 slice 2: a signed grant verifies at execute, so no cached answer stands in for its signature.
        Some(cmd @ Cmd::TeamGrantSet(_)) => Some(cmd),
        // ADR-0156 slice 3: a transfer is named by its own id and a probe reads the checkout now, so no cached answer stands in.
        Some(cmd @ (Cmd::TaskTransfer(_) | Cmd::TaskCheckpointProbe(_))) => Some(cmd),
        // ADR-0155 slice 2 supplement: a team statement is judged against the versions this node kept, so no cached answer stands in.
        Some(cmd @ Cmd::TeamStatement(_)) => Some(cmd),
        // ADR-0156 slice 1: a signed quota group verifies at execute, so no cached answer stands in for its signature.
        Some(cmd @ (Cmd::QuotaGroupSet(_) | Cmd::QuotaGroupClear(_))) => Some(cmd),
        _ => None,
    };
    // ADR-0208: the board keeps a new card's key itself, for the project and past a restart. The answers kept here are found by the key
    // alone, and a refusal ("the board is full") would be given again when there is room.
    if let Some(Cmd::BoardEdit(edit)) = &req.command {
        if !req.idempotency_key.is_empty()
            && matches!(edit.edit, Some(v1::board_edit::Edit::Create(_)))
        {
            let answer = super::execute::board_edit(ctx, edit, &req.idempotency_key);
            let resp = response(&req.request_id, answer);
            let _ = send(writer, STREAM_COMMANDS, KIND_RESPONSE, resp.encode_to_vec());
            return true;
        }
    }
    if let Some(cmd) = before_idempotency {
        let resp = response(&req.request_id, execute(ctx, cmd));
        let _ = send(writer, STREAM_COMMANDS, KIND_RESPONSE, resp.encode_to_vec());
        return true;
    }
    // F1360: held until this attempt's answer is stored, so a retry with the same key waits for it instead of running again.
    let _claim = if req.idempotency_key.is_empty() {
        None
    } else {
        match ctx.claim(&req.idempotency_key) {
            Ok(claim) => Some(claim),
            Err(mut prev) => {
                // Same result, addressed to this attempt: the client matches responses by request id.
                prev.request_id.clone_from(&req.request_id);
                let _ = send(writer, STREAM_COMMANDS, KIND_RESPONSE, prev.encode_to_vec());
                return true;
            }
        }
    };
    let Some(cmd) = &req.command else {
        let resp = response(&req.request_id, Err(invalid("command")));
        let _ = send(writer, STREAM_COMMANDS, KIND_RESPONSE, resp.encode_to_vec());
        return true;
    };

    // Terminal subscriptions need the stream the request arrived on.
    if let Cmd::TerminalSubscribe(sub) = cmd {
        let outcome = subscribe(ctx, sub, frame.stream_id);
        let resp = response(
            &req.request_id,
            outcome.as_ref().map(|_| ok_empty()).map_err(Clone::clone),
        );
        let _ = send(writer, STREAM_COMMANDS, KIND_RESPONSE, resp.encode_to_vec());
        if let Ok(Subscribed { history, snap, sub }) = outcome {
            // ADR-0100 Amendment A: kept while its subscription lasts, so the map stays as small as what this connection watches.
            streams.repainters.retain(|_, r| r.open());
            streams.repainters.insert(frame.stream_id, sub.repainter());
            let (writer, alive, stop) = (Arc::clone(writer), Arc::clone(alive), Arc::clone(stop));
            let stream_id = frame.stream_id;
            let _ = std::thread::Builder::new()
                .name("agora-control-term".into())
                .spawn(move || pump(&writer, stream_id, history, &snap, &sub, &alive, &stop));
        }
        return true;
    }

    // ADR-0088: one relayed connection to a preview forward, on the stream the request arrived on.
    if let Cmd::PreviewConnect(c) = cmd {
        let previews = &mut streams.previews;
        previews.retain(|_, i| !i.finished());
        let outcome = match previews.get(&frame.stream_id) {
            // A stream still carrying a connection the client has not ended takes no second one.
            Some(old) if !old.peer_closed() => Err(invalid("stream_id")),
            old => {
                // The client ended the old one: sealed first, so none of its frames can follow on the stream once the new
                // connection is answered (review of d267e547).
                if let Some(old) = old {
                    old.seal();
                }
                previews.remove(&frame.stream_id);
                preview_connect(ctx, c, frame.stream_id, writer, alive, stop, previews)
            }
        };
        let (result, after) = match outcome {
            Ok((ok, after)) => (Ok(ok), Some(after)),
            Err(e) => (Err(e), None),
        };
        let _ = send(
            writer,
            STREAM_COMMANDS,
            KIND_RESPONSE,
            response(&req.request_id, result).encode_to_vec(),
        );
        // After the answer, so the stream's first frame never comes before it.
        if let Some(after) = after {
            after();
        }
        return true;
    }

    // A chat transcript: the snapshot, then every new entry, on the stream the request arrived on.
    if let Cmd::ChatSubscribe(sub) = cmd {
        let agent = AgentId::new(sub.agent_id.clone());
        let (known, transcript) = {
            let sup = ctx.sup();
            let view = sup.list().into_iter().find(|v| v.id == agent);
            let transcript = view
                .as_ref()
                .filter(|v| v.terminal)
                .and_then(|v| sup.transcript_spec(&v.kind, &v.id));
            (view.is_some(), transcript)
        };
        // ADR-0168: a terminal agent of a kind with `[transcript]` has its conversation read from its session file. The first look
        // reads a file, so it runs on the subscription's own thread (below), never here on the connection's reader: the keys behind
        // this command on the connection never wait for it (ADR-0022).
        if let (true, Some(source), Some(chats)) = (known, transcript, ctx.terminal_chats.as_ref())
        {
            let resp = response(&req.request_id, Ok(ok_empty()));
            let _ = send(writer, STREAM_COMMANDS, KIND_RESPONSE, resp.encode_to_vec());
            let (writer, alive, stop) = (Arc::clone(writer), Arc::clone(alive), Arc::clone(stop));
            let (chats, board) = (Arc::clone(chats), Arc::clone(&ctx.chat));
            let stream_id = frame.stream_id;
            let _ = std::thread::Builder::new()
                .name("agora-control-chat".into())
                .spawn(move || {
                    chats.open(&agent, source, crate::grants::now_ms());
                    let (entries, subscription) = board.follow(&agent);
                    pump_chat(&writer, stream_id, entries, subscription, &alive, &stop);
                });
            return true;
        }
        // t-13780: ended before this node started: its conversation is read from its file, on the subscription's own thread as above.
        let ended = if known {
            None
        } else {
            ctx.ended_chat(&sub.agent_id)
        };
        if let Some(started_ms) = ended {
            let resp = response(&req.request_id, Ok(ok_empty()));
            let _ = send(writer, STREAM_COMMANDS, KIND_RESPONSE, resp.encode_to_vec());
            let (writer, alive, stop) = (Arc::clone(writer), Arc::clone(alive), Arc::clone(stop));
            let board = Arc::clone(&ctx.chat);
            let stream_id = frame.stream_id;
            let _ = std::thread::Builder::new()
                .name("agora-control-chat".into())
                .spawn(move || {
                    let (entries, subscription) = board.follow_ended(&agent, started_ms);
                    pump_chat(&writer, stream_id, entries, subscription, &alive, &stop);
                });
            return true;
        }
        let outcome = if known {
            Ok(ctx.chat.follow(&agent))
        } else {
            Err(Error::new(ErrorCode::AgentNotFound).with("agent_id", sub.agent_id.as_str()))
        };
        let resp = response(
            &req.request_id,
            outcome.as_ref().map(|_| ok_empty()).map_err(Clone::clone),
        );
        let _ = send(writer, STREAM_COMMANDS, KIND_RESPONSE, resp.encode_to_vec());
        if let Ok((entries, subscription)) = outcome {
            let (writer, alive, stop) = (Arc::clone(writer), Arc::clone(alive), Arc::clone(stop));
            let stream_id = frame.stream_id;
            let _ = std::thread::Builder::new()
                .name("agora-control-chat".into())
                .spawn(move || pump_chat(&writer, stream_id, entries, subscription, &alive, &stop));
        }
        return true;
    }

    // ADR-0089 decision 4 (M3.3): an older page reads the agent's whole transcript file (up to its cap), so it is answered off this
    // reader: the commands behind it on the connection, a person's keystrokes among them, never wait for a file read (ADR-0022, input
    // outranks output; agent-165's review). A read changes nothing, so it is not kept for an idempotency key.
    if matches!(
        cmd,
        Cmd::ChatHistory(_)
            | Cmd::ChatEarlierHistory(_)
            | Cmd::TaskAnchorConversationRead(_)
            | Cmd::AgentImageRead(_)
    ) {
        let (page_ctx, page_writer, page_cmd, request_id) = (
            Arc::clone(ctx),
            Arc::clone(writer),
            cmd.clone(),
            req.request_id.clone(),
        );
        let spawned = std::thread::Builder::new()
            .name("agora-control-history".into())
            .spawn(move || {
                let resp = response(&request_id, execute(&page_ctx, &page_cmd));
                let _ = send(
                    &page_writer,
                    STREAM_COMMANDS,
                    KIND_RESPONSE,
                    resp.encode_to_vec(),
                );
            });
        if spawned.is_err() {
            let resp = response(
                &req.request_id,
                Err(Error::new(ErrorCode::Internal).with("incident_id", "chat.history.thread")),
            );
            let _ = send(writer, STREAM_COMMANDS, KIND_RESPONSE, resp.encode_to_vec());
        }
        return true;
    }

    let resp = response(&req.request_id, execute_received(ctx, cmd, received));
    // ADR-0196 (B): a take changes nothing and its answer is an offer's full address, which is kept in the offer table alone and for
    // its life alone, so it is never kept for an idempotency key.
    if !req.idempotency_key.is_empty() && !matches!(cmd, Cmd::OpenUrlTake(_)) {
        ctx.remember(&req.idempotency_key, &resp);
    }
    let _ = send(writer, STREAM_COMMANDS, KIND_RESPONSE, resp.encode_to_vec());
    true
}

/// Runs a prompt on a thread of its own and comes back when it has its place on the agent's input line, or its answer: the prompts behind it
/// on this connection keep their order, and nothing there waits for its answer. A key goes straight to the terminal, as it always did.
fn prompt_beside(
    ctx: &Arc<ControlContext>,
    writer: &SharedWriter,
    req: &v1::CommandRequest,
    a: &v1::AgentPrompt,
) {
    let (queued, placed) = std::sync::mpsc::channel::<()>();
    let run = {
        let (ctx, writer, a) = (Arc::clone(ctx), Arc::clone(writer), a.clone());
        let (request_id, key) = (req.request_id.clone(), req.idempotency_key.clone());
        move || {
            let go_on = || {
                ctx.placed(&key);
                let _ = queued.send(());
            };
            let resp = if key.is_empty() {
                response(&request_id, super::execute::agent_prompt(&ctx, &a, &go_on))
            } else {
                // F1360: a retry waits for the attempt that runs.
                if ctx.repeat_goes_on(&key) {
                    let _ = queued.send(());
                }
                match ctx.claim(&key) {
                    Ok(_claim) => {
                        let (resp, keep) = message_once(&ctx, &request_id, &key, &a, || {
                            super::execute::agent_prompt(&ctx, &a, &go_on)
                        });
                        if keep {
                            ctx.remember(&key, &resp);
                        }
                        resp
                    }
                    Err(mut prev) => {
                        prev.request_id.clone_from(&request_id);
                        *prev
                    }
                }
            };
            let _ = send(
                &writer,
                STREAM_COMMANDS,
                KIND_RESPONSE,
                resp.encode_to_vec(),
            );
        }
    };
    let spawned = std::thread::Builder::new()
        .name("agora-prompt".into())
        .spawn(run);
    if spawned.is_ok() {
        // An error: the thread ended, so the prompt is answered.
        let _ = placed.recv();
        return;
    }
    let resp = response(
        &req.request_id,
        Err(Error::new(ErrorCode::Internal).with("incident_id", "agent.prompt.thread")),
    );
    let _ = send(writer, STREAM_COMMANDS, KIND_RESPONSE, resp.encode_to_vec());
}

/// Runs a message to an agent unless this machine already took it before a restart (t-13602). Then the answer is yes again, or, when it
/// stopped while it took it, `node.timeout`: the words the window has for "it may have arrived". That answer
/// holds for its ten minutes only, so it is not to be remembered under the key (the second value: whether to).
fn message_once(
    ctx: &ControlContext,
    request_id: &str,
    key: &str,
    a: &v1::AgentPrompt,
    run: impl FnOnce() -> Result<v1::CommandOk, Error>,
) -> (v1::CommandResponse, bool) {
    let Some(keys) = &ctx.message_keys else {
        return (response(request_id, run()), true);
    };
    let hash = message_keys::hash_of(key, a);
    let lock = || keys.lock().unwrap_or_else(|e| e.into_inner());
    let known = lock().begin(&hash, crate::daemon::now_ms());
    match known {
        Some(message_keys::Known::Accepted) => (response(request_id, Ok(ok_empty())), true),
        Some(message_keys::Known::Unknown) => (
            response(
                request_id,
                Err(Error::new(ErrorCode::NodeTimeout).with("node_id", ctx.node_id.as_str())),
            ),
            false,
        ),
        None => {
            let resp = response(request_id, run());
            lock().end(&hash, &resp, crate::daemon::now_ms());
            (resp, true)
        }
    }
}

/// An accepted terminal subscription: the history frames the window asked for (ADR-0100), the snapshot they end at,
/// and the live output after it.
pub(super) struct Subscribed {
    pub(super) history: Vec<Vec<u8>>,
    pub(super) snap: Snapshot,
    pub(super) sub: OutputSubscription,
}

pub(super) fn subscribe(
    ctx: &ControlContext,
    sub: &v1::TerminalSubscribe,
    stream_id: u32,
) -> Result<Subscribed, Error> {
    if stream_id < agora_protocol::frame::FIRST_DYNAMIC_STREAM {
        return Err(invalid("stream_id"));
    }
    if !sub.format.is_empty() && sub.format != "terminal.raw" {
        return Err(capability_missing(&sub.format));
    }
    let id = agent_of_terminal(&sub.terminal_id).ok_or_else(|| {
        Error::new(ErrorCode::AgentNotFound).with("agent_id", sub.terminal_id.as_str())
    })?;
    use crate::terminal::TerminalKey;
    // t-5903: from the node's list of terminals, as input is (t-5867), never under the supervisor's lock, which an agent's start holds
    // across its worktree and spawn. t-606 step B: also a terminal sign-in's terminal (its stream only, never a prompt).
    let key = |k: fn(String) -> TerminalKey| k(id.as_str().to_string());
    let link = ctx
        .terminals
        .get(&key(TerminalKey::Agent))
        .or_else(|| ctx.terminals.get(&key(TerminalKey::SignIn)));
    // ADR-0100: the window's count, capped by what the terminal keeps (and by the replay's byte cap). Copying and formatting a history
    // holds no lock but the terminal's own.
    let lines = usize::try_from(sub.history_lines).unwrap_or(usize::MAX);
    // ADR-0100 Amendment C: of an ended agent, what its terminal held at the end, while the node keeps it.
    let (history, snap, subscription) = link
        .map(|l| l.watch().subscribe_with_history(lines))
        .or_else(|| ctx.terminals.subscribe_ended(id.as_str(), lines))
        .ok_or_else(|| {
            Error::new(ErrorCode::AgentNotFound).with("agent_id", sub.terminal_id.as_str())
        })?;
    Ok(Subscribed {
        history,
        snap,
        sub: subscription,
    })
}

pub(super) fn exit_payload(st: &agora_platform::ExitStatus) -> Vec<u8> {
    let code = st
        .code
        .or_else(|| st.signal.map(|s| -s))
        .unwrap_or(i32::MIN);
    code.to_le_bytes().to_vec()
}

/// The exit frame of a terminal that ended in a way this subscriber did not see.
pub(super) fn unknown_exit_payload() -> Vec<u8> {
    i32::MIN.to_le_bytes().to_vec()
}

/// A terminal size as the resize frame carries it: columns, then rows, each a little-endian u16.
pub(super) fn size_payload(s: agora_vt::Size) -> Vec<u8> {
    let mut p = s.cols.to_le_bytes().to_vec();
    p.extend_from_slice(&s.rows.to_le_bytes());
    p
}

pub(super) fn pump(
    writer: &SharedWriter,
    stream: u32,
    history: Vec<Vec<u8>>,
    snap: &Snapshot,
    sub: &OutputSubscription,
    alive: &AtomicBool,
    stop: &AtomicBool,
) {
    // ADR-0100: the history the window asked for comes first, then the snapshot it ends at; each frame is let go once sent.
    for frame in history {
        if send(writer, stream, KIND_TERM_HISTORY, frame).is_err() {
            return;
        }
    }
    // Each repaint is followed by the size it was made at, so a client that paints the screen itself (rather than resizing the
    // agent to fit) knows how wide the program thinks its lines are.
    let repaint = |snap: &Snapshot| {
        send(writer, stream, KIND_TERM_SNAPSHOT, snap.to_ansi())
            .and_then(|()| send(writer, stream, KIND_TERM_RESIZE, size_payload(snap.size)))
    };
    if repaint(snap).is_err() {
        return;
    }
    // t-12083: how the stream ends. A terminal the node let go (ADR-0079: the node stops and the holder keeps the process running)
    // ends with a close, never an exit, so the client subscribes again and gets the screen from the next node; a client told the
    // process ended would wait for nothing more. Otherwise the exit, with its code when it is known.
    let end = |st: Option<&agora_platform::ExitStatus>| {
        if sub.let_go() {
            send(writer, stream, STREAM_CLOSE, Vec::new())
        } else {
            send(
                writer,
                stream,
                KIND_TERM_EXIT,
                st.map_or_else(unknown_exit_payload, exit_payload),
            )
        }
    };
    while alive.load(Ordering::Acquire) && !stop.load(Ordering::Acquire) {
        let sent = match sub.recv_timeout(POLL) {
            Ok(Output::Data(b)) => send(writer, stream, KIND_TERM_DATA, b.to_vec()),
            Ok(Output::Resize(s)) => send(writer, stream, KIND_TERM_RESIZE, size_payload(s)),
            // ADR-0100 Amendment A: the screen the client asked for, after everything the stream held before it.
            Ok(Output::Repaint(c)) => repaint(&c.into_snapshot()),
            Ok(Output::Exited(st)) => {
                let _ = end(Some(&st));
                return;
            }
            // What was dropped can include the exit: a terminal that has ended says so after its last snapshot, and one that is
            // already gone (or a subscription that ends without its exit) gets the unknown exit, so the client still hears it ended.
            // F1500: always this subscription's own terminal, never the one a restart started for the agent since.
            Ok(Output::Lagged) => match sub.resync().map(|s| (s.exit, s)) {
                Some((None, s)) => repaint(&s),
                Some((Some(st), s)) => {
                    let _ = repaint(&s).and_then(|()| end(Some(&st)));
                    return;
                }
                None => {
                    let _ = end(None);
                    return;
                }
            },
            Err(RecvTimeoutError::Timeout) => Ok(()),
            Err(RecvTimeoutError::Disconnected) => {
                let _ = end(None);
                return;
            }
        };
        if sent.is_err() {
            return;
        }
    }
}

pub(super) fn pump_chat(
    writer: &SharedWriter,
    stream: u32,
    entries: Vec<v1::ChatEntry>,
    subscription: crate::chat::ChatSubscription,
    alive: &AtomicBool,
    stop: &AtomicBool,
) {
    let snapshot = v1::ChatSnapshot { entries };
    if send(writer, stream, KIND_CHAT_SNAPSHOT, snapshot.encode_to_vec()).is_err() {
        return;
    }
    while alive.load(Ordering::Acquire) && !stop.load(Ordering::Acquire) {
        match subscription.recv_timeout(POLL) {
            Ok(e) => {
                if send(writer, stream, KIND_CHAT_ENTRY, e.encode_to_vec()).is_err() {
                    return;
                }
            }
            Err(RecvTimeoutError::Timeout) => {}
            // The follower was dropped: the transcript changed faster than this client read it (ADR-0090). The stream is ended
            // explicitly (a close frame), never left silent, so the client (and the uplink relay in front of it) subscribes again and
            // gets the ring as a fresh snapshot instead of keeping a transcript with a hole in it.
            Err(RecvTimeoutError::Disconnected) => {
                let _ = send(writer, stream, STREAM_CLOSE, Vec::new());
                return;
            }
        }
    }
}

/// A blocking client for the control socket (used by the CLI and tests).
/// Writes frames on a control connection ([`Client::writer`]).
pub struct FrameWriter(pub(super) LocalStream);

impl FrameWriter {
    pub fn send(&mut self, frame: &Frame) -> io::Result<()> {
        let bytes = frame
            .encode(DEFAULT_MAX_PAYLOAD)
            .map_err(|_| io::Error::new(io::ErrorKind::InvalidData, "frame too large"))?;
        self.0.write_all(&bytes)
    }
}
