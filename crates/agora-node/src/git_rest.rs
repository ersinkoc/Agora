//! t-14105: which folders the Git watch (`daemon::watch_git`) reads this round. A folder where nothing moves is read less often: each
//! read starts two or three programs, which on Windows cost more than everything else an idle node does.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::{Duration, Instant};

use agora_core::{AgentId, AgentState};

/// How many reads in a row must find the same, with nothing moving meanwhile, before a folder rests.
pub(crate) const SAME_READS: u32 = 3;
/// A resting folder is read every this many rounds (15 s at `GIT_POLL`).
pub(crate) const REST_ROUNDS: u32 = 3;
/// How long after a client asked for a folder's changes it does not rest. The node is not told when a window closes its view;
/// one that stays open asks again within this time (`apps/web/src/net/openChanges.ts`). Long, as the hub keeps an audit row of each
/// question.
pub(crate) const ASKED_FOR: Duration = Duration::from_secs(30 * 60);

/// The folders whose changes a client asked for, and when it last did.
#[derive(Default)]
pub struct Asked(Mutex<HashMap<PathBuf, Instant>>);

impl Asked {
    pub fn note(&self, folder: &Path, now: Instant) {
        let mut asked = self.0.lock().unwrap_or_else(|e| e.into_inner());
        asked.retain(|_, at| now.saturating_duration_since(*at) < ASKED_FOR);
        asked.insert(folder.to_path_buf(), now);
    }

    #[cfg(test)]
    pub(crate) fn forget(&self) {
        self.0.lock().unwrap_or_else(|e| e.into_inner()).clear();
    }

    pub(crate) fn lately(&self, folder: &Path, now: Instant) -> bool {
        self.0
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .get(folder)
            .is_some_and(|at| now.saturating_duration_since(*at) < ASKED_FOR)
    }
}

/// One running agent as the watch sees it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Sign {
    pub id: AgentId,
    pub state: AgentState,
    /// The counts of its terminal's screen changes and inputs; `None` for an agent without a terminal.
    pub terminal: Option<(u64, u64)>,
}

impl Sign {
    /// It may be changing files now, whatever its counts say. An agent without a terminal has only its state to go by.
    fn moves(&self) -> bool {
        match self.state {
            AgentState::Working => true,
            AgentState::Unknown => self.terminal.is_none(),
            AgentState::Blocked | AgentState::Idle | AgentState::Done => false,
        }
    }
}

struct Folder<T> {
    signs: Vec<Sign>,
    found: Option<T>,
    same: u32,
    waited: u32,
}

/// The watch's memory of each folder; `T` is what a read finds.
pub(crate) struct Rest<T>(HashMap<PathBuf, Folder<T>>);

impl<T> Default for Rest<T> {
    fn default() -> Self {
        Rest(HashMap::new())
    }
}

impl<T: PartialEq> Rest<T> {
    /// Whether `folder` is read this round. `signs`: its running agents, always in the same order.
    pub fn due(&mut self, folder: &Path, signs: Vec<Sign>, asked: &Asked, now: Instant) -> bool {
        let Some(f) = self.0.get_mut(folder) else {
            self.0.insert(
                folder.to_path_buf(),
                Folder {
                    signs,
                    found: None,
                    same: 0,
                    waited: 0,
                },
            );
            return true;
        };
        let moved = f.signs != signs || signs.iter().any(Sign::moves) || asked.lately(folder, now);
        f.signs = signs;
        if moved {
            f.same = 0;
        }
        f.waited += 1;
        if f.same < SAME_READS || f.waited >= REST_ROUNDS {
            f.waited = 0;
            return true;
        }
        false
    }

    /// What a read of `folder` found (`None`: nothing could be read).
    pub fn read(&mut self, folder: &Path, found: Option<T>) {
        let Some(f) = self.0.get_mut(folder) else {
            return;
        };
        if f.found == found {
            f.same = f.same.saturating_add(1);
        } else {
            f.same = 0;
            f.found = found;
        }
    }

    /// Every folder is read again in the next round.
    pub fn wake(&mut self) {
        for f in self.0.values_mut() {
            f.same = 0;
        }
    }

