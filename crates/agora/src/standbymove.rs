//! t-15525: a standby copy goes on with its machine's new release by itself. An update restarts the machine's local service (its node);
//! the standby copy is a process of its own under a supervisor of its own, which knows of no update, so it ran the old program until its
//! login service started again, and a hub of a newer store refused its copy (`hub.standby_schema`) all that time.
//!
//! The node of a release, once it is up and past its own check, looks at the standby of its home. One that runs another release is ended
//! once, by force, and its supervisor starts it again from the program on disk, which is the one this node runs. By force, because a
//! supervisor from before this rule starts only a child that ended as a crash does; the copy is made to be cut at any moment
//! (`agora_hub::standby_copy`). A supervisor of this release or later finds [`MOVE_FILE`], starts the standby at once and checks it: one
//! that does not begin in time is started from the program before this one until the supervisor starts anew.

use std::path::{Path, PathBuf};
use std::time::Duration;

use crate::frontdoor::{self, Role};
use crate::standbyrun;

/// `<home>/run/standby.version`: `version pid` of the standby, written once it runs, before it opens its copy (which may
/// move the copy to its store version, for as long as that takes).
pub(crate) const VERSION_FILE: &str = "standby.version";
/// `<home>/run/standby.update`: `version pid`, the release the standby `pid` is ended for, written just before.
pub(crate) const MOVE_FILE: &str = "standby.update";

/// The first look comes after the node's own check ([`crate::supervise::UPDATE_START_WAIT`]): a release put back moves no standby.
const FIRST_LOOK: Duration = Duration::from_secs(90);
const LOOK_EVERY: Duration = Duration::from_secs(20);
/// A standby that followed this long has heard its hub (it gives a silent one up after 25 s), and a candidate asks for votes only after
/// 90 s of silence: no takeover of its own can be under way.
const FOLLOWED_MS: u64 = 30_000;
/// The same for a hub that refused the copy's schema: it answered this shortly ago.
const REFUSED_MS: u64 = 60_000;
/// A supervisor from before this rule takes an end within 10 s of the start for a refusal and leaves the standby stopped.
const RAN_MS: u64 = 15_000;

/// Says that this standby (`version`, `pid`) runs and is about to open its copy.
pub(crate) fn write_started(run: &Path, version: &str, pid: u32) -> std::io::Result<()> {
    agora_platform::write_private(
        &run.join(VERSION_FILE),
        format!("{version} {pid}\n").as_bytes(),
    )
}

/// The version and pid in [`VERSION_FILE`], when there is one.
pub(crate) fn read_started(run: &Path) -> Option<(String, u32)> {
    let text = std::fs::read_to_string(run.join(VERSION_FILE)).ok()?;
    let mut words = text.split_whitespace();
    let version = words.next()?.to_string();
    let pid = words.next()?.parse().ok()?;
    agora_protocol::release::version_shape(&version).then_some((version, pid))
}

/// The release the standby `pid`, which just ended, was ended for. The file goes in any case.
pub(crate) fn take_move(run: &Path, pid: u32) -> Option<String> {
    agora_node::updates::take_pid_marker(&run.join(MOVE_FILE), pid)
        .filter(|v| agora_protocol::release::version_shape(v))
}

/// What a look at the standby found.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Seen {
    /// The release it said it runs; `None` for one from before [`VERSION_FILE`].
    version: Option<String>,
    /// When this run of it started.
    since_ms: u64,
    /// Its state: the word, when it was written, and the detail.
    state: (String, u64, String),
    /// A round it won waits for its takeover.
    won: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Next {
    /// It runs this release.
    Done,
    /// Not at this moment.
    Later,
    Move,
}

/// Whether the standby is ended now, for the release `mine`.
fn next(seen: &Seen, mine: &str, now_ms: u64) -> Next {
    if seen.version.as_deref() == Some(mine) {
        return Next::Done;
    }
    let (word, at, detail) = &seen.state;
    let age = now_ms.saturating_sub(*at);
    // A state from before this run of it says nothing about it: its version is not written yet either.
    if seen.won || *at < seen.since_ms || now_ms.saturating_sub(seen.since_ms) < RAN_MS {
        return Next::Later;
    }
    let refused = agora_protocol::ErrorCode::HubStandbySchema.as_str();
    match word.as_str() {
        "following" if age >= FOLLOWED_MS => Next::Move,
        "refused" if detail == refused && age <= REFUSED_MS => Next::Move,
        _ => Next::Later,
    }
}

/// One look at the standby of `home`, and its end when it is time. `true` when nothing is left to do in this run of the node.
fn look(home: &Path, program: &Path, mine: &str) -> bool {
    let run = home.join("run");
    // The hub's own machine keeps no copy: after a takeover this home is the hub, and nothing of it is ended here.
    if frontdoor::holder(home, Role::Hub).is_some()
        || !frontdoor::load(home).is_some_and(|m| m.has("standby") && !m.has("hub"))
    {
        return true;
    }
    // One started from here on runs the program on disk.
    let Some(child) = frontdoor::supervised_standby(home) else {
        return true;
    };
    let Ok(id) = agora_platform::process_identity(child) else {
        return false;
    };
    let dir = home.join("standby");
    let Some((since_ms, state)) = standbyrun::state_of_run(&dir, child, id.started) else {
        return false;
    };
    let seen = Seen {
        version: read_started(&run)
            .filter(|(_, pid)| *pid == child)
            .map(|(v, _)| v),
        since_ms,
        state,
        won: dir.join(standbyrun::WON_FILE).exists(),
    };
    match next(&seen, mine, agora_hub::server::now_ms()) {
        Next::Done => return true,
        Next::Later => return false,
        Next::Move => {}
    }
    // Only into the program this node proves: one put in place since says another version.
    if crate::update::installed_version(program).as_deref() != Some(mine) {
        return false;
    }
    // Without the note its supervisor takes the end for a crash and starts it again after its wait.
    let _ =
        agora_platform::write_private(&run.join(MOVE_FILE), format!("{mine} {child}\n").as_bytes());
    let ended = agora_platform::kill_one_if_same(&id);
    // Operational log, not UI text.
    crate::err_line(&match &ended {
        Ok(()) => format!(
            "standby: its process {child} ran {}; ended, so that it starts again with {mine}",
            seen.version.as_deref().unwrap_or("an earlier version")
        ),
        Err(e) => format!("standby: its process {child} could not be ended for {mine}: {e}"),
    });
    true
}

