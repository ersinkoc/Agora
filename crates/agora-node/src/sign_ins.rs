//! t-606 (ADR-0092 decision 4, option A; `docs/design/acp-authenticate.md`): signing an ACP agent in from the window.
//!
//! A start the ACP bridge refused as `agent.sign_in_required`, after it said how the agent signs in (`auth/required`), is kept here as a
//! **pending sign-in**, in memory only, under the id the start had (the ledger keeps that id reserved, so it is never another start's,
//! also after a restart). It is not an agent. `AgentSignInRequired` announces it with the methods this node can run; the owner's
//! `AgentSignIn` (its signature checked where the hub's command entered, `grants::agent_sign_in`) names one, whose hash the node checks
//! against its own copy here. The sign-in then runs off every lock (`control::execute`), the start is tried once again under the same id,
//! and `AgentSignInEnded` says how it went. At most [`PENDING_MAX`] are kept, each for [`PENDING_FOR_MS`]; a node restart forgets them.
//!
//! An agent method signs in with `authenticate` through the kind's bridge; a terminal method runs the kind's own program with the method's
//! arguments and variables in a terminal of its own (`signin-agent-N`, step B), the owner's only: what the person types there (a code, a
//! choice) is the agent's own sign-in. A terminal method is announced only when every argument is plain text and every variable a name
//! the node lets a sign-in set ([`env_allowed`]); its values stay on the node.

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
    /// The methods as announced, which the signed hash must match, each with what the bridge said of it (a terminal method's
    /// variables' values included: they never leave the node).
    methods: Vec<(SignInMethod, AuthMethod)>,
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

