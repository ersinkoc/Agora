//! ADR-0192 slice 2 (t-10593): the owner's message to every agent. The hub checks the text, the scope and the person's rate, records
//! `Event.broadcast_posted` (a `BroadcastRecord`) with the request's idempotency key in one transaction, then hands one `MeshPost` to
//! each running agent the scope matches on a machine that is linked now: marked `MeshPost.broadcast` where the machine agreed
//! `mesh.broadcast.v1`, as a person's plain channel post where it agreed only `team_chat.post.v1`, and nothing where it agreed neither.
//! Machines that are offline get nothing yet: the waiting list is slice 3 (t-10594), so `waiting_nodes` is 0.

use std::collections::{HashMap, VecDeque};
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
        let recipients: Vec<Recipient> = matched
            .into_iter()
            .filter(|(_, a)| router.is_connected(&a.node_id))
            .filter_map(|(k, a)| {
                let marked =
                    router.has_capability(&a.node_id, agora_protocol::handshake::MESH_BROADCAST_V1);
                let plain =
                    router.has_capability(&a.node_id, agora_protocol::handshake::TEAM_CHAT_POST_V1);
                if !marked && !plain {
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
        if broadcast_id.is_empty() {
            return Err(internal("broadcast-id"));
        }
        match self.broadcast_writes.admit(&who.user, now) {
            crate::dispatch::Admit::Yes => {}
            admit => {
                return Err(Refused {
                    error: Error::new(ErrorCode::RateLimited).with("limit", MAX_AN_HOUR as i64),
                    audit: admit == crate::dispatch::Admit::First,
                })
            }
        }
        let answer = v1::BroadcastPosted {
            broadcast_id: broadcast_id.clone(),
            delivered_to: recipients.len() as u32,
            waiting_nodes: 0,
        };
        let event = Body::BroadcastPosted(v1::BroadcastRecord {
            broadcast_id: broadcast_id.clone(),
            person_id: who.user.clone(),
            person_name: name.clone(),
            scope: Some(scope),
            body: body.to_string(),
            wake: post.wake,
            deadline_ms: deadline(post.deadline_ms, now_ms),
            delivered_to: answer.delivered_to,
        });
        let record = key_record(now_ms, &answer);
        let settings: Vec<(&str, &[u8])> = key_at
            .as_deref()
            .map(|at| (at, record.as_slice()))
            .into_iter()
            .collect();
        let stored = self
            .write_unrecorded(&mut g)
            .and_then(|()| self.store_hub_events(&mut g, vec![event], &settings, None, now_ms));
        drop(g);
        if stored.is_err() {
            self.broadcast_writes.give_back(&who.user, now);
            return Err(internal("broadcast-store"));
        }
        let text = agora_mesh::mcp::channel_text(CHANNEL, body);
        // One broadcast is one post however many agents it reaches (ADR-0147 Amendment B).
        let post_id = crate::board::new_post_id();
        // Best effort, as a Team chat post: a link that ended since does not get its copy, and `delivered_to` stays the count at the
        // moment the hub decided.
        for r in recipients {
            let copy = v1::CommandRequest {
                command: Some(v1::command_request::Command::MeshPost(v1::MeshPost {
                    to: r.local,
                    body: text.clone(),
                    origin: RESERVED_HUB_ID.to_string(),
                    from_person: from_person.clone(),
                    from_person_name: name.clone(),
                    post_id: post_id.clone(),
                    broadcast: r.marked.then(|| v1::BroadcastMark {
                        broadcast_id: broadcast_id.clone(),
                        wake: post.wake,
                    }),
                    ..Default::default()
                })),
                ..Default::default()
            };
            let _ = router.send(&r.node, copy);
        }
        if key_at.is_some() {
            self.forget_old_broadcast_keys(now_ms);
        }
        Ok(Broadcast {
            answer,
            replayed: false,
        })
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
                seq: seq as u64 + 1,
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
        // a1, a2, a3 on n1 and b1 on n2; not c1 (n3 takes neither word) nor d1 (n4 is not linked).
        assert_eq!(
            (sent.answer.delivered_to, sent.answer.waiting_nodes),
            (4, 0)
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
        assert!(send_at(&f, &post("1", None), "", t0).is_ok());
        let refused = send_at(&f, &post("2", None), "", t0 + Duration::from_secs(59));
        assert!(
            refused.as_ref().is_err_and(|r| r.audit),
            "the first refusal of its span is a row"
        );
        assert_eq!(refused_with(refused, "limit", "6"), rate);
        let again = send_at(&f, &post("2", None), "", t0 + Duration::from_secs(59));
        assert!(
            again.as_ref().is_err_and(|r| !r.audit),
            "a second one is not"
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
}
