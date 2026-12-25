//! ADR-0190 Amendment E: whether the node's notice, typed into a terminal agent, began a turn.
//!
//! Sure or nothing. Right before the notice's Enter the node notes how many writes the terminal took. The first hook report after it
//! decides once: it began the turn only if that report is the kind's "a prompt was submitted" event, of the same process, and the
//! Enter is the only write since. Anything else first, and it is not known for good. Pure state, no clock or I/O.

/// What is known of the last notice entered into a terminal agent.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum WakeTurn {
    #[default]
    Unknown,
    /// Its Enter was sent to the process of `launch`; `writes` is the terminal's count once that Enter is written and nothing else.
    Entered { launch: u64, writes: u64 },
    /// The process of `launch` reported that a prompt was submitted, and only the notice can have been it.
    Started { launch: u64 },
}

impl WakeTurn {
    /// The notice's Enter is about to be written; `before` is the count of writes when the box was last seen to hold the notice alone.
    pub fn entered(launch: u64, before: u64) -> Self {
        Self::Entered {
            launch,
            writes: before.wrapping_add(1),
        }
    }

    /// A hook report was taken from the process of `launch`, whose terminal took `writes` writes; `prompt`: the report's event says that
    /// a prompt was submitted.
    pub fn reported(&mut self, launch: u64, writes: u64, prompt: bool) {
        if let Self::Entered {
            launch: at,
            writes: only_enter,
        } = *self
        {
            *self = if prompt && at == launch && only_enter == writes {
                Self::Started { launch }
            } else {
                Self::Unknown
            };
        }
    }

    pub fn started(self, launch: u64) -> bool {
        self == Self::Started { launch }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_prompt_report_right_after_the_enter_says_the_turn_began() {
        let after = |launch, writes, prompt| {
            let mut w = WakeTurn::entered(7, 3);
            w.reported(launch, writes, prompt);
            w
        };
        assert!(after(7, 4, true).started(7));
        // A key between the Enter and the report; a report before the Enter was written; another process; another event.
        for other in [
            after(7, 5, true),
            after(7, 3, true),
            after(8, 4, true),
            after(7, 4, false),
        ] {
            assert_eq!(other, WakeTurn::Unknown);
        }
        // Decided once: a later prompt report changes nothing, and a restart ends what was known.
        let mut w = after(7, 4, false);
        w.reported(7, 4, true);
        assert_eq!(w, WakeTurn::Unknown);
        assert!(!after(7, 4, true).started(8));
        let mut started = after(7, 4, true);
        started.reported(7, 9, false);
        assert!(started.started(7));
    }
}
