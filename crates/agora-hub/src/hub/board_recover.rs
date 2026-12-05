//! ADR-0039 Amendment E: the hub's side of recovering one damaged shared board. Recovery is taken only while the project's saved
//! board is one the hub refuses to restore (85d50b2ca keeps such a record untouched and answers `board.unavailable`): the record is
//! then probed alone, as F2420 probes an old spelling's board, and nothing is loaded or written by the probe. Who may ask (the owner
//! of the whole hub) is decided by the command (t-2319 step E2).

// Wired to `CommandRequest.board_recover` in t-2319 step E2.
#![allow(dead_code)]

use super::*;
use crate::board_recover::{self as recover, Asker, Chunk, RecoverError, SetAside};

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
                Ok(true) => recover::reset(&self.store, project, expected_sha256, now_ms, asker),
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
}
