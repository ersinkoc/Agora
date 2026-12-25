//! A note the node leaves about the holder it is connected to (ADR-0093 "Build status"): the link version it agreed with it.
//!
//! `agora doctor` and `agora status` are not the node, so the holder does not answer them (it admits only the node holding the role
//! lock, `docs/specs/holder-link.md`). They cannot ask it its version, and they must not attach to it. The node already knows the
//! answer from its `Hello`; it writes it to `<home>/run/hold.link` (owner-only) and the readers check that the holder it names still
//! runs. Nothing here touches the holder or any agent's data.

use std::io::Read;
use std::path::{Path, PathBuf};

use crate::holder_link::LINK_VERSION_PROOF;

/// ADR-0079 Amendment B: the two places a home has for a holder. An earlier version knows the first only.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Place {
    /// `run/`.
    First,
    /// `run/2/`, for a holder beside one from an earlier version.
    Second,
}

impl Place {
    pub const ALL: [Self; 2] = [Self::First, Self::Second];

    /// The place's folder beneath the home.
    fn beneath(self) -> &'static str {
        match self {
            Self::First => "run",
            Self::Second => "run/2",
        }
    }

    pub fn dir(self, home: &Path) -> PathBuf {
        home.join(self.beneath())
    }
}

const HOLDER_INFO: &str = "hold.pid";
/// A PID, start time and agent count fit in fewer than 64 bytes, even at their type bounds.
const MAX_HOLDER_INFO_BYTES: u64 = 128;

/// The holder's identity and agent count note, written as `pid start agents`.
pub fn info_path(home: &Path, place: Place) -> PathBuf {
    place.dir(home).join(HOLDER_INFO)
}

/// Read a holder note and confirm the process has the recorded start time.
pub fn read_identity(home: &Path, place: Place) -> Option<(u32, u64, usize)> {
    let (pid, start, kept) = read_info(home, place)?;
    (agora_platform::process_start_time(pid) == Some(start)).then_some((pid, start, kept))
}

fn read_info(home: &Path, place: Place) -> Option<(u32, u64, usize)> {
    // This note can select a process to stop. Refuse links in every path component beneath the home.
    let note = Path::new(place.beneath()).join(HOLDER_INFO);
    let file = agora_platform::open_read_beneath_no_follow(home, &note).ok()?;
    if !file.metadata().ok()?.is_file() {
        return None;
    }
    let mut text = String::new();
    file.take(MAX_HOLDER_INFO_BYTES)
        .read_to_string(&mut text)
        .ok()?;
    let mut fields = text.split_whitespace();
    Some((
        fields.next()?.parse().ok()?,
        fields.next()?.parse().ok()?,
        fields.next()?.parse().ok()?,
    ))
}

/// `<home>/run/hold.link`: `version pid start` on one line.
pub fn path(home: &Path, place: Place) -> PathBuf {
    place.dir(home).join("hold.link")
}

/// Records the version agreed with the holder `pid` (started at `start`). Best effort: a note that cannot be written only means that
/// doctor stays silent.
pub fn write(home: &Path, place: Place, version: u16, pid: u32, start: u64) {
    let _ = agora_platform::write_private(
        &path(home, place),
        format!("{version} {pid} {start}\n").as_bytes(),
    );
}

/// t-6783: records that the node refused this home's holder, which speaks only link `version` (1 or 2), under the identity the holder
/// wrote itself (`run/hold.pid`, checked against its start time), so `agora doctor` and `agora status` can name it. `true` when the
/// note is new or changed (the caller logs it once); `false` when it already said so, or the holder's identity cannot be read (nothing
/// is written then: doctor stays silent rather than name a process it cannot vouch for).
pub fn note_refused(home: &Path, place: Place, version: u16) -> bool {
    let Some((pid, start, _)) = read_identity(home, place) else {
        return false;
    };
    if running_holder(home, place)
        .is_some_and(|h| h.pid == pid && h.start == start && h.version == version)
    {
        return false;
    }
    write(home, place, version, pid, start);
    true
}

/// A running holder the node refuses (t-6783): it speaks only link version 1 or 2, below the proof (ADR-0137).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RefusedHolder {
    pub pid: u32,
    pub version: u16,
    /// How many agents it keeps, unseen by the node (`run/hold.pid`), 0 when that cannot be read.
    pub kept: usize,
}

/// The holder of `home` when the node's note says it speaks only link version 1 or 2 and that process still runs (same pid and start
/// time): one the node refuses. `None` for no note, a newer holder, an ended holder or a stale note. Read only.
pub fn refused_holder(home: &Path) -> Option<RefusedHolder> {
    running_holders(home).find_map(|h| h.as_refused(home))
}

/// The running holder's identity and negotiated link version, from the node's note.
pub(crate) struct RunningHolder {
    pub(crate) pid: u32,
    pub(crate) version: u16,
    start: u64,
    place: Place,
}

