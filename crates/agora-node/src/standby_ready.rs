//! t-13685: whether this machine, a standby of the hub, could take the hub over, for the owner's window (`StandbyReadyChanged`). The
//! program knows (`agora status` words the same facts); this node asks it ([`configure`]) and says what changed.

use agora_protocol::v1::{StandbyReady, StandbyReadyChanged};
use std::sync::OnceLock;

/// What the program finds now: `None` on a machine that is no standby, else ready (`Ok`), or the reason it is not, as a word of
/// `StandbyReadyChanged.reason` (empty: another one).
pub type Found = Option<Result<(), &'static str>>;

type Look = Box<dyn Fn() -> Found + Send + Sync>;

static LOOK: OnceLock<Look> = OnceLock::new();

/// The program's start says how this process's node finds it (once; a second call changes nothing).
pub fn configure(look: impl Fn() -> Found + Send + Sync + 'static) {
    let _ = LOOK.set(Box::new(look));
}

/// How often it is looked at: a few small files.
const EVERY_MS: u64 = 30_000;
/// The same answer is said again after this long, so that a window can tell how old it is.
const AGAIN_MS: u64 = 3_600_000;

/// What was said last, and when it was looked at last.
#[derive(Default)]
pub struct Watch {
    looked_ms: Option<u64>,
    said: Option<StandbyReadyChanged>,
}

impl Watch {
    /// What to say now, if anything.
    pub fn due(&mut self, now_ms: u64) -> Option<StandbyReadyChanged> {
        self.due_with(now_ms, || LOOK.get().and_then(|look| look()))
    }

    fn due_with(
        &mut self,
        now_ms: u64,
        look: impl FnOnce() -> Found,
    ) -> Option<StandbyReadyChanged> {
        // A clock that was set back looks again at once.
        let rests = |since: u64, for_ms: u64| now_ms >= since && now_ms - since < for_ms;
        if self.looked_ms.is_some_and(|at| rests(at, EVERY_MS)) {
            return None;
        }
        self.looked_ms = Some(now_ms);
        let (state, reason) = match look() {
            // Not a standby: nothing to say, or that what was said no longer holds.
            None if self
                .said
                .as_ref()
                .is_none_or(|s| s.state() == StandbyReady::Unspecified) =>
            {
                return None
            }
            None => (StandbyReady::Unspecified, ""),
            Some(Ok(())) => (StandbyReady::Yes, ""),
            Some(Err(reason)) => (StandbyReady::No, reason),
        };
        if self.said.as_ref().is_some_and(|s| {
            s.state() == state && s.reason == reason && rests(s.checked_at_ms, AGAIN_MS)
        }) {
            return None;
        }
        let said = StandbyReadyChanged {
            state: state.into(),
            reason: reason.into(),
            checked_at_ms: now_ms,
        };
        self.said = Some(said.clone());
        Some(said)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_standby_says_a_change_at_once_and_the_same_answer_once_an_hour() {
        let mut w = Watch::default();
        let mut at = |now: u64, found: Found| {
            w.due_with(now, || found)
                .map(|s| (s.state(), s.reason, s.checked_at_ms))
        };
        let t = 1_000_000;
        assert_eq!(at(t, None), None, "no standby says nothing");
        let no = |now| Some((StandbyReady::No, "no_commit".to_string(), now));
        let yes = |now| Some((StandbyReady::Yes, String::new(), now));
        assert_eq!(
            at(t + 1, Some(Err("no_commit"))),
            None,
            "not looked at again yet"
        );
        assert_eq!(at(t + EVERY_MS, Some(Err("no_commit"))), no(t + EVERY_MS));
        let ready = t + 2 * EVERY_MS;
        assert_eq!(at(ready, Some(Ok(()))), yes(ready));
        assert_eq!(at(ready + EVERY_MS, Some(Ok(()))), None);
        assert_eq!(at(ready + AGAIN_MS, Some(Ok(()))), yes(ready + AGAIN_MS));
        // The clock was set back: said again, with the time it has now.
        assert_eq!(at(t, Some(Ok(()))), yes(t));
        // No longer a standby: said once.
        assert_eq!(
            at(t + EVERY_MS, None),
            Some((StandbyReady::Unspecified, String::new(), t + EVERY_MS))
        );
        assert_eq!(at(t + 2 * AGAIN_MS, None), None);
    }
}