/// `AGORA_STANDBY_MOVE_MS` (tests): the wait before the first look and between looks.
fn waits() -> (Duration, Duration) {
    std::env::var("AGORA_STANDBY_MOVE_MS")
        .ok()
        .and_then(|v| v.parse().ok())
        .map(Duration::from_millis)
        .map_or((FIRST_LOOK, LOOK_EVERY), |d| (d, d))
}

/// Looks at the home's standby from a thread of its own until it runs this node's release. Ends it at most once in a run of the node,
/// so a standby that went back to the program before stays there. Only for the node its supervisor runs: one started by hand may be any
/// program.
pub(crate) fn spawn(home: PathBuf, program: PathBuf) {
    // Without the thread the standby goes on as before this rule.
    let _ = std::thread::Builder::new()
        .name("agora-standby-move".into())
        .spawn(move || {
            let (first, every) = waits();
            std::thread::sleep(first);
            if frontdoor::supervised_node(&home) != Some(std::process::id()) {
                return;
            }
            while !look(&home, &program, env!("CARGO_PKG_VERSION")) {
                std::thread::sleep(every);
            }
        });
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests {
    use super::*;

    const NOW: u64 = 1_800_000_000_000;

    fn seen(version: Option<&str>, word: &str, age_ms: u64, detail: &str) -> Seen {
        Seen {
            version: version.map(str::to_string),
            since_ms: NOW - 3_600_000,
            state: (word.into(), NOW - age_ms, detail.into()),
            won: false,
        }
    }

    #[test]
    fn a_standby_is_moved_only_while_its_hub_is_heard() {
        let go = |s: &Seen| next(s, "0.3.103", NOW);
        let following = seen(None, "following", 31_000, "wss://hub:1");
        assert_eq!(go(&following), Next::Move);
        assert_eq!(
            go(&seen(Some("0.3.102"), "following", 31_000, "wss://hub:1")),
            Next::Move
        );
        // It runs this release already, whatever it does.
        for word in ["following", "down", "refused"] {
            assert_eq!(go(&seen(Some("0.3.103"), word, 31_000, "")), Next::Done);
        }
        // Connected a moment ago: the hub may be silent all the same.
        assert_eq!(go(&seen(None, "following", 29_000, "")), Next::Later);
        // The hub is away: this machine may be about to take over, or does.
        for word in ["down", "connecting", "no_link", "diverged"] {
            assert_eq!(go(&seen(None, word, 31_000, "")), Next::Later, "{word}");
        }
        assert_eq!(
            go(&Seen {
                won: true,
                ..following.clone()
            }),
            Next::Later
        );
        // What an earlier run of the standby wrote.
        assert_eq!(
            go(&Seen {
                since_ms: NOW - 1_000,
                ..following
            }),
            Next::Later
        );
    }

    #[test]
    fn a_standby_refused_for_its_schema_is_moved_and_one_refused_otherwise_is_not() {
        let go = |s: &Seen| next(s, "0.3.103", NOW);
        assert_eq!(
            go(&seen(None, "refused", 1_000, "hub.standby_schema")),
            Next::Move
        );
        assert_eq!(
            go(&Seen {
                since_ms: NOW - 14_000,
                ..seen(None, "refused", 1_000, "hub.standby_schema")
            }),
            Next::Later,
            "its supervisor would leave it stopped"
        );
        // Asked again every 10 minutes: what the hub said long ago does not say that it is there.
        assert_eq!(
            go(&seen(None, "refused", 61_000, "hub.standby_schema")),
            Next::Later
        );
        assert_eq!(
            go(&seen(None, "refused", 1_000, "hub.superseded")),
            Next::Later
        );
    }

    #[test]
    fn the_notes_name_one_process_and_one_release() {
        let run = std::env::temp_dir().join(format!("agora-standby-move-{}", std::process::id()));
        std::fs::create_dir_all(&run).unwrap();
        assert_eq!(read_started(&run), None);
        write_started(&run, "0.3.103", 7).unwrap();
        assert_eq!(read_started(&run), Some(("0.3.103".into(), 7)));
        std::fs::write(run.join(VERSION_FILE), "newest 7\n").unwrap();
        assert_eq!(read_started(&run), None);

        let note = |text: &str| std::fs::write(run.join(MOVE_FILE), text).unwrap();
        assert_eq!(take_move(&run, 7), None);
        note("0.3.103 7\n");
        assert_eq!(take_move(&run, 7), Some("0.3.103".into()));
        assert_eq!(take_move(&run, 7), None);
        for stale in ["0.3.103 8\n", "7\n", "newest 7\n"] {
            note(stale);
            assert_eq!(take_move(&run, 7), None, "{stale}");
            assert!(!run.join(MOVE_FILE).exists());
        }
        std::fs::remove_dir_all(&run).unwrap();
    }
}
