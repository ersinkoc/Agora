//! The bridge handling the agent's ACP messages: session updates, tool calls, usage, diffs and requests.

use super::*;

impl<W: Write> Bridge<W> {
    pub(super) fn update(&mut self, u: &Value, replay_id: Option<&str>) -> io::Result<()> {
        let what = u.get("sessionUpdate").and_then(Value::as_str).unwrap_or("");
        if replay_id.is_none() && matches!(what, "tool_call" | "tool_call_update") {
            self.calls.note(u);
        }
        match what {
            "agent_message_chunk" => {
                if let Some(t) = u.pointer("/content/text").and_then(Value::as_str) {
                    let sid = replay_id.or(self.session.as_deref()).unwrap_or_default();
                    if !self.text.is_empty()
                        && (self.rich.thought
                            || self.text_session != sid
                            || self.text.len() + t.len() > JOIN_MAX)
                    {
                        self.flush_text()?;
                    }
                    if self.text.is_empty() {
                        self.text_session = replay_id
                            .or(self.session.as_deref())
                            .unwrap_or_default()
                            .to_string();
                        self.text_since = Instant::now();
                    }
                    self.text.push_str(t);
                    if self.text.len() >= JOIN_MAX {
                        self.flush_text()?;
                    }
                }
            }
            "agent_thought_chunk" if self.rich.on => {
                if let Some(t) = u.pointer("/content/text").and_then(Value::as_str) {
                    let sid = replay_id
                        .or(self.session.as_deref())
                        .unwrap_or_default()
                        .to_string();
                    // A thought and a message are different entries: whichever the buffer holds goes first.
                    if !self.text.is_empty()
                        && (!self.rich.thought
                            || self.text_session != sid
                            || self.text.len() + t.len() > JOIN_MAX)
                    {
                        self.flush_text()?;
                    }
                    if self.text.is_empty() {
                        self.text_session = sid.clone();
                        self.text_since = Instant::now();
                        self.rich.thought = true;
                    }
                    self.text.push_str(t);
                    if self.text.len() >= JOIN_MAX {
                        self.flush_text()?;
                    }
                }
            }
            "tool_call" | "tool_call_update" if self.rich.on && self.tool_item(u).is_some() => {
                self.flush_text()?;
                if let Some((item, cuts)) = self.tool_item(u) {
                    self.chat(json!({"toolCall": item}), cuts, replay_id)?;
                }
                self.diffs_in(u, replay_id)?;
            }
            "available_commands_update" if self.rich.on && replay_id.is_none() => {
                let commands: Vec<Value> = u
                    .get("availableCommands")
                    .and_then(Value::as_array)
                    .map(|a| {
                        a.iter()
                            .filter_map(|c| {
                                let name = c.get("name")?.as_str().filter(|n| !n.is_empty())?;
                                Some(json!({
                                    "name": clip(name, OPTION_ID_MAX),
                                    "description": clip(c.get("description").and_then(Value::as_str).unwrap_or(""), OPTION_DESCRIPTION_MAX),
                                    "inputHint": clip(c.pointer("/input/hint").and_then(Value::as_str).unwrap_or(""), OPTION_NAME_MAX),
                                }))
                            })
                            .take(COMMANDS_MAX)
                            .collect()
                    })
                    .unwrap_or_default();
                if let Some(sid) = self.session.clone() {
                    self.note(
                        "session/commands",
                        json!({"sessionId": sid, "commands": commands}),
                    )?;
                }
            }
            "config_option_update" if self.rich.on && replay_id.is_none() => {
                self.config_changed(u.get("configOptions"))?;
            }
            "tool_call" => {
                self.flush_text()?;
                let title = u
                    .get("title")
                    .and_then(Value::as_str)
                    .or_else(|| u.get("kind").and_then(Value::as_str))
                    .unwrap_or("tool");
                let (args, place) = u
                    .get("rawInput")
                    .map(|v| bounded_arguments(&v.to_string()))
                    .unwrap_or_default();
                let cuts = place
                    .map(|at| ("/toolCall/argumentsJson".to_string(), at))
                    .into_iter()
                    .collect();
                self.chat(
                    json!({"toolCall": {"tool": title, "argumentsJson": args}}),
                    cuts,
                    replay_id,
                )?;
                self.diffs_in(u, replay_id)?;
            }
            "tool_call_update" => self.diffs_in(u, replay_id)?,
            "plan" => {
                self.flush_text()?;
                // A rich node reads only the entries; a plain one gets the steps as they came (they cannot outgrow the line).
                let (most, text_max) = if self.rich.on {
                    (PLAN_ENTRIES_MAX, PLAN_TEXT_MAX)
                } else {
                    (usize::MAX, usize::MAX)
                };
                // A rich node reads the entries only, so a step's place is not reported (`cuts_value` would leave it out).
                let steps: Vec<String> = u
                    .get("entries")
                    .and_then(Value::as_array)
                    .map(|a| {
                        a.iter()
                            .filter_map(|e| {
                                e.get("content")
                                    .and_then(Value::as_str)
                                    .map(|c| bounded_step(c, text_max).0)
                            })
                            .take(most)
                            .collect()
                    })
                    .unwrap_or_default();
                let mut plan = json!({"steps": steps});
                let mut cuts = Cuts::new();
                if self.rich.on {
                    // ADR-0090: the steps' status and priority.
                    let mut entries = Vec::new();
                    for e in u
                        .get("entries")
                        .and_then(Value::as_array)
                        .into_iter()
                        .flatten()
                    {
                        if entries.len() == PLAN_ENTRIES_MAX {
                            break;
                        }
                        let Some(content) = e.get("content").and_then(Value::as_str) else {
                            continue;
                        };
                        let (text, place) = bounded_step(content, PLAN_TEXT_MAX);
                        if let Some(at) = place {
                            cuts.push((format!("/plan/entries/{}/text", entries.len()), at));
                        }
                        entries.push(json!({"text": text,
                                            "status": clip(e.get("status").and_then(Value::as_str).unwrap_or(""), 40),
                                            "priority": clip(e.get("priority").and_then(Value::as_str).unwrap_or(""), 40)}));
                    }
                    plan["entries"] = Value::Array(entries);
                }
                self.chat(json!({"plan": plan}), cuts, replay_id)?;
            }
            "usage_update" => self.usage(u, replay_id)?,
            "current_mode_update" => {
                let sid = replay_id.or(self.session.as_deref());
                let mode = u
                    .get("currentModeId")
                    .and_then(Value::as_str)
                    .filter(|id| !id.is_empty() && id.len() <= OPTION_ID_MAX);
                if let (Some(sid), Some(mode)) = (sid, mode) {
                    let state = self.session_state.entry(sid.to_owned()).or_default();
                    if mode != state.mode {
                        state.mode = mode.to_string();
                        // A loading session's options are published with its successful reply.
                        if replay_id.is_none() {
                            self.options()?;
                        }
                    }
                }
            }
            _ => {} // agent_thought_chunk, user_message_chunk, available_commands_update, ...
        }
        Ok(())
    }

