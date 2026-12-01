//! t-606 (ADR-0092 decision 4, option A; `docs/design/acp-authenticate.md`): signing an ACP agent in from the window.
//!
//! A start the ACP bridge refused as `agent.sign_in_required`, after it said how the agent signs in (`auth/required`), is kept here as a
//! **pending sign-in**, in memory only, under the id the start had (the ledger keeps that id reserved, so it is never another start's,
//! also after a restart). It is not an agent. `AgentSignInRequired` announces it with the methods this node can run; the owner's
//! `AgentSignIn` (its signature checked where the hub's command entered, `grants::agent_sign_in`) names one, whose hash the node checks
//! against its own copy here. The sign-in then runs off every lock (`control::execute`), the start is tried once again under the same id,
//! and `AgentSignInEnded` says how it went. At most [`PENDING_MAX`] are kept, each for [`PENDING_FOR_MS`]; a node restart forgets them.
//!
//! This build runs agent methods only (`authenticate`); terminal methods are not announced until the node can run them in a terminal of
//! their own (t-606 step B).

use std::collections::BTreeMap;
use std::sync::{Arc, Mutex, MutexGuard};

use agora_adapters::host::AuthMethod;
use agora_protocol::v1::{self, event::Body, SignInKind, SignInMethod, SignInOutcome};
use agora_protocol::{Error, ErrorCode};

/// The capability a node offers while it keeps pending sign-ins (and passes to its ACP bridge in `initialize`).
pub const CAPABILITY: &str = "agent.sign_in.v1";
/// The most pending sign-ins kept; a new one past it pushes the oldest out (`EXPIRED`).
pub const PENDING_MAX: usize = 16;
/// How long a pending sign-in waits for the owner.
pub const PENDING_FOR_MS: u64 = 15 * 60 * 1000;
/// The most methods announced for one.
pub const METHODS_MAX: usize = 8;

/// One refused start kept for its sign-in.
struct Pending {
    /// The start as it was asked (already authorized when it first came): run again, under the same id, once signed in.
    launch: v1::AgentLaunch,
    kind: String,
    project_id: String,
    /// The methods as announced, which the signed hash must match.
    methods: Vec<SignInMethod>,
    expires_at_ms: u64,
    /// A sign-in of it runs (one at a time).
    busy: bool,
    /// Its place in arrival order, so the oldest goes first when there are too many.
    seq: u64,
}

#[derive(Default)]
struct State {
    pending: BTreeMap<String, Pending>,
    seq: u64,
}

/// What [`SignIns::begin`] hands the sign-in run: the start to try again and the method to sign in with.
#[derive(Debug, Clone)]
pub struct Begun {
    pub launch: v1::AgentLaunch,
    pub method_id: String,
}

/// The pending sign-ins of this node.
pub struct SignIns {
    state: Mutex<State>,
    /// Where `AgentSignInRequired` and `AgentSignInEnded` are recorded (the ledger learns the reserved id from the first). `None`: tests.
    events: Option<Arc<crate::daemon::EventSink>>,
}

/// A method's text as Agora shows it: no control character and no character that changes how text looks without being seen (bidi
/// overrides, zero-width characters: `agora_core::text::is_hidden`), so what the window shows reads as what was hashed. Anything else
/// is not announced (never cleaned into something else).
fn plain(s: &str) -> bool {
    !s.chars()
        .any(|c| c.is_control() || agora_core::text::is_hidden(c))
}

/// The methods this node announces of what the bridge said: agent methods with plain, non-empty ids and names (this build runs no
/// terminal method), at most [`METHODS_MAX`], in the agent's order.
pub fn announced(methods: &[AuthMethod]) -> Vec<SignInMethod> {
    methods
        .iter()
        .filter(|m| !m.terminal)
        .filter(|m| {
            !m.id.is_empty()
                && !m.name.trim().is_empty()
                && plain(&m.id)
                && plain(&m.name)
                && plain(&m.description)
        })
        .take(METHODS_MAX)
        .map(|m| SignInMethod {
            id: m.id.clone(),
            name: m.name.clone(),
            description: m.description.clone(),
            kind: SignInKind::Agent.into(),
            args: Vec::new(),
            env_names: Vec::new(),
        })
        .collect()
}

/// SHA-256 of a method's signed bytes (`agora-agent-sign-in-method-v1`).
pub fn method_hash(m: &SignInMethod) -> Vec<u8> {
    ring::digest::digest(
        &ring::digest::SHA256,
        &agora_protocol::sign_in::method_bytes(m),
    )
    .as_ref()
    .to_vec()
}

fn refuse(code: ErrorCode, agent: &str) -> Error {
    let agent: String = agent.chars().take(64).collect();
    Error::new(code).with("agent_id", agent.as_str())
}

impl SignIns {
    pub fn new(events: Option<Arc<crate::daemon::EventSink>>) -> Self {
        Self {
            state: Mutex::default(),
            events,
        }
    }

