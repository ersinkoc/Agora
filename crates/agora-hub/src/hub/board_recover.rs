//! ADR-0039 Amendment E: the hub's side of recovering one damaged shared board. Recovery is taken only while the project's saved
//! board is one the hub refuses to restore (85d50b2ca keeps such a record untouched and answers `board.unavailable`): the record is
//! then probed alone, as F2420 probes an old spelling's board, and nothing is loaded or written by the probe. Who may ask (the owner
//! of the whole hub) is decided by the command, `CommandRequest.board_recover` ([`Hub::board_recover_command`]).

use super::*;
use crate::board_recover::{self as recover, Asker, Chunk, RecoverError, SetAside};
use agora_protocol::{Error, ErrorCode};

/// Longest project id a `BoardRecover` names (a project id is at most this anywhere it is checked).
const MAX_PROJECT_BYTES: usize = 256;

/// ADR-0039 Amendment F (t-6750): how long a refused-board verdict given to a member, a viewer or a scoped owner is reused. The parse
/// that decides it runs under the hub lock on a record that may be several MB, and any such person may ask on every request.
const REFUSED_NOTICE_TTL_MS: u64 = 10_000;
/// The most verdicts kept at once; past it a fresh one is given but not kept (grants name few projects, so this is never reached).
const REFUSED_NOTICE_MAX: usize = 512;

impl RecoverError {
    /// The audit row's outcome for a refusal: the error code the command answers with.
    pub(crate) fn outcome(&self) -> &'static str {
        match self {
            Self::NotNeeded => "board.recover_not_needed",
            Self::Mismatch => "board.recover_mismatch",
            Self::Offset => "protocol.invalid_message",
            Self::Store(_) => "internal",
        }
    }

    /// The command's error, naming the project as the hub keeps it (folded).
    fn error(&self, project: &str) -> Error {
        match self {
            Self::NotNeeded => {
                Error::new(ErrorCode::BoardRecoverNotNeeded).with("project_id", project)
            }
            Self::Mismatch => {
                Error::new(ErrorCode::BoardRecoverMismatch).with("project_id", project)
            }
            Self::Offset => Error::new(ErrorCode::ProtocolInvalidMessage).with("field", "offset"),
            Self::Store(_) => Error::new(ErrorCode::Internal).with("incident_id", "board-recover"),
        }
    }
}

impl Hub {
    /// ADR-0039 Amendment E: whether `project`'s saved board is one this hub refuses to restore, so its owner may recover it. `false`
    /// for a board that is loaded, one that would load, and a project with no saved board. The id is folded first, as a board call
    /// folds it (ADR-0115): a board left under an old spelling for a downgrade is never the one recovered (agent-193's review).
    pub fn saved_board_refused(&self, project: &str, now_ms: u64) -> Result<bool, StoreError> {
        let project = agora_core::fold_project_id(project);
        let g = self.lock();
        self.refused_under(&g, &project, now_ms)
    }

    /// [`Self::saved_board_refused`] under the hub lock the caller holds, so no restore runs between the answer and what follows.
    fn refused_under(&self, g: &Inner, project: &str, now_ms: u64) -> Result<bool, StoreError> {
        if self.boards.has(project) {
            return Ok(false);
        }
        let Some(bytes) = self.store.setting(&format!("board.{project}"))? else {
            return Ok(false);
        };
        Ok(super::stream::refused_spelling(project, &bytes, now_ms, &g.view.node_starts).is_some())
    }

    /// EXPORT: the chunk of the refused record from `offset` ([`recover::export`]). The first chunk (offset 0) is audited,
    /// `BoardRecoverExport[project=…,bytes=…]`, with its outcome; a first chunk whose row cannot be written is not given (`internal`,
    /// even for a refusal). `project` is folded first, as in [`Self::saved_board_refused`].
    pub(crate) fn board_recover_export(
        &self,
        project: &str,
        offset: u64,
        asker: &Asker<'_>,
        now_ms: u64,
    ) -> Result<Chunk, RecoverError> {
        let project = agora_core::fold_project_id(project);
        let project = project.as_ref();
        let answer = {
            let g = self.lock();
            match self.refused_under(&g, project, now_ms) {
                Ok(true) => recover::export(&self.store, project, offset),
                Ok(false) => Err(RecoverError::NotNeeded),
                Err(e) => Err(RecoverError::Store(e)),
            }
        };
        if offset != 0 {
            return answer;
        }
        let (bytes, outcome) = match &answer {
            Ok(chunk) => (chunk.total_bytes, "ok"),
            Err(e) => (0, e.outcome()),
        };
        recover::audit_export(&self.store, asker, project, bytes, outcome, now_ms)?;
        answer
    }

