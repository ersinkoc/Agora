//! ADR-0192 slice 2 (t-10593): the owner's message to every agent. The hub checks the text, the scope and the person's rate, records
//! `Event.broadcast_posted` (a `BroadcastRecord`) with the request's idempotency key in one transaction, then hands one `MeshPost` to
//! each running agent the scope matches on a machine that is linked now: marked `MeshPost.broadcast` where the machine agreed
//! `mesh.broadcast.v1`, as a person's plain channel post where it agreed only `team_chat.post.v1`, and nothing where it agreed neither.
//! Slice 3 (t-10594): a machine that runs a matching agent but is offline is written down with the broadcast, in the same transaction;
//! when it links again before the deadline it gets the copies once, for its agents the scope matches then
//! ([`Hub::give_waiting_broadcasts`]).

use std::collections::{BTreeSet, HashMap, VecDeque};
use std::time::{Duration, Instant};

use agora_protocol::{Error, ErrorCode};
use sha2::{Digest, Sha256};

use super::team_chat::{person_address, Refused, MAX_BODY};
use super::*;

/// The most broadcasts one person may write in an hour, over all their windows and the CLI.
pub(crate) const MAX_AN_HOUR: usize = 6;
const HOUR: Duration = Duration::from_secs(60 * 60);
/// And at most one a minute.
const MINUTE: Duration = Duration::from_secs(60);
/// The most agents one broadcast may reach; above it the hub refuses before it sends any, so a scope mistake cannot flood a fleet.
pub(crate) const MAX_RECIPIENTS: usize = 1000;
pub(crate) const MAX_PROJECTS: usize = 64;
pub(crate) const MAX_NODES: usize = 32;
pub(crate) const MAX_KINDS: usize = 32;
/// The deadline when the request names none, and the bounds any other is clamped into (ADR-0192 section 3).
const DEFAULT_KEEP_MS: u64 = 60 * 60 * 1000;
const MIN_KEEP_MS: u64 = 5 * 60 * 1000;
const MAX_KEEP_MS: u64 = 24 * 60 * 60 * 1000;
/// The channel name in front of each copy, as a Team chat post carries `#team`.
pub(crate) const CHANNEL: &str = "#all";
/// The longest idempotency key the hub keeps, and how long it answers a retry.
const MAX_KEY: usize = 128;
const KEY_KEPT_MS: u64 = 24 * 60 * 60 * 1000;
const PRUNE_EVERY_MS: u64 = 60 * 1000;
/// Its own prefix: a `TeamChatPosted` and a `BroadcastPosted` share field numbers, so a key kept for one must never answer the other.
const KEY_PREFIX: &str = "broadcast.key.";
/// Where a broadcast waits for the machines that were offline, one setting each, until its deadline (ADR-0192 section 3).
const WAIT_PREFIX: &str = "broadcast.wait.";
/// The most broadcasts that wait at once; one more that would wait is refused (`rate.limited`, `limit` 32), never an older one dropped.
pub(crate) const MAX_WAITING: usize = 32;
/// The most waiting broadcasts a machine that came back is handed in one pass, and the time between passes. A node takes at most 30
/// posts a minute from one person to one agent (`mesh.rate_limited` past that, and the copy is lost: the hub struck the machine off),
/// shared with the person's Team chat posts. 15 a pass, a pass a minute and a second apart (measured at the hub): even when a backlogged
/// node takes two passes inside one of its minutes, they are 30 at most; in the usual case half the minute stays for the person's posts.
pub(crate) const PER_PASS: usize = 15;
pub(crate) const PASS_GAP: Duration = Duration::from_secs(61);

/// What a broadcast came to.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Broadcast {
    pub answer: v1::BroadcastPosted,
    /// The key named an earlier broadcast: its answer, and nothing was sent again.
    pub replayed: bool,
}

/// Each person's broadcasts in the last hour. One list for both limits, so a broadcast refused by one limit spends nothing of the other.
#[derive(Debug, Default)]
pub(crate) struct Rates {
    seen: std::sync::Mutex<HashMap<String, (VecDeque<Instant>, bool)>>,
}

impl Rates {
    /// Counts one broadcast of `user` at `now` when it fits: fewer than [`MAX_AN_HOUR`] in the last hour and none in the last minute.
    pub(crate) fn admit(&self, user: &str, now: Instant) -> crate::dispatch::Admit {
        use crate::dispatch::Admit;
        let mut g = self.seen.lock().unwrap_or_else(|e| e.into_inner());
        g.retain(|_, (recent, _)| {
            while recent
                .front()
                .is_some_and(|t| now.saturating_duration_since(*t) >= HOUR)
            {
                recent.pop_front();
            }
            !recent.is_empty()
        });
        let (recent, refused) = g.entry(user.to_string()).or_default();
        let full = recent.len() >= MAX_AN_HOUR
            || recent
                .back()
                .is_some_and(|t| now.saturating_duration_since(*t) < MINUTE);
        if full {
            if std::mem::replace(refused, true) {
                return Admit::Again;
            }
            return Admit::First;
        }
        *refused = false;
        recent.push_back(now);
        Admit::Yes
    }

    /// How long until `user` may write one again under both limits (zero when it may now): a minute after their last, and, with
    /// [`MAX_AN_HOUR`] in the last hour, an hour after the oldest of them. A refusal says it (`retry_after_s`), so the person is told
    /// when, not only that (t-10721).
    pub(crate) fn retry_after(&self, user: &str, now: Instant) -> Duration {
        let g = self.seen.lock().unwrap_or_else(|e| e.into_inner());
        let Some((recent, _)) = g.get(user) else {
            return Duration::ZERO;
        };
        let minute = recent.back().map_or(Duration::ZERO, |t| {
            MINUTE.saturating_sub(now.saturating_duration_since(*t))
        });
        let hour = if recent.len() >= MAX_AN_HOUR {
            recent.front().map_or(Duration::ZERO, |t| {
                HOUR.saturating_sub(now.saturating_duration_since(*t))
            })
        } else {
            Duration::ZERO
        };
        minute.max(hour)
    }

    /// Gives back the broadcast [`Rates::admit`] counted for `user` at `at`, when the hub could not keep it: a hub fault never spends
    /// one of the person's broadcasts.
    pub(crate) fn give_back(&self, user: &str, at: Instant) {
        let mut g = self.seen.lock().unwrap_or_else(|e| e.into_inner());
        if let Some((recent, _)) = g.get_mut(user) {
            if let Some(i) = recent.iter().rposition(|t| *t == at) {
                recent.remove(i);
            }
        }
    }
}

/// The deadline the hub applies: 0 is an hour from now; any other is clamped into [now + 5 minutes, now + 24 hours], never refused.
pub(crate) fn deadline(asked_ms: u64, now_ms: u64) -> u64 {
    if asked_ms == 0 {
        return now_ms.saturating_add(DEFAULT_KEEP_MS);
    }
    asked_ms.clamp(
        now_ms.saturating_add(MIN_KEEP_MS),
        now_ms.saturating_add(MAX_KEEP_MS),
    )
}

