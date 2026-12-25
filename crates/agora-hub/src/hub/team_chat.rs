//! t-3741 (hub step): a person's Team chat message. The hub checks who may write to whom, records `PersonMessagePosted` with its
//! `p-<n>` id and the request's idempotency key in one transaction, then hands the text to each reachable recipient's node as a
//! `MeshPost` with `from_person` (docs/reviews/2026-12-07-team-chat-composer-schema-supplement.md, docs/specs/protocol.md).

use agora_protocol::{Error, ErrorCode};
use sha2::{Digest, Sha256};

use super::*;

/// The most bytes of a post's body, after trimming.
pub(crate) const MAX_BODY: usize = 4096;
/// The most posts one person may write in [`RATE_WINDOW`], over all their windows and sessions.
pub(crate) const MAX_POSTS: usize = 20;
pub(crate) const RATE_WINDOW: std::time::Duration = std::time::Duration::from_secs(60);
/// The longest idempotency key the hub keeps.
const MAX_KEY: usize = 128;
/// How long a post's idempotency key answers a retry.
const KEY_KEPT_MS: u64 = 24 * 60 * 60 * 1000;
/// The kept keys are looked over at most this often (agora-ac's n2): a read of every person's keys on each post would grow with the
/// team.
const PRUNE_EVERY_MS: u64 = 60 * 1000;
/// The channel name in front of a post to everyone, as an agent's channel copies carry theirs: Team chat's, never text from a node.
pub(crate) const CHANNEL: &str = "#team";
const COUNTER: &str = "team_chat.next";
const KEY_PREFIX: &str = "team_chat.key.";

/// What a post came to.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Posted {
    pub answer: v1::TeamChatPosted,
    /// The key named an earlier post: its answer, and nothing was sent again.
    pub replayed: bool,
}

/// A refused post, and whether it is worth an audit row (a refusal over the rate limit after the first in its span is not).
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Refused {
    pub error: Error,
    pub audit: bool,
}

impl From<Error> for Refused {
    fn from(error: Error) -> Self {
        Self { error, audit: true }
    }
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

/// The sender as nodes take it: `person:<id>` when the hub's id passes the node's check (ids the hub mints are letters, digits and
/// '-'), else `person:_<hash>`, which no minted id can take (none holds '_'), so a long id never stops a person's posts.
pub(crate) fn person_address(user: &str) -> String {
    let plain = format!("person:{user}");
    if !user.contains('_') && agora_mesh::broker::person_sender(&plain, "").is_some() {
        return plain;
    }
    let hash = Sha256::digest(user.as_bytes());
    let hex: String = hash.iter().take(16).map(|b| format!("{b:02x}")).collect();
    format!("person:_{hex}")
}

/// The display name as nodes take it: every character the node refuses left out (control, zero-width, bidi and byte-order
/// characters, '/'), then cut on a character boundary to the node's 64 bytes.
pub(crate) fn person_name(name: &str) -> String {
    let mut out = String::new();
    let mut buf = [0u8; 4];
    for c in name.chars() {
        if agora_mesh::broker::person_sender("person:x", c.encode_utf8(&mut buf)).is_none() {
            continue;
        }
        if out.len() + c.len_utf8() > agora_mesh::broker::MAX_PERSON_NAME {
            break;
        }
        out.push(c);
    }
    out
}

/// Where a post's idempotency key is kept: by person, never by session, the key hashed so any text a window sent is a safe key.
fn key_setting(user: &str, key: &str) -> String {
    let mut h = Sha256::new();
    h.update(user.as_bytes());
    h.update([0]);
    h.update(key.as_bytes());
    let hex: String = h.finalize().iter().map(|b| format!("{b:02x}")).collect();
    format!("{KEY_PREFIX}{hex}")
}

fn key_record(at_ms: u64, answer: &v1::TeamChatPosted) -> Vec<u8> {
    let mut out = at_ms.to_be_bytes().to_vec();
    out.extend(answer.encode_to_vec());
    out
}

fn read_key_record(bytes: &[u8]) -> Option<(u64, v1::TeamChatPosted)> {
    let (at, rest) = bytes.split_first_chunk::<8>()?;
    Some((
        u64::from_be_bytes(*at),
        v1::TeamChatPosted::decode(rest).ok()?,
    ))
}

/// One recipient the post is handed to: its machine and its id there.
struct Recipient {
    node: String,
    local: String,
}

impl Hub {
    /// The person's display name, for showing only: empty when the hub names nobody (the owner of a hub outside team mode).
    pub(crate) fn person_display_name(&self, user: &str) -> String {
        crate::users::Users::new(self.store())
            .list()
            .ok()
            .and_then(|people| people.into_iter().find(|p| p.id == user))
            .map(|p| person_name(&p.name))
            .unwrap_or_default()
    }