    /// STATUS (Amendment E's note): the refused record's length and SHA-256, read only and not audited, so the owner's window can tell
    /// which board to offer the recovery for. `project` is folded first, as in [`Self::saved_board_refused`].
    pub(crate) fn board_recover_status(
        &self,
        project: &str,
        now_ms: u64,
    ) -> Result<(u64, String), RecoverError> {
        let project = agora_core::fold_project_id(project);
        let project = project.as_ref();
        let g = self.lock();
        match self.refused_under(&g, project, now_ms) {
            Ok(true) => recover::export(&self.store, project, 0).map(|c| (c.total_bytes, c.sha256)),
            Ok(false) => Err(RecoverError::NotNeeded),
            Err(e) => Err(RecoverError::Store(e)),
        }
    }

    /// ADR-0039 Amendment E: `BoardRecover`, answered by the hub itself for the owner of the whole hub only; a member, a viewer and a
    /// scoped owner get `auth.forbidden` before anything else is looked at, and a request aimed at a machine, an action this hub does
    /// not know or a project id that is empty, too long or holds a control character is refused (`protocol.invalid_message`); a
    /// well-formed id with no refused board is `board.recover_not_needed`. A RESET refused for any reason is audited, as
    /// [`Self::board_recover_reset`] audits its own refusals. `None`: not a `BoardRecover`. The caller answers a RESET once a standby
    /// holds it (`after_standby`, action `BoardRecover`).
    pub(crate) fn board_recover_command(
        &self,
        who: &crate::users::Access,
        scope: Option<&crate::scope::Scope>,
        req: &v1::CommandRequest,
        now_ms: u64,
    ) -> Option<v1::CommandResponse> {
        use v1::command_response::Result as R;
        let Some(v1::command_request::Command::BoardRecover(r)) = &req.command else {
            return None;
        };
        let result = match self.board_recover_answer(who, scope, &req.target_node, r, now_ms) {
            Ok(ok) => R::Ok(v1::CommandOk {
                result: Some(v1::command_ok::Result::BoardRecover(ok)),
            }),
            Err(e) => R::Err(e.to_info()),
        };
        Some(v1::CommandResponse {
            request_id: req.request_id.clone(),
            result: Some(result),
        })
    }

    fn board_recover_answer(
        &self,
        who: &crate::users::Access,
        scope: Option<&crate::scope::Scope>,
        target_node: &str,
        r: &v1::BoardRecover,
        now_ms: u64,
    ) -> Result<v1::BoardRecoverResult, Error> {
        use v1::BoardRecoverAction as A;
        let action = A::try_from(r.action).ok();
        let asker = Asker {
            who: &who.user,
            session: &who.session,
        };
        let refused = |e: Error| {
            if action == Some(A::Reset) {
                // An id beyond the bound is not folded at all (a caller could send one the size of a frame); the row names none.
                let project = if r.project_id.len() > MAX_PROJECT_BYTES {
                    std::borrow::Cow::Borrowed("")
                } else {
                    agora_core::fold_project_id(&r.project_id)
                };
                if let Err(audit) = recover::audit_refused_reset(
                    &self.store,
                    &asker,
                    &project,
                    e.code.as_str(),
                    now_ms,
                ) {
                    // The refusal stands either way; operational log, not UI text.
                    crate::log_line!("board recover: refusal not audited: {}", audit.0);
                }
            }
            Err(e)
        };
        if !(who.role == crate::users::Role::Owner && who.projects.is_none()) {
            // Amendment F: STATUS alone, inside a grant, says only whether the board is refused (never its size or hash).
            if action == Some(A::Status) && target_node.is_empty() {
                if let Some(answer) = self.refused_notice_answer(scope, &r.project_id, now_ms) {
                    return answer;
                }
            }
            return refused(Error::new(ErrorCode::AuthForbidden).with("action", "BoardRecover"));
        }
        if !target_node.is_empty() {
            return refused(
                Error::new(ErrorCode::ProtocolInvalidMessage).with("field", "target_node"),
            );
        }
        if r.project_id.is_empty()
            || r.project_id.len() > MAX_PROJECT_BYTES
            || r.project_id.chars().any(char::is_control)
        {
            return refused(
                Error::new(ErrorCode::ProtocolInvalidMessage).with("field", "project_id"),
            );
        }
        let project = agora_core::fold_project_id(&r.project_id);
        let project = project.as_ref();
        let answer = match action {
            Some(A::Export) => self
                .board_recover_export(project, r.offset, &asker, now_ms)
                .map(|c| v1::BoardRecoverResult {
                    total_bytes: c.total_bytes,
                    sha256: c.sha256,
                    chunk: c.chunk,
                    next_offset: c.next_offset,
                    ..Default::default()
                }),
            // Audited by the reset itself, its refusals included.
            Some(A::Reset) => self
                .board_recover_reset(project, &r.expected_sha256, &asker, now_ms)
                .map(|s| v1::BoardRecoverResult {
                    kept_copies: s.kept_copies,
                    set_aside_at_ms: s.set_aside_at_ms,
                    ..Default::default()
                }),
            Some(A::Status) => {
                self.board_recover_status(project, now_ms)
                    .map(|(total_bytes, sha256)| v1::BoardRecoverResult {
                        total_bytes,
                        sha256,
                        ..Default::default()
                    })
            }
            Some(A::Unspecified) | None => {
                return Err(Error::new(ErrorCode::ProtocolInvalidMessage).with("field", "action"))
            }
        };
        answer.map_err(|e| e.error(project))
    }

