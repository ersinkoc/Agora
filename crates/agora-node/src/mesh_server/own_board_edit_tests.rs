//! ADR-0163 (t-6186): the owner's edits of a card on this node's own board ([`MeshServer::edit_own_board`]): a new card in a stage, a
//! change, a place and a reopen, each kept as the store reads it at the next start.
#![allow(clippy::unwrap_used, clippy::expect_used)]
use super::*;
use agora_protocol::v1::{
    board_edit::Edit, BoardTaskArchive, BoardTaskChange, BoardTaskCreate, BoardTaskFinish,
    BoardTaskPlace, BoardTaskReopen, TaskFinishTarget, TaskStage,
};
use agora_protocol::ErrorCode;

struct Dir(PathBuf);

impl Drop for Dir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn agent(id: &str, project: &str) -> AgentInfo {
    AgentInfo {
        id: AgentId::new(id),
        node: "n".into(),
        project: project.into(),
        kind: "fixture".into(),
        label: id.into(),
        worktree: String::new(),
        state: "idle".into(),
    }
}

/// A node whose own board holds project `p` (Review on) and `q` (adopted for its team, Review off), with agent `a` in `q`.
fn server(dir: &Path) -> MeshServer {
    let server = MeshServer::new(&dir.join("m"), Limits::default()).unwrap();
    server.open_local_boards(dir, "n", &["p".to_owned()].into());
    server.mesh.lock().unwrap().register(agent("a", "q"));
    if !server.board_writes_project("q") {
        server.adopt_local_board_without_review("q").unwrap();
    }
    server
}