    /// ADR-0090: an ACP `tool_call` or `tool_call_update` as an adapter-protocol tool item that names its call. `None` when the
    /// update has no usable call id (the older item is sent then). A field the update leaves out is left out here too, so the node
    /// keeps what it holds, as ACP means an update.
    pub(super) fn tool_item(&self, u: &Value) -> Option<(Value, Cuts)> {
        let call = u
            .get("toolCallId")
            .and_then(Value::as_str)
            .filter(|c| !c.is_empty() && c.len() <= 256)?;
        let create = u.get("sessionUpdate").and_then(Value::as_str) == Some("tool_call");
        let mut t = json!({"callId": call});
        let mut cuts = Cuts::new();
        let title = u.get("title").and_then(Value::as_str);
        let kind = u
            .get("kind")
            .and_then(Value::as_str)
            .filter(|k| k.len() <= 40);
        if let Some(title) = title.or(if create { kind.or(Some("tool")) } else { None }) {
            t["tool"] = json!(title);
        }
        if let Some(raw) = u.get("rawInput").filter(|v| !v.is_null()) {
            let (args, place) = bounded_arguments(&raw.to_string());
            t["argumentsJson"] = json!(args);
            cuts.extend(place.map(|at| ("/toolCall/argumentsJson".to_string(), at)));
        } else if create {
            t["argumentsJson"] = json!("");
        }
        if let Some(k) = kind {
            t["kind"] = json!(k);
        }
        if let Some(s) = u
            .get("status")
            .and_then(Value::as_str)
            .filter(|s| s.len() <= 40)
        {
            t["status"] = json!(s);
        }
        if let Some(a) = u.get("locations").and_then(Value::as_array) {
            let mut paths = Vec::new();
            for l in a {
                if paths.len() == LOCATIONS_MAX {
                    break;
                }
                let Some(path) = l.get("path").and_then(Value::as_str) else {
                    continue;
                };
                // Cleaned as the node cleans a path and cut in its middle beyond what the node keeps (1 KiB, head and tail),
                // so the node never keeps this cut's place.
                let (path, place) = cut_kept(
                    crate::text::strip_controls(path, crate::text::Style::Label),
                    PATH_MAX,
                );
                if let Some(at) = place {
                    cuts.push((format!("/toolCall/locations/{}/path", paths.len()), at));
                }
                paths.push(json!({"path": path,
                                  "line": l.get("line").and_then(Value::as_u64).unwrap_or(0)}));
            }
            t["locations"] = Value::Array(paths);
        }
        if let Some((out, place)) = tool_output(u) {
            t["output"] = json!(out);
            cuts.extend(place.map(|at| ("/toolCall/output".to_string(), at)));
        }
        Some((t, cuts))
    }