    /// ADR-0039 Amendment F (t-6750): a member's, a viewer's or a scoped owner's STATUS. `None`: not theirs to ask (no scope, an id that
    /// is empty, too long or holds a control character, or a project outside their grant): the caller answers `auth.forbidden`, so no
    /// one learns that a board they cannot see exists. Inside the grant the answer is an error that holds only the project id:
    /// `board.unavailable` while the saved board is refused, `board.recover_not_needed` otherwise. Nothing of the record leaves the hub.
    fn refused_notice_answer(
        &self,
        scope: Option<&crate::scope::Scope>,
        project_id: &str,
        now_ms: u64,
    ) -> Option<Result<v1::BoardRecoverResult, Error>> {
        if project_id.is_empty()
            || project_id.len() > MAX_PROJECT_BYTES
            || project_id.chars().any(char::is_control)
        {
            return None;
        }
        let scope = scope?;
        let project = agora_core::fold_project_id(project_id);
        if !scope.has_shared_project(&project) {
            return None;
        }
        let refused = match self.refused_notice(&project, now_ms) {
            Ok(refused) => refused,
            Err(_) => {
                return Some(Err(
                    Error::new(ErrorCode::Internal).with("incident_id", "board-recover")
                ))
            }
        };
        Some(Err(if refused {
            Error::new(ErrorCode::BoardUnavailable).with("project_id", project.as_ref())
        } else {
            Error::new(ErrorCode::BoardRecoverNotNeeded).with("project_id", project.as_ref())
        }))
    }

    /// The verdict [`Self::saved_board_refused`] would give, reused for [`REFUSED_NOTICE_TTL_MS`]. Only the notice path reads or fills it
    /// (the owner's STATUS, EXPORT and RESET always look at the record); a RESET forgets its project's entry, so a recovered board
    /// stops answering "unavailable" at once, and any other change is seen within the time-to-live.
    fn refused_notice(&self, project: &str, now_ms: u64) -> Result<bool, StoreError> {
        let key = agora_core::fold_project_id(project).into_owned();
        {
            let kept = self
                .refused_notice
                .lock()
                .unwrap_or_else(|e| e.into_inner());
            if let Some((at, refused)) = kept.get(&key) {
                if now_ms.saturating_sub(*at) < REFUSED_NOTICE_TTL_MS && *at <= now_ms {
                    return Ok(*refused);
                }
            }
        }
        // Read and kept under the hub lock, as RESET forgets it, so a verdict read before a reset is never stored after it.
        let g = self.lock();
        let refused = self.refused_under(&g, &key, now_ms)?;
        let mut kept = self
            .refused_notice
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        kept.retain(|_, (at, _)| {
            now_ms.saturating_sub(*at) < REFUSED_NOTICE_TTL_MS && *at <= now_ms
        });
        if kept.len() < REFUSED_NOTICE_MAX {
            kept.insert(key, (now_ms, refused));
        }
        drop(g);
        Ok(refused)
    }

    /// RESET: sets the refused record aside and starts the project's board afresh ([`recover::reset`], whose transaction writes the
    /// audit row). Checked and done under the hub lock, so no restore or board call runs in between. A refusal is audited too,
    /// `BoardRecoverReset[project=…]` with its code. The project's next board use finds no saved board and starts empty. `project` is
    /// folded first, as in [`Self::saved_board_refused`].
    pub(crate) fn board_recover_reset(
        &self,
        project: &str,
        expected_sha256: &str,
        asker: &Asker<'_>,
        now_ms: u64,
    ) -> Result<SetAside, RecoverError> {
        let project = agora_core::fold_project_id(project);
        let project = project.as_ref();
        let answer = {
            let g = self.lock();
            match self.refused_under(&g, project, now_ms) {
                Ok(true) => {
                    let done = recover::reset(&self.store, project, expected_sha256, now_ms, asker);
                    if done.is_ok() {
                        // Amendment F: a recovered board stops answering "unavailable" to the others at once.
                        self.refused_notice
                            .lock()
                            .unwrap_or_else(|e| e.into_inner())
                            .remove(project);
                    }
                    done
                }
                Ok(false) => Err(RecoverError::NotNeeded),
                Err(e) => Err(RecoverError::Store(e)),
            }
        };
        if let Err(e) = &answer {
            if let Err(audit) =
                recover::audit_refused_reset(&self.store, asker, project, e.outcome(), now_ms)
            {
                // The refusal stands either way; operational log, not UI text.
                crate::log_line!("board recover: {project}: refusal not audited: {}", audit.0);
            }
        }
        answer
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;
    use serde_json::json;

    const OWNER: Asker<'static> = Asker {
        who: "owner",
        session: "s-1",
    };