    /// t-3741: `who`'s post in a project's Team chat (`scope` for a person limited to projects, `None` for the owner's full window). A
    /// retry with the same `key` answers the first outcome and sends nothing again.
    pub(crate) fn team_chat_post(
        &self,
        who: &crate::users::Access,
        scope: Option<&crate::scope::Scope>,
        post: &v1::TeamChatPost,
        key: &str,
        now: std::time::Instant,
        now_ms: u64,
    ) -> Result<Posted, Refused> {
        let project = agora_core::fold_project_id(&post.project_id).into_owned();
        if project.is_empty() {
            return Err(invalid("project_id"));
        }
        let body = post.body.trim();
        if body.is_empty() || body.contains('\0') {
            return Err(invalid("body"));
        }
        if body.len() > MAX_BODY {
            return Err(Error::new(ErrorCode::MeshBodyTooLarge)
                .with("limit", MAX_BODY as i64)
                .into());
        }
        if key.len() > MAX_KEY {
            return Err(invalid("idempotency_key"));
        }
        let from_person = person_address(&who.user);
        let name = self.person_display_name(&who.user);
        if agora_mesh::broker::person_sender(&from_person, &name).is_none() {
            return Err(internal("team-chat-person"));
        }
        let key_at = (!key.is_empty()).then(|| key_setting(&who.user, key));
        let mut g = self.lock();
        if let Some(at) = &key_at {
            match self.store.setting(at) {
                Ok(Some(bytes)) => {
                    if let Some((_, answer)) = read_key_record(&bytes) {
                        return Ok(Posted {
                            answer,
                            replayed: true,
                        });
                    }
                }
                Ok(None) => {}
                Err(_) => return Err(internal("team-chat-key")),
            }
        }
        match self.team_chat_writes.admit(&who.user, now) {
            crate::dispatch::Admit::Yes => {}
            admit => {
                return Err(Refused {
                    error: Error::new(ErrorCode::RateLimited).with("limit", MAX_POSTS as i64),
                    audit: admit == crate::dispatch::Admit::First,
                })
            }
        }
        // Every running agent of the project the person may give a task to; for one agent, the same set decides, so an agent that is
        // not there, not running, of another project or not theirs is the same answer.
        let may = |key: &str| scope.is_none_or(|s| s.may_write_to(key, &project));
        let candidates: Vec<(&String, &crate::projection::AgentView)> = g
            .view
            .agents
            .iter()
            .filter(|(k, a)| {
                a.running
                    && !a.forgotten
                    && agora_core::fold_project_id(&a.project_id) == project
                    && may(k)
            })
            .collect();
        let router = self.router();
        let agreed =
            |node: &str| router.has_capability(node, agora_protocol::handshake::TEAM_CHAT_POST_V1);
        let to_recipient = |(k, a): (&String, &crate::projection::AgentView)| {
            k.strip_prefix(&format!("{}/", a.node_id))
                .map(|local| Recipient {
                    node: a.node_id.clone(),
                    local: local.to_string(),
                })
        };
        let recipients: Vec<Recipient> = if post.to_agent_id.is_empty() {
            candidates
                .into_iter()
                .filter(|(_, a)| router.is_connected(&a.node_id) && agreed(&a.node_id))
                .filter_map(to_recipient)
                .collect()
        } else {
            let Some(one) = candidates
                .into_iter()
                .find(|(k, _)| **k == post.to_agent_id)
            else {
                return Err(Error::new(ErrorCode::MeshRecipientUnknown)
                    .with("to", post.to_agent_id.as_str())
                    .into());
            };
            let node = one.1.node_id.clone();
            if !router.is_connected(&node) {
                return Err(Error::new(ErrorCode::NodeOffline)
                    .with("node_id", node.as_str())
                    .into());
            }
            if !agreed(&node) {
                return Err(Error::new(ErrorCode::ProtocolCapabilityMissing)
                    .with("capability", agora_protocol::handshake::TEAM_CHAT_POST_V1)
                    .into());
            }
            to_recipient(one).into_iter().collect()
        };
        let next = match self.store.setting(COUNTER) {
            Ok(None) => 1,
            Ok(Some(bytes)) => match bytes.as_slice().try_into() {
                Ok(n) => u64::from_be_bytes(n) + 1,
                Err(_) => return Err(internal("team-chat-counter")),
            },
            Err(_) => return Err(internal("team-chat-counter")),
        };
        let answer = v1::TeamChatPosted {
            message_id: format!("p-{next}"),
            delivered_to: recipients.len() as u32,
        };
        let event = Body::PersonMessagePosted(v1::PersonMessagePosted {
            message_id: answer.message_id.clone(),
            project_id: project.clone(),
            person_id: who.user.clone(),
            person_name: name.clone(),
            to_agent_id: post.to_agent_id.clone(),
            body: body.to_string(),
            delivered_to: answer.delivered_to,
        });
        let counter = next.to_be_bytes();
        let record = key_record(now_ms, &answer);
        let mut settings: Vec<(&str, &[u8])> = vec![(COUNTER, &counter)];
        if let Some(at) = &key_at {
            settings.push((at.as_str(), &record));
        }
        let stored = self
            .write_unrecorded(&mut g)
            .and_then(|()| self.store_hub_events(&mut g, vec![event], &settings, None, now_ms));
        drop(g);
        if stored.is_err() {
            return Err(internal("team-chat-store"));
        }
        let text = if post.to_agent_id.is_empty() {
            agora_mesh::mcp::channel_text(CHANNEL, body)
        } else {
            body.to_string()
        };
        // ADR-0147 Amendment B: a post to everyone is one post, however many agents it reaches; a direct one has no id.
        let post_id = if post.to_agent_id.is_empty() {
            crate::board::new_post_id()
        } else {
            String::new()
        };
        // Best effort, like an agent's channel post: a link that ended since does not get its copy, and `delivered_to` stays the count
        // at the moment the hub decided.
        for r in recipients {
            let post = v1::CommandRequest {
                command: Some(v1::command_request::Command::MeshPost(v1::MeshPost {
                    to: r.local,
                    body: text.clone(),
                    origin: RESERVED_HUB_ID.to_string(),
                    from_person: from_person.clone(),
                    from_person_name: name.clone(),
                    post_id: post_id.clone(),
                    ..Default::default()
                })),
                ..Default::default()
            };
            let _ = router.send(&r.node, post);
        }
        if key_at.is_some() {
            self.forget_old_team_chat_keys(now_ms);
        }
        Ok(Posted {
            answer,
            replayed: false,
        })
    }