impl RunningHolder {
    pub(crate) fn as_refused(&self, home: &Path) -> Option<RefusedHolder> {
        (self.version < LINK_VERSION_PROOF).then(|| RefusedHolder {
            pid: self.pid,
            version: self.version,
            kept: read_info(home, self.place)
                .filter(|&(pid, start, _)| pid == self.pid && start == self.start)
                .map_or(0, |(_, _, kept)| kept),
        })
    }
}

/// `<home>/run/hold.nostep`: `pid start` of a keeper that answered the confined-start probe `NotHere` (a macOS keeper from before
/// ADR-0160 step 7: it negotiates link version 7 and runs no confined start).
fn no_step_path(home: &Path, place: Place) -> PathBuf {
    place.dir(home).join("hold.nostep")
}

/// ADR-0160 Amendment B: records that the keeper `pid` (started at `start`) does not run a confined start, so `agora doctor`, which
/// cannot ask the keeper, can name it although its link version passes. Best effort, like [`write`].
pub fn note_no_confined_start(home: &Path, place: Place, pid: u32, start: u64) {
    let _ = agora_platform::write_private(
        &no_step_path(home, place),
        format!("{pid} {start}\n").as_bytes(),
    );
}

/// The running keeper's pid when the note says it does not run a confined start; `None` for no note, a note for another process
/// (a recycled pid or a replaced keeper) or a keeper that ended.
pub(crate) fn keeper_without_confined_start(home: &Path) -> Option<u32> {
    running_holders(home).find_map(|running| {
        let text = std::fs::read_to_string(no_step_path(home, running.place)).ok()?;
        let mut w = text.split_whitespace();
        let (pid, start): (u32, u64) = (w.next()?.parse().ok()?, w.next()?.parse().ok()?);
        (pid == running.pid && start == running.start).then_some(pid)
    })
}

/// The running keepers' processes, for `agora doctor` and `agora status`.
pub fn keeper_processes(home: &Path) -> Vec<u32> {
    running_holders(home).map(|h| h.pid).collect()
}

/// How many agents the running holders of `home` keep, in both places.
pub fn agents_kept(home: &Path) -> usize {
    Place::ALL
        .into_iter()
        .filter_map(|p| read_identity(home, p))
        .map(|(_, _, kept)| kept)
        .sum()
}

/// The running holders of both places, the first place's first.
pub(crate) fn running_holders(home: &Path) -> impl Iterator<Item = RunningHolder> + '_ {
    Place::ALL
        .into_iter()
        .filter_map(|p| running_holder(home, p))
}

/// t-15499: the running keepers that speak an older link version than `newest` and keep an agent, each with how many. Read only.
pub fn older_keepers(home: &Path, newest: u16) -> Vec<(u32, usize)> {
    running_holders(home)
        .filter(|k| k.version < newest)
        .filter_map(|k| {
            let (pid, start, kept) = read_info(home, k.place)?;
            (pid == k.pid && start == k.start && kept > 0).then_some((pid, kept))
        })
        .collect()
}