    /// Two machines with a checkout of `p` and an agent there, so `p` is a shared project.
    fn connected_hub() -> Hub {
        let store = SqliteStore::open_in_memory().unwrap();
        for node in ["alpha", "beta"] {
            let bodies = [
                Body::NodeOnline(v1::NodeOnline {
                    node_id: node.into(),
                    ..Default::default()
                }),
                Body::CheckoutDiscovered(v1::CheckoutDiscovered {
                    checkout_id: "c".into(),
                    node_id: node.into(),
                    project_id: "p".into(),
                    path: "/project".into(),
                }),
                Body::AgentStarted(v1::AgentStarted {
                    agent_id: "a".into(),
                    node_id: node.into(),
                    project_id: "p".into(),
                    kind: "fixture".into(),
                    ..Default::default()
                }),
            ];
            for (i, body) in bodies.into_iter().enumerate() {
                let event = Event {
                    producer_id: node.into(),
                    seq: i as u64 + 1,
                    at_ms: 1000,
                    body: Some(body),
                };
                store
                    .append(node, event.seq, event.at_ms, &event.encode_to_vec())
                    .unwrap();
            }
        }
        let hub = Hub::open(store).unwrap();
        for node in ["alpha", "beta"] {
            hub.node_link_opened(node, Vec::new(), 2000).unwrap();
        }
        for node in ["alpha", "beta"] {
            hub.board_join_settled(node, "p");
        }
        hub
    }

    /// A board the restore refuses (a field the board cannot read), as in 85d50b2ca's test.
    fn damaged() -> Vec<u8> {
        json!({
            "next": 2,
            "tasks": [
                {"id": "t-1", "title": "saved task", "detail": "", "depends_on": [], "done": false, "fields": [256]}
            ],
            "leases": []
        })
        .to_string()
        .into_bytes()
    }

    fn healthy() -> Vec<u8> {
        json!({
            "next": 2,
            "tasks": [{"id": "t-1", "title": "saved task", "detail": "", "depends_on": [], "done": false}],
            "leases": []
        })
        .to_string()
        .into_bytes()
    }

    fn create(hub: &Hub) -> crate::board::Verdict {
        let call = v1::BoardCall {
            from_agent: "a".into(),
            project_id: "p".into(),
            tool: "task_create".into(),
            arguments_json: json!({"title": "new task", "detail": ""}).to_string(),
            ..Default::default()
        };
        hub.board_call("alpha", &call, 2002).verdict
    }

    fn audit(hub: &Hub) -> Vec<(String, String)> {
        let conn = hub.store().lock().unwrap();
        let mut st = conn
            .prepare(
                "SELECT action, outcome FROM audit WHERE action LIKE 'BoardRecover%' ORDER BY id",
            )
            .unwrap();
        let rows = st.query_map([], |r| Ok((r.get(0)?, r.get(1)?))).unwrap();
        rows.collect::<Result<_, _>>().unwrap()
    }

    #[test]
    fn only_a_refused_saved_board_is_recovered() {
        let hub = connected_hub();
        assert!(
            !hub.saved_board_refused("p", 2001).unwrap(),
            "no saved board"
        );
        assert!(matches!(
            hub.board_recover_export("p", 0, &OWNER, 2001),
            Err(RecoverError::NotNeeded)
        ));
        hub.store().set_setting("board.p", &healthy()).unwrap();
        assert!(
            !hub.saved_board_refused("p", 2001).unwrap(),
            "one that reads"
        );
        assert!(matches!(
            hub.board_recover_reset("p", &recover::sha256_hex(&healthy()), &OWNER, 2001),
            Err(RecoverError::NotNeeded)
        ));
        assert_eq!(hub.store().setting("board.p").unwrap(), Some(healthy()));
        assert_eq!(
            audit(&hub),
            vec![
                (
                    "BoardRecoverExport[project=p,bytes=0]".to_string(),
                    "board.recover_not_needed".to_string()
                ),
                (
                    "BoardRecoverReset[project=p]".to_string(),
                    "board.recover_not_needed".to_string()
                ),
            ]
        );
    }