/// What [`SignIns::begin`] hands the sign-in run: the start to try again and the method to sign in with, as the bridge said it.
#[derive(Debug, Clone)]
pub struct Begun {
    pub launch: v1::AgentLaunch,
    pub method_id: String,
    pub method: AuthMethod,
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

/// A variable a terminal sign-in method may set: a name `[A-Z_][A-Z0-9_]*` of at most 64 bytes that is none of what the ACP spec asks a
/// client not to let an agent set (`PATH`, `LD_*`, `DYLD_*`, `NODE_OPTIONS`, `PYTHONPATH`, `BASH_ENV`, `HTTPS_PROXY`, `SSL_CERT_FILE`),
/// nor `HOME`, the temporary folders, what the node keeps from agents (`CLAUDECODE`, `CLAUDE_CODE_*`; the sockets a confined agent's
/// environment leaves out, [`crate::sandbox::SOCKET_VARIABLES`], the same list, so the two never drift apart; the report socket and
/// token), Agora's own (`AGORA_*`), or a hook that makes an interpreter or Git run more code in whatever the program starts
/// (`PYTHONSTARTUP`, `PERL5OPT`, `RUBYOPT`, `JAVA_TOOL_OPTIONS`, `NODE_EXTRA_CA_CERTS`, `GIT_*`, ...). Compared without case (Windows).
/// A method with any other is not announced at all.
pub fn env_allowed(name: &str) -> bool {
    const EXACT: &[&str] = &[
        "PATH",
        "NODE_OPTIONS",
        "PYTHONPATH",
        "BASH_ENV",
        "HTTPS_PROXY",
        "HTTP_PROXY",
        "ALL_PROXY",
        "NO_PROXY",
        "SSL_CERT_FILE",
        "SSL_CERT_DIR",
        "HOME",
        "USERPROFILE",
        "TMPDIR",
        "TEMP",
        "TMP",
        "CLAUDECODE",
        "SHELL",
        "ENV",
        "PYTHONSTARTUP",
        "PYTHONHOME",
        "PERL5OPT",
        "PERL5LIB",
        "RUBYOPT",
        "RUBYLIB",
        "JAVA_TOOL_OPTIONS",
        "_JAVA_OPTIONS",
        "NODE_EXTRA_CA_CERTS",
        "NODE_PATH",
        "PROMPT_COMMAND",
        "ZDOTDIR",
    ];
    const PREFIX: &[&str] = &["LD_", "DYLD_", "CLAUDE_CODE_", "AGORA_", "GIT_"];
    let up = name.to_ascii_uppercase();
    let mut chars = name.chars();
    let shaped = chars
        .next()
        .is_some_and(|c| c.is_ascii_uppercase() || c == '_')
        && chars.all(|c| c.is_ascii_uppercase() || c.is_ascii_digit() || c == '_');
    let scrubbed = crate::sandbox::SOCKET_VARIABLES
        .iter()
        .chain(&[
            crate::supervisor::REPORT_SOCKET_ENV,
            crate::supervisor::REPORT_TOKEN_ENV,
        ])
        .any(|n| n.eq_ignore_ascii_case(name));
    shaped
        && name.len() <= 64
        && !scrubbed
        && !EXACT.contains(&up.as_str())
        && !PREFIX.iter().any(|p| up.starts_with(p))
}

/// The methods this node announces of what the bridge said, each with the bridge's own: methods with plain, non-empty ids and names;
/// a terminal method only with plain arguments and allowed variables ([`env_allowed`]); at most [`METHODS_MAX`], in the agent's order.
fn usable(methods: &[AuthMethod]) -> Vec<(SignInMethod, AuthMethod)> {
    methods
        .iter()
        .filter(|m| {
            !m.id.is_empty()
                && !m.name.trim().is_empty()
                && plain(&m.id)
                && plain(&m.name)
                && plain(&m.description)
        })
        .filter(|m| {
            !m.terminal
                || (m.args.iter().all(|a| plain(a)) && m.env.iter().all(|(k, _)| env_allowed(k)))
        })
        .take(METHODS_MAX)
        .map(|m| {
            let shown = SignInMethod {
                id: m.id.clone(),
                name: m.name.clone(),
                description: m.description.clone(),
                kind: if m.terminal {
                    SignInKind::Terminal
                } else {
                    SignInKind::Agent
                }
                .into(),
                args: if m.terminal {
                    m.args.clone()
                } else {
                    Vec::new()
                },
                env_names: if m.terminal {
                    m.env.iter().map(|(k, _)| k.clone()).collect()
                } else {
                    Vec::new()
                },
            };
            (shown, m.clone())
        })
        .collect()
}

/// The methods this node announces of what the bridge said ([`usable`]), as announced.
pub fn announced(methods: &[AuthMethod]) -> Vec<SignInMethod> {
    usable(methods).into_iter().map(|(m, _)| m).collect()
}

/// What a start refused for its sign-in hands on ([`plan`]).
#[derive(Debug, PartialEq)]
pub enum Plan {
    /// Keep the start for these methods (as before: [`SignIns::keep`] still announces only the [`usable`] ones).
    Keep(Vec<AuthMethod>),
    /// Its agent runs confined where a confined process cannot open a browser, and every method this node could announce signs the
    /// agent in through one (an agent method): nothing is kept, and the start is refused as `agent.sign_in_confined` (F2460), never a
    /// card that would wait for a sign-in that cannot finish.
    Confined,
}

/// T16: an agent method (`authenticate`) runs in the agent's ACP bridge under the start's confinement ([`crate::supervisor::SignInRun`])
/// and signs in through a browser the agent opens itself. Where a confined process cannot open one (`opens_urls` false:
/// `agora_platform::CONFINED_OPENS_URLS`, macOS, whose profile denies `lsopen`), a `confined` agent keeps only its terminal methods: their
/// program prints the address or code in a terminal of the owner's, who opens it. Unconfined, or where a confined process opens URLs,
/// every method is kept.
pub fn plan(methods: Vec<AuthMethod>, confined: bool, opens_urls: bool) -> Plan {
    if !confined || opens_urls {
        return Plan::Keep(methods);
    }
    let terminal: Vec<AuthMethod> = methods.iter().filter(|m| m.terminal).cloned().collect();
    if usable(&terminal).is_empty() && !usable(&methods).is_empty() {
        Plan::Confined
    } else {
        Plan::Keep(terminal)
    }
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
    /// none of `methods` is one this node can run. Past [`PENDING_MAX`] the oldest is pushed out (`EXPIRED`). The node's supervision
    /// tick ends it after [`PENDING_FOR_MS`] ([`Self::expire_due`]).
    pub fn keep(
        &self,
        agent: &str,
        launch: v1::AgentLaunch,
        project_id: &str,
        methods: &[AuthMethod],
        now_ms: u64,
    ) -> bool {
        let methods = usable(methods);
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
            methods: methods.into_iter().map(|(m, _)| m).collect(),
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
        let (m, raw) = p
            .methods
            .iter()
            .find(|(m, _)| m.id == method_id)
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
            method: raw.clone(),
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

    /// Ends every pending sign-in whose time is over and of which no sign-in runs (`EXPIRED`), called on the node's supervision tick, so
    /// no thread waits for each one.
    pub fn expire_due(&self, now_ms: u64) {
        let gone: Vec<String> = {
            let mut st = self.st();
            let due: Vec<String> = st
                .pending
                .iter()
                .filter(|(_, p)| !p.busy && p.expires_at_ms <= now_ms)
                .map(|(id, _)| id.clone())
                .collect();
            for id in &due {
                st.pending.remove(id);
            }
            due
        };
        if !gone.is_empty() {
            self.record(
                gone.iter()
                    .map(|id| Self::ended(id, SignInOutcome::Expired))
                    .collect(),
            );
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

    /// T16: a confined agent where a confined process cannot open a browser (macOS) keeps only its terminal methods; with none, the start
    /// is refused as confined and nothing waits. Unconfined, or where a confined process opens URLs (Linux, Windows), nothing changes.
    #[test]
    fn a_confined_agent_that_cannot_open_a_browser_keeps_only_its_terminal_methods() {
        let both = vec![method("browser", false), method("t", true)];
        let agent_only = vec![method("browser", false), method("key", false)];
        // Confined on macOS.
        assert_eq!(
            plan(both.clone(), true, false),
            Plan::Keep(vec![method("t", true)])
        );
        assert_eq!(plan(agent_only.clone(), true, false), Plan::Confined);
        // A terminal method this node would not announce (a variable it does not let a sign-in set) leaves nothing either.
        let mut bad = method("t", true);
        bad.env = vec![("PATH".into(), "/x".into())];
        assert_eq!(
            plan(vec![method("browser", false), bad], true, false),
            Plan::Confined
        );
        // Nothing this node could announce at all: as before (kept for nothing, so nothing waits), not blamed on confinement.
        assert_eq!(
            plan(vec![method("", false)], true, false),
            Plan::Keep(vec![])
        );
        // Unconfined, or where a confined process opens URLs: every method, unchanged.
        for (confined, opens) in [(false, false), (false, true), (true, true)] {
            assert_eq!(
                plan(both.clone(), confined, opens),
                Plan::Keep(both.clone())
            );
            assert_eq!(
                plan(agent_only.clone(), confined, opens),
                Plan::Keep(agent_only.clone())
            );
        }
    }

    #[test]
    fn only_methods_with_plain_text_are_announced_and_never_a_value() {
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
        assert_eq!(
            a.iter().map(|m| m.id.as_str()).collect::<Vec<_>>(),
            ["a", "t"]
        );
        assert_eq!(a[0].kind, i32::from(SignInKind::Agent));
        // A terminal method: its arguments and variable names, never a value.
        assert_eq!(a[1].kind, i32::from(SignInKind::Terminal));
        assert_eq!(a[1].args, ["--login"]);
        assert_eq!(a[1].env_names, ["K"]);
        assert!(!format!("{:?}", a[1]).contains("secret"));
        let many: Vec<AuthMethod> = (0..12).map(|i| method(&format!("m{i}"), false)).collect();
        assert_eq!(announced(&many).len(), METHODS_MAX);
    }

    /// t-606 step B: a terminal method whose argument is not plain text, or that sets a variable a sign-in may not, is not announced.
    #[test]
    fn a_terminal_method_is_announced_only_with_plain_arguments_and_allowed_variables() {
        let with = |args: &[&str], env: &[&str]| AuthMethod {
            args: args.iter().map(|a| a.to_string()).collect(),
            env: env.iter().map(|k| (k.to_string(), "v".into())).collect(),
            ..method("t", true)
        };
        assert_eq!(
            announced(&[with(&["--login", "two words"], &["FAKE_LOGIN"])]).len(),
            1
        );
        for bad in [with(&["a\u{202e}b"], &[]), with(&["a\nb"], &[])] {
            assert!(announced(&[bad]).is_empty());
        }
        for name in [
            "PATH",
            "Path",
            "LD_PRELOAD",
            "DYLD_INSERT_LIBRARIES",
            "NODE_OPTIONS",
            "PYTHONPATH",
            "BASH_ENV",
            "HTTPS_PROXY",
            "SSL_CERT_FILE",
            "HOME",
            "TMPDIR",
            "CLAUDECODE",
            "CLAUDE_CODE_X",
            "AGORA_HOME",
            "lower",
            "1ST",
            "A-B",
            "",
            // The sockets a confined agent's environment leaves out, and the interpreter and Git hooks.
            "SSH_AUTH_SOCK",
            "ssh_auth_sock",
            "DOCKER_HOST",
            "PYTHONSTARTUP",
            "PERL5OPT",
            "RUBYOPT",
            "JAVA_TOOL_OPTIONS",
            "NODE_EXTRA_CA_CERTS",
            "GIT_SSH_COMMAND",
            "AGORA_AGENT_SOCKET",
        ] {
            assert!(!env_allowed(name), "{name}");
            assert!(announced(&[with(&[], &[name])]).is_empty(), "{name}");
        }
        // Every name of the node's own scrub list, read from the list itself.
        for name in crate::sandbox::SOCKET_VARIABLES {
            assert!(!env_allowed(name), "{name}");
        }
        assert!(env_allowed("FAKE_LOGIN") && env_allowed("_X1"));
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

    /// The supervision tick ends every pending sign-in whose time is over, at once, but none that is running or still in its time.
    #[test]
    fn the_tick_ends_every_pending_sign_in_whose_time_is_over() {
        let s = SignIns::new(None);
        let m = [method("a", false)];
        let hash = method_hash(&announced(&m)[0]);
        assert!(s.keep("agent-1", launch("k"), "p", &m, 0));
        assert!(s.keep("agent-2", launch("k"), "p", &m, 0));
        assert!(s.keep("agent-3", launch("k"), "p", &m, 0));
        assert!(s.keep("agent-4", launch("k"), "p", &m, 10));
        s.begin("agent-3", "a", &hash, 5).unwrap();
        s.expire_due(PENDING_FOR_MS - 1);
        assert_eq!(s.pending().len(), 4, "not before its time");
        s.expire_due(PENDING_FOR_MS);
        let mut left: Vec<String> = s.pending().into_iter().map(|(id, _, _)| id).collect();
        left.sort();
        assert_eq!(
            left,
            ["agent-3", "agent-4"],
            "a running one stays, and one kept later"
        );
        s.expire_due(PENDING_FOR_MS + 10);
        assert_eq!(s.pending().len(), 1, "only the running one");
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