fn invalid(field: &str) -> Refused {
    Error::new(ErrorCode::ProtocolInvalidMessage)
        .with("field", field)
        .into()
}

fn internal(incident: &str) -> Refused {
    Error::new(ErrorCode::Internal)
        .with("incident_id", incident)
        .into()
}

/// Where a broadcast's idempotency key is kept: by person, the key hashed so any text a window sent is a safe key.
fn key_setting(user: &str, key: &str) -> String {
    let mut h = Sha256::new();
    h.update(user.as_bytes());
    h.update([0]);
    h.update(key.as_bytes());
    let hex: String = h.finalize().iter().map(|b| format!("{b:02x}")).collect();
    format!("{KEY_PREFIX}{hex}")
}

fn key_record(at_ms: u64, answer: &v1::BroadcastPosted) -> Vec<u8> {
    let mut out = at_ms.to_be_bytes().to_vec();
    out.extend(answer.encode_to_vec());
    out
}

fn read_key_record(bytes: &[u8]) -> Option<(u64, v1::BroadcastPosted)> {
    let (at, rest) = bytes.split_first_chunk::<8>()?;
    Some((
        u64::from_be_bytes(*at),
        v1::BroadcastPosted::decode(rest).ok()?,
    ))
}

/// A broadcast that waits: when it was written (late copies go out oldest first), its record (the text, the scope, the person, the
/// deadline), the one `post_id` of its copies, and the machines that have not had it yet.
#[derive(Debug, Clone, PartialEq)]
struct Waiting {
    at_ms: u64,
    record: v1::BroadcastRecord,
    post_id: String,
    nodes: Vec<String>,
}

fn put_part(out: &mut Vec<u8>, part: &[u8]) {
    out.extend((part.len() as u32).to_be_bytes());
    out.extend(part);
}

fn take_part<'a>(bytes: &mut &'a [u8]) -> Option<&'a [u8]> {
    let (len, rest) = bytes.split_first_chunk::<4>()?;
    let len = u32::from_be_bytes(*len) as usize;
    if rest.len() < len {
        return None;
    }
    let (part, rest) = rest.split_at(len);
    *bytes = rest;
    Some(part)
}

/// Length-prefixed parts: the time it was written, the record's protobuf, the post id, then each machine id.
fn write_waiting(w: &Waiting) -> Vec<u8> {
    let mut out = Vec::new();
    put_part(&mut out, &w.at_ms.to_be_bytes());
    put_part(&mut out, &w.record.encode_to_vec());
    put_part(&mut out, w.post_id.as_bytes());
    for n in &w.nodes {
        put_part(&mut out, n.as_bytes());
    }
    out
}

fn read_waiting(mut bytes: &[u8]) -> Option<Waiting> {
    let at_ms = u64::from_be_bytes(take_part(&mut bytes)?.try_into().ok()?);
    let record = v1::BroadcastRecord::decode(take_part(&mut bytes)?).ok()?;
    let post_id = String::from_utf8(take_part(&mut bytes)?.to_vec()).ok()?;
    let mut nodes = Vec::new();
    while !bytes.is_empty() {
        nodes.push(String::from_utf8(take_part(&mut bytes)?.to_vec()).ok()?);
    }
    Some(Waiting {
        at_ms,
        record,
        post_id,
        nodes,
    })
}

/// One copy of a broadcast for agent `to` of a machine: a person's channel post from the hub, marked where the machine agreed
/// `mesh.broadcast.v1`.
fn copy(to: String, w: &Waiting, from_person: &str, marked: bool) -> v1::CommandRequest {
    v1::CommandRequest {
        command: Some(v1::command_request::Command::MeshPost(v1::MeshPost {
            to,
            body: agora_mesh::mcp::channel_text(CHANNEL, &w.record.body),
            origin: RESERVED_HUB_ID.to_string(),
            from_person: from_person.to_string(),
            from_person_name: w.record.person_name.clone(),
            post_id: w.post_id.clone(),
            broadcast: marked.then(|| v1::BroadcastMark {
                broadcast_id: w.record.broadcast_id.clone(),
                wake: w.record.wake,
            }),
            ..Default::default()
        })),
        ..Default::default()
    }
}

/// Whether a running agent of `node`, project `project` and kind `kind` is in `scope`: it matches all three lists, an empty list is
/// "all" (agents in no project too), and an id or kind the hub does not know matches nothing.
pub(crate) fn in_scope(scope: &v1::BroadcastScope, node: &str, project: &str, kind: &str) -> bool {
    let project = agora_core::fold_project_id(project);
    (scope.project_ids.is_empty()
        || scope
            .project_ids
            .iter()
            .any(|p| !p.is_empty() && agora_core::fold_project_id(p) == project))
        && (scope.node_ids.is_empty() || scope.node_ids.iter().any(|n| n == node))
        && (scope.kinds.is_empty() || scope.kinds.iter().any(|k| k == kind))
}

/// One agent a copy is handed to: its machine, its id there, and whether that machine takes the mark.
struct Recipient {
    node: String,
    local: String,
    marked: bool,
}

