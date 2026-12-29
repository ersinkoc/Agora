//! t-15751: the words a flow writes into the history of its tasks, in one list. The boards store them as text
//! ([`crate::flow_drive::Taken::history_text`]) and the clients say each in the person's language, so a word is added here and nowhere
//! else, and a stored word never changes. `flow-words.txt` holds the same list, one word a line, for the clients' tests: each word has a
//! text in every language.

use agora_core::flow_run::{EndWhy, TaskFact};

macro_rules! words {
    ($($(#[$doc:meta])* $name:ident = $text:literal,)*) => {
        /// Why a flow's run passed a step: what it did there, the board fact that moved it on, or how it ended.
        #[derive(Debug, Clone, Copy, PartialEq, Eq)]
        pub enum StepWord {
            $($(#[$doc])* $name,)*
        }

        impl StepWord {
            /// Every word a board can write.
            pub const ALL: &'static [Self] = &[$(Self::$name,)*];

            /// The word as it is stored.
            pub fn as_str(self) -> &'static str {
                match self {
                    $(Self::$name => $text,)*
                }
            }
        }
    };
}

words! {
    /// The flow took the task as its next one.
    Taken = "taken",
    /// The task, or its review task, went to an agent.
    Given = "given",
    /// Reported work is opened again to give it back.
    Reopened = "reopened",
    /// A message step.
    Messaged = "messaged",
    /// A move step.
    Moved = "moved",
    SetAside = "set_aside",
    /// A check passed.
    Passed = "passed",
    /// A check failed.
    Failed = "failed",
    /// A give or a check left out, because the person had decided on the work before it.
    DecidedBefore = "decided_before",
    /// The agent handed the task to another one of its slot.
    HandedOn = "handed_on",
    /// The run ended: the owner confirmed the flow with pins that do not name the agent of its task.
    AgentNotConfirmed = "agent_not_confirmed",
    /// The task lay open.
    Open = "open",
    /// An agent holds the task.
    Held = "held",
    /// Its agent reported the task.
    Reported = "reported",
    /// Its agent gave the task back.
    GivenBack = "given_back",
    /// A person sent the task to Review themselves: no agent reported it, and none is asked to check or review it.
    SentToReview = "sent_to_review",
    /// A person took the review from its reviewer, marked it done or deleted it: they look at the work themselves.
    ReviewWithdrawn = "review_withdrawn",
    /// The reviewer let the review go without a word.
    Left = "left",
    /// The person accepted the work.
    ReviewAccepted = "review_accepted",
    /// The person returned the work.
    ReviewReturned = "review_returned",
    /// The task is not there any more.
    Gone = "gone",
    /// The run ended: the flow takes its next task.
    Next = "next",
    /// The run ended: the person returned the work and the flow has no way on for that.
    Returned = "returned",
    /// A give the agent never got, as its machine's node ended first: the card is open and the flow gives it again.
    NotDelivered = "not_delivered",
    /// No way on: the leader was told.
    Blocked = "blocked",
    /// The run ended: the task left the flow.
    TaskGone = "task_gone",
    /// The run ended: the owner stopped it.
    Stopped = "stopped",
}

impl From<TaskFact> for StepWord {
    fn from(fact: TaskFact) -> Self {
        match fact {
            TaskFact::Open => Self::Open,
            TaskFact::Held => Self::Held,
            TaskFact::Reported => Self::Reported,
            TaskFact::SentToReview => Self::SentToReview,
            TaskFact::GivenBack => Self::GivenBack,
            TaskFact::Left => Self::Left,
            TaskFact::ReviewWithdrawn => Self::ReviewWithdrawn,
            TaskFact::ReviewAccepted => Self::ReviewAccepted,
            TaskFact::ReviewReturned => Self::ReviewReturned,
            TaskFact::Gone => Self::Gone,
        }
    }
}

impl From<EndWhy> for StepWord {
    fn from(why: EndWhy) -> Self {
        match why {
            EndWhy::Next => Self::Next,
            EndWhy::Returned => Self::Returned,
            EndWhy::Blocked => Self::Blocked,
            EndWhy::TaskGone => Self::TaskGone,
            EndWhy::Stopped => Self::Stopped,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Histories hold these words, and clients read them: one that changes here is no longer understood there.
    #[test]
    fn the_stored_words_stay_as_they_are() {
        let words: Vec<&str> = StepWord::ALL.iter().map(|w| w.as_str()).collect();
        let listed: Vec<&str> = include_str!("flow-words.txt").lines().collect();
        assert_eq!(words, listed);
    }
}