    fn st(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(|e| e.into_inner())
    }

    fn record(&self, bodies: Vec<Body>) {
        if let Some(events) = &self.events {
            events.record_bodies(bodies);
        }
    }

    fn ended(agent: &str, outcome: SignInOutcome) -> Body {
        Body::AgentSignInEnded(v1::AgentSignInEnded {
            agent_id: agent.to_string(),
            outcome: outcome.into(),
        })
    }

    /// Keeps the refused start `launch`, whose id was `agent`, for its sign-in, and announces it. False (nothing kept, nothing said):
    /// none of `methods` is one this node can run. Past [`PENDING_MAX`] the oldest is pushed out (`EXPIRED`). The caller arranges
    /// [`Self::expire`] after [`PENDING_FOR_MS`].
    pub fn keep(
        &self,
        agent: &str,
        launch: v1::AgentLaunch,
        project_id: &str,
        methods: &[AuthMethod],
        now_ms: u64,
    ) -> bool {
        let methods = announced(methods);
        if methods.is_empty() || agent.is_empty() {
            return false;
        }
        let expires_at_ms = now_ms.saturating_add(PENDING_FOR_MS);
        let kind = launch.kind.clone();
        let mut bodies = Vec::new();
        {
            let mut st = self.st();
            st.seq += 1;
            let seq = st.seq;
            st.pending.insert(
                agent.to_string(),
                Pending {
                    launch,
                    kind: kind.clone(),
                    project_id: project_id.to_string(),
                    methods: methods.clone(),
                    expires_at_ms,
                    busy: false,
                    seq,
                },
            );
            while st.pending.len() > PENDING_MAX {
                let Some(oldest) = st
                    .pending
                    .iter()
                    .filter(|(_, p)| !p.busy)
                    .min_by_key(|(_, p)| p.seq)
                    .map(|(id, _)| id.clone())
                else {
                    break;
                };
                st.pending.remove(&oldest);
                bodies.push(Self::ended(&oldest, SignInOutcome::Expired));
            }
        }
        bodies.push(Body::AgentSignInRequired(v1::AgentSignInRequired {
            agent_id: agent.to_string(),
            kind,
            project_id: project_id.to_string(),
            methods,
            expires_at_ms,
        }));
        self.record(bodies);
        true
    }

    /// The owner chose `method_id` for pending sign-in `agent`, signing `method_hash` (its signature already checked). Refused when
    /// nothing by that id waits now (`not_pending`, also once it expired), a sign-in of it runs (`busy`), it announced no such method
    /// (`method_unknown`), or the hash is not that of the method as this node announced it (`approval_mismatch`). Marks it running.
    pub fn begin(
        &self,
        agent: &str,
        method_id: &str,
        method_hash: &[u8],
        now_ms: u64,
    ) -> Result<Begun, Error> {
        let mut st = self.st();
        let p = st
            .pending
            .get_mut(agent)
            .filter(|p| p.expires_at_ms > now_ms)
            .ok_or_else(|| refuse(ErrorCode::AgentSignInNotPending, agent))?;
        if p.busy {
            return Err(refuse(ErrorCode::AgentSignInBusy, agent));
        }
        let method_id_shown: String = method_id.chars().take(64).collect();
        let m = p
            .methods
            .iter()
            .find(|m| m.id == method_id)
            .ok_or_else(|| {
                refuse(ErrorCode::AgentSignInMethodUnknown, agent)
                    .with("method_id", method_id_shown.as_str())
            })?;
        if method_hash != self::method_hash(m).as_slice() {
            return Err(refuse(ErrorCode::AgentSignInApprovalMismatch, agent)
                .with("method_id", method_id_shown.as_str()));
        }
        p.busy = true;
        Ok(Begun {
            launch: p.launch.clone(),
            method_id: m.id.clone(),
        })
    }

    /// The sign-in of `agent` ended with `outcome`: it is no longer pending (a start that still needs signing in is kept again by
    /// [`Self::keep`], after this).
    pub fn finish(&self, agent: &str, outcome: SignInOutcome) {
        let was = self.st().pending.remove(agent).is_some();
        if was {
            self.record(vec![Self::ended(agent, outcome)]);
        }
    }

    /// Ends `agent`'s pending sign-in if its time is over and no sign-in of it runs.
    pub fn expire(&self, agent: &str, now_ms: u64) {
        let gone = {
            let mut st = self.st();
            match st.pending.get(agent) {
                Some(p) if !p.busy && p.expires_at_ms <= now_ms => {
                    st.pending.remove(agent).is_some()
                }
                _ => false,
            }
        };
        if gone {
            self.record(vec![Self::ended(agent, SignInOutcome::Expired)]);
        }
    }