impl Hub {
    /// ADR-0192: the unscoped owner's message to every running agent `post.scope` matches (`dispatch::route` lets no one else's
    /// through). A retry with the same `key` answers the first outcome and sends nothing again.
    pub(crate) fn broadcast_post(
        &self,
        who: &crate::users::Access,
        post: &v1::BroadcastPost,
        key: &str,
        now: Instant,
        now_ms: u64,
    ) -> Result<Broadcast, Refused> {
        let body = post.body.trim();
        if body.is_empty() || body.contains('\0') {
            return Err(invalid("body"));
        }
        if body.len() > MAX_BODY {
            return Err(Error::new(ErrorCode::MeshBodyTooLarge)
                .with("limit", MAX_BODY as i64)
                .into());
        }
        let scope = post.scope.clone().unwrap_or_default();
        if scope.project_ids.len() > MAX_PROJECTS
            || scope.node_ids.len() > MAX_NODES
            || scope.kinds.len() > MAX_KINDS
        {
            return Err(invalid("scope"));
        }
        if key.len() > MAX_KEY {
            return Err(invalid("idempotency_key"));
        }
        let from_person = person_address(&who.user);
        let name = self.person_display_name(&who.user);
        if agora_mesh::broker::person_sender(&from_person, &name).is_none() {
            return Err(internal("broadcast-person"));
        }
        let key_at = (!key.is_empty()).then(|| key_setting(&who.user, key));
        let mut g = self.lock();
        if let Some(at) = &key_at {
            match self.store.setting(at) {
                Ok(Some(bytes)) => {
                    if let Some((_, answer)) = read_key_record(&bytes) {
                        return Ok(Broadcast {
                            answer,
                            replayed: true,
                        });
                    }
                }
                Ok(None) => {}
                Err(_) => return Err(internal("broadcast-key")),
            }
        }
        // Every running agent the scope matches, wherever it runs; the cap counts them all, so a scope that is too wide is refused
        // whether or not its machines are linked now.
        let matched: Vec<(&String, &crate::projection::AgentView)> = g
            .view
            .agents
            .iter()
            .filter(|(_, a)| {
                a.running && !a.forgotten && in_scope(&scope, &a.node_id, &a.project_id, &a.kind)
            })
            .collect();
        if matched.len() > MAX_RECIPIENTS {
            return Err(invalid("scope"));
        }
        let router = self.router();
        // Each machine's link is looked at once, so a link that opens meanwhile never puts one machine both among the recipients and
        // the waiting: (linked, takes the mark, takes a plain post).
        let mut links: HashMap<&str, (bool, bool, bool)> = HashMap::new();
        for (_, a) in &matched {
            links.entry(a.node_id.as_str()).or_insert_with(|| {
                (
                    router.is_connected(&a.node_id),
                    router.has_capability(&a.node_id, agora_protocol::handshake::MESH_BROADCAST_V1),
                    router.has_capability(&a.node_id, agora_protocol::handshake::TEAM_CHAT_POST_V1),
                )
            });
        }
        // The machines of matching agents that are not linked now wait for it (ADR-0192 section 3); a linked one that agreed neither
        // word gets nothing, now or later.
        let waiting: BTreeSet<String> = links
            .iter()
            .filter(|(_, (linked, _, _))| !linked)
            .map(|(n, _)| n.to_string())
            .collect();
        if !waiting.is_empty() && self.broadcasts_waiting(now_ms)? >= MAX_WAITING {
            return Err(Error::new(ErrorCode::RateLimited)
                .with("limit", MAX_WAITING as i64)
                .into());
        }
        let recipients: Vec<Recipient> = matched
            .iter()
            .filter_map(|(k, a)| {
                let (linked, marked, plain) = links.get(a.node_id.as_str()).copied()?;
                if !linked || !(marked || plain) {
                    return None;
                }
                let local = k.strip_prefix(&format!("{}/", a.node_id))?;
                Some(Recipient {
                    node: a.node_id.clone(),
                    local: local.to_string(),
                    marked,
                })
            })
            .collect();
        let broadcast_id = crate::board::new_post_id();
        // One broadcast is one post however many agents it reaches, now or later (ADR-0147 Amendment B).
        let post_id = crate::board::new_post_id();
        if broadcast_id.is_empty() || post_id.is_empty() {
            return Err(internal("broadcast-id"));
        }
        match self.broadcast_writes.admit(&who.user, now) {
            crate::dispatch::Admit::Yes => {}
            admit => {
                // Whole seconds, rounded up and at least one, so "try again in N" is never early.
                let wait = self.broadcast_writes.retry_after(&who.user, now);
                let wait_s = (wait.as_millis().div_ceil(1000)).max(1) as i64;
                return Err(Refused {
                    error: Error::new(ErrorCode::RateLimited)
                        .with("limit", MAX_AN_HOUR as i64)
                        .with("retry_after_s", wait_s),
                    audit: admit == crate::dispatch::Admit::First,
                });
            }
        }
        let answer = v1::BroadcastPosted {
            broadcast_id: broadcast_id.clone(),
            delivered_to: recipients.len() as u32,
            waiting_nodes: waiting.len() as u32,
        };
        let held = Waiting {
            at_ms: now_ms,
            record: v1::BroadcastRecord {
                broadcast_id: broadcast_id.clone(),
                person_id: who.user.clone(),
                person_name: name.clone(),
                scope: Some(scope),
                body: body.to_string(),
                wake: post.wake,
                deadline_ms: deadline(post.deadline_ms, now_ms),
                delivered_to: answer.delivered_to,
            },
            post_id,
            nodes: waiting.into_iter().collect(),
        };
        let event = Body::BroadcastPosted(held.record.clone());
        let record = key_record(now_ms, &answer);
        let wait_at = format!("{WAIT_PREFIX}{broadcast_id}");
        let wait = write_waiting(&held);
        let mut settings: Vec<(&str, &[u8])> = key_at
            .as_deref()
            .map(|at| (at, record.as_slice()))
            .into_iter()
            .collect();
        if !held.nodes.is_empty() {
            settings.push((&wait_at, &wait));
        }
        let stored = self
            .write_unrecorded(&mut g)
            .and_then(|()| self.store_hub_events(&mut g, vec![event], &settings, None, now_ms));
        drop(g);
        if stored.is_err() {
            self.broadcast_writes.give_back(&who.user, now);
            return Err(internal("broadcast-store"));
        }
        // Best effort, as a Team chat post: a link that ended since does not get its copy, and `delivered_to` stays the count at the
        // moment the hub decided.
        for r in recipients {
            let _ = router.send(&r.node, copy(r.local, &held, &from_person, r.marked));
        }
        if key_at.is_some() {
            self.forget_old_broadcast_keys(now_ms);
        }
        Ok(Broadcast {
            answer,
            replayed: false,
        })
    }

    /// How many broadcasts wait now; one whose deadline passed is dropped on the way (best effort). The caller holds the hub.
    fn broadcasts_waiting(&self, now_ms: u64) -> Result<usize, Refused> {
        let kept = self
            .store
            .settings_with_prefix_keyed(WAIT_PREFIX)
            .map_err(|_| internal("broadcast-waiting"))?;
        let mut count = 0;
        for (k, bytes) in kept {
            match read_waiting(&bytes) {
                Some(w) if w.record.deadline_ms > now_ms => count += 1,
                _ => {
                    let _ = self.store.remove_setting(&k);
                }
            }
        }
        Ok(count)
    }

