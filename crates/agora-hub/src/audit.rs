//! The audit trail (ADR-0049): who did what, where, and how it ended. Every routed command, sign-in, and change to the team is a row.
//! Terminal bytes and message bodies are never in it, only that something happened (ADR-0022). Rows are append-only, held by
//! triggers in the database itself (see `store.rs`), so no command and no bug in the hub can edit or delete one.

use agora_protocol::v1::{
    command_request::Command as C, command_response, ApprovalResolve, ApprovalScope,
    CommandResponse,
};
use rusqlite::{params, OptionalExtension};

use crate::projection::{qualified, split_key, View};
use crate::store::{SqliteStore, StoreError};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Entry {
    pub id: i64,
    pub at_ms: u64,
    pub who: String,
    /// The session that did it (L16): a short id of its token, `""` for the hub itself and for rows written before.
    pub session: String,
    pub action: String,
    pub node: String,
    pub outcome: String,
    pub project_id: String,
    pub agent_id: String,
    pub requested_device_id: String,
    pub signer_verified: bool,
    /// ADR-0088: the forward a `preview.enter` row is about (`""` for every other row).
    pub forward_id: String,
    /// ADR-0088: that forward's port, once the hub knew it (`0`: none).
    pub port: u16,
}

/// Fixed approval metadata captured while the request is still in the hub's view.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct ApprovalDecision {
    action: &'static str,
    outcome: &'static str,
}

impl ApprovalDecision {
    fn new(action: &str, decision: &ApprovalResolve) -> Option<Self> {
        // Keep this vocabulary aligned with the web approval cards' askKind. Only these words go to SQLite.
        let action = match action {
            "agent.start" | "agent.start.remote" => "approval.decision.start",
            "agent.skip_permissions" => "approval.decision.skip",
            action => match action
                .split_whitespace()
                .next()
                .unwrap_or("")
                .to_lowercase()
                .as_str()
            {
                "run_command" | "bash" | "shell" | "execute" | "exec" | "run" | "command"
                | "terminal" => "approval.decision.run",
                "edit" | "write" | "write_file" | "edit_file" | "multiedit" | "apply_patch"
                | "patch" | "notebookedit" | "str_replace" => "approval.decision.edit",
                "read" | "read_file" | "view" => "approval.decision.read",
                "fetch" | "webfetch" | "web_fetch" => "approval.decision.fetch",
                "delete" | "delete_file" | "remove" | "rm" => "approval.decision.delete",
                _ => "approval.decision.other",
            },
        };
        let outcome = match (
            decision.approved,
            ApprovalScope::try_from(decision.scope).ok()?,
        ) {
            (false, _) => "denied",
            (true, ApprovalScope::Always) => "allowed_always",
            (true, ApprovalScope::Once | ApprovalScope::Unspecified) => "allowed_once",
        };
        Some(Self { action, outcome })
    }
}

#[derive(Default)]
pub(crate) struct Target<'a> {
    pub node: &'a str,
    pub(crate) approval_decision: Option<ApprovalDecision>,
    project_id: String,
    agent_id: String,
    requested_device_id: String,
    forward_id: String,
    port: u16,
}