    pub fn retain(&mut self, keep: impl Fn(&Path) -> bool) {
        self.0.retain(|folder, _| keep(folder));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const POLL: Duration = Duration::from_secs(5);

    fn sign(state: AgentState, terminal: Option<(u64, u64)>) -> Vec<Sign> {
        vec![Sign {
            id: AgentId::new("a"),
            state,
            terminal,
        }]
    }

    /// Runs `rounds` rounds over one folder and says in which it was read.
    struct Watch {
        rest: Rest<u32>,
        asked: Asked,
        now: Instant,
    }

    impl Watch {
        fn new() -> Self {
            Watch {
                rest: Rest::default(),
                asked: Asked::default(),
                now: Instant::now(),
            }
        }

        fn run(&mut self, rounds: u32, signs: &[Sign], found: u32) -> Vec<u32> {
            let folder = Path::new("/w");
            let mut read = Vec::new();
            for round in 0..rounds {
                if self.rest.due(folder, signs.to_vec(), &self.asked, self.now) {
                    self.rest.read(folder, Some(found));
                    read.push(round);
                }
                self.now += POLL;
            }
            read
        }
    }

    #[test]
    fn a_folder_where_nothing_moves_is_read_every_15_seconds() {
        let mut w = Watch::new();
        let quiet = sign(AgentState::Idle, Some((7, 1)));
        // The first read, three more that find the same, then every third round.
        assert_eq!(w.run(22, &quiet, 1), [0, 1, 2, 3, 6, 9, 12, 15, 18, 21]);
    }

    #[test]
    fn a_new_finding_brings_back_a_read_every_round() {
        let mut w = Watch::new();
        let quiet = sign(AgentState::Idle, Some((7, 1)));
        w.run(10, &quiet, 1);
        // Round 2 is the next read of the resting folder; it finds a change made by an editor.
        assert_eq!(w.run(16, &quiet, 2), [2, 3, 4, 5, 8, 11, 14]);
    }

    #[test]
    fn output_input_and_a_new_state_end_the_rest_at_once() {
        for next in [
            sign(AgentState::Idle, Some((8, 1))),
            sign(AgentState::Idle, Some((7, 2))),
            sign(AgentState::Blocked, Some((7, 1))),
            Vec::new(),
        ] {
            let mut w = Watch::new();
            w.run(5, &sign(AgentState::Idle, Some((7, 1))), 1);
            assert_eq!(w.run(4, &next, 1), [0, 1, 2], "{next:?}");
        }
    }

    #[test]
    fn a_working_agent_keeps_its_folder_awake_also_without_output() {
        for busy in [
            sign(AgentState::Working, Some((7, 1))),
            sign(AgentState::Working, None),
            sign(AgentState::Unknown, None),
        ] {
            assert_eq!(Watch::new().run(12, &busy, 1).len(), 12, "{busy:?}");
        }
        // An idle chat agent rests, and so does a plain terminal, whose state is never known.
        for quiet in [
            sign(AgentState::Idle, None),
            sign(AgentState::Unknown, Some((7, 1))),
        ] {
            assert_eq!(Watch::new().run(12, &quiet, 1).len(), 6, "{quiet:?}");
        }
    }

    #[test]
    fn a_folder_a_window_asked_for_is_read_every_round_for_half_an_hour() {
        let mut w = Watch::new();
        let quiet = sign(AgentState::Idle, Some((7, 1)));
        w.run(5, &quiet, 1);
        w.asked.note(Path::new("/w"), w.now);
        assert_eq!(w.run(360, &quiet, 1).len(), 360);
        // Then it rests again (the last read already counts as one that found the same); another folder's asking changes nothing here.
        w.asked.note(Path::new("/other"), w.now);
        assert_eq!(w.run(14, &quiet, 1), [0, 1, 4, 7, 10, 13]);
    }

    #[test]
    fn a_wake_reads_every_folder_in_the_next_round() {
        let mut w = Watch::new();
        let quiet = sign(AgentState::Idle, Some((7, 1)));
        w.run(6, &quiet, 1);
        w.rest.wake();
        assert_eq!(w.run(1, &quiet, 1), [0]);
    }
}