    /// ADR-0192 section 3: `node` linked again. Each broadcast that waits for it and whose deadline has not passed is handed to the
    /// agents running there that its scope matches, oldest first and at most [`PER_PASS`] in one pass, once: the machine is struck off
    /// the waiting broadcast in the store before any copy goes out, under the hub, so a second link of the machine (or a restarted hub)
    /// never hands it again; the node's `broadcast_id` check is the second guard. A link that agreed neither word is struck off and
    /// gets nothing. No audit row, and the record's `delivered_to` stays what it was at the post. The agents are the hub's view when
    /// the link opens, before the events the machine buffered while away arrive: one that ended meanwhile is refused by the node, one
    /// that started meanwhile is not handed it. `link` is the link's generation: a pass for a link that is no longer the machine's
    /// latest does nothing (the latest makes its own). Returns whether more wait for the machine after this pass: the caller makes
    /// another after [`PASS_GAP`].
    pub(crate) fn give_waiting_broadcasts(
        &self,
        node: &str,
        link: Option<u64>,
        now_ms: u64,
    ) -> bool {
        let router = self.router();
        if !router.is_connected(node) {
            return false;
        }
        let marked = router.has_capability(node, agora_protocol::handshake::MESH_BROADCAST_V1);
        let plain = router.has_capability(node, agora_protocol::handshake::TEAM_CHAT_POST_V1);
        let g = self.lock();
        if link.is_some_and(|l| g.view.nodes.get(node).map(|n| n.link_generation) != Some(l)) {
            return false;
        }
        let Ok(kept) = self.store.settings_with_prefix_keyed(WAIT_PREFIX) else {
            return false;
        };
        let prefix = format!("{node}/");
        // Those that wait for this machine, oldest first.
        let mut due: Vec<(String, Waiting)> = Vec::new();
        for (k, bytes) in kept {
            match read_waiting(&bytes).filter(|w| w.record.deadline_ms > now_ms) {
                Some(w) if w.nodes.iter().any(|n| n == node) => due.push((k, w)),
                Some(_) => {}
                None => {
                    let _ = self.store.remove_setting(&k);
                }
            }
        }
        due.sort_by(|(_, a), (_, b)| {
            (a.at_ms, &a.record.broadcast_id).cmp(&(b.at_ms, &b.record.broadcast_id))
        });
        let more = due.len() > PER_PASS;
        let mut owed: Vec<(Waiting, Vec<String>)> = Vec::new();
        for (k, mut w) in due.into_iter().take(PER_PASS) {
            w.nodes.retain(|n| n != node);
            let struck = if w.nodes.is_empty() {
                self.store.remove_setting(&k)
            } else {
                self.store.set_setting(&k, &write_waiting(&w))
            };
            // Not struck off: nothing goes out now, and the next link tries again. Each entry is its own write, not one transaction:
            // a crash part way leaves the rest not struck off, and those are handed at the next link.
            if struck.is_err() || !(marked || plain) {
                continue;
            }
            let scope = w.record.scope.clone().unwrap_or_default();
            let agents = g
                .view
                .agents
                .iter()
                .filter(|(_, a)| {
                    a.node_id == node
                        && a.running
                        && !a.forgotten
                        && in_scope(&scope, &a.node_id, &a.project_id, &a.kind)
                })
                .filter_map(|(k, _)| k.strip_prefix(&prefix).map(str::to_string))
                .collect();
            owed.push((w, agents));
        }
        drop(g);
        for (w, agents) in owed {
            let from_person = person_address(&w.record.person_id);
            for local in agents {
                let _ = router.send(node, copy(local, &w, &from_person, marked));
            }
        }
        more
    }

    /// Drops the idempotency keys kept longer than a day, at most once a minute; best effort.
    fn forget_old_broadcast_keys(&self, now_ms: u64) {
        use std::sync::atomic::Ordering;
        let last = self.broadcast_pruned_ms.load(Ordering::Relaxed);
        if (last != 0 && now_ms.saturating_sub(last) < PRUNE_EVERY_MS)
            || self
                .broadcast_pruned_ms
                .compare_exchange(last, now_ms.max(1), Ordering::Relaxed, Ordering::Relaxed)
                .is_err()
        {
            return;
        }
        let Ok(kept) = self.store.settings_with_prefix_keyed(KEY_PREFIX) else {
            return;
        };
        for (k, bytes) in kept {
            let old = read_key_record(&bytes)
                .is_none_or(|(at, _)| now_ms.saturating_sub(at) >= KEY_KEPT_MS);
            if old {
                let _ = self.store.remove_setting(&k);
            }
        }
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests {
    use super::*;
    use crate::dispatch::Admit;
    use crate::router::ToNode;
    use crate::users::{Access, Role};
    use agora_protocol::handshake::{Support, MESH_BROADCAST_V1, TEAM_CHAT_POST_V1};
    use agora_protocol::v1::{AgentStarted, Hello, Resume};
    use tokio::sync::mpsc::UnboundedReceiver;

    const P: &str = "github.com/acme/app#a1b2";
    const Q: &str = "github.com/acme/other#c3d4";
    const NOW_MS: u64 = 1_800_000_000_000;

    /// `node` reports its running agents: (id, project, kind).
    fn node(hub: &Hub, id: &str, agents: &[(&str, &str, &str)]) {
        node_from(hub, id, 1, agents)
    }

    /// As [`node`], its events numbered from `first`: a machine that reports more agents later.
    fn node_from(hub: &Hub, id: &str, first: u64, agents: &[(&str, &str, &str)]) {
        let sup = Support {
            generations: vec![1],
            capabilities: vec![],
            required: vec![],
        };
        let mut session = NodeSession::new(hub.store(), id, &sup);
        session
            .hello(
                &Hello {
                    role: v1::Role::Node as i32,
                    protocol_generations: vec![1],
                    build: "t".into(),
                    ..Default::default()
                },
                0,
            )
            .unwrap();
        session.resume(&Resume::default()).unwrap();
        for (seq, (agent, project, kind)) in agents.iter().enumerate() {
            let ev = Event {
                producer_id: id.into(),
                seq: seq as u64 + first,
                at_ms: 1,
                body: Some(Body::AgentStarted(AgentStarted {
                    node_id: id.into(),
                    agent_id: (*agent).into(),
                    kind: (*kind).into(),
                    project_id: (*project).into(),
                    ..Default::default()
                })),
            };
            hub.ingest(&mut session, &ev.encode_to_vec()).unwrap();
        }
    }

    /// n1 (linked, both words) runs a1 (P, claude-code), a2 (Q, codex) and a3 (no project, claude-code); n2 (linked, Team chat only)
    /// runs b1 (P, codex); n3 (linked, neither) runs c1 (P); n4 (not linked) runs d1 (P).
    struct Fixture {
        hub: Hub,
        n1: UnboundedReceiver<ToNode>,
        n2: UnboundedReceiver<ToNode>,
        n3: UnboundedReceiver<ToNode>,
        _links: Vec<crate::router::Registration>,
    }

    fn fixture() -> Fixture {
        let hub = Hub::open(SqliteStore::open_in_memory().unwrap()).unwrap();
        node(
            &hub,
            "n1",
            &[
                ("a1", P, "claude-code"),
                ("a2", Q, "codex"),
                ("a3", "", "claude-code"),
            ],
        );
        node(&hub, "n2", &[("b1", P, "codex")]);
        node(&hub, "n3", &[("c1", P, "claude-code")]);
        node(&hub, "n4", &[("d1", P, "claude-code")]);
        let (l1, n1) = hub.router().register_with_capabilities(
            "n1",
            vec![MESH_BROADCAST_V1.into(), TEAM_CHAT_POST_V1.into()],
        );
        let (l2, n2) = hub
            .router()
            .register_with_capabilities("n2", vec![TEAM_CHAT_POST_V1.into()]);
        let (l3, n3) = hub.router().register_with_capabilities("n3", vec![]);
        Fixture {
            hub,
            n1,
            n2,
            n3,
            _links: vec![l1, l2, l3],
        }
    }

    fn owner() -> Access {
        Access {
            role: Role::Owner,
            user: "owner".into(),
            projects: None,
            session: "s1".into(),
            session_key: None,
        }
    }

    fn post(body: &str, scope: Option<v1::BroadcastScope>) -> v1::BroadcastPost {
        v1::BroadcastPost {
            scope,
            body: body.into(),
            wake: false,
            deadline_ms: 0,
        }
    }

    fn scope(projects: &[&str], nodes: &[&str], kinds: &[&str]) -> Option<v1::BroadcastScope> {
        let v = |l: &[&str]| l.iter().map(|s| s.to_string()).collect();
        Some(v1::BroadcastScope {
            project_ids: v(projects),
            node_ids: v(nodes),
            kinds: v(kinds),
        })
    }

    fn send_at(
        f: &Fixture,
        p: &v1::BroadcastPost,
        key: &str,
        now: Instant,
    ) -> Result<Broadcast, Refused> {
        f.hub.broadcast_post(&owner(), p, key, now, NOW_MS)
    }

    fn posts(rx: &mut UnboundedReceiver<ToNode>) -> Vec<v1::MeshPost> {
        let mut out = Vec::new();
        while let Ok(ToNode::Command { request, .. }) = rx.try_recv() {
            match request.command {
                Some(v1::command_request::Command::MeshPost(p)) => out.push(p),
                other => panic!("not a post: {other:?}"),
            }
        }
        out
    }

    fn recorded(hub: &Hub) -> Vec<v1::BroadcastRecord> {
        hub.store()
            .events_after(0, 10_000)
            .unwrap()
            .into_iter()
            .filter_map(|e| match Event::decode(e.payload.as_slice()).ok()?.body {
                Some(Body::BroadcastPosted(m)) => Some(m),
                _ => None,
            })
            .collect()
    }

    fn code(r: Result<Broadcast, Refused>) -> (String, Vec<(String, String)>) {
        let e = r.expect_err("refused").error;
        let params = e
            .params
            .iter()
            .map(|(k, v)| (k.clone(), format!("{v:?}")))
            .collect();
        (e.code.as_str().to_string(), params)
    }

    /// The refusal's code, and whether its parameter `k` reads `v`.
    fn refused_with(r: Result<Broadcast, Refused>, k: &str, v: &str) -> (String, bool) {
        let (code, params) = code(r);
        let holds = params.iter().any(|(pk, pv)| pk == k && pv.contains(v));
        (code, holds)
    }

    fn to(posts: &[v1::MeshPost]) -> Vec<&str> {
        posts.iter().map(|p| p.to.as_str()).collect()
    }

    #[test]
    fn a_message_to_everyone_reaches_every_linked_machine_that_takes_it_marked_where_it_agreed() {
        let mut f = fixture();
        let mut p = post("  hello all \n", None);
        p.wake = true;
        let sent = send_at(&f, &p, "", Instant::now()).unwrap();
        assert!(!sent.replayed);
        assert_eq!(sent.answer.broadcast_id.len(), 32);
        assert!(sent
            .answer
            .broadcast_id
            .bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b)));
        // a1, a2, a3 on n1 and b1 on n2; not c1 (n3 takes neither word) nor d1 (n4 is not linked: it waits).
        assert_eq!(
            (sent.answer.delivered_to, sent.answer.waiting_nodes),
            (4, 1)
        );
        let one = posts(&mut f.n1);
        let two = posts(&mut f.n2);
        assert_eq!(to(&one), ["a1", "a2", "a3"]);
        assert_eq!(to(&two), ["b1"]);
        assert!(posts(&mut f.n3).is_empty(), "n3 agreed neither");
        let post_id = one[0].post_id.clone();
        assert!(agora_protocol::is_post_id(&post_id));
        for p in one.iter().chain(&two) {
            assert_eq!(p.body, "[#all] hello all");
            assert_eq!(p.origin, "hub");
            assert_eq!(p.from_agent, "");
            assert_eq!(p.from_person, "person:owner");
            assert_eq!(p.post_id, post_id, "one post, one id in every copy");
            assert!(p.reply_to.is_empty() && p.refs.is_empty());
        }
        let mark = v1::BroadcastMark {
            broadcast_id: sent.answer.broadcast_id.clone(),
            wake: true,
        };
        assert!(one.iter().all(|p| p.broadcast.as_ref() == Some(&mark)));
        assert!(
            two.iter().all(|p| p.broadcast.is_none()),
            "a Team chat only link gets a plain post"
        );
        assert_eq!(
            recorded(&f.hub),
            [v1::BroadcastRecord {
                broadcast_id: sent.answer.broadcast_id.clone(),
                person_id: "owner".into(),
                person_name: String::new(),
                scope: Some(v1::BroadcastScope::default()),
                body: "hello all".into(),
                wake: true,
                deadline_ms: NOW_MS + 60 * 60 * 1000,
                delivered_to: 4,
            }]
        );
    }

