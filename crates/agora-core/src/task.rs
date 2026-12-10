//! Task board entries: open → claimed → done.

use crate::ids::{AgentId, TaskId};

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TaskState {
    Open,
    Claimed(AgentId),
    Review(AgentId),
    Done(AgentId),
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
}