    /// ACP `usage_update`: the cost is the session's running total, so the report carries its growth since the last one (like
    /// tokens, which are reported as they grow); `used` and `size` are the context's level and size (ADR-0058), passed on as they
    /// are. Nothing is sent when neither changed.
    pub(super) fn usage(&mut self, u: &Value, replay_id: Option<&str>) -> io::Result<()> {
        let sid = replay_id.or(self.session.as_deref()).unwrap_or_default();
        let previous = self.session_state.entry(sid.to_owned()).or_default();
        let cost = u.get("cost").and_then(cost_micros);
        let grew = cost
            .as_ref()
            .map(|(currency, micros)| match &previous.cost {
                Some((c, last)) if c == currency => micros.saturating_sub(*last),
                _ => *micros,
            });
        let context = (
            u.get("used").and_then(Value::as_u64).unwrap_or(0),
            u.get("size").and_then(Value::as_u64).unwrap_or(0),
        );
        let context_moved = context != (0, 0) && context != previous.context;
        if context != (0, 0) {
            previous.context = context;
        }
        let currency = cost.as_ref().map(|(c, _)| c.clone());
        if let Some(c) = cost.filter(|(currency, micros)| {
            previous
                .cost
                .as_ref()
                .is_none_or(|(previous_currency, last)| {
                    currency != previous_currency || micros >= last
                })
        }) {
            previous.cost = Some(c);
        }
        let grew = grew.filter(|g| *g > 0);
        if grew.is_none() && !context_moved {
            return Ok(());
        }
        let mut p = json!({"sessionId": sid, "model": previous.model, "inputTokens": 0, "outputTokens": 0,
                           "contextTokens": previous.context.0, "contextWindow": previous.context.1});
        if let (Some(g), Some(c)) = (grew, currency) {
            p["costMicros"] = json!(g);
            p["currency"] = json!(c);
        }
        self.note("usage/report", p)
    }

    pub(super) fn diffs_in(&mut self, u: &Value, replay_id: Option<&str>) -> io::Result<()> {
        let Some(content) = u.get("content").and_then(Value::as_array) else {
            return Ok(());
        };
        for c in content
            .iter()
            .filter(|c| c.get("type").and_then(Value::as_str) == Some("diff"))
        {
            let path = c.get("path").and_then(Value::as_str).unwrap_or("");
            let new = c.get("newText").and_then(Value::as_str).unwrap_or("");
            let old = c.get("oldText").and_then(Value::as_str);
            self.flush_text()?;
            let (diff, place) = cut_kept(replace_diff(path, old, new), DIFF_MAX);
            let cuts = place
                .map(|at| ("/diff/unifiedDiff".to_string(), at))
                .into_iter()
                .collect();
            self.chat(
                json!({"diff": {"path": path, "unifiedDiff": diff}}),
                cuts,
                replay_id,
            )?;
        }
        Ok(())
    }

