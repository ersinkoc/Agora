//! Shared projects and the leases this node renews on the hub for its agents.

use super::*;

/// What this node last learned from the hub about each project (ADR-0039). A project known to be shared fails closed when
/// the hub cannot be reached; one not known to be shared keeps working on the node's own broker.
#[derive(Default)]
pub(super) struct Shares {
    shared: Mutex<HashMap<String, Share>>,
}

struct Share {
    shared: bool,
    at: Instant,
    promoted: Option<std::collections::BTreeMap<String, (AgentId, String)>>,
}

impl Shares {
    pub(super) fn get(&self, project: &str) -> Option<(bool, Instant)> {
        self.shared
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .get(project)
            .map(|s| (s.shared, s.at))
    }

    pub(super) fn set(&self, project: &str, shared: bool) {
        let mut states = self.shared.lock().unwrap_or_else(|e| e.into_inner());
        if !states.get(project).is_some_and(|s| s.promoted.is_some()) {
            states.insert(
                project.to_owned(),
                Share {
                    shared,
                    at: Instant::now(),
                    promoted: None,
                },
            );
        }
    }

    pub(super) fn promote(
        &self,
        project: &str,
        lease_ids: std::collections::BTreeMap<String, (AgentId, String)>,
    ) {
        self.shared
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .insert(
                project.to_owned(),
                Share {
                    shared: true,
                    at: Instant::now(),
                    promoted: Some(lease_ids),
                },
            );
    }

    pub(super) fn is_promoted(&self, project: &str) -> bool {
        self.shared
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .get(project)
            .is_some_and(|s| s.promoted.is_some())
    }

    pub(super) fn promoted_lease_id(
        &self,
        project: &str,
        agent: &AgentId,
        id: &str,
    ) -> Option<String> {
        let states = self.shared.lock().unwrap_or_else(|e| e.into_inner());
        let (holder, shared) = states.get(project)?.promoted.as_ref()?.get(id)?;
        (holder == agent).then(|| shared.clone())
    }

    /// "Not shared", from an answer to a question asked at `asked`: ignored when something newer (a `BoardJoin`) said it is shared
    /// meanwhile, so a late answer cannot send the project back to the local broker.
    pub(super) fn set_not_shared_since(&self, project: &str, asked: Instant) {
        let mut g = self.shared.lock().unwrap_or_else(|e| e.into_inner());
        if g.get(project)
            .is_some_and(|s| s.promoted.is_some() || (s.shared && s.at >= asked))
        {
            return;
        }
        g.insert(
            project.to_owned(),
            Share {
                shared: false,
                at: Instant::now(),
                promoted: None,
            },
        );
    }
}

/// ADR-0039: the shared-board leases this node renews for its running agents ([`crate::lease_renewal`]), and the signal an agent's
/// own lease call waits on until a renewal of its leases that is on its way has been answered. A leaf lock: nothing else is taken
/// while it is held, and no link is called under it (a link may answer inline).
#[derive(Default)]
pub(crate) struct LeaseRenewals {
    pub(super) table: Mutex<Renewals>,
    pub(super) settled: Condvar,
    /// Where the table is kept across a restart; `None` until the node opens it (tests without a data folder keep nothing).
    pub(super) file: Mutex<Option<PathBuf>>,
    /// Wakes the writer: something to keep changed, or the server stops.
    pub(super) wake: Condvar,
}

impl LeaseRenewals {
    pub(super) fn lock(&self) -> std::sync::MutexGuard<'_, Renewals> {
        self.table.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// `agent` starts a lease call of its own on the board: waits (at most `wait`) for a renewal of its leases that is on its way
    /// to be answered, so the two never cross at the hub (a release overtaken by a renewal would take the paths back), and none
    /// is started until the returned guard is dropped.
    pub(super) fn begin_call(&self, agent: &AgentId, wait: Duration) -> LeaseCall<'_> {
        let start = Instant::now();
        let mut t = self.lock();
        // Busy first: while it waits, no renewal of another of its grants starts (review of #1243: staggered renewals kept the call
        // waiting the whole bound, and it then crossed one).
        t.begin_call(agent);
        while t.in_flight(agent) {
            let rest = wait.saturating_sub(start.elapsed());
            if rest.is_zero() {
                break;
            }
            t = self
                .settled
                .wait_timeout(t, rest)
                .unwrap_or_else(|e| e.into_inner())
                .0;
        }
        LeaseCall {
            slot: self,
            agent: agent.clone(),
        }
    }

    pub(super) fn answered(&self, key: u64, outcome: RenewOutcome, sent_at_ms: u64) {
        self.lock().answered(key, outcome, sent_at_ms, mono_ms());
        self.changed();
    }

    /// Something changed: a waiting lease call looks again, and the writer keeps the table if it must.
    pub(super) fn changed(&self) {
        self.settled.notify_all();
        self.wake.notify_all();
    }

    /// Writes the table to its file if what is kept changed. The file's slot is held through the whole write (the table's lock only
    /// while the rows are copied out), so two writes never interleave and nothing is written after [`Self::stop_keeping`].
    pub(super) fn persist(&self) {
        let slot = self.file.lock().unwrap_or_else(|e| e.into_inner());
        self.persist_into(slot.as_deref());
    }

    pub(super) fn persist_into(&self, file: Option<&Path>) {
        let Some(file) = file else {
            return;
        };
        let rows = {
            let mut t = self.lock();
            if !t.take_dirty() {
                return;
            }
            t.rows()
        };
        let bytes = lease_renewal::encode(&rows, mono_ms(), now_ms());
        if let Err(e) = agora_platform::write_private(file, &bytes) {
            // Operational log, not UI text: the renewals go on; a restart in between loses them (those leases end at their TTL).
            crate::log_line!("mesh: lease renewals not kept: {e}");
            self.lock().mark_dirty();
        }
    }

    /// Writes the table as it is now, and nothing after.
    pub(super) fn stop_keeping(&self) {
        let mut slot = self.file.lock().unwrap_or_else(|e| e.into_inner());
        self.persist_into(slot.as_deref());
        *slot = None;
    }
}