    #[test]
    fn the_scope_matches_projects_folded_machines_and_kinds_and_an_unknown_one_matches_nothing() {
        let cases: Vec<(Option<v1::BroadcastScope>, Vec<&str>, Vec<&str>)> = vec![
            // A project an older node named with its path's case is the same project (ADR-0115).
            (
                scope(&["github.com/Acme/App#a1b2"], &[], &[]),
                vec!["a1"],
                vec!["b1"],
            ),
            (scope(&[P, Q], &["n1"], &[]), vec!["a1", "a2"], vec![]),
            (scope(&[], &[], &["codex"]), vec!["a2"], vec!["b1"]),
            (scope(&[], &["n2"], &["claude-code"]), vec![], vec![]),
            // An empty project list takes agents in no project too; a named one never does.
            (
                scope(&[], &["n1"], &["claude-code"]),
                vec!["a1", "a3"],
                vec![],
            ),
            (scope(&[""], &[], &[]), vec![], vec![]),
            (
                scope(&["github.com/nobody/none#ffff"], &["nX"], &[]),
                vec![],
                vec![],
            ),
        ];
        for (i, (s, on_n1, on_n2)) in cases.into_iter().enumerate() {
            let mut f = fixture();
            let sent = send_at(&f, &post("hi", s.clone()), "", Instant::now()).unwrap();
            let one = posts(&mut f.n1);
            let two = posts(&mut f.n2);
            assert_eq!(
                (to(&one), to(&two)),
                (on_n1.clone(), on_n2.clone()),
                "case {i}: {s:?}"
            );
            assert_eq!(
                sent.answer.delivered_to as usize,
                on_n1.len() + on_n2.len(),
                "case {i}"
            );
            assert_eq!(
                recorded(&f.hub)[0].scope,
                s,
                "case {i}: the record keeps the scope as named"
            );
        }
    }