fn dir(tag: &str) -> Dir {
    let dir = std::env::temp_dir().join(format!("own-edit-{tag}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    Dir(dir)
}

fn create(title: &str, stage: TaskStage) -> Edit {
    Edit::Create(BoardTaskCreate {
        title: title.into(),
        stage: stage as i32,
        ..Default::default()
    })
}

fn task(server: &MeshServer, id: &str) -> agora_mesh::broker::TaskEntry {
    let m = server.mesh.lock().unwrap();
    m.export_tasks()
        .1
        .into_iter()
        .find(|t| t.id.as_str() == id)
        .unwrap()
}

fn fields(server: &MeshServer, id: &str) -> agora_protocol::v1::TaskFields {
    task(server, id).fields.unwrap_or_default()
}

fn code(r: Result<String, agora_protocol::Error>) -> (ErrorCode, String) {
    let e = r.unwrap_err();
    let field = match e.params.get("field") {
        Some(agora_protocol::ParamValue::Str(f)) => f.clone(),
        _ => String::new(),
    };
    (e.code, field)
}

/// t-6186: the owner adds a card in To do, moves it to the Backlog, places a second card before it and reopens a done card in To do;
/// each card names no creator (the forwarded command names no person), and after a restart the board is read whole, not set aside.
#[test]
fn the_owners_edits_of_a_machines_own_board_are_kept_across_a_restart() {
    let d = dir("kept");
    let s = server(&d.0);
    let first = s
        .edit_own_board("p", create("first", TaskStage::Todo), 1)
        .unwrap();
    assert_eq!(fields(&s, &first).stage, TaskStage::Todo as i32);
    assert!(fields(&s, &first).created_by.is_empty());
    s.edit_own_board(
        "p",
        Edit::Change(BoardTaskChange {
            task_id: first.clone(),
            stage: Some(TaskStage::Unspecified as i32),
            ..Default::default()
        }),
        2,
    )
    .unwrap();
    assert_eq!(fields(&s, &first).stage, TaskStage::Unspecified as i32);
    let second = s
        .edit_own_board("p", create("second", TaskStage::Todo), 3)
        .unwrap();
    s.edit_own_board(
        "p",
        Edit::Place(BoardTaskPlace {
            task_id: second.clone(),
            before_task_id: first.clone(),
        }),
        4,
    )
    .unwrap();
    assert!(fields(&s, &second).rank < fields(&s, &first).rank);

    // A card agent a finished on the board without Review, reopened in To do.
    let a = AgentId::new("a");
    let done = {
        let mut boards = s.local_boards.lock().unwrap();
        boards
            .as_mut()
            .unwrap()
            .mutate(&s.mesh, "q", |m| {
                let id = m
                    .task_create(&a, "parser", "", &[])
                    .map_err(|e| e.to_error(&m.limits()))?;
                m.task_claim(&a, id.as_str())
                    .map_err(|e| e.to_error(&m.limits()))?;
                m.task_complete(&a, id.as_str(), "written")
                    .map_err(|e| e.to_error(&m.limits()))?;
                Ok(id.as_str().to_owned())
            })
            .unwrap()
    };
    assert_eq!(task(&s, &done).status, agora_mesh::broker::TaskStatus::Done);
    s.edit_own_board(
        "q",
        Edit::Reopen(BoardTaskReopen {
            task_id: done.clone(),
            stage: TaskStage::Todo as i32,
        }),
        5,
    )
    .unwrap();
    assert_eq!(task(&s, &done).status, agora_mesh::broker::TaskStatus::Open);
    assert_eq!(fields(&s, &done).stage, TaskStage::Todo as i32);
    drop(s);

    let s = server(&d.0);
    assert!(
        s.local_boards.lock().unwrap().is_some(),
        "the board is read, not set aside"
    );
    assert!(!d.0.join("local-task-boards.json.corrupt").exists());
    assert_eq!(fields(&s, &first).stage, TaskStage::Unspecified as i32);
    assert!(fields(&s, &second).rank < fields(&s, &first).rank);
    assert_eq!(task(&s, &done).status, agora_mesh::broker::TaskStatus::Open);
    assert_eq!(fields(&s, &done).stage, TaskStage::Todo as i32);
}

/// t-6186, t-6360: a machine's board keeps no archive, so Archive is refused and nothing changes; a project this board does not write is
/// `board.unavailable`.
#[test]
fn archive_is_refused_on_a_machines_own_board() {
    let d = dir("refused");
    let s = server(&d.0);
    let id = s
        .edit_own_board("p", create("first", TaskStage::Todo), 1)
        .unwrap();
    let invalid = (ErrorCode::ProtocolInvalidMessage, "edit".to_owned());
    let archive = Edit::Archive(BoardTaskArchive {
        task_id: id.clone(),
        archived: true,
    });
    assert_eq!(code(s.edit_own_board("p", archive, 2)), invalid);
    assert_eq!(task(&s, &id).status, agora_mesh::broker::TaskStatus::Open);
    assert_eq!(
        code(s.edit_own_board("elsewhere", create("x", TaskStage::Todo), 3)).0,
        ErrorCode::BoardUnavailable
    );
    // Reopening a card that is not done is the board's own refusal, as on the hub's board.
    assert_eq!(
        code(s.edit_own_board(
            "p",
            Edit::Reopen(BoardTaskReopen {
                task_id: id,
                stage: TaskStage::Todo as i32,
            }),
            4,
        )),
        (
            ErrorCode::ProtocolInvalidMessage,
            "reopen.task_id".to_owned()
        )
    );
}

/// t-6186, t-6360: an edit that would leave a card this store cannot read at its next start (here a person's Send to review with an
/// empty actor, which leaves `reported_by_user_id` empty) is refused before it is written, so the board stays readable after a restart.
#[test]
fn an_edit_the_store_could_not_read_back_is_refused_and_never_written() {
    let d = dir("unreadable");
    let s = server(&d.0);
    let id = s
        .edit_own_board("p", create("first", TaskStage::Todo), 1)
        .unwrap();
    let refused = {
        let mut boards = s.local_boards.lock().unwrap();
        boards.as_mut().unwrap().mutate_readable(&s.mesh, "p", |m| {
            m.edit_board(
                "p",
                "",
                Edit::Finish(BoardTaskFinish {
                    task_id: id.clone(),
                    target: TaskFinishTarget::Review as i32,
                    ..Default::default()
                }),
                2,
            )
        })
    };
    assert_eq!(refused.unwrap_err().code, ErrorCode::ProtocolInvalidMessage);
    assert_eq!(task(&s, &id).status, agora_mesh::broker::TaskStatus::Open);
    drop(s);
    let s = server(&d.0);
    assert!(s.local_boards.lock().unwrap().is_some());
    assert_eq!(task(&s, &id).status, agora_mesh::broker::TaskStatus::Open);
}

/// The newest public row of card `task` the board has to send (its `LocalTaskBoardChanged` upserts since the last take).
fn sent_row(server: &MeshServer, task: &str) -> Option<agora_protocol::v1::LocalTaskBoardRow> {
    let mut boards = server.local_boards.lock().unwrap();
    boards
        .as_mut()
        .unwrap()
        .take_public_events(false)
        .into_iter()
        .filter_map(|body| match body {
            agora_protocol::v1::event::Body::LocalTaskBoardChanged(c) => match c.task {
                Some(agora_protocol::v1::local_task_board_changed::Task::Upsert(row))
                    if row.task_id == task =>
                {
                    Some(row)
                }
                _ => None,
            },
            _ => None,
        })
        .next_back()
}

/// t-6186: a card that depends on a card not done is sent to the hub as waiting (`waits`, the window's Blocked), as the board's keeper
/// reads it; once that card is done, the card is sent again without it.
#[test]
fn a_card_waiting_on_an_unfinished_card_is_sent_as_waiting_until_that_card_is_done() {
    let d = dir("waits");
    let s = server(&d.0);
    let first = s
        .edit_own_board("q", create("first", TaskStage::Todo), 1)
        .unwrap();
    let second = s
        .edit_own_board(
            "q",
            Edit::Create(BoardTaskCreate {
                title: "second".into(),
                stage: TaskStage::Todo as i32,
                depends_on: vec![first.clone()],
                ..Default::default()
            }),
            2,
        )
        .unwrap();
    let waits = |row: Option<agora_protocol::v1::LocalTaskBoardRow>| {
        row.unwrap().fields.unwrap_or_default().waits
    };
    assert!(waits(sent_row(&s, &second)));
    let a = AgentId::new("a");
    {
        let mut boards = s.local_boards.lock().unwrap();
        boards
            .as_mut()
            .unwrap()
            .mutate(&s.mesh, "q", |m| {
                m.task_claim(&a, &first)
                    .map_err(|e| e.to_error(&m.limits()))?;
                m.task_complete(&a, &first, "done")
                    .map_err(|e| e.to_error(&m.limits()))
            })
            .unwrap();
    }
    assert!(
        !waits(sent_row(&s, &second)),
        "sent again, no longer waiting"
    );
    assert_eq!(fields(&s, &second).stage, TaskStage::Todo as i32);
}

/// ADR-0195: a card whose dependency waits in Review is sent to the hub as not waiting but waiting on a review (`waits_on_review`), the
/// same rule `task_claim` keeps there (a done one makes it wait on nothing: the test above).
#[test]
fn a_card_whose_dependency_waits_in_review_is_sent_as_waiting_on_a_review() {
    let d = dir("waits-review");
    let s = server(&d.0);
    let first = s
        .edit_own_board("p", create("first", TaskStage::Todo), 1)
        .unwrap();
    let second = s
        .edit_own_board(
            "p",
            Edit::Create(BoardTaskCreate {
                title: "second".into(),
                stage: TaskStage::Todo as i32,
                depends_on: vec![first.clone()],
                ..Default::default()
            }),
            2,
        )
        .unwrap();
    let flags = |row: Option<agora_protocol::v1::LocalTaskBoardRow>| {
        let f = row.unwrap().fields.unwrap_or_default();
        (f.waits, f.waits_on_review)
    };
    assert_eq!(flags(sent_row(&s, &second)), (true, false));
    s.edit_own_board(
        "p",
        Edit::Finish(BoardTaskFinish {
            task_id: first.clone(),
            target: TaskFinishTarget::Review as i32,
            reason: "checked".into(),
            claim_revision: 0,
            authorization: None,
        }),
        3,
    )
    .unwrap();
    assert_eq!(
        flags(sent_row(&s, &second)),
        (false, true),
        "the first waits in Review: the second can start, not be accepted"
    );
}

/// t-6360: a machine's own board takes a person's Mark done / Send to review (`Edit::Finish`) on open cards, writes `VERSION_6` only
/// when a person-finished ownerless Done/Review row is present, keeps `reporting_agent_id` empty in `LocalTaskBoardRow`, survives a
/// restart, and refuses a `VERSION_6` row stamped at `version < 6`.
#[test]
fn person_finish_open_card_done_and_review_and_version_6_round_trip() {
    let d = dir("person-finish-open");
    let s = server(&d.0);
    let done_id = s
        .edit_own_board("p", create("mark-done", TaskStage::Todo), 1)
        .unwrap();
    let review_id = s
        .edit_own_board("p", create("send-review", TaskStage::Todo), 2)
        .unwrap();
    let store_path = d.0.join("local-task-boards.json");
    let before_json: serde_json::Value =
        serde_json::from_slice(&std::fs::read(&store_path).unwrap()).unwrap();
    assert!(
        before_json["version"].as_u64().unwrap() < 6,
        "store without person-finished rows stays below VERSION_6"
    );

    s.edit_own_board(
        "p",
        Edit::Finish(BoardTaskFinish {
            task_id: done_id.clone(),
            target: TaskFinishTarget::Done as i32,
            reason: "already fixed".into(),
            claim_revision: 0,
            authorization: None,
        }),
        3,
    )
    .unwrap();
    let done_entry = task(&s, &done_id);
    assert_eq!(done_entry.status, agora_mesh::broker::TaskStatus::Done);
    assert!(done_entry.owner.is_none());
    let done_row = sent_row(&s, &done_id).unwrap();
    assert!(done_row.done);
    assert!(done_row.claimed_by_agent_id.is_empty());
    assert!(done_row.review.is_none());

    s.edit_own_board(
        "p",
        Edit::Finish(BoardTaskFinish {
            task_id: review_id.clone(),
            target: TaskFinishTarget::Review as i32,
            reason: "please verify".into(),
            claim_revision: 0,
            authorization: None,
        }),
        4,
    )
    .unwrap();

    let review_entry = task(&s, &review_id);
    assert_eq!(review_entry.status, agora_mesh::broker::TaskStatus::Review);
    assert!(review_entry.owner.is_none());
    let review_row = sent_row(&s, &review_id).unwrap();
    assert!(review_row.claimed_by_agent_id.is_empty());
    let review_meta = review_row.review.unwrap();
    assert_eq!(
        review_meta.state,
        agora_protocol::v1::TaskReviewState::Pending as i32
    );
    assert!(review_meta.reporting_agent_id.is_empty());
    assert_eq!(review_meta.reported_by_user_id, "owner");

    let v6_bytes = std::fs::read(&store_path).unwrap();
    let v6_json: serde_json::Value = serde_json::from_slice(&v6_bytes).unwrap();
    assert_eq!(v6_json["version"].as_u64(), Some(6));
    drop(s);

    // Restart reads VERSION_6 cleanly without setting it aside.
    let s = server(&d.0);
    assert!(s.local_boards.lock().unwrap().is_some());
    assert!(!d.0.join("local-task-boards.json.corrupt").exists());
    assert_eq!(
        task(&s, &done_id).status,
        agora_mesh::broker::TaskStatus::Done
    );
    assert_eq!(
        task(&s, &review_id).status,
        agora_mesh::broker::TaskStatus::Review
    );
    drop(s);

    // Bidirectional guard: VERSION_6 rows in a store stamped with version 5 are not read. t-6622: each is set aside alone and kept
    // beside the store (before, the whole store was set aside), and the board opens without them.
    let mut downgraded = v6_json;
    downgraded["version"] = serde_json::json!(5);
    std::fs::write(&store_path, serde_json::to_vec(&downgraded).unwrap()).unwrap();
    let s = MeshServer::new(&d.0.join("m"), Limits::default()).unwrap();
    s.open_local_boards(&d.0, "n", &["p".to_owned()].into());
    assert!(s.local_boards.lock().unwrap().is_some());
    assert!(!d.0.join("local-task-boards.json.corrupt").exists());
    assert!(s
        .mesh
        .lock()
        .unwrap()
        .export_tasks()
        .1
        .iter()
        .all(|t| t.id.as_str() != done_id && t.id.as_str() != review_id));
    assert_eq!(rows_aside::count(&d.0).unwrap(), 2);
    drop(s);
}

/// t-6622 (t-6485's follow-up): below VERSION_6 no release writes a card a person finished (Done or Review with no holder, or a review
/// no agent reported), so such a row there is damaged: it is set aside alone, kept beside the store as t-6454 keeps any row this node
/// cannot read, and the rest of the board opens. Before, the whole store was set aside (quarantined), and every other card with it.
#[test]
fn a_person_finished_row_in_a_store_below_version_6_is_set_aside_alone() {
    let d = dir("person-finish-below-6");
    let s = server(&d.0);
    let kept = s
        .edit_own_board("p", create("kept", TaskStage::Todo), 1)
        .unwrap();
    let spoiled = s
        .edit_own_board("p", create("spoiled", TaskStage::Todo), 2)
        .unwrap();
    drop(s);
    let path = d.0.join("local-task-boards.json");
    let mut store: serde_json::Value =
        serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
    assert!(store["version"].as_u64().unwrap() < 6);
    let row = store["tasks"]
        .as_array_mut()
        .unwrap()
        .iter_mut()
        .find(|row| row["id"] == spoiled.as_str())
        .unwrap();
    row["state"] = serde_json::json!("done");
    row["owner"] = serde_json::Value::Null;
    std::fs::write(&path, serde_json::to_vec(&store).unwrap()).unwrap();

    let s = MeshServer::new(&d.0.join("m"), Limits::default()).unwrap();
    s.open_local_boards(&d.0, "n", &["p".to_owned()].into());
    assert!(
        s.local_boards.lock().unwrap().is_some(),
        "the board opens with the card it can read"
    );
    assert!(!d.0.join("local-task-boards.json.corrupt").exists());
    assert_eq!(task(&s, &kept).title, "kept");
    assert!(s
        .mesh
        .lock()
        .unwrap()
        .export_tasks()
        .1
        .iter()
        .all(|t| t.id.as_str() != spoiled));
    assert_eq!(rows_aside::count(&d.0).unwrap(), 1);
    drop(s);
}

/// t-6360: finishing a claimed card checks `claim_revision`, releases the holder's claim and finishes in one durable commit, and refuses
/// a stale `claim_revision` with `task.finish_stale` and nothing changed.
#[test]
fn person_finish_claimed_card_checks_claim_revision_and_releases_atomically() {
    let d = dir("person-finish-claimed");
    let s = server(&d.0);
    let id = s
        .edit_own_board("q", create("claimed", TaskStage::Todo), 1)
        .unwrap();
    // `"q"` has review off, so Send to review is refused.
    assert_eq!(
        code(s.edit_own_board(
            "q",
            Edit::Finish(BoardTaskFinish {
                task_id: id.clone(),
                target: TaskFinishTarget::Review as i32,
                ..Default::default()
            }),
            2,
        ))
        .0,
        ErrorCode::ProtocolInvalidMessage
    );
    let a = AgentId::new("a");
    {
        let mut boards = s.local_boards.lock().unwrap();
        boards
            .as_mut()
            .unwrap()
            .mutate_with_anchor(
                &s.mesh,
                "q",
                Some(&super::local_board::AnchorEdit::Assign {
                    task: id.clone(),
                    owner: a.clone(),
                    anchor: None,
                }),
                |m| {
                    m.task_claim(&a, &id).map_err(|e| e.to_error(&m.limits()))?;
                    Ok(())
                },
            )
            .unwrap();
    }
    let claim_rev = s.transfer_preview_for_test("q", &id).1;
    for bad_rev in [0, claim_rev + 1] {
        assert_eq!(
            code(s.edit_own_board(
                "q",
                Edit::Finish(BoardTaskFinish {
                    task_id: id.clone(),
                    target: TaskFinishTarget::Done as i32,
                    claim_revision: bad_rev,
                    ..Default::default()
                }),
                3,
            ))
            .0,
            ErrorCode::TaskFinishStale
        );
        assert_eq!(
            task(&s, &id).status,
            agora_mesh::broker::TaskStatus::Claimed
        );
        assert_eq!(task(&s, &id).owner.as_ref(), Some(&a));
    }

    let (finished_id, released) = s
        .edit_own_board_with_release(
            "q",
            Edit::Finish(BoardTaskFinish {
                task_id: id.clone(),
                target: TaskFinishTarget::Done as i32,
                reason: "done by owner".into(),
                claim_revision: claim_rev,
                authorization: None,
            }),
            4,
        )
        .unwrap();
    assert_eq!(finished_id, id);
    assert_eq!(released.as_ref(), Some(&a));
    assert_eq!(task(&s, &id).status, agora_mesh::broker::TaskStatus::Done);
    assert!(task(&s, &id).owner.is_none());

    // A retry after it finished is also `task.finish_stale`.
    assert_eq!(
        code(s.edit_own_board(
            "q",
            Edit::Finish(BoardTaskFinish {
                task_id: id,
                target: TaskFinishTarget::Done as i32,
                claim_revision: claim_rev,
                ..Default::default()
            }),
            5,
        ))
        .0,
        ErrorCode::TaskFinishStale
    );
}

/// t-15843: a card reported on a board without Review keeps the number of the claim it was reported under, so a flow whose card was handed on
/// and reported before it looked can take it up; an open card and one the person finished have none.
#[test]
fn a_reported_card_keeps_the_number_of_its_claim() {
    let d = dir("reported-claim");
    let s = server(&d.0);
    let id = s
        .edit_own_board("q", create("work", TaskStage::Todo), 1)
        .unwrap();
    let a = AgentId::new("a");
    let number = || {
        let boards = s.local_boards.lock().unwrap();
        boards.as_ref().unwrap().claim_revision("q", &id)
    };
    let change =
        |edit: Option<&super::local_board::AnchorEdit>,
         act: &dyn Fn(&mut Mesh) -> Result<(), agora_mesh::broker::MeshError>| {
            let mut boards = s.local_boards.lock().unwrap();
            let act = |m: &mut Mesh| act(m).map_err(|e| e.to_error(&m.limits()));
            boards
                .as_mut()
                .unwrap()
                .mutate_with_anchor(&s.mesh, "q", edit, act)
                .unwrap();
        };
    assert_eq!(number(), None);
    let assign = super::local_board::AnchorEdit::Assign {
        task: id.clone(),
        owner: a.clone(),
        anchor: None,
    };
    change(Some(&assign), &|m| m.task_claim(&a, &id));
    let held = number();
    assert!(held.is_some());
    change(None, &|m| m.task_complete(&a, &id, "done"));
    assert_eq!(number(), held);
}

/// t-6381 (#1279): a window's read of a card on this node's own board answers its detail (as plain text) and its dependencies, and
/// while it is claimed the claim's revision, the one Take back names; a done card's is 0. A card the board does not hold is
/// `task.not_found`, a project it does not hold `board.unavailable`.
#[test]
fn a_card_on_the_own_board_is_read_with_its_detail_dependencies_and_claim() {
    let d = dir("read");
    let s = server(&d.0);
    let first = s
        .edit_own_board("q", create("first", TaskStage::Todo), 1)
        .unwrap();
    let second = s
        .edit_own_board(
            "q",
            Edit::Create(BoardTaskCreate {
                title: "second".into(),
                detail: "Read the parser.\nThen \u{202e}fix it.".into(),
                stage: TaskStage::Todo as i32,
                depends_on: vec![first.clone()],
                ..Default::default()
            }),
            2,
        )
        .unwrap();
    let read = s.read_own_board("q", &second).unwrap();
    assert_eq!(read.detail, "Read the parser.\nThen \\u{202e}fix it.");
    assert_eq!(read.depends_on, vec![first.clone()]);
    assert!(read.history.is_empty());
    assert_eq!(read.claim_revision, 0, "open: nothing to take back");

    let a = AgentId::new("a");
    {
        let mut boards = s.local_boards.lock().unwrap();
        boards
            .as_mut()
            .unwrap()
            .mutate_with_anchor(
                &s.mesh,
                "q",
                Some(&super::local_board::AnchorEdit::Assign {
                    task: first.clone(),
                    owner: a.clone(),
                    anchor: None,
                }),
                |m| {
                    m.task_claim(&a, &first)
                        .map_err(|e| e.to_error(&m.limits()))?;
                    Ok(())
                },
            )
            .unwrap();
    }
    let claim_rev = s.transfer_preview_for_test("q", &first).1;
    assert_ne!(claim_rev, 0);
    assert_eq!(
        s.read_own_board("q", &first).unwrap().claim_revision,
        claim_rev,
        "the claim's revision, as Take back and Mark done name it"
    );
    {
        let mut boards = s.local_boards.lock().unwrap();
        boards
            .as_mut()
            .unwrap()
            .mutate(&s.mesh, "q", |m| {
                m.task_complete(&a, &first, "done")
                    .map_err(|e| e.to_error(&m.limits()))
            })
            .unwrap();
    }
    assert_eq!(s.read_own_board("q", &first).unwrap().claim_revision, 0);

    assert_eq!(
        s.read_own_board("q", "t-404").unwrap_err().code,
        ErrorCode::TaskNotFound
    );
    assert_eq!(
        s.read_own_board("elsewhere", &first).unwrap_err().code,
        ErrorCode::BoardUnavailable
    );
}

/// t-6485 (F2700, F2702): every edit the owner makes of a machine's Review board, each decision of a report, and an agent's claim
/// and report between them, is read back after a restart with no card set aside: a decided report stays with its card as the owner
/// reopens it or marks it done (protocol.md), a returned report the owner sent may be claimed, and a decision the store could not
/// read back is never written.
#[test]
fn every_edit_of_a_review_board_is_read_back_after_a_restart() {
    use agora_protocol::v1::{LocalTaskReviewDecide, TaskReviewDecision};
    let d = dir("every-edit");
    let s = server(&d.0);
    let finish = |s: &MeshServer, id: &str, target: TaskFinishTarget, claim_revision, at| {
        s.edit_own_board(
            "p",
            Edit::Finish(BoardTaskFinish {
                task_id: id.into(),
                target: target as i32,
                reason: "by hand".into(),
                claim_revision,
                authorization: None,
            }),
            at,
        )
        .unwrap();
    };
    let reopen = |s: &MeshServer, id: &str, at| {
        s.edit_own_board(
            "p",
            Edit::Reopen(BoardTaskReopen {
                task_id: id.into(),
                stage: TaskStage::Todo as i32,
            }),
            at,
        )
        .unwrap();
    };
    let decide = |s: &MeshServer, id: &str, decision: TaskReviewDecision, at| {
        let report_revision = task(s, id).review.unwrap().metadata.report_revision;
        s.local_review_decide(
            &LocalTaskReviewDecide {
                project_id: "p".into(),
                task_id: id.into(),
                report_revision,
                decision: decision as i32,
                authorization: None,
                return_note: String::new(),
            },
            "owner-device",
            at,
        )
        .unwrap();
    };
    let b = AgentId::new("b");
    let claim = |s: &MeshServer, id: &str| {
        let mut boards = s.local_boards.lock().unwrap();
        boards
            .as_mut()
            .unwrap()
            .mutate_with_anchor(
                &s.mesh,
                "p",
                Some(&super::local_board::AnchorEdit::Assign {
                    task: id.into(),
                    owner: b.clone(),
                    anchor: None,
                }),
                |m| m.task_claim(&b, id).map_err(|e| e.to_error(&m.limits())),
            )
            .unwrap();
    };
    let report = |s: &MeshServer, id: &str| {
        let mut boards = s.local_boards.lock().unwrap();
        boards
            .as_mut()
            .unwrap()
            .mutate(&s.mesh, "p", |m| {
                m.task_complete(&b, id, "done")
                    .map_err(|e| e.to_error(&m.limits()))
            })
            .unwrap();
    };
    let restart = |s: MeshServer, ids: &[&str], step: &str| {
        drop(s);
        let s = server(&d.0);
        s.mesh.lock().unwrap().register(agent("b", "p"));
        assert!(
            s.local_boards.lock().unwrap().is_some(),
            "{step}: the board opens"
        );
        assert!(
            !d.0.join(super::local_board::rows_aside::FILE).exists(),
            "{step}: no card is set aside"
        );
        for id in ids {
            task(&s, id);
        }
        s
    };
    s.mesh.lock().unwrap().register(agent("b", "p"));
    let first = s
        .edit_own_board("p", create("first", TaskStage::Todo), 1)
        .unwrap();
    let second = s
        .edit_own_board("p", create("second", TaskStage::Unspecified), 2)
        .unwrap();
    s.edit_own_board(
        "p",
        Edit::Change(BoardTaskChange {
            task_id: first.clone(),
            title: Some("first, renamed".into()),
            ..Default::default()
        }),
        3,
    )
    .unwrap();
    s.edit_own_board(
        "p",
        Edit::Place(BoardTaskPlace {
            task_id: second.clone(),
            before_task_id: first.clone(),
        }),
        4,
    )
    .unwrap();
    let ids = [first.as_str(), second.as_str()];
    let s = restart(s, &ids, "create, change, place");
    // The owner sends it to review and accepts, then reopens it (F2702).
    finish(&s, &first, TaskFinishTarget::Review, 0, 5);
    decide(&s, &first, TaskReviewDecision::Accept, 6);
    let s = restart(s, &ids, "accepted");
    reopen(&s, &first, 7);
    let s = restart(s, &ids, "an accepted card reopened");
    // Sent again and returned (F2700); an agent claims it, reports, and its report is returned; the owner marks it done (F2702).
    finish(&s, &first, TaskFinishTarget::Review, 0, 8);
    decide(&s, &first, TaskReviewDecision::Return, 9);
    let s = restart(s, &ids, "the owner's report returned");
    // t-17069: it was in To do before; returned, it is in the Backlog.
    assert_eq!(task(&s, &first).fields.map_or(0, |f| f.stage), 0);
    claim(&s, &first);
    let s = restart(s, &ids, "a returned card claimed");
    report(&s, &first);
    decide(&s, &first, TaskReviewDecision::Return, 10);
    let s = restart(s, &ids, "the agent's report returned");
    finish(&s, &first, TaskFinishTarget::Done, 0, 11);
    let s = restart(s, &ids, "a returned card marked done");
    reopen(&s, &first, 12);
    // The second card: marked done, reopened.
    finish(&s, &second, TaskFinishTarget::Done, 0, 13);
    reopen(&s, &second, 14);
    let s = restart(s, &ids, "reopened again");
    // An agent's report accepted, the card reopened and marked done by hand: the accepted report stays with it.
    claim(&s, &first);
    report(&s, &first);
    decide(&s, &first, TaskReviewDecision::Accept, 15);
    reopen(&s, &first, 16);
    finish(&s, &first, TaskFinishTarget::Done, 0, 17);
    let s = restart(s, &ids, "an accepted card reopened and marked done");
    let done = task(&s, &first);
    assert_eq!(
        (done.status, done.owner),
        (agora_mesh::broker::TaskStatus::Done, None)
    );
    let kept = done.review.unwrap().metadata;
    assert_eq!(
        (kept.state(), kept.reporting_agent_id.as_str()),
        (agora_protocol::v1::TaskReviewState::Accepted, "b")
    );
    reopen(&s, &first, 18);
    let s = restart(s, &ids, "and reopened");
    assert_eq!(
        task(&s, &first).status,
        agora_mesh::broker::TaskStatus::Open
    );
    assert_eq!(
        task(&s, &second).status,
        agora_mesh::broker::TaskStatus::Open
    );
}

fn new_card(title: &str) -> BoardTaskCreate {
    BoardTaskCreate {
        title: title.into(),
        ..Default::default()
    }
}

fn titles(server: &MeshServer) -> Vec<String> {
    let mut all: Vec<String> = server
        .mesh
        .lock()
        .unwrap()
        .export_tasks()
        .1
        .into_iter()
        .map(|t| t.title)
        .collect();
    all.sort();
    all
}

const STORE: &str = "local-task-boards.json";
const REQUESTS: &str = "local-task-board-requests.json";

/// ADR-0208: a new card asked for again is the one already made, past a restart too; another key or project is another card.
#[test]
fn a_card_asked_for_again_is_the_one_already_made() {
    let d = dir("once");
    let s = server(&d.0);
    let send = |s: &MeshServer, project: &str, key: &str| {
        s.create_on_own_board_once(project, new_card(&format!("{project} {key}")), key, 1)
            .unwrap()
    };
    let first = send(&s, "p", "k");
    assert_eq!(send(&s, "p", "k"), first);
    assert_ne!(send(&s, "q", "k"), first);
    drop(s);
    let s = server(&d.0);
    assert_eq!(send(&s, "p", "k"), first, "known after a restart");
    assert_ne!(send(&s, "p", "k2"), first);
    assert_eq!(titles(&s), ["p k", "p k2", "q k"]);
    let long = s.create_on_own_board_once("p", new_card("x"), &"k".repeat(129), 1);
    assert_eq!(
        code(long),
        (
            ErrorCode::ProtocolInvalidMessage,
            "idempotency_key".to_string()
        )
    );
    // The board an older release reads holds nothing of it.
    let store = std::fs::read_to_string(d.0.join(STORE)).unwrap();
    assert!(!store.contains("request"), "{store}");
}

/// ADR-0208: the machine stopped after it wrote the request and before it wrote the card. The entry is dropped when the board opens,
/// before a commit takes the store to the revision it names: the key never names the card that got the number instead.
#[test]
fn a_request_whose_card_was_never_written_names_no_other_card() {
    let d = dir("once-crash");
    let s = server(&d.0);
    let before = std::fs::read(d.0.join(STORE)).unwrap();
    let lost = s
        .create_on_own_board_once("p", new_card("lost"), "k", 1)
        .unwrap();
    drop(s);
    std::fs::write(d.0.join(STORE), before).unwrap();
    for _ in 0..2 {
        // The second start: the store has passed that revision.
        let s = server(&d.0);
        if titles(&s).is_empty() {
            let other = s
                .create_on_own_board_once("p", new_card("other"), "k2", 2)
                .unwrap();
            assert_eq!(other, lost, "the number is given again, so the case is met");
        }
    }
    let s = server(&d.0);
    let again = s
        .create_on_own_board_once("p", new_card("lost"), "k", 3)
        .unwrap();
    assert_ne!(again, lost);
    assert_eq!(titles(&s), ["lost", "other"]);
}

/// ADR-0208: a commit that fails while the machine runs leaves no entry either.
#[test]
fn a_request_whose_commit_failed_names_no_other_card() {
    let d = dir("once-failed");
    let s = server(&d.0);
    let (store, aside) = (d.0.join(STORE), d.0.join("aside"));
    std::fs::rename(&store, &aside).unwrap();
    std::fs::create_dir(&store).unwrap();
    let failed = s.create_on_own_board_once("p", new_card("first"), "k", 1);
    assert_eq!(failed.unwrap_err().code, ErrorCode::BoardNotSaved);
    std::fs::remove_dir(&store).unwrap();
    std::fs::rename(&aside, &store).unwrap();
    let other = s
        .create_on_own_board_once("p", new_card("other"), "k2", 2)
        .unwrap();
    let again = s
        .create_on_own_board_once("p", new_card("first"), "k", 3)
        .unwrap();
    assert_ne!(again, other);
    drop(s);
    let s = server(&d.0);
    assert_eq!(titles(&s), ["first", "other"]);
    assert_eq!(
        s.create_on_own_board_once("p", new_card("first"), "k", 4)
            .unwrap(),
        again
    );
}

/// ADR-0208: a request that cannot be written makes no card, and the board goes on with everything else.
#[test]
fn a_request_that_cannot_be_kept_makes_no_card() {
    let d = dir("once-unkept");
    let s = server(&d.0);
    std::fs::create_dir(d.0.join(REQUESTS)).unwrap();
    let refused = s.create_on_own_board_once("p", new_card("first"), "k", 1);
    assert_eq!(refused.unwrap_err().code, ErrorCode::BoardNotSaved);
    assert!(titles(&s).is_empty());
    s.edit_own_board("p", create("plain", TaskStage::Todo), 2)
        .unwrap();
    std::fs::remove_dir(d.0.join(REQUESTS)).unwrap();
    s.create_on_own_board_once("p", new_card("first"), "k", 3)
        .unwrap();
    assert_eq!(titles(&s), ["first", "plain"]);
}