    /// agent-193's review: an id in an older spelling recovers the folded project's board, and the record left under that spelling
    /// for a downgrade (refused too, when probed alone) is never exported or set aside.
    #[test]
    fn an_old_spelling_recovers_the_folded_board_and_leaves_its_own_record() {
        let hub = connected_hub();
        let old = "github.com/o/Repo#abc";
        let folded = agora_core::fold_project_id(old).into_owned();
        assert_ne!(folded, old);
        let left = b"{\"left\": \"for a downgrade\"}".to_vec();
        hub.store()
            .set_setting(&format!("board.{folded}"), &damaged())
            .unwrap();
        hub.store()
            .set_setting(&format!("board.{old}"), &left)
            .unwrap();
        assert!(hub.saved_board_refused(old, 2001).unwrap());
        let chunk = hub.board_recover_export(old, 0, &OWNER, 2001).unwrap();
        assert_eq!(chunk.chunk, damaged());
        hub.board_recover_reset(old, &chunk.sha256, &OWNER, 2002)
            .unwrap();
        assert_eq!(
            hub.store().setting(&format!("board.{folded}")).unwrap(),
            None
        );
        assert_eq!(
            recover::set_aside_copies(hub.store(), &folded).unwrap(),
            vec![(2002, damaged())]
        );
        assert_eq!(
            hub.store().setting(&format!("board.{old}")).unwrap(),
            Some(left)
        );
        assert!(recover::set_aside_copies(hub.store(), old)
            .unwrap()
            .is_empty());
        let rows = audit(&hub);
        assert_eq!(
            rows[0].0,
            format!(
                "BoardRecoverExport[project={folded},bytes={}]",
                damaged().len()
            )
        );
        assert!(rows[1]
            .0
            .starts_with(&format!("BoardRecoverReset[project={folded},sha256=")));
    }

    #[test]
    fn a_refused_board_is_exported_then_reset_and_the_project_starts_empty() {
        let hub = connected_hub();
        hub.store().set_setting("board.p", &damaged()).unwrap();
        hub.store().set_setting("board.other", &healthy()).unwrap();
        assert!(matches!(
            create(&hub),
            crate::board::Verdict::Invalid(e) if e.code == agora_protocol::ErrorCode::BoardUnavailable
        ));
        assert!(hub.saved_board_refused("p", 2003).unwrap());
        assert!(!hub.saved_board_refused("other", 2003).unwrap());

        let chunk = hub.board_recover_export("p", 0, &OWNER, 2003).unwrap();
        assert_eq!(chunk.chunk, damaged());
        assert_eq!(chunk.sha256, recover::sha256_hex(&damaged()));
        assert!(matches!(
            hub.board_recover_reset("p", &recover::sha256_hex(b"stale"), &OWNER, 2004),
            Err(RecoverError::Mismatch)
        ));
        assert_eq!(hub.store().setting("board.p").unwrap(), Some(damaged()));

        let done = hub
            .board_recover_reset("p", &chunk.sha256, &OWNER, 2005)
            .unwrap();
        assert_eq!(done.kept_copies, 1);
        assert_eq!(hub.store().setting("board.p").unwrap(), None);
        assert_eq!(
            recover::set_aside_copies(hub.store(), "p").unwrap(),
            vec![(2005, damaged())]
        );
        assert_eq!(hub.store().setting("board.other").unwrap(), Some(healthy()));
        assert!(!hub.saved_board_refused("p", 2006).unwrap());
        // The next board use starts with an empty board.
        assert!(matches!(
            create(&hub),
            crate::board::Verdict::Done {
                is_error: false,
                ..
            }
        ));
        let rows = audit(&hub);
        assert_eq!(rows.len(), 3);
        assert_eq!(
            rows[0].0,
            format!("BoardRecoverExport[project=p,bytes={}]", damaged().len())
        );
        assert_eq!(
            rows[1],
            (
                "BoardRecoverReset[project=p]".into(),
                "board.recover_mismatch".into()
            )
        );
        assert!(rows[2].0.starts_with("BoardRecoverReset[project=p,sha256="));
        assert_eq!(rows[2].1, "ok");
    }

    fn owner() -> crate::users::Access {
        crate::users::Access {
            role: crate::users::Role::Owner,
            user: "owner".into(),
            projects: None,
            session: "s-1".into(),
            session_key: None,
        }
    }

    fn recover_request(action: v1::BoardRecoverAction, project: &str) -> v1::CommandRequest {
        v1::CommandRequest {
            request_id: "r".into(),
            command: Some(v1::command_request::Command::BoardRecover(
                v1::BoardRecover {
                    project_id: project.into(),
                    action: action as i32,
                    ..Default::default()
                },
            )),
            ..Default::default()
        }
    }

    fn ask(
        hub: &Hub,
        who: &crate::users::Access,
        req: &v1::CommandRequest,
    ) -> Result<v1::BoardRecoverResult, agora_protocol::v1::ErrorInfo> {
        ask_in(hub, who, None, req)
    }

