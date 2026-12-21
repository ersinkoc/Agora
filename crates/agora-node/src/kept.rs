//! ADR-0160 Amendments C and D (t-11636 slice 4b B+C): what the node keeps of a confined terminal agent its holder started under the
//! node's token and keeps (Windows): the kept job's name, and the grants it takes back once that job is over.
//!
//! Made only where the holder keeps a start (Windows with its confinement on, `agora_platform::holder_keeps_start`).

use std::io;
use std::sync::{Mutex, Weak};

use crate::holder::HolderHub;

/// The name of a kept job (`Local\agora-keep-` and 32 hex digits). It names a kernel object that lets the node tell whether the agent's
/// job is over, so it is never printed: not in a log, an error or a `Debug` (agent-249's read of 4b B+C, M3). It is written only in
/// the node's ledger, which the ledger writes owner-only.
#[derive(Clone, Default, PartialEq, Eq)]
pub struct KeptJobName(String);

impl std::fmt::Debug for KeptJobName {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("KeptJobName(..)")
    }
}

impl KeptJobName {
    /// `name` when it is a kept job's name as the link carries it; anything else is no name.
    pub fn new(name: &str) -> Option<Self> {
        crate::holder_link::kept_job_name_fits(name).then(|| Self(name.to_owned()))
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }

    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }
}

/// How many kept agents' grants may wait at once for their job to end (agent-249's M2). A full list refuses new kept starts: an entry is
/// never dropped to make room, since a dropped entry is a grant nobody takes back while the holder runs.
pub const KEPT_ENDS_MAX: usize = 64;

/// A kept agent's grants, waiting for its job to be over. Its grants are taken back once the job is proven over by its name; while a
/// process is left in it, it is asked again on the next supervision tick. One whose state cannot be told is let go: its grants stay for
/// the sweep at the holder's end, the ledger naming the holder as their owner.
pub enum KeptEnd {
    /// t-11636 slice 4b: one this node started kept: its confinement and hook settings grant.
    /// Its parts boxed: far larger than the other kind (clippy's `large_enum_variant`).
    Started {
        confinement: Box<agora_platform::KeptConfinement>,
        grant: Option<Box<agora_platform::KeptGrant>>,
        job: KeptJobName,
    },
    /// t-11636 slice 5b (ADR-0160 Amendment C decision 4): one an earlier node started that this node took up after its check
    /// ([`agora_platform::kept_take_up_check`]): the ACL ledgers that check found for it, owned by `holder` (pid and start time), which
    /// stays their owner (the ADR's build note: the node takes over the duty to take them back, not the `#owner` line). Its hook
    /// settings grant is not among them: the sweep at the holder's end takes it back (follow-ups).
    TakenUp {
        ledgers: Vec<std::path::PathBuf>,
        holder: (u32, u64),
        job: KeptJobName,
    },
}

impl std::fmt::Debug for KeptEnd {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            Self::Started { .. } => "KeptEnd::Started",
            Self::TakenUp { .. } => "KeptEnd::TakenUp",
        })
    }
}

/// What [`KeptEnd::settle`] found.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Settled {
    /// The job is over: the grants are taken back, the ledger removed.
    Done,
    /// A process is left in the job: asked again later.
    Again,
    /// It cannot be told (the kind that stopped the reading): left to the sweep at the holder's end.
    LeftToSweep(io::ErrorKind),
}

/// One parked entry's step ([`KeptEnds::settle`]): [`KeptEnd`]'s, or a test's.
pub trait Settle {
    fn settle(&mut self) -> Settled;
}

impl Settle for KeptEnd {
    fn settle(&mut self) -> Settled {
        KeptEnd::settle(self)
    }
}

impl KeptEnd {
    /// The kept job's name.
    pub fn job(&self) -> &KeptJobName {
        match self {
            Self::Started { job, .. } | Self::TakenUp { job, .. } => job,
        }
    }

    /// `Started`: the hook settings grant first (its record names the job too), then the confinement. Dropping `self` after `Done`
    /// takes the grants back and removes the ledger. After `LeftToSweep`, one that was kept (the agent ran) takes nothing back: its
    /// grants wait for the sweep at the holder's end, the ledger naming the holder. One parked before `Keep` (refused, or past its
    /// deadline) was never kept, so dropping it takes its grants back at once: the safe side, as for a start of the node's own that
    /// failed. `TakenUp`: [`settle_taken_up`]; dropping one takes nothing back.
    pub fn settle(&mut self) -> Settled {
        match self {
            Self::Started {
                confinement,
                grant,
                job,
            } => {
                if let Some(g) = grant {
                    match g.take_back() {
                        Ok(()) => *grant = None,
                        Err(e) if e.kind() == io::ErrorKind::WouldBlock => return Settled::Again,
                        Err(e) => return Settled::LeftToSweep(e.kind()),
                    }
                }
                match confinement.end(job.as_str()) {
                    Ok(()) => Settled::Done,
                    Err(e) if e.kind() == io::ErrorKind::WouldBlock => Settled::Again,
                    Err(e) => Settled::LeftToSweep(e.kind()),
                }
            }
            Self::TakenUp {
                ledgers,
                holder,
                job,
            } => {
                let holder = *holder;
                settle_taken_up(
                    agora_platform::kept_job_ended(job.as_str()),
                    ledgers,
                    |path| agora_platform::take_back_kept_ledger(path, holder),
                )
            }
        }
    }
}