/// Read the version without contacting the holder. A reused PID does not validate the old note.
pub(crate) fn running_holder(home: &Path, place: Place) -> Option<RunningHolder> {
    if !agora_platform::HOLDER_BUILT {
        return None;
    }
    let text = std::fs::read_to_string(path(home, place)).ok()?;
    let mut w = text.split_whitespace();
    let (version, pid, start): (u16, u32, u64) = (
        w.next()?.parse().ok()?,
        w.next()?.parse().ok()?,
        w.next()?.parse().ok()?,
    );
    if agora_platform::process_start_time(pid) != Some(start) {
        return None;
    }
    Some(RunningHolder {
        pid,
        version,
        start,
        place,
    })
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests {
    use super::*;
    use std::ops::Deref;

    struct Home(PathBuf);

    impl Deref for Home {
        type Target = Path;

        fn deref(&self) -> &Path {
            &self.0
        }
    }

    impl Drop for Home {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    fn home(name: &str) -> Home {
        let nonce = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let d = std::env::temp_dir().join(format!(
            "agora-holder-note-{name}-{}-{nonce}",
            std::process::id()
        ));
        std::fs::create_dir(&d).unwrap();
        std::fs::create_dir(d.join("run")).unwrap();
        Home(d)
    }

    /// t-15499: only a running holder of an older version that keeps an agent counts, and only by its own process.
    #[test]
    fn an_older_keeper_counts_only_while_it_runs_and_keeps_an_agent() {
        if !agora_platform::HOLDER_BUILT {
            return;
        }
        let h = home("older");
        let me = std::process::id();
        let start = agora_platform::process_start_time(me).unwrap();
        let keeps_in = |place, pid: u32, start: u64, agents: usize| {
            std::fs::write(info_path(&h, place), format!("{pid} {start} {agents}\n")).unwrap();
        };
        let keeps = |pid, start, agents| keeps_in(Place::First, pid, start, agents);
        assert_eq!(older_keepers(&h, 9), []);
        write(&h, Place::First, 6, me, start);
        assert_eq!(older_keepers(&h, 9), []);
        keeps(me, start, 3);
        assert_eq!(older_keepers(&h, 9), [(me, 3)]);
        assert_eq!(older_keepers(&h, 6), []);
        keeps(me, start, 0);
        assert_eq!(older_keepers(&h, 9), []);
        keeps(me, start + 1, 3);
        assert_eq!(older_keepers(&h, 9), []);
        keeps(me, start, 3);
        write(&h, Place::First, 6, me, start + 1);
        assert_eq!(older_keepers(&h, 9), []);
        // One in each place: both.
        write(&h, Place::First, 6, me, start);
        std::fs::create_dir_all(info_path(&h, Place::Second).parent().unwrap()).unwrap();
        write(&h, Place::Second, 7, me, start);
        keeps_in(Place::Second, me, start, 2);
        assert_eq!(older_keepers(&h, 9), [(me, 3), (me, 2)]);
        assert_eq!(older_keepers(&h, 7), [(me, 3)]);
    }

    /// t-6783: a running holder of link version 1 or 2 is the refused one; 3 and later, an ended one, a recycled pid or garbage are not.
    #[test]
    fn only_a_running_holder_below_the_proof_is_refused() {
        if !agora_platform::HOLDER_BUILT {
            return;
        }
        let h = home("refused");
        let me = std::process::id();
        let start = agora_platform::process_start_time(me).unwrap();
        // No note.
        assert_eq!(refused_holder(&h), None);
        // Version 1 and running (this process stands in for the holder), keeping 2 agents.
        write(&h, Place::First, 1, me, start);
        std::fs::write(info_path(&h, Place::First), format!("{me} {start} 2\n")).unwrap();
        assert_eq!(
            refused_holder(&h),
            Some(RefusedHolder {
                pid: me,
                version: 1,
                kept: 2
            })
        );
        std::fs::write(
            info_path(&h, Place::First),
            format!("{me} {} 2\n", start + 1),
        )
        .unwrap();
        assert_eq!(
            refused_holder(&h),
            Some(RefusedHolder {
                pid: me,
                version: 1,
                kept: 0
            })
        );
        // Version 2: refused too.
        write(&h, Place::First, 2, me, start);
        assert_eq!(refused_holder(&h).map(|r| r.version), Some(2));
        // Version 3 (the proof): not refused.
        write(&h, Place::First, 3, me, start);
        assert_eq!(refused_holder(&h), None);
        // Version 1 but a different start time (a recycled pid) or garbage.
        write(&h, Place::First, 1, me, start + 1);
        assert_eq!(refused_holder(&h), None);
        std::fs::write(path(&h, Place::First), "x\n").unwrap();
        assert_eq!(refused_holder(&h), None);
    }

    /// t-6783: the node notes a refused holder under the identity the holder wrote (`run/hold.pid`, checked against its start time),
    /// says it is new once (the caller logs it once), and writes nothing for a holder whose identity it cannot read.
    #[test]
    fn a_refused_holder_is_noted_once_under_its_own_identity() {
        if !agora_platform::HOLDER_BUILT {
            return;
        }
        let h = home("note-refused");
        let me = std::process::id();
        let start = agora_platform::process_start_time(me).unwrap();
        // No identity to vouch for: nothing written.
        assert!(!note_refused(&h, Place::First, 2));
        assert!(!path(&h, Place::First).exists());
        // A stale identity (another start time): nothing written.
        std::fs::write(
            info_path(&h, Place::First),
            format!("{me} {} 1\n", start + 1),
        )
        .unwrap();
        assert!(!note_refused(&h, Place::First, 2));
        assert!(!path(&h, Place::First).exists());
        std::fs::write(info_path(&h, Place::First), format!("{me} {start} 1\n")).unwrap();
        assert!(note_refused(&h, Place::First, 2), "new");
        assert!(!note_refused(&h, Place::First, 2), "said once");
        assert_eq!(
            refused_holder(&h),
            Some(RefusedHolder {
                pid: me,
                version: 2,
                kept: 1
            })
        );
        // The same holder seen at another version (a test, or a misreport) is said again.
        assert!(note_refused(&h, Place::First, 1));
    }

    /// ADR-0160 Amendment B: the note names the running keeper it was written for, and nothing else.
    #[test]
    fn a_keeper_that_runs_no_confined_start_is_named_only_while_it_runs() {
        if !agora_platform::HOLDER_BUILT {
            return;
        }
        let h = home("nostep");
        let me = std::process::id();
        let start = agora_platform::process_start_time(me).unwrap();
        assert_eq!(keeper_without_confined_start(&h), None);
        write(&h, Place::First, 7, me, start);
        assert_eq!(keeper_without_confined_start(&h), None, "no note yet");
        note_no_confined_start(&h, Place::First, me, start);
        assert_eq!(keeper_without_confined_start(&h), Some(me));
        note_no_confined_start(&h, Place::First, me, start + 1);
        assert_eq!(
            keeper_without_confined_start(&h),
            None,
            "another start time"
        );
        std::fs::write(no_step_path(&h, Place::First), "garbage").unwrap();
        assert_eq!(keeper_without_confined_start(&h), None);
    }
}
