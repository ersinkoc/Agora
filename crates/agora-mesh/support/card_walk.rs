//! t-18384: every state a board's cards can come to by what a person, two agents and a flow do to them, for the tests of whoever stores a
//! board. A store that refuses one of them loses a card, or a whole board, at its next start.
#![allow(clippy::expect_used)]

use std::collections::{BTreeSet, VecDeque};

use agora_core::AgentId;
use agora_mesh::broker::{AgentInfo, Limits, Mesh, ReviewAnswer, TaskEntry};
use agora_protocol::v1::{
    board_edit::Edit, BoardTaskArchive, BoardTaskChange, BoardTaskCreate, BoardTaskFinish,
    BoardTaskReopen, TaskFinishTarget, TaskStage,
};

const NOW: u64 = 5;
/// More states than this is a walk that does not end.
const MOST: usize = 200_000;

pub(crate) struct Walk {
    /// Agent ids as this board names them (`node/a` on the shared board, `a` on a machine's own).
    pub(crate) agents: [&'static str; 2],
    /// A flow may make a review of the work, take its report back and set it aside.
    pub(crate) flow: bool,
    /// The most steps from the new card; `usize::MAX`: until no new state is found.
    pub(crate) steps: usize,
    /// What the board's keeper does after each change.
    pub(crate) settle: fn(&mut Mesh),
}

type Step = Box<dyn Fn(&mut Mesh) -> bool>;

impl Walk {
    /// Calls `seen` once for each state, with the shortest way to it. Returns how many there are.
    pub(crate) fn each(&self, mut seen: impl FnMut(&[String], &Mesh)) -> usize {
        let mut first = Mesh::new(Limits::default());
        for id in self.agents {
            first.register(AgentInfo {
                id: AgentId::new(id),
                kind: "fixture".into(),
                node: id.split_once('/').map_or("n", |(node, _)| node).into(),
                project: "p".into(),
                label: id.into(),
                worktree: String::new(),
                state: "idle".into(),
            });
        }
        let card = Edit::Create(BoardTaskCreate {
            title: "work".into(),
            ..Default::default()
        });
        first
            .edit_board("p", "owner", card, NOW)
            .expect("a new card");
        let mut known = BTreeSet::from([key(&first)]);
        let mut next = VecDeque::from([(Vec::<String>::new(), first)]);
        while let Some((way, mesh)) = next.pop_front() {
            seen(&way, &mesh);
            let before = mesh.export_tasks();
            if way.len() >= self.steps {
                continue;
            }
            for (name, step) in self.steps_from(&mesh) {
                let mut after = mesh.clone();
                if !step(&mut after) {
                    continue;
                }
                (self.settle)(&mut after);
                let _ = after.take_events();
                if known.insert(key(&after)) {
                    assert!(known.len() < MOST, "the walk does not end: {way:?}");
                    let mut way = way.clone();
                    way.push(name);
                    next.push_back((way, after));
                }
            }
            // t-19270: a copy shares its cards with the board it was taken from, and no step on a copy reaches that board: the undo after a
            // change that could not be stored is such a copy.
            assert!(
                mesh.export_tasks() == before,
                "a step on a copy changed the board it came from: {way:?}"
            );
        }
        known.len()
    }

