//! The bridge serving requests and notifications from the node.

use super::*;

// ADR-0199. Recheck the file at delivery, including after a wait in the prompt queue.
// Do not forward a partial message when any of its images is missing or changed.
pub(super) fn checked_images(value: &Value) -> Option<Vec<crate::host::PromptImage>> {
    let images = value.as_array()?;
    if images.len() > 6 {
        return None;
    }
    let mut budget = 32 * 1024 * 1024u64;
    let mut checked = Vec::new();
    for raw in images {
        let image: crate::host::PromptImage = serde_json::from_value(raw.clone()).ok()?;
        if image.size > 8 * 1024 * 1024
            || !matches!(
                image.mime.as_str(),
                "image/png" | "image/jpeg" | "image/gif" | "image/webp"
            )
        {
            return None;
        }
        budget = budget.checked_sub(image.size)?;
        checked.push(image);
    }
    Some(checked)
}

fn image_blocks(value: &Value) -> Option<Vec<Value>> {
    use agora_platform::{ConfinedDir, EntryKind};
    use std::io::Read;
    let mut blocks = Vec::new();
    for image in checked_images(value)? {
        let folder = image.path.parent()?;
        // The confined bridge can open only its own folder, not its parent.
        let dir = ConfinedDir::open_root(folder).ok()?;
        if dir.real_path().ok()? != folder {
            return None;
        }
        let name = image.path.file_name()?;
        let entry = dir.entry(name).ok()??;
        if entry.kind != EntryKind::File || entry.links != 1 {
            return None;
        }
        let mut bytes = Vec::new();
        dir.open_read(name)
            .ok()?
            .take(image.size + 1)
            .read_to_end(&mut bytes)
            .ok()?;
        if bytes.len() as u64 != image.size
            || ring::digest::digest(&ring::digest::SHA256, &bytes).as_ref() != image.digest
        {
            return None;
        }
        let mut block = json!({"type":"image","mimeType":image.mime});
        block["data"] = Value::String(agora_protocol::sshsig::base64_encode(&bytes));
        blocks.push(block);
    }
    Some(blocks)
}