/// t-11636 slice 5b: a taken-up kept agent's step. Only a job proven over (`ended` is `Ok(true)`: agent-249's M2 of the slice 5 plan)
/// lets its ledgers be taken back, each through `take_back` (which leaves one another owner holds now, or that is gone: its `Ok(true)`
/// and `Ok(false)` are not told apart on purpose, since either way nothing of it is left for this node to take back); a process left in
/// it is `Again`; any other answer takes nothing back and leaves them to the sweep at the holder's end. A ledger that cannot be taken
/// back stops the step there: it and those after it are left to that sweep.
pub(crate) fn settle_taken_up(
    ended: io::Result<bool>,
    ledgers: &mut Vec<std::path::PathBuf>,
    mut take_back: impl FnMut(&std::path::Path) -> io::Result<bool>,
) -> Settled {
    match ended {
        Ok(false) => Settled::Again,
        Err(e) => Settled::LeftToSweep(e.kind()),
        Ok(true) => {
            while let Some(path) = ledgers.first() {
                match take_back(path) {
                    Ok(_) => {
                        ledgers.remove(0);
                    }
                    Err(e) => return Settled::LeftToSweep(e.kind()),
                }
            }
            Settled::Done
        }
    }
}

/// The node's list of [`KeptEnd`]s (memory only: after a node restart they are left to the sweep at the holder's end, and the next
/// session ends a kept agent this node does not track, `HolderHub::end_unadopted_all`, so none is orphaned).
pub struct KeptEnds<T: Settle = KeptEnd>(Mutex<Vec<T>>);

impl<T: Settle> Default for KeptEnds<T> {
    fn default() -> Self {
        Self(Mutex::new(Vec::new()))
    }
}

impl<T: Settle> KeptEnds<T> {
    fn list(&self) -> std::sync::MutexGuard<'_, Vec<T>> {
        self.0.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// Whether a new kept start may be made: the list has room. A soft bound (agent-249's S4): two starts at once may both see room
    /// and park past it; [`Self::park`] never drops one.
    pub fn has_room(&self) -> bool {
        self.list().len() < KEPT_ENDS_MAX
    }

    /// Parks `end`. Never drops one: a start is made only while [`Self::has_room`], so a full list here is one start too many, kept
    /// all the same (its grants are worth more than the bound).
    pub fn park(&self, end: T) {
        self.list().push(end);
    }

    /// One supervision tick: each entry asked once; those done or left to the sweep leave the list. Returned: the kinds that left one
    /// to the sweep, for the caller's log (never the job's name), and the entries that left, which the caller drops away from its
    /// locks: dropping a finished agent's confinement takes its folders' permissions back, which takes seconds on a large worktree.
    pub fn settle(&self) -> (Vec<io::ErrorKind>, Vec<T>) {
        let mut left = Vec::new();
        let mut gone = Vec::new();
        let mut list = self.list();
        for mut e in std::mem::take(&mut *list) {
            match e.settle() {
                Settled::Again => list.push(e),
                Settled::Done => gone.push(e),
                Settled::LeftToSweep(kind) => {
                    left.push(kind);
                    gone.push(e);
                }
            }
        }
        (left, gone)
    }

    pub fn len(&self) -> usize {
        self.list().len()
    }

    pub fn is_empty(&self) -> bool {
        self.list().is_empty()
    }
}

/// A kept agent's grants, held by its terminal: when the terminal goes (the agent ended, or was ended), they are parked in its holder
/// hub's [`KeptEnds`], so the tick takes them back once the job is over. A hub that is gone leaves them to the sweep.
pub struct KeptAgent {
    /// In a lock only so a terminal shared between threads stays `Sync`; nothing but the drop takes it.
    end: Mutex<Option<KeptEnd>>,
    job: KeptJobName,
    hub: Weak<HolderHub>,
}

impl std::fmt::Debug for KeptAgent {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("KeptAgent")
    }
}

impl KeptAgent {
    pub fn new(end: KeptEnd, hub: Weak<HolderHub>) -> Self {
        Self {
            job: end.job().clone(),
            end: Mutex::new(Some(end)),
            hub,
        }
    }

    pub fn job(&self) -> &KeptJobName {
        &self.job
    }
}