enum Resource<'a> {
    Machine,
    Project(&'a str),
    Agent(&'a str),
    Approval(&'a str),
    Terminal(&'a str),
    Workspace(&'a str),
    Worktree(&'a str),
    Checkout(&'a str),
}

impl<'a> Target<'a> {
    /// ADR-0088: one forward of `node` and its port (`0` when the entry was refused before the hub knew it).
    pub(crate) fn of_preview(node: &'a str, forward_id: &str, port: u16) -> Self {
        Self {
            node,
            forward_id: bounded_id(forward_id),
            port,
            ..Self::default()
        }
    }

    /// ADR-0108: one agent of `node` (its own id) and its project, for a row the hub writes about that agent itself.
    pub(crate) fn of_agent(node: &'a str, agent_id: &str, project_id: &str) -> Self {
        Self {
            node,
            agent_id: bounded_id(agent_id),
            project_id: bounded_id(project_id),
            ..Self::default()
        }
    }

    /// Uses only identifiers documented by the command and the hub's current node-qualified projection.
    pub(crate) fn for_command(node: &'a str, command: Option<&'a C>, view: &View) -> Self {
        use Resource::*;
        let mut target = Self {
            node,
            ..Self::default()
        };
        let Some(cmd) = command else { return target };
        let resource = match cmd {
            C::AgentStart(c) => Project(&c.project_id),
            C::AgentLaunch(c) => Project(&c.project_id),
            C::AgentForget(c) => {
                let (producer, id) = split_key(&c.agent_id).unwrap_or((&c.agent_id, ""));
                target.node = producer;
                Agent(id)
            }
            C::AgentResume(c) => Agent(&c.agent_id),
            C::AgentStop(c) => Agent(&c.agent_id),
            C::AgentPrompt(c) => Agent(&c.agent_id),
            C::AgentSetMode(c) => Agent(&c.agent_id),
            C::AgentSetModel(c) => Agent(&c.agent_id),
            C::AgentSetConfig(c) => Agent(&c.agent_id),
            C::AgentCancelTurn(c) => Agent(&c.agent_id),
            C::ChatSubscribe(c) => Agent(&c.agent_id),
            C::ChatHistory(c) => Agent(&c.agent_id),
            C::ChatEarlierHistory(c) => Agent(&c.agent_id),
            C::TaskAnchorConversationRead(c) => Agent(&c.agent_id),
            C::TerminalInput(c) => Terminal(&c.terminal_id),
            C::TerminalResize(c) => Terminal(&c.terminal_id),
            C::TerminalSubscribe(c) => Terminal(&c.terminal_id),
            C::WorkspaceQuery(c) => Workspace(&c.workspace_id),
            C::FilesList(c) => Worktree(&c.worktree_id),
            C::FilesRead(c) => Worktree(&c.worktree_id),
            C::FilesWrite(c) => Worktree(&c.worktree_id),
            C::FilesWatch(c) => Worktree(&c.worktree_id),
            C::GitDiff(c) => Worktree(&c.worktree_id),
            C::GitStatus(c) => Worktree(&c.worktree_id),
            C::GitLog(c) => Worktree(&c.worktree_id),
            C::WorktreeRemove(c) => Worktree(&c.worktree_id),
            C::WorktreeCreate(c) => Checkout(&c.checkout_id),
            C::ApprovalResolve(c) => Approval(&c.approval_id),
            C::TaskUpdate(c) => Project(&c.project_id),
            C::TaskDispatch(c) => {
                target.project_id = bounded_id(&c.project_id);
                Agent(&c.agent_id)
            }
            C::GrantCreate(c) => match c.scope.split_once(':') {
                Some(("agent", id)) => Agent(id),
                Some(("project", id)) => Project(id),
                _ => Machine,
            },
            _ => Machine,
        };
        let node = target.node;
        let q = |id: &str| qualified(node, id);
        // Approval and terminal records carry the qualified agent id. Any other node prefix is outside this command's scope.
        let local_id = |key: &str| match split_key(key) {
            Some((producer, id)) if producer == node => bounded_id(id),
            _ => String::new(),
        };
        let checkout_project = |key: &str| view.checkouts.get(key).map(|c| c.1.as_str());
        let project = match resource {
            Machine => None,
            Project(id) => Some(id),
            Agent(id) => {
                target.agent_id = bounded_id(id);
                None
            }
            Approval(id) => {
                if let Some(approval) = view.approvals.get(&q(id)) {
                    target.agent_id = local_id(&approval.agent_id);
                    if let C::ApprovalResolve(decision) = cmd {
                        target.approval_decision =
                            ApprovalDecision::new(&approval.action, decision);
                    }
                }
                None
            }
            Terminal(id) => {
                if let Some(terminal) = view.terminals.get(&q(id)) {
                    target.agent_id = local_id(&terminal.agent_id);
                }
                None
            }
            Workspace(id) => view.workspaces.get(&q(id)).map(|w| w.project_id.as_str()),
            Worktree(id) => view
                .worktrees
                .get(&q(id))
                .and_then(|w| checkout_project(&w.checkout_id)),
            Checkout(id) => checkout_project(&q(id)),
        };
        if let Some(id) = project {
            target.project_id = bounded_id(id);
        } else if target.project_id.is_empty() && !target.agent_id.is_empty() {
            if let Some(agent) = view.agents.get(&q(&target.agent_id)) {
                target.project_id = bounded_id(&agent.project_id);
            }
        }
        let device = match cmd {
            C::ApprovalResolve(c) => Some(c.signer_device_id.as_str()),
            C::GrantCreate(c) => Some(c.signer_device_id.as_str()),
            C::AgentLaunch(c) => c.authorization.as_ref().map(|a| a.device_id.as_str()),
            C::AgentResume(c) => c.authorization.as_ref().map(|a| a.device_id.as_str()),
            C::DirectoryList(c) => c.authorization.as_ref().map(|a| a.device_id.as_str()),
            C::DirectoryInspect(c) => c.authorization.as_ref().map(|a| a.device_id.as_str()),
            _ => None,
        };
        target.requested_device_id = bounded_id(device.unwrap_or_default());
        target
    }
}

fn bounded_id(id: &str) -> String {
    const MAX_ID_BYTES: usize = 256;
    // A clipped id could look like a different, valid id.
    if id.len() > MAX_ID_BYTES || id.chars().any(char::is_control) {
        return String::new();
    }
    id.to_string()
}

pub struct Audit<'a> {
    store: &'a SqliteStore,
}

fn db(e: rusqlite::Error) -> StoreError {
    StoreError(e.to_string())
}

fn to_i64(v: u64) -> i64 {
    i64::try_from(v).unwrap_or(i64::MAX)
}

impl<'a> Audit<'a> {
    pub fn new(store: &'a SqliteStore) -> Self {
        Self { store }
    }

    /// Appends a row that no session made (the hub itself, the command line) and returns its id. `outcome` is `sent` for a command
    /// still on its way (see [`Self::finish`]), else what ended it.
    pub fn record(
        &self,
        at_ms: u64,
        who: &str,
        action: &str,
        node: &str,
        outcome: &str,
    ) -> Result<i64, StoreError> {
        self.record_in("", at_ms, who, action, node, outcome)
    }

    /// [`Self::record`] for a row a session made: `session` is its [`session_id`].
    pub fn record_in(
        &self,
        session: &str,
        at_ms: u64,
        who: &str,
        action: &str,
        node: &str,
        outcome: &str,
    ) -> Result<i64, StoreError> {
        self.record_target(
            session,
            at_ms,
            who,
            action,
            outcome,
            &Target {
                node,
                ..Target::default()
            },
        )
    }

    pub(crate) fn record_target(
        &self,
        session: &str,
        at_ms: u64,
        who: &str,
        action: &str,
        outcome: &str,
        target: &Target<'_>,
    ) -> Result<i64, StoreError> {
        // The row and its link in one write transaction (ADR-0086 Amendment B): the lock first, as the chain's head is read.
        let mut conn = self.store.lock()?;
        let tx = crate::store::write_tx(&mut conn).map_err(db)?;
        tx.execute(
            "INSERT INTO audit (at_ms, who, session, action, node, outcome, project_id, agent_id, requested_device_id,
                                forward_id, port)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11)",
            params![to_i64(at_ms), who, session, action, target.node, outcome,
                    target.project_id, target.agent_id, target.requested_device_id,
                    target.forward_id, target.port],
        )
        .map_err(db)?;
        let id = tx.last_insert_rowid();
        crate::audit_chain::link_new_row(&tx, id).map_err(db)?;
        tx.commit().map_err(db)?;
        Ok(id)
    }

    /// Says how a `sent` command ended: `ok` or the error code. A row that is no longer `sent` is left as it is.
    pub fn finish(&self, id: i64, outcome: &str) -> Result<(), StoreError> {
        self.settle(id, outcome, false)
    }

    pub(crate) fn finish_response(
        &self,
        id: i64,
        response: &CommandResponse,
        fresh: bool,
        decision: Option<ApprovalDecision>,
        at_ms: u64,
    ) -> Result<(), StoreError> {
        match &response.result {
            Some(command_response::Result::Ok(_)) => match decision.filter(|_| fresh) {
                Some(decision) => self.settle_approval(id, decision, at_ms),
                None => self.settle(id, "ok", fresh),
            },
            Some(command_response::Result::Err(info)) => self.finish(id, &info.code),
            None => self.finish(id, "ok"),
        }
    }

    fn settle(&self, id: i64, outcome: &str, accepted: bool) -> Result<(), StoreError> {
        let mut conn = self.store.lock()?;
        // A row no longer `sent` (answered already) is left as it is, without taking the write lock.
        let open: Option<String> = conn
            .prepare_cached("SELECT outcome FROM audit WHERE id = ?1")
            .and_then(|mut st| st.query_row([id], |r| r.get(0)).optional())
            .map_err(db)?;
        if open.as_deref() != Some("sent") {
            return Ok(());
        }
        let tx = crate::store::write_tx(&mut conn).map_err(db)?;
        Self::settle_on(&tx, id, outcome, accepted)?;
        tx.commit().map_err(db)
    }

    fn settle_on(
        conn: &rusqlite::Connection,
        id: i64,
        outcome: &str,
        accepted: bool,
    ) -> Result<usize, StoreError> {
        let changed = conn
            .execute(
                "UPDATE audit SET outcome = ?2, signer_verified = (?3 AND requested_device_id != '')
                 WHERE id = ?1 AND outcome = 'sent'",
                params![id, outcome, accepted],
            )
            .map_err(db)?;
        // The one change a row may have is a link of the chain too, in the same transaction (ADR-0086 Amendment B).
        if changed == 1 {
            crate::audit_chain::link_outcome(conn, id).map_err(db)?;
        }
        Ok(changed)
    }

    fn settle_approval(
        &self,
        id: i64,
        decision: ApprovalDecision,
        at_ms: u64,
    ) -> Result<(), StoreError> {
        let mut conn = self.store.lock()?;
        let tx = crate::store::write_tx(&mut conn).map_err(db)?;
        if Self::settle_on(&tx, id, "ok", true)? == 1 {
            let added = tx.execute(
                "INSERT INTO audit (at_ms, who, session, action, node, outcome, project_id, agent_id,
                                    requested_device_id, signer_verified)
                 SELECT ?2, who, session, ?3, node, ?4, project_id, agent_id, requested_device_id,
                        signer_verified FROM audit WHERE id = ?1 AND action = 'ApprovalResolve'
                        AND signer_verified AND agent_id != ''",
                params![id, to_i64(at_ms), decision.action, decision.outcome],
            )
            .map_err(db)?;
            if added == 1 {
                crate::audit_chain::link_new_row(&tx, tx.last_insert_rowid()).map_err(db)?;
            }
        }
        tx.commit().map_err(db)
    }

    /// The newest `limit` rows at or after `since_ms`, oldest first; `who` narrows it to one person.
    pub fn list(
        &self,
        since_ms: u64,
        who: Option<&str>,
        limit: usize,
    ) -> Result<Vec<Entry>, StoreError> {
        let conn = self.store.lock()?;
        let mut st = conn
            .prepare(
                "SELECT id, at_ms, who, session, action, node, outcome,
                        project_id, agent_id, requested_device_id, signer_verified, forward_id, port FROM (
                     SELECT * FROM audit WHERE at_ms >= ?1 AND (?2 IS NULL OR who = ?2) ORDER BY id DESC LIMIT ?3
                 ) ORDER BY id",
            )
            .map_err(db)?;
        let rows = st
            .query_map(
                params![
                    to_i64(since_ms),
                    who,
                    i64::try_from(limit).unwrap_or(i64::MAX)
                ],
                |r| {
                    Ok(Entry {
                        id: r.get(0)?,
                        at_ms: u64::try_from(r.get::<_, i64>(1)?).unwrap_or(0),
                        who: r.get(2)?,
                        session: r.get(3)?,
                        action: r.get(4)?,
                        node: r.get(5)?,
                        outcome: r.get(6)?,
                        project_id: r.get(7)?,
                        agent_id: r.get(8)?,
                        requested_device_id: r.get(9)?,
                        signer_verified: r.get(10)?,
                        forward_id: r.get(11)?,
                        port: u16::try_from(r.get::<_, i64>(12)?).unwrap_or(0),
                    })
                },
            )
            .map_err(db)?;
        rows.collect::<Result<_, _>>().map_err(db)
    }

    /// The outcome of one row (for tests and the page).
    pub fn outcome(&self, id: i64) -> Option<String> {
        let conn = self.store.lock().ok()?;
        conn.query_row("SELECT outcome FROM audit WHERE id = ?1", [id], |r| {
            r.get(0)
        })
        .optional()
        .ok()?
    }
}

/// One row as JSON.
/// A short id of a session for the audit trail: the first 6 hex digits of its token's hash. It tells two sessions apart on the page
/// and says nothing about the token (L16).
pub fn session_id(token_hash: &[u8]) -> String {
    token_hash
        .iter()
        .take(3)
        .map(|b| format!("{b:02x}"))
        .collect()
}

pub fn json_value(e: &Entry) -> serde_json::Value {
    serde_json::json!({
        "id": e.id, "at_ms": e.at_ms, "who": e.who, "session": e.session, "action": e.action, "node": e.node, "outcome": e.outcome,
        "project_id": e.project_id, "agent_id": e.agent_id, "requested_device_id": e.requested_device_id,
        "signer_device_id": if e.signer_verified { e.requested_device_id.as_str() } else { "" },
        "forward_id": e.forward_id, "port": e.port,
    })
}

/// One row as a JSON line (`agora hub audit export`).
pub fn json_line(e: &Entry) -> String {
    json_value(e).to_string()
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests {
    use super::*;

    #[test]
    fn approval_decisions_settle_with_the_command_and_export_only_the_category() {
        use agora_protocol::v1::{self, event::Body};

        let mut view = View::default();
        for body in [
            Body::AgentStarted(v1::AgentStarted {
                agent_id: "agent-1".into(),
                node_id: "machine".into(),
                project_id: "project".into(),
                ..Default::default()
            }),
            Body::ApprovalRequested(v1::ApprovalRequested {
                approval_id: "ask".into(),
                agent_id: "agent-1".into(),
                action: "Run_Command PRIVATE_ACTION_SUFFIX".into(),
                detail: "PRIVATE_REQUEST_DETAIL".into(),
                ..Default::default()
            }),
        ] {
            view.apply(&v1::Event {
                producer_id: "machine".into(),
                body: Some(body),
                ..Default::default()
            });
        }
        let store = SqliteStore::open_in_memory().unwrap();
        let audit = Audit::new(&store);
        let ok = CommandResponse {
            result: Some(command_response::Result::Ok(v1::CommandOk::default())),
            ..Default::default()
        };
        let rejected = CommandResponse {
            result: Some(command_response::Result::Err(v1::ErrorInfo {
                code: "approval.signature_invalid".into(),
                ..Default::default()
            })),
            ..Default::default()
        };
        for (approved, scope, fresh, resp, expected) in [
            (true, ApprovalScope::Once, true, &ok, Some("allowed_once")),
            (
                true,
                ApprovalScope::Always,
                true,
                &ok,
                Some("allowed_always"),
            ),
            (
                true,
                ApprovalScope::Unspecified,
                true,
                &ok,
                Some("allowed_once"),
            ),
            (false, ApprovalScope::Unspecified, true, &ok, Some("denied")),
            (true, ApprovalScope::Always, false, &ok, None),
            (true, ApprovalScope::Once, true, &rejected, None),
            (
                true,
                ApprovalScope::Once,
                true,
                &CommandResponse::default(),
                None,
            ),
        ] {
            let cmd = C::ApprovalResolve(ApprovalResolve {
                approval_id: "ask".into(),
                approved,
                scope: scope as i32,
                signer_device_id: "browser".into(),
                signature: b"PRIVATE_SIGNATURE".to_vec(),
                ..Default::default()
            });
            assert!(Target::for_command("other", Some(&cmd), &view)
                .approval_decision
                .is_none());
            let target = Target::for_command("machine", Some(&cmd), &view);
            let id = audit
                .record_target("abc123", 10, "eda", "ApprovalResolve", "sent", &target)
                .unwrap();
            for _ in 0..2 {
                audit
                    .finish_response(id, resp, fresh, target.approval_decision, 20)
                    .unwrap();
            }
            let rows = audit.list(0, Some("eda"), 1).unwrap();
            let entry = &rows[0];
            if let Some(expected) = expected {
                assert_eq!(
                    (
                        entry.at_ms,
                        entry.who.as_str(),
                        entry.session.as_str(),
                        entry.node.as_str(),
                        entry.project_id.as_str(),
                        entry.agent_id.as_str()
                    ),
                    (20, "eda", "abc123", "machine", "project", "agent-1")
                );
                let row = json_value(entry);
                assert_eq!(row["action"], "approval.decision.run");
                assert_eq!(row["outcome"], expected);
                assert_eq!(row["signer_device_id"], "browser");
                assert!(!json_line(entry).contains("PRIVATE_"));
            } else {
                assert_eq!(entry.id, id);
            }
            assert_ne!(audit.outcome(id).as_deref(), Some("sent"));
        }
        let rows = audit.list(0, None, 100).unwrap();
        assert_eq!(
            rows.iter()
                .filter(|row| row.action == "approval.decision.run")
                .count(),
            4
        );
        assert_eq!(
            rows.iter()
                .filter(|row| row.action == "ApprovalResolve")
                .count(),
            7
        );
    }

    #[test]
    fn approval_command_remains_sent_if_its_decision_row_cannot_be_written() {
        let store = SqliteStore::open_in_memory().unwrap();
        let audit = Audit::new(&store);
        let id = audit
            .record_target(
                "abc123",
                10,
                "eda",
                "ApprovalResolve",
                "sent",
                &Target {
                    node: "machine",
                    agent_id: "agent".into(),
                    requested_device_id: "browser".into(),
                    ..Target::default()
                },
            )
            .unwrap();
        store
            .lock()
            .unwrap()
            .execute_batch(
                "CREATE TRIGGER reject_decision BEFORE INSERT ON audit
             WHEN NEW.action = 'approval.decision.edit'
             BEGIN SELECT RAISE(ABORT, 'fixture write failure'); END;",
            )
            .unwrap();
        let decision = ApprovalDecision::new(
            "write_file",
            &ApprovalResolve {
                approved: true,
                ..ApprovalResolve::default()
            },
        )
        .unwrap();
        assert!(audit.settle_approval(id, decision, 20).is_err());
        assert_eq!(audit.outcome(id).as_deref(), Some("sent"));
        assert_eq!(audit.list(0, None, 10).unwrap().len(), 1);
    }

    #[test]
    fn command_targets_cover_each_resource_and_signed_request_ids() {
        use agora_protocol::v1::{self, event::Body};

        let mut view = View::default();
        for (node, body) in [
            (
                "n1",
                Body::AgentStarted(v1::AgentStarted {
                    agent_id: "a".into(),
                    node_id: "n1".into(),
                    project_id: "agent-project".into(),
                    ..Default::default()
                }),
            ),
            (
                "n2",
                Body::AgentStarted(v1::AgentStarted {
                    agent_id: "unseen".into(),
                    node_id: "n2".into(),
                    project_id: "other-machine".into(),
                    ..Default::default()
                }),
            ),
            (
                "n1",
                Body::TerminalOpened(v1::TerminalOpened {
                    terminal_id: "t".into(),
                    agent_id: "a".into(),
                    ..Default::default()
                }),
            ),
            (
                "n1",
                Body::ApprovalRequested(v1::ApprovalRequested {
                    approval_id: "ap".into(),
                    agent_id: "a".into(),
                    ..Default::default()
                }),
            ),
            (
                "n1",
                Body::WorkspaceRegistered(v1::WorkspaceRegistered {
                    workspace_id: "w".into(),
                    project_id: "workspace-project".into(),
                    ..Default::default()
                }),
            ),
            (
                "n1",
                Body::CheckoutDiscovered(v1::CheckoutDiscovered {
                    checkout_id: "c".into(),
                    project_id: "checkout-project".into(),
                    ..Default::default()
                }),
            ),
            (
                "n1",
                Body::WorktreeCreated(v1::WorktreeCreated {
                    worktree_id: "wt".into(),
                    checkout_id: "c".into(),
                    ..Default::default()
                }),
            ),
        ] {
            view.apply(&v1::Event {
                producer_id: node.into(),
                body: Some(body),
                ..Default::default()
            });
        }

        // The local agent and project ids are separate from the node; the device is a request claim here.
        let cases = [
            (C::TerminalOpen(v1::TerminalOpen::default()), ("", "", "")),
            (C::GrantRevoke(v1::GrantRevoke::default()), ("", "", "")),
            (C::PreviewOpen(v1::PreviewOpen::default()), ("", "", "")),
            (
                C::TaskUpdate(v1::TaskUpdate {
                    project_id: "sent-project".into(),
                    ..Default::default()
                }),
                ("sent-project", "", ""),
            ),
            (
                C::TaskDispatch(v1::TaskDispatch {
                    project_id: "sent-project".into(),
                    agent_id: "a".into(),
                    ..Default::default()
                }),
                ("sent-project", "a", ""),
            ),
            (
                C::AgentLaunch(v1::AgentLaunch {
                    project_id: "launch-project".into(),
                    authorization: Some(v1::DirectoryAuthorization {
                        device_id: "launch-device".into(),
                        ..Default::default()
                    }),
                    ..Default::default()
                }),
                ("launch-project", "", "launch-device"),
            ),
            (
                C::GrantCreate(v1::GrantCreate {
                    scope: "agent:a".into(),
                    signer_device_id: "grant-device".into(),
                    ..Default::default()
                }),
                ("agent-project", "a", "grant-device"),
            ),
            (
                C::ApprovalResolve(v1::ApprovalResolve {
                    approval_id: "ap".into(),
                    signer_device_id: "approval-device".into(),
                    ..Default::default()
                }),
                ("agent-project", "a", "approval-device"),
            ),
            (
                C::TerminalInput(v1::TerminalInput {
                    terminal_id: "t".into(),
                    ..Default::default()
                }),
                ("agent-project", "a", ""),
            ),
            (
                C::WorkspaceQuery(v1::WorkspaceQuery {
                    workspace_id: "w".into(),
                    ..Default::default()
                }),
                ("workspace-project", "", ""),
            ),
            (
                C::FilesRead(v1::FilesRead {
                    worktree_id: "wt".into(),
                    ..Default::default()
                }),
                ("checkout-project", "", ""),
            ),
            (
                C::WorktreeCreate(v1::WorktreeCreate {
                    checkout_id: "c".into(),
                    ..Default::default()
                }),
                ("checkout-project", "", ""),
            ),
            (
                C::TerminalInput(v1::TerminalInput {
                    terminal_id: "missing".into(),
                    ..Default::default()
                }),
                ("", "", ""),
            ),
            (
                C::AgentStop(v1::AgentStop {
                    agent_id: "unseen".into(),
                    ..Default::default()
                }),
                ("", "unseen", ""),
            ),
        ];
        for (command, expected) in cases {
            let target = Target::for_command("n1", Some(&command), &view);
            assert_eq!(target.node, "n1");
            assert_eq!(
                (
                    target.project_id.as_str(),
                    target.agent_id.as_str(),
                    target.requested_device_id.as_str()
                ),
                expected,
                "{command:?}",
            );
        }
        let no_command = Target::for_command("n1", None, &view);
        assert_eq!(no_command.node, "n1");
        assert!(
            no_command.project_id.is_empty()
                && no_command.agent_id.is_empty()
                && no_command.requested_device_id.is_empty()
        );
    }

    #[test]
    fn audit_identifier_limits_count_utf8_bytes_and_reject_controls() {
        let at_limit = "é".repeat(128);
        assert_eq!(bounded_id(&at_limit), at_limit);
        assert_eq!(bounded_id(&format!("{at_limit}x")), "");
        assert_eq!(bounded_id(&"a".repeat(257)), "");
        assert_eq!(bounded_id("agent\nalpha"), "");
        assert_eq!(bounded_id("agent\u{0085}alpha"), "");
    }

    #[test]
    fn rows_are_appended_finished_once_and_never_edited_or_deleted() {
        let store = SqliteStore::open_in_memory().unwrap();
        let audit = Audit::new(&store);
        let a = audit
            .record(10, "owner", "AgentStop", "n1", "sent")
            .unwrap();
        let b = audit.record(11, "eda", "sign_in", "", "ok").unwrap();
        audit.finish(a, "ok").unwrap();
        audit.finish(a, "node.timeout").unwrap(); // already finished: unchanged
        assert_eq!(audit.outcome(a).as_deref(), Some("ok"));
        assert_eq!(audit.list(0, None, 10).unwrap().len(), 2);
        assert_eq!(audit.list(0, Some("eda"), 10).unwrap()[0].id, b);
        assert_eq!(audit.list(11, None, 10).unwrap().len(), 1);
        assert_eq!(
            audit.list(0, None, 1).unwrap()[0].id,
            b,
            "the newest rows win the limit"
        );
        let conn = store.lock().unwrap();
        assert!(conn.execute("DELETE FROM audit", []).is_err());
        assert!(conn
            .execute("UPDATE audit SET project_id = 'other'", [])
            .is_err());
        assert!(conn
            .execute("UPDATE audit SET signer_verified = 1", [])
            .is_err());
        assert!(conn.execute("UPDATE audit SET who = 'x'", []).is_err());
        assert!(conn
            .execute("UPDATE audit SET outcome = 'x' WHERE id = 1", [])
            .is_err());
    }

    /// ADR-0088: a preview entry's row names the forward and its port (none for a refused entry), fixed like the rest; other rows
    /// name neither.
    #[test]
    fn a_preview_entry_row_names_the_forward_and_its_port() {
        let store = SqliteStore::open_in_memory().unwrap();
        let audit = Audit::new(&store);
        audit
            .record_target(
                "abc123",
                10,
                "eda",
                "preview.enter",
                "ok",
                &Target::of_preview("n1", "fw-1", 5173),
            )
            .unwrap();
        audit
            .record_target(
                "abc123",
                11,
                "eda",
                "preview.enter",
                "preview.unknown",
                &Target::of_preview("n1", "fw-2", 0),
            )
            .unwrap();
        audit
            .record(12, "owner", "AgentStop", "n1", "sent")
            .unwrap();
        let rows: Vec<_> = audit.list(0, None, 10).unwrap();
        let json: Vec<_> = rows.iter().map(json_value).collect();
        assert_eq!(
            (json[0]["forward_id"].as_str(), json[0]["port"].as_u64()),
            (Some("fw-1"), Some(5173))
        );
        assert_eq!(json[0]["node"], "n1");
        assert_eq!(
            (json[1]["forward_id"].as_str(), json[1]["port"].as_u64()),
            (Some("fw-2"), Some(0))
        );
        assert_eq!(
            (json[2]["forward_id"].as_str(), json[2]["port"].as_u64()),
            (Some(""), Some(0))
        );
        let conn = store.lock().unwrap();
        assert!(conn
            .execute("UPDATE audit SET port = 1 WHERE id = 3", [])
            .is_err());
        assert!(conn
            .execute("UPDATE audit SET forward_id = 'x' WHERE id = 3", [])
            .is_err());
        // The outcome of a `sent` row still settles.
        drop(conn);
        audit.finish(3, "ok").unwrap();
        assert_eq!(audit.outcome(3).as_deref(), Some("ok"));
    }
}