    #[test]
    fn a_bad_message_is_refused_before_anything_is_kept_or_sent() {
        let mut f = fixture();
        let long = "x".repeat(MAX_BODY + 1);
        let many = |n: usize| (0..n).map(|i| format!("v{i}")).collect::<Vec<_>>();
        let wide = |projects: usize, nodes: usize, kinds: usize| {
            Some(v1::BroadcastScope {
                project_ids: many(projects),
                node_ids: many(nodes),
                kinds: many(kinds),
            })
        };
        let invalid = ("protocol.invalid_message".to_string(), true);
        let now = Instant::now();
        assert_eq!(
            refused_with(send_at(&f, &post("  \n", None), "", now), "field", "body"),
            invalid
        );
        assert_eq!(
            refused_with(send_at(&f, &post("a\0b", None), "", now), "field", "body"),
            invalid
        );
        assert_eq!(
            code(send_at(&f, &post(&long, None), "", now)).0,
            "mesh.body_too_large"
        );
        assert!(send_at(&f, &post(&"x".repeat(MAX_BODY), wide(64, 32, 32)), "", now).is_ok());
        let _ = (posts(&mut f.n1), recorded(&f.hub));
        let later = now + MINUTE;
        for s in [wide(65, 0, 0), wide(0, 33, 0), wide(0, 0, 33)] {
            assert_eq!(
                refused_with(send_at(&f, &post("hi", s), "", later), "field", "scope"),
                invalid
            );
        }
        assert_eq!(
            refused_with(
                send_at(&f, &post("hi", None), &"k".repeat(MAX_KEY + 1), later),
                "field",
                "idempotency_key"
            ),
            invalid
        );
        assert_eq!(recorded(&f.hub).len(), 1, "only the first was kept");
        assert!(posts(&mut f.n1).is_empty() && posts(&mut f.n2).is_empty());
        // None of the refusals spent the minute's broadcast.
        assert!(send_at(&f, &post("hi", None), "", later).is_ok());
    }

    #[test]
    fn more_than_a_thousand_agents_is_refused_before_any_is_sent_and_spends_nothing() {
        let mut f = fixture();
        let agents: Vec<String> = (0..MAX_RECIPIENTS).map(|i| format!("m{i}")).collect();
        let list: Vec<(&str, &str, &str)> =
            agents.iter().map(|a| (a.as_str(), P, "codex")).collect();
        node(&f.hub, "n5", &list);
        // With n1's three, n2's b1, n3's c1 and n4's d1: over the cap, whether or not their machines are linked.
        let now = Instant::now();
        assert_eq!(
            refused_with(send_at(&f, &post("hi", None), "", now), "field", "scope"),
            ("protocol.invalid_message".to_string(), true)
        );
        assert!(recorded(&f.hub).is_empty());
        assert!(posts(&mut f.n1).is_empty());
        // Narrowed to fit: sent, and the refusal did not spend the minute.
        let sent = send_at(&f, &post("hi", scope(&[], &["n1"], &[])), "", now).unwrap();
        assert_eq!(sent.answer.delivered_to, 3);
    }

    #[test]
    fn a_retry_with_its_key_answers_the_first_and_sends_nothing_again() {
        let mut f = fixture();
        let now = Instant::now();
        let first = send_at(&f, &post("hi", None), "k1", now).unwrap();
        let _ = posts(&mut f.n1);
        let again = send_at(&f, &post("something else", None), "k1", now + HOUR).unwrap();
        assert!(again.replayed);
        assert_eq!(again.answer, first.answer);
        assert!(posts(&mut f.n1).is_empty());
        assert_eq!(recorded(&f.hub).len(), 1);
        // A Team chat post's key of the same text is another key: it never answers a broadcast, nor the other way round.
        let team = f
            .hub
            .team_chat_post(
                &owner(),
                None,
                &v1::TeamChatPost {
                    project_id: P.into(),
                    to_agent_id: String::new(),
                    body: "team".into(),
                },
                "k2",
                now,
                10,
            )
            .unwrap();
        assert!(!team.replayed);
        let fresh = send_at(&f, &post("hi", None), "k2", now + 2 * HOUR).unwrap();
        assert!(!fresh.replayed);
        assert_ne!(fresh.answer.broadcast_id, first.answer.broadcast_id);
    }

    #[test]
    fn a_person_writes_one_a_minute_and_six_an_hour() {
        let f = fixture();
        let t0 = Instant::now();
        let rate = ("rate.limited".to_string(), true);
        // How long the refusal says to wait (t-10721).
        let wait = |r: Result<Broadcast, Refused>| {
            r.expect_err("refused")
                .error
                .params
                .get("retry_after_s")
                .cloned()
        };
        let secs = |s: i64| Some(agora_protocol::ParamValue::Int(s));
        assert!(send_at(&f, &post("1", None), "", t0).is_ok());
        let first = send_at(&f, &post("2", None), "", t0 + Duration::from_secs(10));
        assert!(
            first.as_ref().is_err_and(|r| r.audit),
            "the first refusal of its span is a row"
        );
        assert_eq!(wait(first), secs(50), "a minute after the last");
        assert_eq!(
            wait(send_at(
                &f,
                &post("2", None),
                "",
                t0 + Duration::from_millis(59_500)
            )),
            secs(1),
            "rounded up, never early"
        );
        let refused = send_at(&f, &post("2", None), "", t0 + Duration::from_secs(59));
        assert!(
            refused.as_ref().is_err_and(|r| !r.audit),
            "only the first refusal of its span is a row"
        );
        assert_eq!(refused_with(refused, "limit", "6"), rate);
        let again = send_at(&f, &post("2", None), "", t0 + Duration::from_secs(59));
        assert!(
            again.as_ref().is_err_and(|r| !r.audit),
            "a later one is not either"
        );
        for i in 1..MAX_AN_HOUR {
            let at = t0 + MINUTE * i as u32;
            assert!(send_at(&f, &post("n", None), "", at).is_ok(), "{i}");
        }
        let seventh = t0 + MINUTE * MAX_AN_HOUR as u32;
        assert_eq!(
            refused_with(send_at(&f, &post("7", None), "", seventh), "limit", "6"),
            rate
        );
        assert_eq!(
            wait(send_at(&f, &post("7", None), "", seventh)),
            secs(60 * 60 - 6 * 60),
            "six in the hour: an hour after the oldest, though the minute rule allows one"
        );
        assert!(
            send_at(&f, &post("7", None), "", t0 + HOUR).is_ok(),
            "the first left the hour"
        );
    }

    #[test]
    fn the_rates_of_one_person_never_touch_another_s() {
        let rates = Rates::default();
        let t0 = Instant::now();
        assert_eq!(rates.admit("a", t0), Admit::Yes);
        assert_eq!(rates.admit("b", t0), Admit::Yes);
        assert_eq!(rates.admit("a", t0), Admit::First);
        // A broadcast the hub could not keep is given back (agent-249's N1); another person's stays.
        rates.give_back("a", t0);
        assert_eq!(rates.admit("a", t0), Admit::Yes);
        assert_eq!(rates.admit("b", t0), Admit::First);
    }