    fn ask_in(
        hub: &Hub,
        who: &crate::users::Access,
        scope: Option<&crate::scope::Scope>,
        req: &v1::CommandRequest,
    ) -> Result<v1::BoardRecoverResult, agora_protocol::v1::ErrorInfo> {
        ask_at(hub, who, scope, req, 2003)
    }

    fn ask_at(
        hub: &Hub,
        who: &crate::users::Access,
        scope: Option<&crate::scope::Scope>,
        req: &v1::CommandRequest,
        now_ms: u64,
    ) -> Result<v1::BoardRecoverResult, agora_protocol::v1::ErrorInfo> {
        match hub
            .board_recover_command(who, scope, req, now_ms)
            .unwrap()
            .result
        {
            Some(v1::command_response::Result::Ok(v1::CommandOk {
                result: Some(v1::command_ok::Result::BoardRecover(r)),
            })) => Ok(r),
            Some(v1::command_response::Result::Err(e)) => Err(e),
            other => panic!("{other:?}"),
        }
    }

    /// Amendment E point 2: the owner of the whole hub alone; a member, a viewer and a scoped owner are refused before anything else,
    /// a refused RESET is audited, and a malformed request is refused. Not a `BoardRecover`: not answered here.
    #[test]
    fn the_command_is_the_owners_alone() {
        use v1::BoardRecoverAction as A;
        let hub = connected_hub();
        hub.store().set_setting("board.p", &damaged()).unwrap();
        let other = v1::CommandRequest {
            command: Some(v1::command_request::Command::TaskRead(Default::default())),
            ..Default::default()
        };
        assert!(hub
            .board_recover_command(&owner(), None, &other, 2003)
            .is_none());
        for who in [
            crate::users::Access {
                role: crate::users::Role::Member,
                ..owner()
            },
            crate::users::Access {
                role: crate::users::Role::Viewer,
                ..owner()
            },
            crate::users::Access {
                projects: Some(["p".to_string()].into()),
                ..owner()
            },
        ] {
            for action in [A::Export, A::Reset, A::Status] {
                for target in ["", "alpha"] {
                    let req = v1::CommandRequest {
                        target_node: target.into(),
                        ..recover_request(action, "p")
                    };
                    assert_eq!(ask(&hub, &who, &req).unwrap_err().code, "auth.forbidden");
                }
            }
        }
        assert_eq!(hub.store().setting("board.p").unwrap(), Some(damaged()));
        let rows = audit(&hub);
        assert_eq!(rows.len(), 6, "one row per refused RESET: {rows:?}");
        assert!(rows
            .iter()
            .all(|(a, o)| a == "BoardRecoverReset[project=p]" && o == "auth.forbidden"));
        // An id beyond the bound is refused and audited without being folded or named.
        let viewer = crate::users::Access {
            role: crate::users::Role::Viewer,
            ..owner()
        };
        let long = recover_request(A::Reset, &"p".repeat(MAX_PROJECT_BYTES + 1));
        assert_eq!(
            ask(&hub, &viewer, &long).unwrap_err().code,
            "auth.forbidden"
        );
        assert_eq!(
            audit(&hub).last(),
            Some(&(
                "BoardRecoverReset[project=]".to_string(),
                "auth.forbidden".to_string()
            ))
        );

        let invalid = |req: v1::CommandRequest, field: &str| {
            let e = ask(&hub, &owner(), &req).unwrap_err();
            assert_eq!(e.code, "protocol.invalid_message");
            assert_eq!(
                e.params.get("field").and_then(|v| match &v.value {
                    Some(agora_protocol::v1::param_value::Value::Str(s)) => Some(s.as_str()),
                    _ => None,
                }),
                Some(field)
            );
        };
        invalid(
            v1::CommandRequest {
                target_node: "alpha".into(),
                ..recover_request(A::Status, "p")
            },
            "target_node",
        );
        invalid(recover_request(A::Unspecified, "p"), "action");
        let mut unknown = recover_request(A::Status, "p");
        if let Some(v1::command_request::Command::BoardRecover(r)) = &mut unknown.command {
            r.action = 9;
        }
        invalid(unknown, "action");
        for project in [String::new(), "p".repeat(257), "p\n".into()] {
            invalid(recover_request(A::Status, &project), "project_id");
        }
        assert_eq!(hub.store().setting("board.p").unwrap(), Some(damaged()));
    }

    fn grant(projects: &[&str]) -> crate::scope::Scope {
        crate::scope::Scope::from_view(
            projects.iter().map(|p| (*p).to_string()).collect(),
            &crate::projection::View::default(),
        )
    }