/// An agent's own lease call under way (see [`LeaseRenewals::begin_call`]).
pub(super) struct LeaseCall<'a> {
    pub(super) slot: &'a LeaseRenewals,
    pub(super) agent: AgentId,
}

impl Drop for LeaseCall<'_> {
    fn drop(&mut self) {
        self.slot.lock().end_call(&self.agent);
    }
}

/// The answer to one renewal. A link that drops the call without answering (the uplink does while the hub is not connected) counts
/// as "not decided", so the grant is tried again until its end and never stays marked as on its way.
pub(super) struct RenewalReply {
    pub(super) slot: Arc<LeaseRenewals>,
    pub(super) key: u64,
    pub(super) sent_at_ms: u64,
    pub(super) done: bool,
}

impl RenewalReply {
    pub(super) fn finish(mut self, reply: Result<BoardReply, BoardError>) {
        self.done = true;
        let outcome = lease_renewal::classify(
            reply
                .as_ref()
                .map(|r| (r.shared, r.result_json.as_str()))
                .map_err(BoardError::code),
        );
        self.slot.answered(self.key, outcome, self.sent_at_ms);
    }
}

impl Drop for RenewalReply {
    fn drop(&mut self) {
        if !self.done {
            self.slot
                .answered(self.key, RenewOutcome::Retry, self.sent_at_ms);
        }
    }
}

/// Sends the renewals that are due, each as its agent's own `lease_acquire` on the project's board. Called from the ticker; never
/// waits for an answer.
pub(super) fn renew_due(slot: &Arc<LeaseRenewals>, remote: &RemoteSlot) {
    let due = slot.lock().due(mono_ms());
    if due.is_empty() {
        return;
    }
    let link = remote.lock().unwrap_or_else(|e| e.into_inner()).clone();
    for r in due {
        let reply = RenewalReply {
            slot: Arc::clone(slot),
            key: r.key,
            sent_at_ms: r.sent_at_ms,
            done: false,
        };
        // No link (`mesh.remote` is off, or the hub never connected): dropping the reply says "not decided".
        if let Some(link) = &link {
            link.board(
                r.agent.as_str(),
                &r.project,
                "lease_acquire",
                &r.arguments.to_string(),
                Box::new(move |res| reply.finish(res)),
            );
        }
    }
}

/// F517954: tells each agent whose lease ended without its doing, once for each lease.
pub(super) fn tell_lost(slot: &LeaseRenewals, mesh: &Mutex<Mesh>) {
    let lost = slot.lock().take_lost();
    if lost.is_empty() {
        return;
    }
    let mut m = mesh.lock().unwrap_or_else(|e| e.into_inner());
    for l in lost {
        m.lease_ended(&l.agent, &l.paths, l.holder.as_ref(), now_ms());
    }
}

/// The board granted the agent's own `lease_acquire` (its MCP tool result): the lease is renewed from now on.
pub(super) fn note_granted(
    renewals: &LeaseRenewals,
    agent: &AgentId,
    project: &str,
    args: &Value,
    result: &Value,
    sent_at_ms: u64,
    on_board: bool,
) {
    let Some((text, false)) = tool_text(result) else {
        return;
    };
    let Ok(answer) = serde_json::from_str::<Value>(text) else {
        return;
    };
    let (Some(id), Some(paths), Some(ttl_s)) = (
        answer.get("lease_id").and_then(Value::as_str),
        args.get("paths").and_then(Value::as_array),
        args.get("ttl_s"),
    ) else {
        return;
    };
    let Some(paths) = paths
        .iter()
        .map(|p| p.as_str().map(str::to_string))
        .collect::<Option<Vec<_>>>()
    else {
        return;
    };
    renewals
        .lock()
        .granted(agent, project, id, &paths, ttl_s, sent_at_ms, on_board);
    renewals.changed();
}

/// A lease call the node's own broker answered (a project only this machine has): a granted lease is remembered (not renewed) so
/// that it is renewed once the project becomes shared and the node hands it to the board; a released one is forgotten. Only a line
/// that names a lease tool is read again.
pub(super) fn note_local_lease(
    renewals: &LeaseRenewals,
    mesh: &Mutex<Mesh>,
    agent: &AgentId,
    text: &str,
    reply: &Message,
    sent_at_ms: u64,
) {
    if !text.contains("lease_") {
        return;
    }
    let (Ok(Message::Request { method, params, .. }), Message::Response { result, .. }) =
        (agora_protocol::jsonrpc::parse_line(text), reply)
    else {
        return;
    };
    let (Some(name), Some(args)) = (
        params.get("name").and_then(Value::as_str),
        params.get("arguments"),
    ) else {
        return;
    };
    if method != "tools/call" {
        return;
    }
    match name {
        "lease_acquire" => {
            let Some(project) = mesh
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .agent_info(agent)
                .map(|i| i.project.clone())
            else {
                return;
            };
            note_granted(renewals, agent, &project, args, result, sent_at_ms, false);
        }
        "lease_release" => {
            if let (Some(id), Some((_, false))) = (
                args.get("lease_id").and_then(Value::as_str),
                tool_text(result),
            ) {
                renewals.lock().released(agent, id);
                renewals.changed();
            }
        }
        _ => {}
    }
}