impl Drop for KeptAgent {
    fn drop(&mut self) {
        let end = self.end.get_mut().unwrap_or_else(|e| e.into_inner()).take();
        if let (Some(end), Some(hub)) = (end, self.hub.upgrade()) {
            hub.kept_ends().park(end);
        }
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests {
    use super::*;

    const NAME: &str = "Local\\agora-keep-0123456789abcdef0123456789abcdef";

    /// agent-249's M3: the name is never printed; only a kept job's name is one.
    #[test]
    fn a_kept_job_name_is_never_printed_and_only_a_kept_jobs_name_is_one() {
        let name = KeptJobName::new(NAME).unwrap();
        assert_eq!(name.as_str(), NAME);
        assert!(!format!("{name:?}").contains("0123456789abcdef"));
        for other in [
            "",
            "Local\\agora-keep-",
            "Local\\agora-keep-0123456789ABCDEF0123456789abcdef",
            "Global\\agora-keep-0123456789abcdef0123456789abcdef",
            "Local\\agora-keep-0123456789abcdef0123456789abcdef0",
        ] {
            assert!(KeptJobName::new(other).is_none(), "{other:?}");
        }
    }

    struct FakeEnd {
        answers: Vec<Settled>,
    }

    impl Settle for FakeEnd {
        fn settle(&mut self) -> Settled {
            if self.answers.len() > 1 {
                self.answers.remove(0)
            } else {
                self.answers[0]
            }
        }
    }

    /// t-11636 slice 5b (agent-249's M2 of the slice 5 plan): a taken-up agent's ledgers are taken back only once its job is proven
    /// over; an answer that is neither (an error) takes nothing back, and one that fails stops the step with the rest left.
    #[test]
    fn a_taken_up_agents_ledgers_are_taken_back_only_once_its_job_is_proven_over() {
        let paths = || vec![std::path::PathBuf::from("a"), std::path::PathBuf::from("b")];
        let taken = std::cell::RefCell::new(Vec::new());
        let mut ledgers = paths();
        let back = |p: &std::path::Path| {
            taken.borrow_mut().push(p.to_path_buf());
            Ok(true)
        };
        assert_eq!(
            settle_taken_up(
                Err(io::Error::from(io::ErrorKind::PermissionDenied)),
                &mut ledgers,
                &back
            ),
            Settled::LeftToSweep(io::ErrorKind::PermissionDenied)
        );
        assert_eq!(
            settle_taken_up(Ok(false), &mut ledgers, &back),
            Settled::Again
        );
        assert!(
            taken.borrow().is_empty(),
            "nothing taken back before the job is over"
        );
        assert_eq!(ledgers, paths());
        assert_eq!(
            settle_taken_up(Ok(true), &mut ledgers, &back),
            Settled::Done
        );
        assert_eq!(*taken.borrow(), paths());
        assert!(ledgers.is_empty());
        // One that fails stops there: it and the rest are left.
        let mut ledgers = paths();
        let mut calls = 0;
        let got = settle_taken_up(Ok(true), &mut ledgers, |_| {
            calls += 1;
            Err(io::Error::from(io::ErrorKind::Other))
        });
        assert_eq!(
            (got, calls, ledgers),
            (Settled::LeftToSweep(io::ErrorKind::Other), 1, paths())
        );
    }

    /// agent-249's M2: the list is bounded (a full one refuses new kept starts, it never drops one); an entry leaves it once its job
    /// is over or cannot be told, and stays while a process is left in the job.
    #[test]
    fn the_kept_ends_are_bounded_and_settled_once_their_jobs_are_over() {
        let ends: KeptEnds<FakeEnd> = KeptEnds::default();
        for _ in 0..KEPT_ENDS_MAX - 1 {
            ends.park(FakeEnd {
                answers: vec![Settled::Again],
            });
        }
        assert!(ends.has_room());
        ends.park(FakeEnd {
            answers: vec![Settled::Again, Settled::Done],
        });
        assert!(!ends.has_room(), "a full list refuses new kept starts");
        // Parked all the same past the bound: never dropped.
        ends.park(FakeEnd {
            answers: vec![Settled::LeftToSweep(io::ErrorKind::PermissionDenied)],
        });
        assert_eq!(ends.len(), KEPT_ENDS_MAX + 1);
        let (left, gone) = ends.settle();
        assert_eq!(left, vec![io::ErrorKind::PermissionDenied]);
        assert_eq!(
            gone.len(),
            1,
            "handed to the caller, dropped away from the list's lock"
        );
        assert_eq!(ends.len(), KEPT_ENDS_MAX);
        let (left, gone) = ends.settle();
        assert!(left.is_empty());
        assert_eq!(gone.len(), 1);
        assert_eq!(ends.len(), KEPT_ENDS_MAX - 1);
        assert!(ends.has_room());
    }
}
