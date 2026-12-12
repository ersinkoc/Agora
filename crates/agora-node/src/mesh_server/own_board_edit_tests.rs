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

/// t-6186: a machine's board keeps no archive and this step takes no person's Mark done or Send to review, so each is refused and
/// nothing changes; a project this board does not write is `board.unavailable`.
#[test]
fn archive_and_finish_are_refused_on_a_machines_own_board() {
    let d = dir("refused");
    let s = server(&d.0);
    let id = s
        .edit_own_board("p", create("first", TaskStage::Todo), 1)
        .unwrap();
    let invalid = (ErrorCode::ProtocolInvalidMessage, "edit".to_owned());
    for edit in [
        Edit::Archive(BoardTaskArchive {
            task_id: id.clone(),
            archived: true,
        }),
        Edit::Finish(BoardTaskFinish {
            task_id: id.clone(),
            target: TaskFinishTarget::Done as i32,
            ..Default::default()
        }),
        Edit::Finish(BoardTaskFinish {
            task_id: id.clone(),
            target: TaskFinishTarget::Review as i32,
            ..Default::default()
        }),
    ] {
        assert_eq!(code(s.edit_own_board("p", edit, 2)), invalid);
    }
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

/// t-6186: an edit that would leave a card this store cannot read at its next start (here a person's Mark done, which names no agent)
/// is refused before it is written, so the board stays readable after a restart.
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
                    target: TaskFinishTarget::Done as i32,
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