impl<W: Write> Bridge<W> {
    /// A request or notification from the node.
    pub(super) fn handle_node(&mut self, msg: &Value) -> io::Result<ControlFlow<Option<Value>>> {
        let id = msg.get("id").cloned();
        let method = msg.get("method").and_then(Value::as_str).unwrap_or("");
        let params = msg.get("params").cloned().unwrap_or(Value::Null);
        let done = |me: &mut Self| match &id {
            Some(id) => me.reply(id, json!({})),
            None => Ok(()),
        };
        match method {
            "initialize" => {
                let offered = |name: &str| {
                    params
                        .get("nodeCapabilities")
                        .and_then(Value::as_array)
                        .is_some_and(|a| a.iter().any(|c| c.as_str() == Some(name)))
                };
                self.rich.on = offered("chat.rich");
                self.sign_in_node = offered("agent.sign_in.v1");
                // t-606: terminal sign-in is offered to the agent only when the node can run it (ACP: an agent lists a terminal
                // method only to a client that says so).
                let mut client = json!({"fs": {"readTextFile": false, "writeTextFile": false}, "terminal": false});
                if self.sign_in_node {
                    client["auth"] = json!({"terminal": true});
                }
                self.ask_agent(
                    "initialize",
                    json!({"protocolVersion": 1, "clientCapabilities": client}),
                    Waiting::Initialize {
                        node_id: id.clone().unwrap_or(Value::Null),
                    },
                );
            }
            "session/start" => {
                let cwd = params
                    .get("worktree")
                    .and_then(Value::as_str)
                    .unwrap_or(".")
                    .to_string();
                self.calls.cwd = cwd.trim_end_matches('/').to_string();
                let resume = params
                    .get("resumeSessionId")
                    .and_then(Value::as_str)
                    .map(str::to_string);
                let node_id = id.clone().unwrap_or(Value::Null);
                // Audit F54 (Codex review of #920): every line about a session carries its id, so one over the limit is refused.
                if resume.as_ref().is_some_and(|r| r.len() > SESSION_ID_MAX) {
                    if !node_id.is_null() {
                        let data = json!({"code": "protocol.invalid_message", "params": {"field": "resumeSessionId"}});
                        self.send_node(&json!({"jsonrpc": "2.0", "id": node_id,
                            "error": {"code": -32602, "message": "invalid params", "data": data}}))?;
                    }
                    return Ok(ControlFlow::Continue(()));
                }
                // The node's MCP servers (the agent's own mesh server), as ACP stdio servers.
                let servers = if self.mcp_stdio {
                    acp_mcp_servers(params.get("mcpServers"))
                } else {
                    Vec::new()
                };
                // ADR-0154 Amendment A: a picked conversation is loaded or not started; never a new one in its place.
                if resume.is_some() && !self.can_load && self.strict_resume {
                    self.refused_because(
                        &node_id,
                        "session",
                        0,
                        ("load_session_unsupported", &[]),
                    )?;
                    return Ok(ControlFlow::Continue(()));
                }
                match resume.filter(|_| self.can_load) {
                    Some(r) => {
                        self.ask_agent(
                            "session/load",
                            json!({"sessionId": r, "cwd": cwd, "mcpServers": servers}),
                            Waiting::NewSession {
                                node_id,
                                resume_id: Some(r),
                            },
                        );
                    }
                    None => self.ask_agent(
                        "session/new",
                        json!({"cwd": cwd, "mcpServers": servers}),
                        Waiting::NewSession {
                            node_id,
                            resume_id: None,
                        },
                    ),
                }
            }
            "session/prompt" => {
                let text = params
                    .get("text")
                    .and_then(Value::as_str)
                    .unwrap_or("")
                    .to_string();
                let Some(sid) = self.session.clone() else {
                    if let Some(id) = &id {
                        self.send_node(&json!({"jsonrpc": "2.0", "id": id, "error": {"code": -32000, "message": "no session"}}))?;
                    }
                    return Ok(ControlFlow::Continue(()));
                };
                let refuse = |me: &mut Self, code: i64, reason: &str| {
                    if let Some(id) = &id {
                        me.send_node(&json!({
                            "jsonrpc":"2.0", "id":id,
                            "error":{"code":code,"message":reason,"data":{"code":reason}}
                        }))?;
                    }
                    Ok::<_, io::Error>(ControlFlow::Continue(()))
                };
                let image = params.get("images").is_some();
                // ADR-0199 Amendment B: a message of images with no words goes as the image blocks alone, never an empty text block.
                let mut prompt = if text.is_empty() && image {
                    Vec::new()
                } else {
                    vec![json!({"type":"text","text":text})]
                };
                if let Some(images) = params.get("images") {
                    // File reads and encoding run here on the dispatcher. Refuse before doing that
                    // bounded work when the writer already has a line waiting.
                    if !self.agent.ready_for_image() {
                        return refuse(self, -32603, "adapter.busy");
                    }
                    let Some(blocks) = self.image_prompts.then(|| image_blocks(images)).flatten()
                    else {
                        return refuse(self, -32602, "adapter.image_unavailable");
                    };
                    prompt.extend(blocks);
                }
                // A prompt of nothing (no words and an empty list of images) never reaches the agent: the node refuses one before,
                // and this process is the adapter's boundary, so it does too.
                if prompt.is_empty() {
                    return refuse(self, -32602, "adapter.image_unavailable");
                }
                let mut request = json!({"sessionId":sid});
                request["prompt"] = Value::Array(prompt);
                // This turn's stderr starts here, before the agent can have the prompt: taken after, a loaded bridge counted what the
                // agent wrote on receiving it as before the turn (t-12371). Kept only once the prompt is on its way.
                let mark = self.stderr_mark();
                // A failed enqueue never counts as delivery. A broken pipe also reports the
                // agent exit separately through the normal exit path.
                if !self.try_ask_agent(
                    "session/prompt",
                    request,
                    Waiting::Prompt {
                        cancelling: false,
                        superseded: false,
                    },
                    image,
                ) {
                    return refuse(self, -32603, "adapter.busy");
                }
                done(self)?;
                self.said = false;
                self.turn_mark = mark;
                self.silence = Silence::new(Instant::now());
                // A permission still pending keeps the agent waiting for the user, whatever else it is sent.
                self.state(if self.perms.is_empty() {
                    "WORKING"
                } else {
                    "BLOCKED"
                })?;
                // A cancelled prompt still unanswered (the node's cancel grace passed) no longer counts for the turn: this one's
                // reply ends it, and its own late reply ends nothing.
                for request in self.waiting.values_mut() {
                    if let Waiting::Prompt {
                        cancelling: true,
                        superseded,
                    } = request
                    {
                        *superseded = true;
                    }
                }
            }
            // t-606: sign the agent in with an agent method it listed, before `session/start`. A terminal method is the node's to run,
            // never `authenticate` (ACP); an id the agent did not list is refused too.
            "auth/authenticate" => {
                let method = params.get("methodId").and_then(Value::as_str).unwrap_or("");
                let listed = self.sign_in_node
                    && self
                        .sign_in
                        .iter()
                        .any(|m| !m.terminal && !m.id.is_empty() && m.id == method);
                let node_id = id.clone().unwrap_or(Value::Null);
                if !listed {
                    if !node_id.is_null() {
                        // The id is said back only when it fits; a longer one is not cut into another id.
                        let named = if method.len() <= SIGN_IN_ID_MAX {
                            method
                        } else {
                            ""
                        };
                        let data = json!({"code": "agent.sign_in.method_unknown", "params": {"agent_id": "", "method_id": named}});
                        self.send_node(&json!({"jsonrpc": "2.0", "id": node_id,
                            "error": {"code": -32602, "message": "not an agent sign-in method", "data": data}}))?;
                    }
                    return Ok(ControlFlow::Continue(()));
                }
                self.ask_agent(
                    "authenticate",
                    json!({ "methodId": method }),
                    Waiting::Authenticate { node_id },
                );
            }
            "session/cancel" => {
                done(self)?;
                if let Some(sid) = self.session.clone() {
                    for request in self.waiting.values_mut() {
                        if let Waiting::Prompt { cancelling, .. } = request {
                            *cancelling = true;
                        }
                    }
                    self.tell_agent("session/cancel", json!({"sessionId": sid}));
                    self.cancel_permissions();
                }
            }
            "approval/resolve" => {
                let approval = params
                    .get("approvalId")
                    .and_then(Value::as_str)
                    .unwrap_or("");
                let approved = params
                    .get("approved")
                    .and_then(Value::as_bool)
                    .unwrap_or(false);
                // ADR-0101: the scope is read first; a value this build does not know is refused and nothing is sent.
                let Some(always) = decision_scope(&params) else {
                    if let Some(id) = &id {
                        self.send_node(&json!({"jsonrpc": "2.0", "id": id,
                            "error": {"code": -32602, "message": "protocol.invalid_message",
                                      "data": {"code": "protocol.invalid_message", "params": {"field": "scope"}}}}))?;
                    }
                    return Ok(ControlFlow::Continue(()));
                };
                let Some(p) = self.perms.get(approval) else {
                    // A permission the bridge already answered `cancelled` (a prompt's reply, a cancel, a change of session), or
                    // never knew: the decision cannot reach the agent, so it is refused and the node cancels its entry.
                    if let Some(id) = &id {
                        self.send_node(&json!({"jsonrpc": "2.0", "id": id,
                            "error": {"code": -32602, "message": "unknown approval",
                                "data": {"code": "approval.answered_elsewhere"}}}))?;
                    }
                    return Ok(ControlFlow::Continue(()));
                };
                // ADR-0101: exactly the option the person's answer names, captured when the agent asked. An answer the agent did not
                // offer is refused before anything is sent, and the request stays held (answered again, or `cancelled` at turn end).
                let chosen = match (approved, always) {
                    (true, false) => Ok(p.once.clone()),
                    (true, true) => Ok(p.always.clone()),
                    (false, false) => Err(p.reject.clone()),
                    (false, true) => {
                        // A remembered refusal is reserved: never sent.
                        if let Some(id) = &id {
                            self.send_node(&json!({"jsonrpc": "2.0", "id": id,
                                "error": {"code": -32602, "message": "protocol.invalid_message",
                                          "data": {"code": "protocol.invalid_message", "params": {"field": "scope"}}}}))?;
                        }
                        return Ok(ControlFlow::Continue(()));
                    }
                };
                let outcome = match chosen {
                    Ok(Some(option)) | Err(Some(option)) => {
                        json!({"outcome": "selected", "optionId": option})
                    }
                    Err(None) => json!({"outcome": "cancelled"}),
                    Ok(None) => {
                        if let Some(id) = &id {
                            self.send_node(&json!({"jsonrpc": "2.0", "id": id,
                                "error": {"code": -32602, "message": "approval.scope_unavailable",
                                          "data": {"code": "approval.scope_unavailable"}}}))?;
                        }
                        return Ok(ControlFlow::Continue(()));
                    }
                };
                let Some(p) = self.perms.remove(approval) else {
                    return Ok(ControlFlow::Continue(()));
                };
                // Codex review of PR #1007: the node is answered only once the answer was written to the agent's stdin (the node
                // records an always answer as one the agent holds on this success).
                match self.send_agent_reported(
                    &json!({"jsonrpc": "2.0", "id": p.request, "result": {"outcome": outcome}}),
                ) {
                    Delivery::Failed => {
                        if let Some(id) = &id {
                            self.undelivered(id)?;
                        }
                        return Ok(ControlFlow::Continue(()));
                    }
                    Delivery::Done => done(self)?,
                    Delivery::Pending(token) => {
                        if let Some(id) = &id {
                            self.delivering.insert(
                                token,
                                Delivering {
                                    node_id: id.clone(),
                                    by: Instant::now() + DELIVER_WAIT,
                                },
                            );
                        }
                    }
                }
                // Permissions are kept only while a prompt runs (one outside a turn is refused, any prompt's reply cancels them).
                if self.perms.is_empty() {
                    self.state("WORKING")?;
                }
            }
            "session/set_option" => self.set_option(id, &params)?,
            "session/set_config" => self.set_config(id, &params)?,
            "session/stop" | "shutdown" => {
                self.flush_text()?;
                return Ok(ControlFlow::Break(id));
            }
            // `mesh/deliver` and anything else new: acknowledged, not acted on.
            _ => done(self)?,
        }
        Ok(ControlFlow::Continue(()))
    }
}