    #[test]
    fn the_deadline_is_an_hour_by_default_and_clamped_never_refused() {
        let now = NOW_MS;
        assert_eq!(deadline(0, now), now + DEFAULT_KEEP_MS);
        assert_eq!(
            deadline(1, now),
            now + MIN_KEEP_MS,
            "in the past: five minutes"
        );
        assert_eq!(deadline(now + 60_000, now), now + MIN_KEEP_MS);
        assert_eq!(
            deadline(now + 2 * DEFAULT_KEEP_MS, now),
            now + 2 * DEFAULT_KEEP_MS
        );
        assert_eq!(deadline(u64::MAX, now), now + MAX_KEEP_MS);
        assert_eq!(deadline(0, u64::MAX), u64::MAX, "no overflow");
        assert_eq!(deadline(5, u64::MAX - 1), u64::MAX);
    }

    /// What waits for its machines now, by broadcast id.
    fn waiting(hub: &Hub) -> Vec<(String, Vec<String>)> {
        hub.store()
            .settings_with_prefix_keyed(WAIT_PREFIX)
            .unwrap()
            .into_iter()
            .map(|(k, v)| {
                let w = read_waiting(&v).unwrap();
                assert_eq!(k, format!("{WAIT_PREFIX}{}", w.record.broadcast_id));
                (w.record.broadcast_id, w.nodes)
            })
            .collect()
    }

    fn link(
        hub: &Hub,
        id: &str,
        words: &[&str],
    ) -> (crate::router::Registration, UnboundedReceiver<ToNode>) {
        hub.router()
            .register_with_capabilities(id, words.iter().map(|w| w.to_string()).collect())
    }

    #[test]
    fn a_machine_that_was_offline_gets_it_once_when_it_links_again_before_the_deadline() {
        let mut f = fixture();
        let mut p = post("hello all", None);
        p.wake = true;
        let sent = send_at(&f, &p, "", Instant::now()).unwrap();
        let live = posts(&mut f.n1);
        let id = sent.answer.broadcast_id.clone();
        assert_eq!(waiting(&f.hub), [(id.clone(), vec!["n4".to_string()])]);
        // A machine that had it live is never handed it again.
        f.hub.give_waiting_broadcasts("n1", None, NOW_MS + 1);
        assert!(posts(&mut f.n1).is_empty());
        let (_l4, mut n4) = link(&f.hub, "n4", &[MESH_BROADCAST_V1, TEAM_CHAT_POST_V1]);
        f.hub
            .give_waiting_broadcasts("n4", None, NOW_MS + 30 * 60 * 1000);
        let late = posts(&mut n4);
        assert_eq!(to(&late), ["d1"]);
        let l = &late[0];
        assert_eq!(l.body, "[#all] hello all");
        assert_eq!(
            (l.origin.as_str(), l.from_person.as_str()),
            ("hub", "person:owner")
        );
        assert_eq!(
            l.post_id, live[0].post_id,
            "the same post as the live copies"
        );
        assert_eq!(
            l.broadcast,
            Some(v1::BroadcastMark {
                broadcast_id: id.clone(),
                wake: true
            })
        );
        assert!(
            waiting(&f.hub).is_empty(),
            "struck off before its copies went out"
        );
        // Once: the same link, or a second link of the machine, gets nothing more.
        f.hub
            .give_waiting_broadcasts("n4", None, NOW_MS + 30 * 60 * 1000);
        let (_again, mut n4b) = link(&f.hub, "n4", &[MESH_BROADCAST_V1]);
        f.hub
            .give_waiting_broadcasts("n4", None, NOW_MS + 30 * 60 * 1000);
        assert!(posts(&mut n4).is_empty() && posts(&mut n4b).is_empty());
        // The record keeps the count of the post: a late delivery writes nothing.
        assert_eq!(recorded(&f.hub).len(), 1);
        assert_eq!(recorded(&f.hub)[0].delivered_to, 4);
    }

    #[test]
    fn a_machine_that_comes_back_gets_the_broadcasts_that_waited_for_it_oldest_first() {
        let f = fixture();
        let t0 = Instant::now();
        let mut ids = Vec::new();
        for (i, text) in ["first", "second", "third"].iter().enumerate() {
            let sent = f
                .hub
                .broadcast_post(
                    &owner(),
                    &post(text, scope(&[], &["n4"], &[])),
                    "",
                    t0 + MINUTE * i as u32,
                    NOW_MS + 60_000 * i as u64,
                )
                .unwrap();
            assert_eq!(
                (sent.answer.delivered_to, sent.answer.waiting_nodes),
                (0, 1)
            );
            ids.push(sent.answer.broadcast_id);
        }
        let (_l4, mut n4) = link(&f.hub, "n4", &[MESH_BROADCAST_V1]);
        f.hub
            .give_waiting_broadcasts("n4", None, NOW_MS + 3 * 60_000);
        let late = posts(&mut n4);
        assert_eq!(
            late.iter().map(|p| p.body.as_str()).collect::<Vec<_>>(),
            ["[#all] first", "[#all] second", "[#all] third"],
            "in the order they were written, whatever their ids"
        );
        assert_eq!(
            late.iter()
                .map(|p| p.broadcast.as_ref().unwrap().broadcast_id.clone())
                .collect::<Vec<_>>(),
            ids
        );
        assert!(waiting(&f.hub).is_empty());
    }

    #[test]
    fn a_machine_that_comes_back_to_many_is_handed_fifteen_a_pass_and_never_by_a_link_that_is_not_its_latest(
    ) {
        let f = fixture();
        for i in 0..25u64 {
            let w = Waiting {
                at_ms: NOW_MS + i,
                record: v1::BroadcastRecord {
                    broadcast_id: format!("{i:032x}"),
                    person_id: "owner".into(),
                    scope: Some(v1::BroadcastScope::default()),
                    body: format!("m{i}"),
                    deadline_ms: NOW_MS + 60 * 60 * 1000,
                    ..Default::default()
                },
                post_id: format!("p{i}"),
                nodes: vec!["n4".into(), "n5".into()],
            };
            f.hub
                .store()
                .set_setting(
                    &format!("{WAIT_PREFIX}{}", w.record.broadcast_id),
                    &write_waiting(&w),
                )
                .unwrap();
        }
        let (_l4, mut n4) = link(&f.hub, "n4", &[MESH_BROADCAST_V1]);
        // A pass for a link that is not the machine's latest hands nothing and strikes nothing off.
        assert!(!f.hub.give_waiting_broadcasts("n4", Some(7), NOW_MS + 1));
        assert!(posts(&mut n4).is_empty());
        assert!(
            f.hub.give_waiting_broadcasts("n4", None, NOW_MS + 1),
            "more wait"
        );
        let first = posts(&mut n4);
        assert_eq!(first.len(), PER_PASS);
        assert_eq!(first[0].body, "[#all] m0");
        assert_eq!(first[PER_PASS - 1].body, "[#all] m14");
        assert!(
            !f.hub.give_waiting_broadcasts("n4", None, NOW_MS + 61_000),
            "none after this pass"
        );
        let second = posts(&mut n4);
        assert_eq!(
            second.iter().map(|p| p.body.as_str()).collect::<Vec<_>>(),
            (15..25).map(|i| format!("[#all] m{i}")).collect::<Vec<_>>()
        );
        // n5 still waits for all of them.
        let left = waiting(&f.hub);
        assert_eq!(left.len(), 25);
        assert!(left.iter().all(|(_, nodes)| nodes == &["n5".to_string()]));
    }