    /// The pending sign-ins' ids, kinds and projects (for tests and `agora doctor`).
    pub fn pending(&self) -> Vec<(String, String, String)> {
        self.st()
            .pending
            .iter()
            .map(|(id, p)| (id.clone(), p.kind.clone(), p.project_id.clone()))
            .collect()
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    fn method(id: &str, terminal: bool) -> AuthMethod {
        AuthMethod {
            id: id.into(),
            name: format!("Method {id}"),
            description: String::new(),
            terminal,
            args: if terminal {
                vec!["--login".into()]
            } else {
                vec![]
            },
            env: if terminal {
                vec![("K".into(), "secret".into())]
            } else {
                vec![]
            },
        }
    }

    fn launch(kind: &str) -> v1::AgentLaunch {
        v1::AgentLaunch {
            kind: kind.into(),
            ..Default::default()
        }
    }

    #[test]
    fn only_agent_methods_with_plain_text_are_announced_and_never_a_value() {
        let mut odd = method("odd", false);
        odd.name = "two\nlines".into();
        let mut bidi = method("bidi", false);
        bidi.description = "safe\u{202e}txe".into();
        let mut zero = method("zero\u{200b}", false);
        zero.name = "Zero".into();
        let a = announced(&[
            method("a", false),
            method("t", true),
            odd,
            bidi,
            zero,
            method("", false),
        ]);
        assert_eq!(a.len(), 1);
        assert_eq!(a[0].id, "a");
        assert_eq!(a[0].kind, i32::from(SignInKind::Agent));
        let many: Vec<AuthMethod> = (0..12).map(|i| method(&format!("m{i}"), false)).collect();
        assert_eq!(announced(&many).len(), METHODS_MAX);
        // A start with only terminal methods keeps nothing here (this build cannot run one).
        let s = SignIns::new(None);
        assert!(!s.keep("agent-1", launch("k"), "p", &[method("t", true)], 0));
        assert!(s.pending().is_empty());
    }

    #[test]
    fn a_sign_in_begins_only_for_the_method_as_announced_once_at_a_time() {
        let s = SignIns::new(None);
        assert!(s.keep(
            "agent-3",
            launch("k"),
            "p",
            &[method("a", false), method("b", false)],
            1000
        ));
        let m = &announced(&[method("a", false)])[0];
        let hash = method_hash(m);
        let code = |r: Result<Begun, Error>| r.err().map(|e| e.code);
        assert_eq!(
            code(s.begin("agent-9", "a", &hash, 2000)),
            Some(ErrorCode::AgentSignInNotPending)
        );
        assert_eq!(
            code(s.begin("agent-3", "zz", &hash, 2000)),
            Some(ErrorCode::AgentSignInMethodUnknown)
        );
        // Another method's hash, or a changed one, is not this method's.
        let other = method_hash(&announced(&[method("b", false)])[0]);
        assert_eq!(
            code(s.begin("agent-3", "a", &other, 2000)),
            Some(ErrorCode::AgentSignInApprovalMismatch)
        );
        let mut changed = m.clone();
        changed.description = "else".into();
        assert_eq!(
            code(s.begin("agent-3", "a", &method_hash(&changed), 2000)),
            Some(ErrorCode::AgentSignInApprovalMismatch)
        );
        let begun = s.begin("agent-3", "a", &hash, 2000).unwrap();
        assert_eq!(
            (begun.method_id.as_str(), begun.launch.kind.as_str()),
            ("a", "k")
        );
        assert_eq!(
            code(s.begin("agent-3", "a", &hash, 2000)),
            Some(ErrorCode::AgentSignInBusy)
        );
        // Running: not expired under it; once finished, nothing waits.
        s.expire("agent-3", u64::MAX);
        assert_eq!(s.pending().len(), 1);
        s.finish("agent-3", SignInOutcome::Started);
        assert_eq!(
            code(s.begin("agent-3", "a", &hash, 2000)),
            Some(ErrorCode::AgentSignInNotPending)
        );
    }

    #[test]
    fn a_pending_sign_in_expires_and_at_most_sixteen_are_kept() {
        let s = SignIns::new(None);
        assert!(s.keep("agent-1", launch("k"), "p", &[method("a", false)], 0));
        let hash = method_hash(&announced(&[method("a", false)])[0]);
        assert_eq!(
            s.begin("agent-1", "a", &hash, PENDING_FOR_MS)
                .err()
                .map(|e| e.code),
            Some(ErrorCode::AgentSignInNotPending),
            "its time is over"
        );
        s.expire("agent-1", PENDING_FOR_MS - 1);
        assert_eq!(s.pending().len(), 1, "not before its time");
        s.expire("agent-1", PENDING_FOR_MS);
        assert!(s.pending().is_empty());
        for i in 0..=PENDING_MAX {
            assert!(s.keep(
                &format!("agent-{}", 10 + i),
                launch("k"),
                "p",
                &[method("a", false)],
                0
            ));
        }
        let kept = s.pending();
        assert_eq!(kept.len(), PENDING_MAX);
        assert!(
            !kept.iter().any(|(id, _, _)| id == "agent-10"),
            "the oldest went"
        );
    }
}