    /// A message from the agent: a request or notification, or the answer to one of ours.
    pub(super) fn handle_agent(&mut self, msg: &Value) -> io::Result<()> {
        let id = msg.get("id").cloned();
        let method = msg.get("method").and_then(Value::as_str);
        match (method, id) {
            (Some("session/update"), _) => {
                if let Some(u) = msg.pointer("/params/update") {
                    // ACP replays history before acknowledging the load. Route those updates
                    // without changing the session used for commands.
                    let replay_id = msg
                        .pointer("/params/sessionId")
                        .and_then(Value::as_str)
                        .filter(|&id| self.session.as_deref() != Some(id));
                    if replay_id.is_some_and(|id| {
                        !self.waiting.values().any(|request| {
                            matches!(
                                request,
                                Waiting::NewSession { resume_id: Some(requested), .. }
                                    if requested == id
                            )
                        })
                    }) {
                        return Ok(());
                    }
                    self.update(u, replay_id)?;
                }
            }
            (Some("session/request_permission"), Some(request)) => {
                // Fail closed: while a cancelled prompt is unanswered, a request may be the stopped turn's (a new turn's is refused
                // too, until then). With no prompt running it belongs to no turn (Audit F1241, Codex review of #794): a `blocked`
                // could be read by the node as the start of its next prompt, and the decision would end that turn early.
                if self.cancel_open() || !self.prompt_open() {
                    self.cancel_permission(request);
                    return Ok(());
                }
                self.flush_text()?;
                let p = msg.get("params").cloned().unwrap_or(Value::Null);
                let call = p.get("toolCall").cloned().unwrap_or(Value::Null);
                // What the agent names is bounded before it goes anywhere: its request line may be as long as `MAX_LINE`, and every line the
                // bridge builds from it (the approval request, the notice, the log) carries more than the agent's own did (F2737).
                let call = self.calls.asked(&call);
                let action = call.action();
                // (option id, name, kind) of every option with an id.
                let options: Vec<(String, String, String)> = p
                    .get("options")
                    .and_then(Value::as_array)
                    .map(|a| {
                        a.iter()
                            .filter_map(|o| {
                                let text = |k: &str| {
                                    o.get(k).and_then(Value::as_str).unwrap_or("").to_string()
                                };
                                Some((
                                    o.get("optionId")?.as_str()?.to_string(),
                                    text("name"),
                                    text("kind"),
                                ))
                            })
                            .collect()
                    })
                    .unwrap_or_default();
                let first = |kind: &str| {
                    options
                        .iter()
                        .find(|(_, _, k)| k == kind)
                        .map(|(id, _, _)| id.clone())
                };
                let mut always_options = options.iter().filter(|(_, _, k)| k == "allow_always");
                // ADR-0101 (Codex review): exactly one always option, or none is offered; two would leave the signed answer ambiguous.
                // An id that does not fit the line is not offered as "always" (the person can still allow once): it is signed as it is, so it
                // is never cut.
                let always = match (always_options.next(), always_options.next()) {
                    (Some(one), None) if one.0.len() <= APPROVAL_TEXT_MAX => Some(one.clone()),
                    _ => None,
                };
                let once = first("allow_once");
                let reject = first("reject_once");
                // F518956: with several ways to allow once, Allow takes the first, and the card says so.
                let names: Vec<&str> = options
                    .iter()
                    .filter(|(_, _, k)| k == "allow_once")
                    .map(|(_, n, _)| n.as_str())
                    .collect();
                let choices = ask::Choices::of(&names);
                if (once.is_none() && always.is_none()) || choices.is_err() {
                    // ADR-0101: nothing to allow, or no true word on what an Allow would do, so nobody is asked: refused at once, and the
                    // person is told why.
                    match &reject {
                        Some(option) => self.send_agent(&json!({"jsonrpc": "2.0", "id": request,
                            "result": {"outcome": {"outcome": "selected", "optionId": option}}})),
                        None => self.send_agent(&json!({"jsonrpc": "2.0", "id": request,
                            "result": {"outcome": {"outcome": "cancelled"}}})),
                    };
                    let reason = json!({"action": action});
                    self.log_reason("WARN", "adapter.permission_unanswerable", &reason)?;
                    self.notice("adapter.permission_unanswerable", &reason)?;
                    return Ok(());
                }
                let detail = call.detail(choices.ok().flatten().as_ref(), &self.calls.cwd);
                let mut scopes = Vec::new();
                if once.is_some() {
                    scopes.push("APPROVAL_SCOPE_ONCE");
                }
                let (always_label, always_option_id) = match &always {
                    Some((id, name, _)) => {
                        scopes.push("APPROVAL_SCOPE_ALWAYS");
                        (clip(name, APPROVAL_TEXT_MAX), id.clone())
                    }
                    None => (String::new(), String::new()),
                };
                self.next += 1;
                let approval = format!("acp-{}", self.next);
                self.perms.insert(
                    approval.clone(),
                    Permission {
                        request,
                        once,
                        always: always.map(|(id, _, _)| id),
                        reject,
                    },
                );
                let sid = self.session.clone().unwrap_or_default();
                self.said = true;
                self.state("BLOCKED")?;
                self.note(
                    "approval/request",
                    json!({"sessionId": sid, "approvalId": approval, "action": action, "detail": detail,
                           "scopes": scopes, "alwaysLabel": always_label, "alwaysOptionId": always_option_id}),
                )?;
            }
            // Files and terminals are the agent's own business in its worktree; the bridge offers neither.
            (Some(_), Some(id)) => {
                self.send_agent(
                    &json!({"jsonrpc": "2.0", "id": id, "error": {"code": -32601, "message": "method not found"}}),
                );
            }
            (Some(_), None) => {}
            (None, Some(id)) => {
                let has_result = msg.get("result").is_some();
                let has_error = msg.get("error").is_some();
                if has_result == has_error {
                    return Ok(());
                }
                let Some(n) = id.as_u64() else { return Ok(()) };
                match self.waiting.remove(&n) {
                    Some(Waiting::Initialize { node_id }) => {
                        if msg.get("error").is_some() {
                            self.refused(&node_id, "initialize", msg)?;
                        } else {
                            self.initialized = true;
                            self.can_load = msg
                                .pointer("/result/agentCapabilities/loadSession")
                                .and_then(Value::as_bool)
                                .unwrap_or(false);
                            self.image_prompts = msg
                                .pointer("/result/agentCapabilities/promptCapabilities/image")
                                .and_then(Value::as_bool)
                                == Some(true);
                            self.mcp_stdio = msg
                                .pointer("/result/agentCapabilities/mcpCapabilities/stdio")
                                .and_then(Value::as_bool)
                                .unwrap_or(true);
                            self.sign_in = sign_in_methods(msg.pointer("/result/authMethods"));
                            if !node_id.is_null() {
                                self.reply(
                                    &node_id,
                                    json!({"adapterName": "acp-bridge", "version": "1", "agentKind": "acp",
                                           "capabilities": self.capabilities()}),
                                )?;
                            }
                        }
                    }
                    Some(Waiting::NewSession { node_id, resume_id }) => {
                        // What a loaded session replayed reaches the node before the answer, text still held for its window too: the
                        // node takes everything before the answer as the replay (review of #1103, B1).
                        self.flush_text()?;
                        let sid = msg
                            .pointer("/result/sessionId")
                            .and_then(Value::as_str)
                            .map(str::to_string)
                            .or(resume_id);
                        match sid {
                            // Audit F54 (Codex review of #920): an id over the limit is refused, never cut (that would be
                            // another session), so no line the bridge sends about the session outgrows the node's limit.
                            Some(sid)
                                if msg.get("error").is_none() && sid.len() > SESSION_ID_MAX =>
                            {
                                self.refused_because(
                                    &node_id,
                                    "session",
                                    0,
                                    ("session_id_too_long", &[]),
                                )?;
                            }
                            Some(sid) if msg.get("error").is_none() => {
                                if self.session.as_deref() != Some(sid.as_str()) {
                                    // A reply from the previous session cannot finish the new turn.
                                    self.waiting.retain(|_, request| {
                                        !matches!(request, Waiting::Prompt { .. })
                                    });
                                    self.cancel_permissions();
                                }
                                let state = self.session_state.entry(sid.clone()).or_default();
                                self.session = Some(sid.clone());
                                if let Some(m) = msg
                                    .pointer("/result/models/currentModelId")
                                    .and_then(Value::as_str)
                                {
                                    state.model = clip(m, MODEL_MAX);
                                }
                                self.models = acp_options(
                                    msg.pointer("/result/models/availableModels"),
                                    "modelId",
                                    false,
                                );
                                self.modes = acp_options(
                                    msg.pointer("/result/modes/availableModes"),
                                    "id",
                                    true,
                                );
                                if let Some(m) = msg
                                    .pointer("/result/modes/currentModeId")
                                    .and_then(Value::as_str)
                                    .filter(|m| m.len() <= OPTION_ID_MAX)
                                {
                                    state.mode = m.to_string();
                                }
                                self.reply(&node_id, json!({"sessionId": sid}))?;
                                self.note(
                                    "session/reported",
                                    json!({"sessionId": sid, "nativeSessionId": sid}),
                                )?;
                                if self.rich.on {
                                    self.rich.modes_from = None;
                                    self.rich.models_from = None;
                                    let list = msg.pointer("/result/configOptions");
                                    self.rich.config = acp_config(list);
                                    self.derive_from_config();
                                    self.note(
                                        "session/config",
                                        json!({"sessionId": sid, "options": &self.rich.config}),
                                    )?;
                                }
                                self.options()?;
                                self.state("IDLE")?;
                            }
                            // ADR-0092 decision 4 (t-591): nobody signed the agent in on this machine; say how it signs in.
                            _ if msg.pointer("/error/code").and_then(Value::as_i64)
                                == Some(AUTH_REQUIRED)
                                && !self.sign_in.is_empty() =>
                            {
                                self.sign_in_required(&node_id)?;
                            }
                            _ => {
                                self.refused(&node_id, "session", msg)?;
                            }
                        }
                    }
                    // A cancelled prompt a newer one replaced: the newer turn is not its business.
                    Some(Waiting::Prompt {
                        superseded: true, ..
                    }) => {}
                    Some(Waiting::Prompt { .. }) => {
                        self.flush_text()?;
                        // Audit F1240: prompts overlap when the node sends one into a running turn (a spawned helper's request,
                        // a node without `turns`). Only the last reply ends the turn: until then no `idle` is reported; this reply's
                        // own failure or stop is still reported (whether it was empty cannot be told). Cancelled prompts do not hold
                        // the turn open. Any reply ends every pending permission (fail closed): ACP names the session in one, not the
                        // prompt, so it may be this finished prompt's; the agent asks again if it still needs it.
                        self.cancel_permissions();
                        let still_open = self.prompt_open();
                        match turn_outcome(msg, self.said || still_open) {
                            Some((code, mut params)) => {
                                // A failed or empty turn says nothing about why; what the agent wrote to stderr meanwhile often does
                                // (an expired login, a provider's refusal).
                                let mut places = Vec::new();
                                if code != "adapter.turn_stopped" {
                                    let (tail, at) = self.turn_stderr();
                                    if !tail.is_empty() {
                                        params["stderr_tail"] = json!(tail);
                                        places = at;
                                    }
                                }
                                self.notice_cut(code, &params, "stderr_tail", &places)?;
                                self.log_reason("WARN", code, &params)?;
                                if !still_open {
                                    self.state_because("IDLE", code)?;
                                }
                            }
                            None if !still_open => self.state("IDLE")?,
                            None => {}
                        }
                        if still_open {
                            self.state("WORKING")?;
                        }
                    }
                    // t-606: the agent's answer to `authenticate`: signed in, or refused (said as any refusal of the agent's).
                    Some(Waiting::Authenticate { node_id }) => {
                        if msg.get("error").is_some() {
                            self.refused(&node_id, "authenticate", msg)?;
                        } else {
                            self.reply(&node_id, json!({}))?;
                        }
                    }
                    Some(Waiting::SetConfig {
                        node_id,
                        session_id,
                        id,
                        value,
                    }) => {
                        if msg.get("error").is_some() {
                            let data =
                                json!({"code": "adapter.option_refused", "params": {"id": id}});
                            self.send_node(&json!({"jsonrpc": "2.0", "id": node_id,
                                "error": {"code": -32000, "message": "the agent refused", "data": data}}))?;
                        } else {
                            self.reply(&node_id, json!({}))?;
                            if self.session.as_deref() == Some(session_id.as_str()) {
                                match msg.pointer("/result/configOptions") {
                                    Some(list) => self.config_changed(Some(list))?,
                                    None => {
                                        // The agent did not repeat its options: the one that was set holds the new value.
                                        let mut kept = std::mem::take(&mut self.rich.config);
                                        if let Some(o) = kept
                                            .iter_mut()
                                            .find(|o| o["id"].as_str() == Some(id.as_str()))
                                        {
                                            o["current"] = json!(value);
                                        }
                                        self.config_replaced(kept)?;
                                    }
                                }
                            }
                        }
                    }
                    Some(Waiting::SetOption {
                        node_id,
                        session_id,
                        mode,
                        id,
                    }) => {
                        if msg.get("error").is_some() {
                            let data =
                                json!({"code": "adapter.option_refused", "params": {"id": id}});
                            self.send_node(&json!({"jsonrpc": "2.0", "id": node_id,
                                "error": {"code": -32000, "message": "the agent refused", "data": data}}))?;
                        } else {
                            let is_current = self.session.as_deref() == Some(session_id.as_str());
                            let state = self.session_state.entry(session_id).or_default();
                            if mode {
                                state.mode = id;
                            } else {
                                state.model = clip(&id, MODEL_MAX);
                            }
                            self.reply(&node_id, json!({}))?;
                            if is_current {
                                self.options()?;
                            }
                        }
                    }
                    None => {}
                }
            }
            (None, None) => {}
        }
        Ok(())
    }
}