    #[test]
    fn a_machine_that_comes_back_after_the_deadline_gets_nothing() {
        let f = fixture();
        let mut p = post("hello", None);
        p.deadline_ms = NOW_MS + 10 * 60 * 1000;
        send_at(&f, &p, "", Instant::now()).unwrap();
        let (_l4, mut n4) = link(&f.hub, "n4", &[MESH_BROADCAST_V1]);
        f.hub
            .give_waiting_broadcasts("n4", None, NOW_MS + 10 * 60 * 1000);
        assert!(posts(&mut n4).is_empty());
        assert!(
            waiting(&f.hub).is_empty(),
            "a broadcast past its deadline is dropped"
        );
    }

    #[test]
    fn a_machine_that_comes_back_agreeing_neither_word_is_struck_off_and_gets_nothing() {
        let f = fixture();
        send_at(&f, &post("hello", None), "", Instant::now()).unwrap();
        let (l4, mut n4) = link(&f.hub, "n4", &[]);
        f.hub.give_waiting_broadcasts("n4", None, NOW_MS + 1);
        assert!(posts(&mut n4).is_empty());
        assert!(waiting(&f.hub).is_empty());
        drop(l4);
        let (_l4, mut n4) = link(&f.hub, "n4", &[MESH_BROADCAST_V1]);
        f.hub.give_waiting_broadcasts("n4", None, NOW_MS + 1);
        assert!(posts(&mut n4).is_empty(), "never later either");
    }

    #[test]
    fn the_machine_that_comes_back_hands_it_to_its_agents_the_scope_matches_then() {
        let f = fixture();
        let sent = send_at(
            &f,
            &post("hello", scope(&[], &[], &["claude-code"])),
            "",
            Instant::now(),
        )
        .unwrap();
        // n1's a1 and a3 now (n3's c1 is skipped: n3 agreed neither word), and n4 waits for d1.
        assert_eq!(
            (sent.answer.delivered_to, sent.answer.waiting_nodes),
            (2, 1)
        );
        // While it waits the hub learns of two more agents of n4: one in scope, one not.
        node_from(
            &f.hub,
            "n4",
            2,
            &[("d2", Q, "codex"), ("d3", "", "claude-code")],
        );
        let (_l4, mut n4) = link(&f.hub, "n4", &[TEAM_CHAT_POST_V1]);
        f.hub.give_waiting_broadcasts("n4", None, NOW_MS + 1);
        let late = posts(&mut n4);
        assert_eq!(to(&late), ["d1", "d3"]);
        assert!(
            late.iter().all(|p| p.broadcast.is_none()),
            "a Team chat only link gets a plain post"
        );
    }

    #[test]
    fn a_restarted_hub_still_hands_it_to_a_machine_that_waits_and_never_to_one_that_had_it() {
        let dir = std::env::temp_dir().join(format!("agora-broadcast-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let db = dir.join("hub.db");
        {
            let hub = Hub::open(SqliteStore::open(&db).unwrap()).unwrap();
            node(&hub, "n1", &[("a1", P, "claude-code")]);
            node(&hub, "n4", &[("d1", P, "claude-code")]);
            let (_l1, mut n1) = link(&hub, "n1", &[MESH_BROADCAST_V1]);
            let sent = hub
                .broadcast_post(&owner(), &post("hello", None), "", Instant::now(), NOW_MS)
                .unwrap();
            assert_eq!(
                (sent.answer.delivered_to, sent.answer.waiting_nodes),
                (1, 1)
            );
            assert_eq!(to(&posts(&mut n1)), ["a1"]);
        }
        let hub = Hub::open(SqliteStore::open(&db).unwrap()).unwrap();
        let (_l1, mut n1) = link(&hub, "n1", &[MESH_BROADCAST_V1]);
        let (_l4, mut n4) = link(&hub, "n4", &[MESH_BROADCAST_V1]);
        hub.give_waiting_broadcasts("n1", None, NOW_MS + 1);
        hub.give_waiting_broadcasts("n4", None, NOW_MS + 1);
        assert!(posts(&mut n1).is_empty(), "had it live before the restart");
        assert_eq!(to(&posts(&mut n4)), ["d1"]);
        drop(hub);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn at_most_thirty_two_wait_and_one_more_is_refused_without_spending_a_slot() {
        let f = fixture();
        let entry = |id: &str, deadline_ms: u64| Waiting {
            at_ms: NOW_MS,
            record: v1::BroadcastRecord {
                broadcast_id: id.into(),
                deadline_ms,
                ..Default::default()
            },
            post_id: "p".into(),
            nodes: vec!["n9".into()],
        };
        for i in 0..MAX_WAITING {
            let w = entry(&format!("{i:032x}"), NOW_MS + 60_000);
            f.hub
                .store()
                .set_setting(
                    &format!("{WAIT_PREFIX}{}", w.record.broadcast_id),
                    &write_waiting(&w),
                )
                .unwrap();
        }
        // One past its deadline does not count, and goes.
        let old = entry("old", NOW_MS);
        f.hub
            .store()
            .set_setting(&format!("{WAIT_PREFIX}old"), &write_waiting(&old))
            .unwrap();
        let now = Instant::now();
        assert_eq!(
            refused_with(send_at(&f, &post("hello", None), "", now), "limit", "32"),
            ("rate.limited".to_string(), true)
        );
        assert_eq!(waiting(&f.hub).len(), MAX_WAITING);
        assert!(recorded(&f.hub).is_empty());
        // A broadcast that waits for no machine is not held by the cap, and the refusal spent none of the person's slots.
        let sent = send_at(&f, &post("hello", scope(&[], &["n1"], &[])), "", now).unwrap();
        assert_eq!(
            (sent.answer.delivered_to, sent.answer.waiting_nodes),
            (3, 0)
        );
    }

    #[test]
    fn a_damaged_waiting_entry_is_never_read_as_one() {
        let w = Waiting {
            at_ms: 7,
            record: v1::BroadcastRecord {
                broadcast_id: "b".into(),
                body: "hi".into(),
                ..Default::default()
            },
            post_id: "p".into(),
            nodes: vec!["n1".into(), "n2".into()],
        };
        let bytes = write_waiting(&w);
        assert_eq!(read_waiting(&bytes), Some(w));
        for cut in [1, 5, 12, 13, bytes.len() - 1] {
            assert_eq!(read_waiting(&bytes[..cut]), None, "cut at {cut}");
        }
        let mut bad = bytes.clone();
        bad[3] = 0xff;
        assert_eq!(read_waiting(&bad), None);
        // A time that is not 8 bytes.
        let mut short = Vec::new();
        put_part(&mut short, &[1, 2, 3]);
        assert_eq!(read_waiting(&short), None);
    }
}