    fn steps_from(&self, mesh: &Mesh) -> Vec<(String, Step)> {
        let mut steps: Vec<(String, Step)> = Vec::new();
        let review_on: Step = Box::new(|m| {
            m.enable_review("p");
            true
        });
        steps.push(("turn Review on".into(), review_on));
        let cards = mesh.export_tasks().1;
        for card in &cards {
            let id = card.id.as_str().to_owned();
            let mut add = |name: &str, step: Step| steps.push((format!("{name} {id}"), step));
            for agent in self.agents {
                let by = AgentId::new(agent);
                let (who, task) = (by.clone(), id.clone());
                add(
                    &format!("{agent} claims"),
                    Box::new(move |m| m.task_claim(&who, &task).is_ok()),
                );
                let (who, task) = (by.clone(), id.clone());
                add(
                    &format!("{agent} releases"),
                    Box::new(move |m| m.task_release(&who, &task)),
                );
                let (who, task) = (by.clone(), id.clone());
                add(
                    &format!("{agent} gives back"),
                    Box::new(move |m| m.give_back(&who, &task, "line 4").is_ok()),
                );
                let (who, task) = (by.clone(), id.clone());
                add(
                    &format!("{agent} reports"),
                    Box::new(move |m| {
                        m.task_complete_with_refs(&who, &task, "done", &["a.rs".into()], NOW)
                            .is_ok()
                    }),
                );
                let task = id.clone();
                add(
                    &format!("person takes back from {agent}"),
                    Box::new(move |m| m.take_back("p", &task, &by).is_ok()),
                );
            }
            for edit in edits(&id) {
                let name = format!("person {edit:?}");
                add(
                    &name,
                    Box::new(move |m| m.edit_board("p", "owner", edit.clone(), NOW).is_ok()),
                );
            }
            if let Some(report) = &card.review {
                let revision = report.metadata.report_revision;
                for (name, answer) in [
                    ("person accepts", ReviewAnswer::Accept),
                    ("person returns", ReviewAnswer::Return { note: "" }),
                    (
                        "person returns with words",
                        ReviewAnswer::Return { note: "again" },
                    ),
                ] {
                    let task = id.clone();
                    add(
                        name,
                        Box::new(move |m| {
                            m.review_decide_kept("p", &task, revision, "owner", answer, NOW, false)
                                .is_ok()
                        }),
                    );
                }
                if self.flow {
                    let task = id.clone();
                    add(
                        "flow sends back",
                        Box::new(move |m| {
                            m.flow_send_back("p", &task, revision, "ship", NOW).is_ok()
                        }),
                    );
                }
            }
            if self.flow {
                for reason in [None, Some("no agent")] {
                    let task = id.clone();
                    add(
                        &format!("flow sets aside {reason:?}"),
                        Box::new(move |m| m.flow_set_aside("p", &task, reason).is_ok()),
                    );
                }
                // One review at a time: a second one finds no kind of card the first did not.
                if cards.len() == 1 {
                    let task = id.clone();
                    add(
                        "flow asks for a review of",
                        Box::new(move |m| m.flow_create_review("p", &task, NOW).is_ok()),
                    );
                }
            }
        }
        steps
    }
}

/// What the board's own buttons and drags do to a card.
fn edits(task: &str) -> Vec<Edit> {
    let task_id = task.to_owned();
    let mut edits = Vec::new();
    for target in [TaskFinishTarget::Done, TaskFinishTarget::Review] {
        edits.push(Edit::Finish(BoardTaskFinish {
            task_id: task_id.clone(),
            target: target as i32,
            reason: "by hand".into(),
            ..Default::default()
        }));
    }
    for archived in [true, false] {
        edits.push(Edit::Archive(BoardTaskArchive {
            task_id: task_id.clone(),
            archived,
        }));
    }
    for stage in [TaskStage::Unspecified, TaskStage::Todo] {
        edits.push(Edit::Reopen(BoardTaskReopen {
            task_id: task_id.clone(),
            stage: stage as i32,
        }));
        edits.push(Edit::Change(BoardTaskChange {
            task_id: task_id.clone(),
            stage: Some(stage as i32),
            ..Default::default()
        }));
    }
    edits
}

/// A state without what only counts up: a report's number.
fn key(mesh: &Mesh) -> String {
    let mut cards: Vec<TaskEntry> = mesh.export_tasks().1;
    for card in &mut cards {
        if let Some(report) = &mut card.review {
            report.metadata.report_revision = report.metadata.report_revision.min(1);
        }
    }
    format!("{} {cards:?}", mesh.review_enabled("p"))
}
