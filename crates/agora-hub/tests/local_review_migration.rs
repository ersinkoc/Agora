use agora_hub::{projection::View, server::snapshot_of};
use agora_protocol::v1::{
    event::Body, local_task_board_changed::Task, CheckoutDiscovered, Event, LocalTaskBoardChanged,
    LocalTaskBoardRow, TaskChanged,
};

const PROJECT: &str = "github.com/owner/repo#root";
const LEGACY_PROJECT: &str = "github.com/OWNER/Repo#root";

fn apply(view: &mut View, producer: &str, body: Body) {
    view.apply(&Event {
        producer_id: producer.into(),
        seq: 1,
        body: Some(body),
        ..Default::default()
    });
}

#[test]
fn adopting_a_local_board_retires_only_the_same_writers_old_row() {
    let mut view = View::default();
    for node in ["a", "b"] {
        apply(
            &mut view,
            node,
            Body::CheckoutDiscovered(CheckoutDiscovered {
                checkout_id: "c".into(),
                node_id: node.into(),
                project_id: PROJECT.into(),
                path: "/p".into(),
            }),
        );
    }
    let legacy = |task: &str, title: &str| {
        Body::TaskChanged(TaskChanged {
            task_id: task.into(),
            project_id: LEGACY_PROJECT.into(),
            title: title.into(),
            ..Default::default()
        })
    };
    apply(&mut view, "a", legacy("t-1", "same writer"));
    apply(&mut view, "b", legacy("t-2", "another writer"));
    apply(&mut view, "hub", legacy("t-3", "shared"));
    apply(&mut view, "a", legacy("t-4", "retired with writer"));
    let upsert = |id: &str, revision| {
        Body::LocalTaskBoardChanged(LocalTaskBoardChanged {
            project_id: PROJECT.into(),
            revision,
            task: Some(Task::Upsert(LocalTaskBoardRow {
                fields: None,
                task_id: id.into(),
                title: "scoped".into(),
                ..Default::default()
            })),
            ..Default::default()
        })
    };
    for id in ["t-1", "t-2", "t-3"] {
        apply(&mut view, "a", upsert(id, 1));
    }
    apply(
        &mut view,
        "a",
        Body::LocalTaskBoardChanged(LocalTaskBoardChanged {
            project_id: PROJECT.into(),
            revision: 2,
            task: Some(Task::RemoveTaskId("t-1".into())),
            ..Default::default()
        }),
    );
    apply(&mut view, "a", legacy("t-1", "late ordinary retry"));
    assert!(!snapshot_of(&view, 9)
        .tasks
        .iter()
        .any(|task| task.task_id == "t-1"));
    apply(&mut view, "a", upsert("t-1", 3));

    let snapshot = snapshot_of(&view, 9);
    let shared: Vec<_> = snapshot
        .tasks
        .iter()
        .filter(|t| t.local_board_node_id.is_empty())
        .map(|t| (t.task_id.as_str(), t.title.as_str()))
        .collect();
    assert_eq!(
        shared,
        [
            ("t-2", "another writer"),
            ("t-3", "shared"),
            ("t-4", "retired with writer")
        ]
    );
    let local_count = snapshot
        .tasks
        .iter()
        .filter(|t| t.local_board_node_id == "a")
        .count();
    assert_eq!(local_count, 3);
    apply(
        &mut view,
        "a",
        Body::LocalTaskBoardChanged(LocalTaskBoardChanged {
            project_id: PROJECT.into(),
            revision: 4,
            state: agora_protocol::v1::LocalTaskBoardState::Promoted as i32,
            ..Default::default()
        }),
    );
    let snapshot = snapshot_of(&view, 10);
    assert_eq!(
        snapshot
            .tasks
            .iter()
            .map(|t| t.title.as_str())
            .collect::<Vec<_>>(),
        ["another writer", "shared"]
    );
}