    /// ADR-0039 Amendment F (t-6750): a member, a viewer and a scoped owner whose grant covers the project learn only that its board
    /// could not be read (`board.unavailable`) or that nothing is wrong (`board.recover_not_needed`), with the project id and nothing of
    /// the record; a project outside the grant, no scope at all and every other action stay `auth.forbidden` (a refused RESET audited),
    /// and the unscoped owner's STATUS, EXPORT and RESET are unchanged.
    #[test]
    fn a_grant_inside_learns_only_that_a_board_is_refused() {
        use v1::BoardRecoverAction as A;
        let hub = connected_hub();
        hub.store().set_setting("board.p", &damaged()).unwrap();
        hub.store().set_setting("board.other", &healthy()).unwrap();
        hub.store().set_setting("board.hidden", &damaged()).unwrap();
        let scope = grant(&["alpha/p", "beta/other"]);
        let who = |role, projects: Option<&[&str]>| crate::users::Access {
            role,
            projects: projects.map(|p| p.iter().map(|s| (*s).to_string()).collect()),
            ..owner()
        };
        for access in [
            who(crate::users::Role::Member, Some(&["alpha/p", "beta/other"])),
            who(crate::users::Role::Viewer, Some(&["alpha/p", "beta/other"])),
            who(crate::users::Role::Owner, Some(&["alpha/p", "beta/other"])),
        ] {
            let refused = ask_in(
                &hub,
                &access,
                Some(&scope),
                &recover_request(A::Status, "p"),
            )
            .unwrap_err();
            assert_eq!(refused.code, "board.unavailable");
            let healthy_one = ask_in(
                &hub,
                &access,
                Some(&scope),
                &recover_request(A::Status, "other"),
            )
            .unwrap_err();
            assert_eq!(healthy_one.code, "board.recover_not_needed");
            // An old spelling of a granted project is the folded project's.
            for error in [&refused, &healthy_one] {
                let named: Vec<_> = error.params.keys().map(String::as_str).collect();
                assert_eq!(named, ["project_id"], "{error:?}");
            }
            // Outside the grant, an id that cannot name a project, another action and a target: forbidden, and nothing changed.
            for req in [
                recover_request(A::Status, "hidden"),
                recover_request(A::Status, "missing"),
                recover_request(A::Status, ""),
                recover_request(A::Status, &"p".repeat(MAX_PROJECT_BYTES + 1)),
                recover_request(A::Export, "p"),
                recover_request(A::Reset, "p"),
                v1::CommandRequest {
                    target_node: "alpha".into(),
                    ..recover_request(A::Status, "p")
                },
            ] {
                assert_eq!(
                    ask_in(&hub, &access, Some(&scope), &req).unwrap_err().code,
                    "auth.forbidden"
                );
            }
            // No scope at all is no grant.
            assert_eq!(
                ask_in(&hub, &access, None, &recover_request(A::Status, "p"))
                    .unwrap_err()
                    .code,
                "auth.forbidden"
            );
        }
        assert_eq!(hub.store().setting("board.p").unwrap(), Some(damaged()));
        // The unscoped owner's answers keep their size and hash.
        let status = ask(&hub, &owner(), &recover_request(A::Status, "p")).unwrap();
        assert_eq!(status.sha256, recover::sha256_hex(&damaged()));
        assert_eq!(status.total_bytes, damaged().len() as u64);
        // Only a refused RESET is audited: one per role.
        let rows = audit(&hub);
        assert!(
            rows.iter()
                .all(|(a, o)| a.starts_with("BoardRecoverReset[") && o == "auth.forbidden"),
            "{rows:?}"
        );
        assert_eq!(rows.len(), 3, "{rows:?}");
    }

