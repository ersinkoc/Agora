//! Task board entries: open → claimed → done.

use crate::ids::{AgentId, TaskId};

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TaskState {
    Open,
    Claimed(AgentId),
    Review(AgentId),
    Done(AgentId),
}

impl TaskState {
    /// The agent that holds, reported or finished the task. `None` while it is open, and when a person moved it to Review or Done
    /// themselves (ADR-0163 Amendment A, [`Task::finish_by_person`]): no agent did that.
    pub fn agent(&self) -> Option<&AgentId> {
        match self {
            TaskState::Open => None,
            TaskState::Claimed(a) | TaskState::Review(a) | TaskState::Done(a) => {
                Some(a).filter(|a| !a.as_str().is_empty())
            }
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TaskError {
    /// Already claimed or done.
    NotOpen,
    /// Only the claiming agent may complete or release.
    NotClaimedByAgent,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Task {
    pub id: TaskId,
    pub title: String,
    state: TaskState,
}

impl Task {
    pub fn new(id: TaskId, title: impl Into<String>) -> Self {
        Self {
            id,
            title: title.into(),
            state: TaskState::Open,
        }
    }

    pub fn state(&self) -> &TaskState {
        &self.state
    }

    pub fn claim(&mut self, agent: &AgentId) -> Result<(), TaskError> {
        match self.state {
            TaskState::Open => {
                self.state = TaskState::Claimed(agent.clone());
                Ok(())
            }
            _ => Err(TaskError::NotOpen),
        }
    }

    pub fn complete(&mut self, agent: &AgentId) -> Result<(), TaskError> {
        match &self.state {
            TaskState::Claimed(by) if by == agent => {
                self.state = TaskState::Done(agent.clone());
                Ok(())
            }
            _ => Err(TaskError::NotClaimedByAgent),
        }
    }

    pub fn submit_for_review(&mut self, agent: &AgentId) -> Result<(), TaskError> {
        match &self.state {
            TaskState::Claimed(by) if by == agent => {
                self.state = TaskState::Review(agent.clone());
                Ok(())
            }
            _ => Err(TaskError::NotClaimedByAgent),
        }
    }

    /// The caller authorizes the decision. A report can be accepted or returned while it is pending.
    pub fn decide_review(&mut self, accept: bool) -> Result<(), TaskError> {
        let TaskState::Review(agent) = &self.state else {
            return Err(TaskError::NotClaimedByAgent);
        };
        self.state = if accept {
            TaskState::Done(agent.clone())
        } else {
            TaskState::Open
        };
        Ok(())
    }

    /// ADR-0163: a person puts a done task back to open, with no holder; an agent must claim it again. The caller authorizes it.
    pub fn reopen(&mut self) -> Result<(), TaskError> {
        match self.state {
            TaskState::Done(_) => {
                self.state = TaskState::Open;
                Ok(())
            }
            _ => Err(TaskError::NotOpen),
        }
    }

    /// ADR-0163 Amendment A: a person's own move of an open task to Done, or to Review (`review`), without an agent's report. The
    /// state then names no agent (an empty id: [`TaskState::agent`] is `None`). The caller authorizes it and ends a claim first, as
    /// Take back does.
    pub fn finish_by_person(&mut self, review: bool) -> Result<(), TaskError> {
        match self.state {
            TaskState::Open => {
                let nobody = AgentId::new("");
                self.state = if review {
                    TaskState::Review(nobody)
                } else {
                    TaskState::Done(nobody)
                };
                Ok(())
            }
            _ => Err(TaskError::NotOpen),
        }
    }

    /// Give a claimed task back (also the first half of a handoff).
    pub fn release(&mut self, agent: &AgentId) -> Result<(), TaskError> {
        match &self.state {
            TaskState::Claimed(by) if by == agent => {
                self.state = TaskState::Open;
                Ok(())
            }
            _ => Err(TaskError::NotClaimedByAgent),
        }
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    #[test]
    fn lifecycle() {
        let (a, b) = (AgentId::new("a"), AgentId::new("b"));
        let mut t = Task::new(TaskId::new("t"), "do it");
        assert_eq!(t.claim(&a), Ok(()));
        assert_eq!(t.claim(&b), Err(TaskError::NotOpen));
        assert_eq!(t.complete(&b), Err(TaskError::NotClaimedByAgent));
        assert_eq!(t.release(&a), Ok(()));
        assert_eq!(t.claim(&b), Ok(()));
        assert_eq!(t.complete(&b), Ok(()));
        assert_eq!(t.state(), &TaskState::Done(b));
        assert_eq!(t.claim(&a), Err(TaskError::NotOpen));
    }

    #[test]
    fn a_person_finishes_only_an_open_task_and_no_agent_is_named() {
        let a = AgentId::new("a");
        let mut t = Task::new(TaskId::new("t"), "do it");
        t.claim(&a).unwrap();
        assert_eq!(t.state().agent(), Some(&a));
        assert_eq!(t.finish_by_person(false), Err(TaskError::NotOpen));
        t.release(&a).unwrap();
        assert_eq!(t.finish_by_person(true), Ok(()));
        assert!(matches!(t.state(), TaskState::Review(_)));
        assert_eq!(t.state().agent(), None);
        // Decided like any review: Accept makes it done, still with no agent.
        t.decide_review(true).unwrap();
        assert!(matches!(t.state(), TaskState::Done(_)));
        assert_eq!(t.state().agent(), None);
        assert_eq!(t.complete(&a), Err(TaskError::NotClaimedByAgent));
        t.reopen().unwrap();
        assert_eq!(t.finish_by_person(false), Ok(()));
        assert!(matches!(t.state(), TaskState::Done(_)));
        assert_eq!(t.state().agent(), None);
        assert_eq!(t.claim(&a), Err(TaskError::NotOpen));
    }

    #[test]
    fn accepting_a_report_keeps_the_task_and_the_reporting_agent() {
        let reporter = AgentId::new("agent-17");
        let mut task = Task::new(TaskId::new("task-42"), "Review the release notes");
        task.claim(&reporter).unwrap();
        task.submit_for_review(&reporter).unwrap();
        task.decide_review(true).unwrap();

        assert_eq!(task.id, TaskId::new("task-42"));
        assert_eq!(task.title, "Review the release notes");
        assert_eq!(task.state(), &TaskState::Done(reporter));
    }

    #[test]
    fn returning_a_report_reopens_it_for_another_agent_and_ends_the_review() {
        let (a, b) = (AgentId::new("a"), AgentId::new("b"));
        let mut task = Task::new(TaskId::new("t"), "do it");
        task.claim(&a).unwrap();
        task.submit_for_review(&a).unwrap();
        task.decide_review(false).unwrap();
        assert_eq!(task.state(), &TaskState::Open);
        assert_eq!(task.state().agent(), None);

        // A late decision must not undo the return or the next claim.
        let open = task.clone();
        task.claim(&b).unwrap();
        for start in [open, task] {
            for accept in [true, false] {
                let mut current = start.clone();
                assert_eq!(
                    current.decide_review(accept),
                    Err(TaskError::NotClaimedByAgent)
                );
                assert_eq!(current, start);
            }
        }
    }

    #[test]
    fn only_a_done_task_reopens_and_then_has_no_holder() {
        let a = AgentId::new("a");
        let mut t = Task::new(TaskId::new("t"), "do it");
        assert_eq!(t.reopen(), Err(TaskError::NotOpen));
        t.claim(&a).unwrap();
        assert_eq!(t.reopen(), Err(TaskError::NotOpen));
        t.submit_for_review(&a).unwrap();
        assert_eq!(t.reopen(), Err(TaskError::NotOpen));
        t.decide_review(true).unwrap();
        assert_eq!(t.reopen(), Ok(()));
        assert_eq!(t.state(), &TaskState::Open);
        assert_eq!(t.complete(&a), Err(TaskError::NotClaimedByAgent));
        assert_eq!(t.claim(&a), Ok(()));
    }

    #[test]
    fn refused_claim_finish_by_person_and_reopen_leave_the_task_unchanged() {
        let holder = AgentId::new("one");
        let other = AgentId::new("two");
        for state in [
            TaskState::Open,
            TaskState::Claimed(holder.clone()),
            TaskState::Review(holder.clone()),
            TaskState::Done(holder.clone()),
        ] {
            let start = Task {
                state,
                ..Task::new(TaskId::new("t"), "Keep this title")
            };
            let mut task = start.clone();
            if !matches!(start.state(), TaskState::Open) {
                for who in [&holder, &other] {
                    assert_eq!(task.claim(who), Err(TaskError::NotOpen));
                    assert_eq!(task, start);
                }
                for review in [false, true] {
                    assert_eq!(task.finish_by_person(review), Err(TaskError::NotOpen));
                    assert_eq!(task, start);
                }
            }
            if !matches!(start.state(), TaskState::Done(_)) {
                assert_eq!(task.reopen(), Err(TaskError::NotOpen));
                assert_eq!(task, start);
            }
        }
    }

    #[test]
    fn only_the_holder_can_complete_submit_or_release_and_a_refusal_changes_nothing() {
        let holder = AgentId::new("one");
        let other = AgentId::new("two");
        let claimed = TaskState::Claimed(holder.clone());
        let review = TaskState::Review(holder.clone());
        let done = TaskState::Done(holder.clone());
        type Transition = fn(&mut Task, &AgentId) -> Result<(), TaskError>;
        let transitions: [(Transition, &TaskState); 3] = [
            (Task::complete, &done),
            (Task::submit_for_review, &review),
            (Task::release, &TaskState::Open),
        ];
        for state in [&TaskState::Open, &claimed, &review, &done] {
            let start = Task {
                state: state.clone(),
                ..Task::new(TaskId::new("t"), "title")
            };
            for who in [&holder, &other] {
                for (operation, expected) in transitions {
                    let mut task = start.clone();
                    let result = operation(&mut task, who);
                    if state == &claimed && who == &holder {
                        assert_eq!(result, Ok(()));
                        assert_eq!(task.state(), expected);
                    } else {
                        assert_eq!(result, Err(TaskError::NotClaimedByAgent));
                        assert_eq!(task, start);
                    }
                }
            }
        }
    }
}