    /// Drops the idempotency keys kept longer than a day, at most once a minute; best effort (one left behind answers a retry a little
    /// longer).
    fn forget_old_team_chat_keys(&self, now_ms: u64) {
        use std::sync::atomic::Ordering;
        let last = self.team_chat_pruned_ms.load(Ordering::Relaxed);
        if (last != 0 && now_ms.saturating_sub(last) < PRUNE_EVERY_MS)
            || self
                .team_chat_pruned_ms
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
    use crate::router::ToNode;
    use crate::users::{Access, Role};
    use agora_protocol::handshake::{Support, TEAM_CHAT_POST_V1};
    use agora_protocol::v1::{AgentStarted, Hello, Resume};
    use tokio::sync::mpsc::UnboundedReceiver;

    const P: &str = "github.com/acme/app#a1b2";

    /// `node` reports its running agents, each with its project.
    fn node(hub: &Hub, id: &str, agents: &[(&str, &str)]) {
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
        for (seq, (agent, project)) in agents.iter().enumerate() {
            let ev = Event {
                producer_id: id.into(),
                seq: seq as u64 + 1,
                at_ms: 1,
                body: Some(Body::AgentStarted(AgentStarted {
                    node_id: id.into(),
                    agent_id: (*agent).into(),
                    kind: "claude-code".into(),
                    project_id: (*project).into(),
                    ..Default::default()
                })),
            };
            hub.ingest(&mut session, &ev.encode_to_vec()).unwrap();
        }
    }

    /// n1 (linked, agreed) runs a1 and a2 of P and x of another project; n2 (linked, not agreed) runs b1 of P; n3 (not linked)
    /// runs c1 of P.
    struct Fixture {
        hub: Hub,
        n1: UnboundedReceiver<ToNode>,
        n2: UnboundedReceiver<ToNode>,
        _links: Vec<crate::router::Registration>,
    }

    fn fixture_on(store: SqliteStore) -> Fixture {
        let hub = Hub::open(store).unwrap();
        node(&hub, "n1", &[("a1", P), ("a2", P), ("x", "other")]);
        node(&hub, "n2", &[("b1", P)]);
        node(&hub, "n3", &[("c1", P)]);
        let (l1, n1) = hub
            .router()
            .register_with_capabilities("n1", vec![TEAM_CHAT_POST_V1.into()]);
        let (l2, n2) = hub.router().register_with_capabilities("n2", vec![]);
        Fixture {
            hub,
            n1,
            n2,
            _links: vec![l1, l2],
        }
    }

    fn fixture() -> Fixture {
        fixture_on(SqliteStore::open_in_memory().unwrap())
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

    fn post(to: &str, body: &str) -> v1::TeamChatPost {
        v1::TeamChatPost {
            project_id: P.into(),
            to_agent_id: to.into(),
            body: body.into(),
        }
    }

    fn send(
        f: &Fixture,
        who: &Access,
        scope: Option<&crate::scope::Scope>,
        p: &v1::TeamChatPost,
        key: &str,
    ) -> Result<Posted, Refused> {
        f.hub
            .team_chat_post(who, scope, p, key, std::time::Instant::now(), 10)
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

    /// The hub's recorded person messages, oldest first.
    fn recorded(hub: &Hub) -> Vec<v1::PersonMessagePosted> {
        hub.store()
            .events_after(0, 10_000)
            .unwrap()
            .into_iter()
            .filter_map(|e| match Event::decode(e.payload.as_slice()).ok()?.body {
                Some(Body::PersonMessagePosted(m)) => Some(m),
                _ => None,
            })
            .collect()
    }

    fn code(r: Result<Posted, Refused>) -> (String, Vec<(String, String)>) {
        let e = r.expect_err("refused").error;
        let params = e
            .params
            .iter()
            .map(|(k, v)| (k.clone(), format!("{v:?}")))
            .collect();
        (e.code.as_str().to_string(), params)
    }

    #[test]
    fn a_post_to_everyone_reaches_the_agreed_machines_running_agents_of_the_project_only() {
        let mut f = fixture();
        let posted = send(&f, &owner(), None, &post("", "  hello team \n"), "").unwrap();
        assert_eq!(
            posted,
            Posted {
                answer: v1::TeamChatPosted {
                    message_id: "p-1".into(),
                    delivered_to: 2,
                },
                replayed: false,
            }
        );
        let got = posts(&mut f.n1);
        let to: Vec<&str> = got.iter().map(|p| p.to.as_str()).collect();
        assert_eq!(to, ["a1", "a2"], "not x, of another project");
        for p in &got {
            assert_eq!(p.body, "[#team] hello team");
            assert_eq!(p.origin, "hub");
            assert_eq!(p.from_agent, "");
            assert_eq!(p.from_person, "person:owner");
            assert_eq!(p.from_person_name, "");
            assert!(p.reply_to.is_empty() && p.refs.is_empty());
            assert!(
                agora_mesh::broker::person_sender(&p.from_person, &p.from_person_name).is_some()
            );
        }
        // ADR-0147 Amendment B (t-3966): one post, one id in every copy.
        assert!(agora_protocol::is_post_id(&got[0].post_id));
        assert!(got.iter().all(|p| p.post_id == got[0].post_id));
        let kept_id = got[0].post_id.clone();
        assert!(posts(&mut f.n2).is_empty(), "n2 did not agree");
        let kept = recorded(&f.hub);
        assert_eq!(
            kept,
            [v1::PersonMessagePosted {
                message_id: "p-1".into(),
                project_id: P.into(),
                person_id: "owner".into(),
                person_name: String::new(),
                to_agent_id: String::new(),
                body: "hello team".into(),
                delivered_to: 2,
            }]
        );
        // The next is p-2.
        let next = send(&f, &owner(), None, &post("n1/a1", "just you"), "").unwrap();
        assert_eq!(next.answer.message_id, "p-2");
        assert_eq!(next.answer.delivered_to, 1);
        let got = posts(&mut f.n1);
        assert_eq!(got.len(), 1);
        assert_eq!(
            (got[0].to.as_str(), got[0].body.as_str()),
            ("a1", "just you")
        );
        assert_eq!(got[0].post_id, "", "a direct post has no post id");
        // Another post to everyone has another id.
        send(&f, &owner(), None, &post("", "again"), "").unwrap();
        let again = posts(&mut f.n1);
        assert!(agora_protocol::is_post_id(&again[0].post_id));
        assert_ne!(again[0].post_id, kept_id);
    }

    #[test]
    fn a_refused_post_records_and_sends_nothing() {
        let mut f = fixture();
        let big = "x".repeat(MAX_BODY + 1);
        let long_key = "k".repeat(MAX_KEY + 1);
        let cases: Vec<(v1::TeamChatPost, &str, &str, (&str, &str))> = vec![
            (
                v1::TeamChatPost {
                    project_id: String::new(),
                    ..post("", "hi")
                },
                "",
                "protocol.invalid_message",
                ("field", "project_id"),
            ),
            (
                post("", " \n\t"),
                "",
                "protocol.invalid_message",
                ("field", "body"),
            ),
            (
                post("", "a\0b"),
                "",
                "protocol.invalid_message",
                ("field", "body"),
            ),
            (post("", &big), "", "mesh.body_too_large", ("limit", "4096")),
            (
                post("", "hi"),
                &long_key,
                "protocol.invalid_message",
                ("field", "idempotency_key"),
            ),
            // Not there, of another project, or a key the window spelled otherwise: one answer.
            (
                post("n1/nobody", "hi"),
                "",
                "mesh.recipient_unknown",
                ("to", "n1/nobody"),
            ),
            (
                post("n1/x", "hi"),
                "",
                "mesh.recipient_unknown",
                ("to", "n1/x"),
            ),
            (post("a1", "hi"), "", "mesh.recipient_unknown", ("to", "a1")),
            (post("n3/c1", "hi"), "", "node.offline", ("node_id", "n3")),
            (
                post("n2/b1", "hi"),
                "",
                "protocol.capability_missing",
                ("capability", TEAM_CHAT_POST_V1),
            ),
        ];
        for (p, key, want, (k, v)) in cases {
            let (got, params) = code(send(&f, &owner(), None, &p, key));
            assert_eq!(got, want, "{p:?}");
            let shown = params
                .iter()
                .find(|(pk, _)| pk == k)
                .map(|(_, pv)| pv.clone())
                .unwrap_or_default();
            assert!(shown.contains(v), "{p:?}: {params:?}");
        }
        assert!(recorded(&f.hub).is_empty());
        assert!(posts(&mut f.n1).is_empty() && posts(&mut f.n2).is_empty());
        assert_eq!(f.hub.store().setting(COUNTER).unwrap(), None);
        // Exactly 4096 bytes after trimming is fine.
        let edge = format!(" {} ", "y".repeat(MAX_BODY));
        assert!(send(&f, &owner(), None, &post("n1/a1", &edge), "").is_ok());
    }

    #[test]
    fn a_retry_with_its_key_answers_the_first_outcome_and_sends_nothing_also_after_a_restart() {
        let dir = std::env::temp_dir().join(format!("agora-team-chat-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let db = dir.join("hub.db");
        let first = {
            let mut f = fixture_on(SqliteStore::open(&db).unwrap());
            let first = send(&f, &owner(), None, &post("", "once"), "key-1").unwrap();
            assert_eq!(posts(&mut f.n1).len(), 2);
            // Another body under the same key: the key decides.
            let again = send(&f, &owner(), None, &post("n1/a1", "twice"), "key-1").unwrap();
            assert_eq!(again.answer, first.answer);
            assert!(again.replayed);
            assert!(posts(&mut f.n1).is_empty());
            // Another person's same key is theirs.
            let other = Access {
                user: "eda".into(),
                ..owner()
            };
            assert_eq!(
                send(&f, &other, None, &post("", "mine"), "key-1")
                    .unwrap()
                    .answer
                    .message_id,
                "p-2"
            );
            first
        };
        let mut f = fixture_on(SqliteStore::open(&db).unwrap());
        let again = send(&f, &owner(), None, &post("", "once"), "key-1").unwrap();
        assert_eq!((again.answer, again.replayed), (first.answer, true));
        assert!(posts(&mut f.n1).is_empty());
        assert_eq!(recorded(&f.hub).len(), 2);
        // The counter goes on from the store.
        assert_eq!(
            send(&f, &owner(), None, &post("", "new"), "")
                .unwrap()
                .answer
                .message_id,
            "p-3"
        );
        drop(f);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_key_is_forgotten_after_a_day() {
        let f = fixture();
        let at = |ms: u64, key: &str, body: &str| {
            f.hub.team_chat_post(
                &owner(),
                None,
                &post("n1/a1", body),
                key,
                std::time::Instant::now(),
                ms,
            )
        };
        let first = at(10, "k", "a").unwrap();
        // Another post a day later drops it; the same key then posts anew.
        at(10 + KEY_KEPT_MS, "other", "b").unwrap();
        let again = at(20 + KEY_KEPT_MS, "k", "c").unwrap();
        assert!(!again.replayed);
        assert_ne!(again.answer.message_id, first.answer.message_id);
    }

    /// agora-ac's n2: the keys are looked over at most once a minute, so an old key may answer a little longer, never less.
    #[test]
    fn the_kept_keys_are_looked_over_at_most_once_a_minute() {
        let f = fixture();
        let at = |ms: u64, key: &str| {
            f.hub.team_chat_post(
                &owner(),
                None,
                &post("n1/a1", "x"),
                key,
                std::time::Instant::now(),
                ms,
            )
        };
        let first = at(10, "k").unwrap();
        // Looked over 30 s before `k` is a day old: kept.
        at(10 + KEY_KEPT_MS - 30_000, "a").unwrap();
        // `k` is old now, but the last look was 30 s ago: it still answers.
        at(10 + KEY_KEPT_MS + 1, "b").unwrap();
        let retry = at(10 + KEY_KEPT_MS + 2, "k").unwrap();
        assert_eq!((retry.answer, retry.replayed), (first.answer.clone(), true));
        // A minute after the last look, it goes.
        at(10 + KEY_KEPT_MS + 30_000, "c").unwrap();
        let again = at(10 + KEY_KEPT_MS + 30_001, "k").unwrap();
        assert!(!again.replayed);
    }

    #[test]
    fn a_person_writes_at_most_twenty_posts_a_minute_over_all_their_sessions() {
        let f = fixture();
        let a = owner();
        let b = Access {
            session: "s2".into(),
            session_key: None,
            ..owner()
        };
        let keyed = send(&f, &a, None, &post("n1/a1", "kept"), "k").unwrap();
        for i in 1..MAX_POSTS {
            let who = if i % 2 == 0 { &a } else { &b };
            send(&f, who, None, &post("n1/a1", "hi"), "").unwrap();
        }
        let first = send(&f, &b, None, &post("n1/a1", "hi"), "").unwrap_err();
        assert_eq!(first.error.code, ErrorCode::RateLimited);
        assert!(first.audit, "the first refusal of the span is a row");
        let again = send(&f, &a, None, &post("n1/a1", "hi"), "").unwrap_err();
        assert_eq!(again.error.code, ErrorCode::RateLimited);
        assert!(!again.audit, "later ones are not");
        // A retry of a recorded post is still answered, and counts nothing.
        let retry = send(&f, &a, None, &post("n1/a1", "kept"), "k").unwrap();
        assert_eq!((retry.answer, retry.replayed), (keyed.answer, true));
        let other = Access {
            user: "eda".into(),
            ..owner()
        };
        assert!(
            send(&f, &other, None, &post("n1/a1", "hi"), "").is_ok(),
            "per person"
        );
        assert_eq!(recorded(&f.hub).len(), MAX_POSTS + 1);
    }

    #[test]
    fn a_member_reaches_only_the_agents_they_could_give_a_task_to() {
        let mut f = fixture();
        // A grant for P on n1 only; n2's agent is the project's too, but n2's owner gave nothing.
        let (_l2, mut n2) = f
            .hub
            .router()
            .register_with_capabilities("n2", vec![TEAM_CHAT_POST_V1.into()]);
        let member = Access {
            role: Role::Member,
            user: "eda".into(),
            projects: Some(["n1/github.com/acme/app#a1b2".to_string()].into()),
            session: "s3".into(),
            session_key: None,
        };
        let scope =
            crate::scope::Scope::from_view(member.projects.clone().unwrap(), &f.hub.view().0);
        let posted = send(&f, &member, Some(&scope), &post("", "all of you"), "").unwrap();
        assert_eq!(posted.answer.delivered_to, 2);
        assert_eq!(posts(&mut f.n1).len(), 2);
        assert!(posts(&mut n2).is_empty(), "n2's agent is not the member's");
        let (got, _) = code(send(&f, &member, Some(&scope), &post("n2/b1", "hi"), ""));
        assert_eq!(got, "mesh.recipient_unknown");
        // The owner reaches both.
        assert_eq!(
            send(&f, &owner(), None, &post("", "all"), "")
                .unwrap()
                .answer
                .delivered_to,
            3
        );
        assert_eq!(posts(&mut n2).len(), 1);
        // The member's post is recorded with their id; a window of theirs is shown it, and the direct one to n1/a1.
        let kept = recorded(&f.hub);
        assert_eq!(kept[0].person_id, "eda");
        assert!(scope.sees_person_message(&kept[0]));
        let to_n2 = v1::PersonMessagePosted {
            to_agent_id: "n2/b1".into(),
            ..kept[0].clone()
        };
        assert!(!scope.sees_person_message(&to_n2));
        let to_n1 = v1::PersonMessagePosted {
            to_agent_id: "n1/a1".into(),
            ..kept[0].clone()
        };
        assert!(scope.sees_person_message(&to_n1));
        // A window of theirs opened later is shown the same: the post to everyone and the owner's to n1/a1, not the one to n2/b1.
        send(&f, &owner(), None, &post("n1/a1", "to a1"), "").unwrap();
        send(&f, &owner(), None, &post("n2/b1", "to b1"), "").unwrap();
        let bodies = |view: &View| -> Vec<String> {
            view.recent_messages()
                .iter()
                .filter_map(|m| match &m.event.body {
                    Some(Body::PersonMessagePosted(p)) => Some(p.body.clone()),
                    _ => None,
                })
                .collect()
        };
        assert_eq!(
            bodies(&scope.filter_view(&f.hub.view().0)),
            ["all of you", "all", "to a1"]
        );
        assert_eq!(
            bodies(&f.hub.view().0),
            ["all of you", "all", "to a1", "to b1"],
            "the owner's window gets all"
        );
        drop(f._links);
    }

    #[test]
    fn the_sender_and_the_name_always_pass_the_nodes_check() {
        assert_eq!(person_address("eda-2"), "person:eda-2");
        assert_eq!(person_address("owner"), "person:owner");
        // An id the node would refuse (too long, or with characters it refuses) gets a form no minted id can take.
        for id in [
            "é".repeat(65),
            "a:b".into(),
            "a/b".into(),
            "x_y".into(),
            "a\u{202E}b".into(),
        ] {
            let address = person_address(&id);
            assert!(address.starts_with("person:_"), "{id}: {address}");
            assert!(
                agora_mesh::broker::person_sender(&address, "").is_some(),
                "{id}"
            );
        }
        assert_eq!(
            person_address(&"é".repeat(64)),
            format!("person:{}", "é".repeat(64)),
            "128 bytes fit"
        );
        assert_eq!(
            person_name("Eda / Ops\u{202E}\u{200B}\u{FEFF}\n"),
            "Eda  Ops"
        );
        let long = person_name(&"é".repeat(40));
        assert_eq!(
            long,
            "é".repeat(32),
            "cut on a character boundary at 64 bytes"
        );
        for name in ["Eda", "", "a/b\u{2066}c", &"ş".repeat(100)] {
            assert!(
                agora_mesh::broker::person_sender("person:x", &person_name(name)).is_some(),
                "{name}"
            );
        }
    }
}