    /// Amendment F's cache: the verdict is reused for [`REFUSED_NOTICE_TTL_MS`] (the record is read once), a RESET ends "unavailable"
    /// for everyone at once, a change made any other way is seen once the time-to-live has passed, and the owner's STATUS never reads it.
    #[test]
    fn the_refused_verdict_is_reused_for_a_while_and_a_reset_ends_it() {
        use v1::BoardRecoverAction as A;
        let hub = connected_hub();
        let scope = grant(&["alpha/p"]);
        let member = crate::users::Access {
            role: crate::users::Role::Member,
            projects: Some(["alpha/p".to_string()].into()),
            ..owner()
        };
        let status = |now| {
            ask_at(
                &hub,
                &member,
                Some(&scope),
                &recover_request(A::Status, "p"),
                now,
            )
            .unwrap_err()
            .code
        };
        hub.store().set_setting("board.p", &damaged()).unwrap();
        assert_eq!(status(10_000), "board.unavailable");
        // Repaired by hand under the hub: still "unavailable" inside the time-to-live, "not needed" after it.
        hub.store().set_setting("board.p", &healthy()).unwrap();
        assert_eq!(
            status(10_000 + REFUSED_NOTICE_TTL_MS - 1),
            "board.unavailable"
        );
        assert_eq!(
            status(10_000 + REFUSED_NOTICE_TTL_MS),
            "board.recover_not_needed"
        );
        // The owner's STATUS reads the record, never the verdict kept for the others.
        hub.store().set_setting("board.p", &damaged()).unwrap();
        assert_eq!(status(30_000), "board.unavailable");
        hub.store().set_setting("board.p", &healthy()).unwrap();
        assert_eq!(
            ask_at(
                &hub,
                &owner(),
                None,
                &recover_request(A::Status, "p"),
                30_001
            )
            .unwrap_err()
            .code,
            "board.recover_not_needed"
        );
        assert_eq!(status(30_002), "board.unavailable");
        // A RESET forgets it at once.
        hub.store().set_setting("board.p", &damaged()).unwrap();
        assert_eq!(status(50_000), "board.unavailable");
        let sha = recover::sha256_hex(&damaged());
        hub.board_recover_reset("p", &sha, &OWNER, 50_001).unwrap();
        assert_eq!(status(50_002), "board.recover_not_needed");
        // A clock that moved back is no reason to keep an old verdict.
        hub.store().set_setting("board.p", &damaged()).unwrap();
        assert_eq!(status(1_000), "board.unavailable");
    }

    /// The kept verdicts stay bounded and drop with time.
    #[test]
    fn the_kept_verdicts_are_bounded_and_expire() {
        let hub = connected_hub();
        for i in 0..REFUSED_NOTICE_MAX + 20 {
            hub.refused_notice(&format!("p{i}"), 5_000).unwrap();
        }
        let kept = |hub: &Hub| hub.refused_notice.lock().unwrap().len();
        assert_eq!(kept(&hub), REFUSED_NOTICE_MAX);
        hub.refused_notice("fresh", 5_000 + REFUSED_NOTICE_TTL_MS)
            .unwrap();
        assert_eq!(kept(&hub), 1);
    }

    /// Amendment E's note and points 3-4 through the command: STATUS names the refused record (read only, not audited), EXPORT gives it,
    /// RESET with a stale hash is `board.recover_mismatch` and with the right one sets it aside; after that, and for a board that reads,
    /// the answer is `board.recover_not_needed`.
    #[test]
    fn status_export_and_reset_through_the_command() {
        use v1::BoardRecoverAction as A;
        let hub = connected_hub();
        hub.store().set_setting("board.p", &damaged()).unwrap();
        hub.store().set_setting("board.other", &healthy()).unwrap();
        let sha = recover::sha256_hex(&damaged());

        let status = ask(&hub, &owner(), &recover_request(A::Status, "p")).unwrap();
        assert_eq!(
            (
                status.total_bytes,
                status.sha256.as_str(),
                status.chunk.len()
            ),
            (damaged().len() as u64, sha.as_str(), 0)
        );
        assert!(audit(&hub).is_empty(), "STATUS writes no audit row");
        let e = ask(&hub, &owner(), &recover_request(A::Status, "other")).unwrap_err();
        assert_eq!(e.code, "board.recover_not_needed");

        let export = ask(&hub, &owner(), &recover_request(A::Export, "p")).unwrap();
        assert_eq!((export.chunk, export.next_offset), (damaged(), 0));
        let mut beyond = recover_request(A::Export, "p");
        if let Some(v1::command_request::Command::BoardRecover(r)) = &mut beyond.command {
            r.offset = damaged().len() as u64 + 1;
        }
        assert_eq!(
            ask(&hub, &owner(), &beyond).unwrap_err().code,
            "protocol.invalid_message"
        );

        let reset = |expected: &str| {
            let mut req = recover_request(A::Reset, "p");
            if let Some(v1::command_request::Command::BoardRecover(r)) = &mut req.command {
                r.expected_sha256 = expected.into();
            }
            ask(&hub, &owner(), &req)
        };
        let e = reset(&recover::sha256_hex(b"stale")).unwrap_err();
        assert_eq!(e.code, "board.recover_mismatch");
        assert_eq!(hub.store().setting("board.p").unwrap(), Some(damaged()));
        let done = reset(&sha).unwrap();
        assert_eq!((done.kept_copies, done.set_aside_at_ms), (1, 2003));
        assert_eq!(hub.store().setting("board.p").unwrap(), None);
        assert_eq!(
            ask(&hub, &owner(), &recover_request(A::Status, "p"))
                .unwrap_err()
                .code,
            "board.recover_not_needed"
        );
        let rows = audit(&hub);
        assert_eq!(rows.len(), 3, "{rows:?}");
        assert_eq!(rows[1].1, "board.recover_mismatch");
        assert_eq!(rows[2].1, "ok");
    }
}
