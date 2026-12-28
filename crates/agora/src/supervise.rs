//! `agora supervise hub|node`: the supervisor the front door starts detached instead of the role itself (ADR-0062 item 8).
//!
//! It runs the role's own command line (the one `agora` ran before, from `machine.toml`) as a child bound to it
//! (`agora_platform::spawn_bound`), and starts it again after a crash by the rule of `agora_core::restart`: never after exit code 0,
//! never after an end soon after the start (a refusal), once per 30 s at most, giving up after 5 restarts in 10 minutes. Every
//! decision is a line in the role's log and in the owner-only `run/<role>.restarts`, which `agora status` reads. Under a service
//! (`--log`) every end the supervisor decides itself exits 0, so the service manager restarts only a crash of the supervisor itself.
//!
//! One end soon after the start is no refusal: the role's folder has no room left (`storagecheck::EXIT_NO_SPACE`). It passes without
//! anyone touching Agora, so the supervisor looks again each minute, without an end, and starts the role once there is room. Only a
//! front door that waits for a first start gets that end at once, to say it to the person who typed `agora`.
//!
//! The supervisor holds the role's lock (`run/<role>.lock`), so two never run on one Agora folder: the front door takes the lock,
//! starts the supervisor and writes the supervisor's process id in it; a supervisor started any other way takes the lock itself.
//! `agora down` stops the supervisor and the child goes with it (Windows: the job ends it; Unix: the stop request is passed on, and a
//! child whose supervisor is killed ends by `agora_platform::end_with_supervisor`).
//!
//! What happens to agents is unchanged: a node child that crashes leaves its agents as any crashed node does (Unix: they keep
//! running in their own sessions and the restarted node finds them by the survivor check of ADR-0060; Windows: each agent is in a
//! job of the node that ends with it), and the restarted node follows the ledger and its resume setting (ADR-0060, default "ask").

use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use agora_core::restart::{Ending, Next, RestartRule, Restarts};
use agora_hub::store::raise::Back;
use agora_i18n::{key, Arg};

use crate::frontdoor::{self, Claim, LockInfo, Role};
use crate::{home, Say};

/// How long a supervisor waits for the front door that started it to write its process id in the lock. The wait ends sooner when that
/// front door ends or lets go of the lock, so this bounds only one that hangs. Not a few seconds (F518964): on a busy disk, as after a
/// machine's start, one small write can take that long, and a supervisor that gave up left the machine without Agora.
const HANDOFF: Duration = Duration::from_secs(60);

/// How often a supervisor that waits for free space looks whether there is room: a full disk is emptied by a person or a cleaner, and
/// each look writes and removes a scratch file of 1 MB.
const SPACE_LOOK: Duration = Duration::from_secs(60);

/// When the role ends because its folder has no room left.
pub(crate) struct Space<'a> {
    /// Whether a first start waits too: under a service. Else only a role that ran under this supervisor before.
    pub from_start: bool,
    /// Whether the role's folder still takes nothing.
    pub full: &'a dyn Fn() -> bool,
    pub look: Duration,
}

/// Sleeps `wait` or until a stop is asked.
fn wait_or_stop(wait: Duration, stop: &dyn Fn() -> bool) {
    let end = Instant::now() + wait;
    while Instant::now() < end && !stop() {
        std::thread::sleep(Duration::from_millis(100));
    }
}

/// `f`, and under a service again each `look` while it fails because the disk is full: what a supervisor writes before it starts its
/// role (its folders, its lock, its log). Said once. A stop asked meanwhile gives the error back.
fn once_there_is_room<T>(
    service: bool,
    look: Duration,
    stop: &dyn Fn() -> bool,
    mut say: impl FnMut(),
    mut f: impl FnMut() -> std::io::Result<T>,
) -> std::io::Result<T> {
    let mut said = false;
    loop {
        match f() {
            Err(e) if service && crate::storagecheck::no_room(&e) && !stop() => {
                if !std::mem::replace(&mut said, true) {
                    say();
                }
                wait_or_stop(look, stop);
            }
            r => return r,
        }
    }
}

/// Writes that this role is up, what its supervisor waits for after an update. On a full disk it is tried again each second beside the
/// role, which runs meanwhile.
pub(crate) fn say_started(write: impl Fn() -> std::io::Result<()> + Send + 'static) {
    if write().is_err_and(|e| crate::storagecheck::no_room(&e)) {
        // Without the thread the note is missing, as it was before.
        let _ = std::thread::Builder::new()
            .name("agora-started".into())
            .spawn(move || {
                once_there_is_room(true, Duration::from_secs(1), &|| false, || {}, write)
            });
    }
}

/// The lines kept in `run/<role>.restarts`.
const RECORD_LINES: usize = 20;

/// How a child ended: an exit code, or (Unix) the signal that killed it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct End {
    pub code: i32,
    /// 0 when it exited with `code`.
    pub signal: i32,
}

impl End {
    fn of(status: &std::process::ExitStatus) -> End {
        End {
            code: status.code().unwrap_or(-1),
            signal: agora_platform::exit_signal(status).unwrap_or(0),
        }
    }

    /// Whether the role ended because its folder has no room left.
    fn no_space(&self) -> bool {
        self.signal == 0 && self.code == i32::from(crate::storagecheck::EXIT_NO_SPACE)
    }

    /// The child's end as the supervisor's own exit code: never 0 (a signal or an out-of-range code becomes 1).
    fn failure(self) -> i32 {
        if self.signal == 0 && (1..=255).contains(&self.code) {
            self.code
        } else {
            1
        }
    }
}

/// What the supervisor did, for its log and its record.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Event {
    /// The child could not be tied to the supervisor, so it is not started (it could outlive the supervisor).
    NotBound,
    /// A stop request reached the supervisor; the child was stopped with it.
    StopRequest,
    /// The child exited with code 0.
    Stopped,
    /// The child ended too soon after its start to be a crash.
    Refused { end: End, up_ms: u64 },
    /// The child crashed and starts again after `wait_ms`.
    Restarting {
        end: End,
        up_ms: u64,
        wait_ms: u64,
        count: usize,
    },
    /// The child ended because its folder has no room left; it starts again once there is some.
    NoSpace,
    /// There is room again: the child starts now.
    SpaceAgain,
    /// The child crashed once more after the allowed restarts.
    GaveUp { end: End },
    /// Before a start: the role already answers here (started by hand), so starting another would fight over its socket or port.
    AlreadyRunning,
    /// Before a start: the lock no longer names this supervisor (`agora down` ran, or another took over).
    LostLock,
    /// ADR-0019 Amendment A: the node put release `version` in place and ended to hand over; started again at once.
    UpdateRestart { version: String },
    /// The node of release `version` started (it wrote its version): the update is done.
    Updated { version: String },
    /// The node of release `version` did not start in time: the previous program was put back and starts; the release is recorded as
    /// failed and never applied again.
    PutBack { version: String },
    /// After [`Self::PutBack`]: that the release failed could not be written down. The previous program starts all the same, and the
    /// record is tried again ([`FailedReleases`]).
    NotRecorded { version: String, error: String },
    /// The release `version` did not start and the previous program could not be put in its place: tried again after the release's next
    /// start.
    NotPutBack { version: String, error: String },
    /// The program could not be started, in the middle of an update or after its put-back: tried again.
    NotStarted { error: String },
    /// ADR-0019 Amendment C, C3 (Q4): the hub's supervisor ended the node of release `version` because that release went back with
    /// the hub; the program now on disk starts at once.
    WentBack { version: String },
    /// ADR-0019 Amendment D, D3: the child ended with the update code only to start again as it is (`run/node.restart` or
    /// `run/hub.restart` named it); the same program starts at once, not counted as a crash.
    AskedRestart,
}

/// How long the node of a new release has to say it started ([`agora_node::updates::VERSION_FILE`]) before the previous program is
/// put back.
pub(crate) const UPDATE_START_WAIT: Duration = Duration::from_secs(60);

/// ADR-0019 Amendment A decisions 5 and 6: what the supervisor does about a node's update, and (Amendment C, C3) about a hub's restart
/// into its machine's new release.
pub(crate) trait Updater {
    /// The child ended with `end`: the release it handed over, to start at once; `None` for any other end (a hand-off left without
    /// the update's exit code is forgotten).
    fn handed_over(&mut self, end: End) -> Option<String>;
    /// Whether the child `pid` started for that release said it is up.
    fn started(&mut self, pid: u32) -> bool;
    /// It did not: the previous program is put back and the release recorded as failed. `Ok(Some(_))`: it is back, only the record
    /// could not be written now. An error: the release is still in place, and the next call tries again.
    fn put_back(&mut self) -> std::io::Result<Option<std::io::Error>>;
    /// Whether the release just handed over failed here before under this supervisor, its record not written yet: it is put back at once.
    fn failed_here(&self) -> bool {
        false
    }
    /// It did: the hand-off is forgotten.
    fn done(&mut self);
    /// A stop came before the node of the release handed over said it is up: the check is kept for the next supervisor (t-601).
    fn keep_unchecked(&mut self) {}
    /// At the supervisor's start: the release a stopped supervisor left unchecked; its first child is checked for it as after a
    /// hand-over.
    fn unchecked(&mut self) -> Option<String> {
        None
    }
    /// The child `pid` ended: the release it ran when the hub's supervisor ended it because that release went back with the hub (Q4),
    /// to start the program now on disk at once; `None` for any other end.
    fn went_back(&mut self, _pid: u32) -> Option<String> {
        None
    }
    /// t-15525: the child `pid` was ended so that it starts again with the release its machine's node runs: that release, checked as one
    /// handed over; `None` for any other end.
    fn moved_on(&mut self, _pid: u32) -> Option<String> {
        None
    }
    /// D3: the child `pid`, which ended with the update code and handed nothing over, asked to start again as it is (its restart
    /// marker names it; the marker is taken in any case).
    fn asked_restart(&mut self, _pid: u32) -> bool {
        false
    }
}

/// t-15525: the standby's release ([`crate::standbymove`]). The program on disk is its node's and proven by that node, so it is never
/// replaced here: a standby that does not come up with it is started from the program before it, until this supervisor starts anew.
pub(crate) struct StandbyUpdater {
    run: PathBuf,
    /// The program before the one on disk, as an update keeps it beside it.
    previous: PathBuf,
    /// The standby is started from `previous`.
    back: std::rc::Rc<std::cell::Cell<bool>>,
}

impl Updater for StandbyUpdater {
    fn handed_over(&mut self, _: End) -> Option<String> {
        None
    }
    fn started(&mut self, pid: u32) -> bool {
        crate::standbymove::read_started(&self.run).is_some_and(|(_, p)| p == pid)
    }
    fn put_back(&mut self) -> std::io::Result<Option<std::io::Error>> {
        // Without it the standby starts once more as it is, by the restart rule.
        self.back.set(self.previous.is_file());
        Ok(None)
    }
    fn done(&mut self) {}
    fn moved_on(&mut self, pid: u32) -> Option<String> {
        let version = crate::standbymove::take_move(&self.run, pid)?;
        self.back.set(false);
        Some(version)
    }
}

/// `cmd` with another program: the same arguments, environment and folder. Where its output goes is the caller's to set; its input is
/// this process's own, as `cmd`'s is (nothing here sets it).
fn with_program(cmd: &std::process::Command, program: &Path) -> std::process::Command {
    let mut other = std::process::Command::new(program);
    other.args(cmd.get_args());
    for (k, v) in cmd.get_envs() {
        match v {
            Some(v) => other.env(k, v),
            None => other.env_remove(k),
        };
    }
    if let Some(dir) = cmd.get_current_dir() {
        other.current_dir(dir);
    }
    other
}

/// ADR-0019 Amendment C, C3 (Q4): the home's node that the hub's supervisor ends because its release went back with the hub,
/// `run/node.back` ("<version> <pid>"), written just before it is ended. Its own supervisor reads it when that child ends and starts the
/// program now on disk at once: the node ends soon after its start, which the restart rule would take for a refusal and leave it
/// stopped, and it is no crash either.
const NODE_BACK_FILE: &str = "node.back";

fn write_node_back(run: &Path, version: &str, pid: u32) -> std::io::Result<()> {
    agora_platform::write_private(
        &run.join(NODE_BACK_FILE),
        format!("{version} {pid}\n").as_bytes(),
    )
}

/// The release named for child `pid`, the file taken in any case (one naming another child is stale).
fn take_node_back(run: &Path, pid: u32) -> Option<String> {
    agora_node::updates::take_pid_marker(&run.join(NODE_BACK_FILE), pid).filter(|v| !v.is_empty())
}

/// No updates (the tests of the restart rule).
#[cfg(test)]
pub(crate) struct NoUpdates;

#[cfg(test)]
impl Updater for NoUpdates {
    fn handed_over(&mut self, _: End) -> Option<String> {
        None
    }
    fn started(&mut self, _: u32) -> bool {
        true
    }
    fn put_back(&mut self) -> std::io::Result<Option<std::io::Error>> {
        Ok(None)
    }
    fn done(&mut self) {}
}

/// How long between two tries to put a program back or to start it, in the middle of an update (at most a look for room).
const SWAP_AGAIN: Duration = Duration::from_secs(5);

/// How long between two tries to write down that a release failed.
const RECORD_AGAIN: Duration = Duration::from_secs(10);

/// The releases put back whose record (`update-failed`) could not be written: a virus scanner or a backup may hold the file for a
/// moment, or the disk is full. Kept in memory until it is written, so that this supervisor does not start such a release again, and
/// tried again beside the role: a record never keeps the machine without its node.
#[derive(Clone, Default)]
struct FailedReleases(Arc<Mutex<Vec<(String, String)>>>);

impl FailedReleases {
    fn st(&self) -> std::sync::MutexGuard<'_, Vec<(String, String)>> {
        self.0.lock().unwrap_or_else(|e| e.into_inner())
    }

    fn has(&self, version: &str, sha256: &str) -> bool {
        self.st().iter().any(|(v, s)| v == version && s == sha256)
    }

    /// Writes the record in `data` now, or else later. Gives the error of the first try.
    fn record(
        &self,
        data: &Path,
        version: &str,
        sha256: &str,
        again: Duration,
    ) -> Option<std::io::Error> {
        let error = agora_node::updates::record_failed(data, version, sha256).err()?;
        let one = (version.to_string(), sha256.to_string());
        if self.has(version, sha256) {
            // Tried again already.
            return Some(error);
        }
        self.st().push(one.clone());
        let (me, data) = (self.clone(), data.to_path_buf());
        // Without the thread it stays in memory only.
        let _ = std::thread::Builder::new()
            .name("agora-failed".into())
            .spawn(move || loop {
                std::thread::sleep(again);
                if agora_node::updates::record_failed(&data, &one.0, &one.1).is_ok() {
                    me.st().retain(|o| *o != one);
                    return;
                }
            });
        Some(error)
    }
}

/// A node's updates: the program this supervisor runs (resolved at its start, `AGORA_PROGRAM` for the node) and its `run` folder.
pub(crate) struct NodeUpdater {
    program: PathBuf,
    run: PathBuf,
    handoff: Option<agora_node::updates::Handoff>,
    failed: FailedReleases,
}

impl NodeUpdater {
    pub(crate) fn new(program: PathBuf, run: PathBuf) -> Self {
        Self {
            program,
            run,
            handoff: None,
            failed: FailedReleases::default(),
        }
    }

    /// What earlier updates left: the program Windows moved aside (`.old`, `.old-<pid>-<n>`, removable once nothing runs it) and a
    /// copy that was never renamed (`.new`); a hand-off no update is waiting on. Gives the error when the second name an update left
    /// behind could not be renewed, for the log.
    pub(crate) fn clean_leftovers(&self) -> Option<std::io::Error> {
        use agora_node::updates::Handoff;
        let mut left = leftovers(&self.program);
        let mut not_renewed = None;
        // ADR-0188 (S3): the same for the second name where it is a file of the program (Windows).
        if !agora_platform::SECOND_NAME_IS_LINK {
            // First, while what an update moved aside is still there to compare: one that a release before 0.3.99 left behind.
            not_renewed = agora_platform::renew_second_name_left_behind(&self.program, &left).err();
            left.extend(second_name_leftovers(&self.program));
        }
        // One that could not be renewed: what it is compared with stays, so the next start tries again.
        if not_renewed.is_none() {
            for file in left {
                let _ = std::fs::remove_file(file);
            }
        }
        Handoff::clear(&self.run);
        not_renewed
    }
}

/// What updates left of `file` beside it: a copy never renamed (`.new`) and the files Windows moved aside.
fn leftovers(file: &Path) -> Vec<PathBuf> {
    let (Some(dir), Some(name)) = (file.parent(), file.file_name()) else {
        return Vec::new();
    };
    let name = name.to_string_lossy();
    let (new, old, aside) = (
        format!("{name}.new"),
        format!("{name}.old"),
        format!("{name}.old-"),
    );
    std::fs::read_dir(dir)
        .into_iter()
        .flatten()
        .flatten()
        .filter(|e| {
            let n = e.file_name();
            let n = n.to_string_lossy();
            n == new.as_str() || n == old.as_str() || n.starts_with(&aside)
        })
        .map(|e| e.path())
        .collect()
}

/// ADR-0188 (S3): the [`leftovers`] of the second name, only when the file of that name is this program: another program's `wing` and
/// what lies beside it are not ours. The two programs are compared only when there is something to remove.
fn second_name_leftovers(program: &Path) -> Vec<PathBuf> {
    let second = program.with_file_name(format!(
        "{}{}",
        agora_platform::SECOND_NAME,
        std::env::consts::EXE_SUFFIX
    ));
    let left = leftovers(&second);
    if left.is_empty()
        || !matches!(
            agora_platform::second_name_beside(program),
            agora_platform::SecondName::Ours(_)
        )
    {
        return Vec::new();
    }
    left
}

impl Updater for NodeUpdater {
    fn handed_over(&mut self, end: End) -> Option<String> {
        use agora_node::updates::{Handoff, EXIT_UPDATE};
        let h = Handoff::read(&self.run);
        Handoff::clear(&self.run);
        if end.signal != 0 || end.code != EXIT_UPDATE {
            self.handoff = None;
            return None;
        }
        let version = h.as_ref().map(|h| h.version.clone());
        self.handoff = h;
        version
    }

    fn started(&mut self, pid: u32) -> bool {
        let want = self.handoff.as_ref().map(|h| h.version.as_str());
        agora_node::updates::read_started(&self.run)
            .is_some_and(|(v, p)| Some(v.as_str()) == want && p == pid)
    }

    fn put_back(&mut self) -> std::io::Result<Option<std::io::Error>> {
        let Some(h) = &self.handoff else {
            return Ok(None);
        };
        agora_platform::replace_program(&h.previous, &self.program)?;
        let unwritten = self
            .failed
            .record(&h.data_dir, &h.version, &h.sha256, RECORD_AGAIN);
        self.handoff = None;
        Ok(unwritten)
    }

    fn failed_here(&self) -> bool {
        let h = self.handoff.as_ref();
        h.is_some_and(|h| self.failed.has(&h.version, &h.sha256))
    }

    fn done(&mut self) {
        self.handoff = None;
    }

    fn keep_unchecked(&mut self) {
        if let Some(h) = self.handoff.take() {
            // Best effort: when it cannot be written, the release stays in place unchecked, as before t-601's fix.
            let _ = h.keep_unchecked(&self.run);
        }
    }

    fn unchecked(&mut self) -> Option<String> {
        let h = agora_node::updates::Handoff::take_unchecked(&self.run)?;
        // Only while the program is still that release and its previous program is there, beside it as the update keeps it: a program
        // put in place since (by hand, by a package) is never put back, and a kept hand-off never names another file to put in its place.
        if h.previous != agora_node::updates::beside(&self.program, ".previous") {
            return None;
        }
        let program = std::fs::read(&self.program).ok()?;
        let sha256: String = ring::digest::digest(&ring::digest::SHA256, &program)
            .as_ref()
            .iter()
            .map(|b| format!("{b:02x}"))
            .collect();
        if sha256 != h.sha256 || !h.previous.is_file() {
            return None;
        }
        let version = h.version.clone();
        self.handoff = Some(h);
        Some(version)
    }

    fn went_back(&mut self, pid: u32) -> Option<String> {
        take_node_back(&self.run, pid)
    }

    fn asked_restart(&mut self, pid: u32) -> bool {
        agora_node::updates::take_restart(&self.run, pid)
    }
}

/// ADR-0019 Amendment C, C3 (t-5509): a hub's restart into its machine's new release, on its owner's `HubRestart`. The hub hands over
/// with the update code and `run/hub.update`; it is started again at once and has [`UPDATE_START_WAIT`] to write `run/hub.version`, or
/// its previous program is put back (`update.hub_put_back`, which its window reads from the version the hub comes back with). The
/// home's node goes back with it (Q4): the release is recorded as failed in that node's data folder, so it is never applied there again,
/// and a node that runs it is ended, so its own supervisor starts the program now on disk at once (`run/node.back` names it; its clean
/// stop keeps the agents).
pub(crate) struct HubUpdater {
    program: PathBuf,
    run: PathBuf,
    /// The hub's database: put back before the program, which could not open a newer one.
    database: PathBuf,
    /// The home's node's data folder (`<home>/data`, where `agora node run` keeps it when the front door starts it).
    node_data: PathBuf,
    handoff: Option<crate::hubrestart::Handoff>,
    failed: FailedReleases,
    /// Ends the home's node, `pid` as its `run/node.version` names it (only while it is that supervised node).
    end_node: Box<dyn FnMut(u32)>,
    /// How long that node has run (since it wrote `run/node.version`) before it is ended: [`NODE_BACK_SETTLE`].
    settle: Duration,
}

/// A node supervisor of a release before `run/node.back` (it runs on until the machine's supervisors start again) takes an end within
/// its rule's refusal time of the start for a refusal, and leaves the node stopped; a later end is a crash, which it starts again
/// after its wait. So the home's node is ended only once it has run longer than that refusal time.
const NODE_BACK_SETTLE: Duration = Duration::from_secs(11);

/// `<home>/run/hub.raise-too-slow`: the release that was put back while it still brought the hub's database up to date, for
/// `agora status`.
const SLOW_RAISE_FILE: &str = "hub.raise-too-slow";

fn write_slow_raise(run_dir: &Path, version: Option<&str>) -> std::io::Result<()> {
    let file = run_dir.join(SLOW_RAISE_FILE);
    match version {
        Some(v) => agora_platform::write_private(&file, format!("{v}\n").as_bytes()),
        None => match std::fs::remove_file(file) {
            Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(e),
            _ => Ok(()),
        },
    }
}

/// The release a too slow raise kept out, while a hub older than it runs (`running`).
pub(crate) fn slow_raise(run_dir: &Path, running: &str) -> Option<String> {
    let text =
        agora_platform::read_small_regular_file_no_follow(&run_dir.join(SLOW_RAISE_FILE), 256)
            .ok()?;
    let version = std::str::from_utf8(&text).ok()?.trim().to_string();
    (agora_protocol::release::version_shape(&version)
        && agora_protocol::release::newer(&version, running))
    .then_some(version)
}

impl HubUpdater {
    pub(crate) fn new(program: PathBuf, home: &Path, hub_dir: &Path) -> Self {
        let at = home.to_path_buf();
        Self {
            program,
            database: hub_dir.join("hub.db"),
            run: home.join("run"),
            node_data: home.join("data"),
            handoff: None,
            failed: FailedReleases::default(),
            end_node: Box::new(move |pid| {
                // Only the node child of the node's supervisor, as the lock names it now, and only the process that started then.
                if crate::frontdoor::supervised_node(&at) == Some(pid) {
                    if let Some(start) = agora_platform::process_start_time(pid) {
                        let _ = agora_platform::terminate_if_started(pid, start);
                    }
                }
            }),
            settle: NODE_BACK_SETTLE,
        }
    }

    /// A hand-off no restart is waiting on (the hub's own leftovers; the program's are the node's supervisor's to clean).
    pub(crate) fn clean_leftovers(&self) {
        crate::hubrestart::Handoff::clear(&self.run);
    }

    /// Q4: the home's node leaves the release put back too.
    fn node_goes_back(&mut self, h: &crate::hubrestart::Handoff) -> Option<std::io::Error> {
        let unwritten = self
            .failed
            .record(&self.node_data, &h.version, &h.sha256, RECORD_AGAIN);
        if let Some((version, pid)) = agora_node::updates::read_started(&self.run) {
            if version == h.version {
                // Best effort: without it, that node's supervisor takes the end for a crash (or a refusal: below).
                let _ = write_node_back(&self.run, &h.version, pid);
                let up = std::fs::metadata(self.run.join(agora_node::updates::VERSION_FILE))
                    .and_then(|m| m.modified())
                    .ok()
                    .and_then(|at| at.elapsed().ok())
                    .unwrap_or(self.settle);
                if let Some(wait) = self.settle.checked_sub(up) {
                    std::thread::sleep(wait);
                }
                (self.end_node)(pid);
            }
        }
        unwritten
    }
}

impl Updater for HubUpdater {
    fn handed_over(&mut self, end: End) -> Option<String> {
        use crate::hubrestart::Handoff;
        let h = Handoff::read(&self.run);
        Handoff::clear(&self.run);
        // Only the update's end, and only a hand-off whose previous program is this program's, beside it: no other file is ever put
        // in its place.
        let previous = agora_node::updates::beside(&self.program, ".previous");
        self.handoff = h.filter(|h| {
            end.signal == 0
                && end.code == agora_node::updates::EXIT_UPDATE
                && h.previous == previous
        });
        self.handoff.as_ref().map(|h| h.version.clone())
    }

    fn started(&mut self, pid: u32) -> bool {
        let want = self.handoff.as_ref().map(|h| h.version.as_str());
        crate::hubrestart::read_started(&self.run)
            .is_some_and(|(v, p)| Some(v.as_str()) == want && p == pid)
    }

    fn put_back(&mut self) -> std::io::Result<Option<std::io::Error>> {
        let Some(h) = self.handoff.clone() else {
            return Ok(None);
        };
        // ADR-0019 Amendment C: the program of before opens no database a newer one brought up to date. When it cannot be put back now,
        // neither is the program, and both are tried again: the release is started and checked once more. It stays when a hub of it wrote
        // `run/hub.version`, which a supervisor stopped at that moment did not read: that hub may have served.
        let ran = crate::hubrestart::read_started(&self.run).is_some_and(|(v, _)| v == h.version);
        let back = agora_hub::store::raise::go_back(&self.database, &h.version, ran)
            .map_err(|e| std::io::Error::other(e.to_string()))?;
        if back == Back::Stays {
            return Err(std::io::Error::other(
                "the hub's database is this release's now, and the one before cannot open it",
            ));
        }
        agora_platform::replace_program(&h.previous, &self.program)?;
        // Best effort: without it `agora status` does not name the reason.
        let _ = write_slow_raise(
            &self.run,
            (back == Back::Unfinished).then_some(h.version.as_str()),
        );
        self.handoff = None;
        Ok(self.node_goes_back(&h))
    }

    fn failed_here(&self) -> bool {
        let h = self.handoff.as_ref();
        h.is_some_and(|h| self.failed.has(&h.version, &h.sha256))
    }

    fn done(&mut self) {
        self.handoff = None;
    }

    fn keep_unchecked(&mut self) {
        if let Some(h) = self.handoff.take() {
            // Best effort: when it cannot be written, the release stays in place unchecked, as a node's.
            let _ = h.keep_unchecked(&self.run);
        }
    }

    fn unchecked(&mut self) -> Option<String> {
        let h = crate::hubrestart::Handoff::take_unchecked(&self.run)?;
        // Only while the program is still that release and its previous program is there, beside it (as a node's, t-601).
        if h.previous != agora_node::updates::beside(&self.program, ".previous")
            || !h.previous.is_file()
            || crate::hubrestart::program_sha256(&self.program)? != h.sha256
        {
            return None;
        }
        let version = h.version.clone();
        self.handoff = Some(h);
        Some(version)
    }

    fn asked_restart(&mut self, pid: u32) -> bool {
        agora_node::updates::take_hub_restart(&self.run, pid)
    }
}

/// Puts the program before the release `version` back. From here until a node runs again nothing ends the supervisor: a Windows machine's
/// sign-in task starts nothing a second time. Gives the release when it is still in place: its next start is checked as this one was.
fn go_back(
    updater: &mut dyn Updater,
    note: &mut dyn FnMut(&Event),
    version: String,
) -> Option<String> {
    match updater.put_back() {
        Ok(unwritten) => {
            note(&Event::PutBack {
                version: version.clone(),
            });
            if let Some(e) = unwritten {
                note(&Event::NotRecorded {
                    version,
                    error: e.to_string(),
                });
            }
            None
        }
        Err(e) => {
            note(&Event::NotPutBack {
                version: version.clone(),
                error: e.to_string(),
            });
            Some(version)
        }
    }
}

/// Runs children made by `start` by the rule until one stops, refuses, or the supervisor gives up or is asked to stop. `blocked` is
/// asked before every start; an event from it ends the supervisor. `stop` says whether a stop was requested (the supervisor's:
/// [`agora_platform::stop_requested`]). Returns the exit code for the supervisor.
#[allow(clippy::too_many_arguments)]
pub(crate) fn run(
    rule: &RestartRule,
    mut start: impl FnMut() -> std::io::Result<agora_platform::Bound>,
    mut blocked: impl FnMut() -> Option<Event>,
    mut note: impl FnMut(&Event),
    updater: &mut dyn Updater,
    update_wait: Duration,
    space: &Space<'_>,
    stop: &dyn Fn() -> bool,
) -> std::io::Result<i32> {
    let clock = Instant::now();
    let ms = |at: Instant| u64::try_from(at.duration_since(clock).as_millis()).unwrap_or(u64::MAX);
    let mut restarts = Restarts::default();
    let mut waits_for_space = space.from_start;
    // Waits until the role's folder takes something again, or a stop is asked.
    let wait_for_room = |note: &mut dyn FnMut(&Event)| {
        note(&Event::NoSpace);
        loop {
            wait_or_stop(space.look, stop);
            if stop() {
                return;
            }
            if !(space.full)() {
                note(&Event::SpaceAgain);
                return;
            }
        }
    };
    // ADR-0019 Amendment A: the release the child just started for, when it was handed over (or left unchecked by a stopped
    // supervisor, t-601).
    let mut updating: Option<String> = updater.unchecked();
    // The previous program was put back and has not started yet.
    let mut went_back = false;
    loop {
        let ended = if stop() {
            Some(Event::StopRequest)
        } else {
            blocked()
        };
        if let Some(e) = ended {
            if updating.is_some() {
                updater.keep_unchecked();
            }
            note(&e);
            return Ok(0);
        }
        let mut b = match start() {
            Ok(b) => b,
            // The new release cannot even be started, or the program just put back is held for a moment: not the supervisor's end.
            Err(e) if updating.is_some() || went_back => {
                note(&Event::NotStarted {
                    error: e.to_string(),
                });
                if let Some(version) = updating.take() {
                    updating = go_back(updater, &mut note, version);
                    went_back = updating.is_none();
                    if went_back {
                        continue;
                    }
                }
                wait_or_stop(space.look.min(SWAP_AGAIN), stop);
                continue;
            }
            Err(e) => return Err(e),
        };
        went_back = false;
        if !b.bound {
            // It could outlive this supervisor, out of reach of `agora down`: not left running (checked before starting anything
            // too, by `children_can_be_bound`).
            let _ = b.child.kill();
            let _ = b.child.wait();
            note(&Event::NotBound);
            return Ok(1);
        }
        let began = ms(Instant::now());
        agora_platform::forward_stop_to(Some(b.child.id()));
        // A request caught between the start and the line above was not passed on: pass it on now, as the handler would have.
        if stop() {
            let _ = agora_platform::terminate_process(b.child.id());
        }
        // ADR-0019 Amendment A decision 6: the node of a new release has `update_wait` to say it is up on this machine (whether it
        // reaches its hub is not asked); else it is ended and the previous program is put back and started at once.
        if let Some(version) = updating.take() {
            let mut until = Instant::now() + update_wait;
            let mut ended = None;
            let up = loop {
                if updater.started(b.child.id()) {
                    break true;
                }
                if stop() {
                    break false;
                }
                // Not known: it has the rest of its time.
                ended = b.child.try_wait().unwrap_or(None);
                if ended.is_some() {
                    break false;
                }
                if Instant::now() >= until {
                    // On a full disk it cannot say so: no verdict on the release either.
                    if !(space.full)() {
                        break false;
                    }
                    until = Instant::now() + update_wait;
                }
                std::thread::sleep(Duration::from_millis(100));
            };
            // An update is what fills a nearly full disk, so an end for want of room says nothing about the release. The previous
            // program would find no room either, and one of before this wait would then stay stopped: the same release is started and
            // checked anew once there is room.
            if let Some(end) = ended.as_ref().map(End::of).filter(End::no_space) {
                if !stop() {
                    agora_platform::forward_stop_to(None);
                    if !waits_for_space {
                        updater.keep_unchecked();
                        note(&Event::Refused {
                            end,
                            up_ms: ms(Instant::now()).saturating_sub(began),
                        });
                        return Ok(end.failure());
                    }
                    wait_for_room(&mut note);
                    updating = Some(version);
                    continue;
                }
            }
            if up {
                updater.done();
                note(&Event::Updated { version });
            } else if !stop() {
                agora_platform::forward_stop_to(None);
                let _ = b.child.kill();
                let _ = b.child.wait();
                updating = go_back(updater, &mut note, version);
                went_back = updating.is_none();
                if updating.is_some() {
                    wait_or_stop(space.look.min(SWAP_AGAIN), stop);
                }
                continue;
            } else {
                // Stopped before that node said it is up: the next supervisor finishes the check (t-601).
                updater.keep_unchecked();
            }
        }
        // Wait without reaping, so the pid a stop request is passed on to stays this child's until the target is cleared.
        let ended = agora_platform::wait_unreaped(&b.child);
        agora_platform::forward_stop_to(None);
        ended?;
        let status = b.child.wait()?;
        if stop() {
            note(&Event::StopRequest);
            return Ok(0);
        }
        let end = End::of(&status);
        // ADR-0019 Amendment A decision 5: a node that put a release in place and ended to hand over starts again at once (not a
        // crash: the restart rule does not count it).
        if let Some(version) = updater.handed_over(end) {
            note(&Event::UpdateRestart {
                version: version.clone(),
            });
            waits_for_space = true;
            // It failed here before, which could not be written down yet for the node to read.
            if updater.failed_here() {
                updating = go_back(updater, &mut note, version);
                went_back = updating.is_none();
            } else {
                updating = Some(version);
            }
            continue;
        }
        // t-15525: ended by its machine's node so that it goes on with that node's release: at once, and checked. Checked as one handed
        // over: a full disk says nothing about the release, so the check waits for room and goes on (the branch below).
        if let Some(version) = updater.moved_on(b.child.id()) {
            note(&Event::UpdateRestart {
                version: version.clone(),
            });
            waits_for_space = true;
            updating = Some(version);
            continue;
        }
        // ADR-0019 Amendment C, C3 (Q4): ended by the hub's supervisor because its release went back with the hub: the program now on
        // disk starts at once (no wait, no restart counted, and not taken for a refusal although it ended soon after its start).
        if let Some(version) = updater.went_back(b.child.id()) {
            note(&Event::WentBack { version });
            continue;
        }
        // ADR-0019 Amendment D, D3: ended with the update code, handing nothing over, only to start again as it is (a restart from the
        // window): the same program starts at once, not counted. Without its marker the same end is a crash, as before.
        if end.signal == 0
            && end.code == agora_node::updates::EXIT_UPDATE
            && updater.asked_restart(b.child.id())
        {
            note(&Event::AskedRestart);
            continue;
        }
        // t-15581: a stop asked while the child ended, or in the instant after the look above, is the person's: the rule's verdict is
        // not this supervisor's end. (The ends above that start again go round the loop, whose first look says the same.)
        if stop() {
            note(&Event::StopRequest);
            return Ok(0);
        }
        let now = ms(Instant::now());
        let up_ms = now.saturating_sub(began);
        waits_for_space |= up_ms >= rule.refusal_ms;
        // Neither a crash nor a refusal, and not counted: it ends without anyone doing something about Agora.
        if waits_for_space && end.no_space() {
            wait_for_room(&mut note);
            continue;
        }
        let ending = if status.success() {
            Ending::Clean
        } else {
            Ending::Failed
        };
        match restarts.after(rule, ending, up_ms, now) {
            Next::Stop => {
                note(&Event::Stopped);
                return Ok(0);
            }
            Next::Refused => {
                note(&Event::Refused { end, up_ms });
                return Ok(end.failure());
            }
            Next::GiveUp => {
                note(&Event::GaveUp { end });
                return Ok(end.failure());
            }
            Next::Restart { wait_ms, count } => {
                note(&Event::Restarting {
                    end,
                    up_ms,
                    wait_ms,
                    count,
                });
                wait_or_stop(Duration::from_millis(wait_ms), stop);
            }
        }
    }
}

/// Makes this process the holder of the role's lock. Started by the front door (`handoff`: the front door's pid and start time), it
/// waits only for that process to write this one's id, and refuses when the lock is anything else (missing: `agora down` freed it
/// meanwhile, and the role must stay stopped). Started any other way, it takes a missing or stale lock and refuses a live holder at
/// once. True when this process holds it.
fn take_lock(lock: &Path, handoff: Option<(u32, u64)>) -> std::io::Result<bool> {
    let me = LockInfo::of(std::process::id())
        .ok_or_else(|| std::io::Error::other("own start time unknown"))?;
    let end = Instant::now() + HANDOFF;
    let mut seen = false;
    loop {
        let mut held = frontdoor::read_lock(lock);
        // It was the front door's a moment ago: Windows may refuse one read in the moment the file is replaced.
        if held.is_none() && std::mem::take(&mut seen) {
            std::thread::sleep(Duration::from_millis(50));
            held = frontdoor::read_lock(lock);
        }
        if held
            .as_ref()
            .is_some_and(|l| l.pid == me.pid && l.start == me.start)
        {
            return Ok(true);
        }
        match handoff {
            Some(from) => match held {
                Some(l) if (l.pid, l.start) == from && l.alive() && Instant::now() < end => {
                    seen = true;
                }
                _ => return Ok(false),
            },
            None => {
                return match held {
                    Some(l) if l.alive() => Ok(false),
                    _ => Ok(matches!(frontdoor::claim(lock)?, Claim::Mine)),
                }
            }
        }
        std::thread::sleep(Duration::from_millis(50));
    }
}

/// `--handoff PID:START`.
fn parse_handoff(text: &str) -> Option<(u32, u64)> {
    let (pid, start) = text.split_once(':')?;
    Some((pid.parse().ok()?, start.parse().ok()?))
}

fn unix_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| u64::try_from(d.as_millis()).unwrap_or(u64::MAX))
        .unwrap_or(0)
}

/// `run/<role>.restarts`.
pub(crate) fn record_path(home: &Path, role: Role) -> PathBuf {
    home.join("run").join(format!("{}.restarts", role.name()))
}

/// One line of the record: when (Unix milliseconds), what, the exit code, how long the child had run, the restart number, the signal.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Record {
    pub at: u64,
    pub kind: String,
    pub end: End,
    pub up_ms: u64,
    pub count: usize,
}

impl Record {
    fn line(&self) -> String {
        format!(
            "{} {} {} {} {} {}",
            self.at, self.kind, self.end.code, self.up_ms, self.count, self.end.signal
        )
    }

    fn parse(line: &str) -> Option<Record> {
        let mut w = line.split_whitespace();
        let at = w.next()?.parse().ok()?;
        let kind = w.next()?.to_string();
        let code = w.next()?.parse().ok()?;
        let up_ms = w.next()?.parse().ok()?;
        let count = w.next()?.parse().ok()?;
        let signal = w.next().and_then(|v| v.parse().ok()).unwrap_or(0);
        Some(Record {
            at,
            kind,
            end: End { code, signal },
            up_ms,
            count,
        })
    }

    fn of(e: &Event, at: u64) -> Option<Record> {
        let clean = End { code: 0, signal: 0 };
        let (kind, end, up_ms, count) = match e {
            Event::Restarting {
                end, up_ms, count, ..
            } => ("restart", *end, *up_ms, *count),
            Event::Refused { end, up_ms } => ("refused", *end, *up_ms, 0),
            Event::GaveUp { end } => ("gave-up", *end, 0, 0),
            Event::Stopped | Event::StopRequest => ("stopped", clean, 0, 0),
            Event::PutBack { .. } => ("put-back", clean, 0, 0),
            _ => return None,
        };
        Some(Record {
            at,
            kind: kind.into(),
            end,
            up_ms,
            count,
        })
    }
}

/// The record of the role's supervisor, oldest first.
pub(crate) fn read_record(home: &Path, role: Role) -> Vec<Record> {
    std::fs::read_to_string(record_path(home, role))
        .map(|t| t.lines().filter_map(Record::parse).collect())
        .unwrap_or_default()
}

fn append_record(path: &Path, r: &Record) {
    let mut lines: Vec<String> = std::fs::read_to_string(path)
        .map(|t| t.lines().map(str::to_string).collect())
        .unwrap_or_default();
    lines.push(r.line());
    let keep = lines.len().saturating_sub(RECORD_LINES);
    let text = lines[keep..].join("\n") + "\n";
    let _ = agora_platform::write_private(path, text.as_bytes());
}

/// "exit code 3" or "signal 9", for the messages below.
fn end_text(say: &Say, end: End) -> String {
    if end.signal != 0 {
        say.text(
            key!("supervise-end-signal"),
            &[("signal", i64::from(end.signal).into())],
        )
    } else {
        say.text(
            key!("supervise-end-code"),
            &[("code", i64::from(end.code).into())],
        )
    }
}

/// The log line of an event.
fn text(say: &Say, role: Role, rule: &RestartRule, e: &Event) -> String {
    let r: Arg = role.label(say).into();
    let secs = |ms: u64| i64::try_from(ms / 1000).unwrap_or(i64::MAX);
    let minutes = secs(rule.window_ms) / 60;
    let max = i64::try_from(rule.max_restarts).unwrap_or(i64::MAX);
    match e {
        Event::NotBound => say.text(
            key!("supervise-not-bound"),
            &[("role", r), ("role_id", role.name().into())],
        ),
        Event::StopRequest => say.text(key!("supervise-stop-request"), &[("role", r)]),
        Event::Stopped => say.text(key!("supervise-stopped"), &[("role", r)]),
        Event::Refused { end, up_ms } => say.text(
            key!("supervise-refused"),
            &[
                ("role", r),
                ("end", end_text(say, *end).into()),
                ("seconds", secs(*up_ms).into()),
            ],
        ),
        Event::Restarting {
            end,
            up_ms,
            wait_ms,
            count,
        } => say.text(
            key!("supervise-restarting"),
            &[
                ("role", r),
                ("end", end_text(say, *end).into()),
                ("seconds", secs(*up_ms).into()),
                ("wait", secs(*wait_ms).into()),
                ("count", i64::try_from(*count).unwrap_or(i64::MAX).into()),
                ("max", max.into()),
                ("minutes", minutes.into()),
            ],
        ),
        Event::NoSpace => say.text(key!("supervise-no-space"), &[("role", r)]),
        Event::SpaceAgain => say.text(key!("supervise-space-again"), &[("role", r)]),
        Event::GaveUp { end } => say.text(
            key!("supervise-gave-up"),
            &[
                ("role", r),
                ("end", end_text(say, *end).into()),
                ("max", max.into()),
                ("minutes", minutes.into()),
            ],
        ),
        Event::AlreadyRunning => say.text(key!("supervise-already-running"), &[("role", r)]),
        Event::LostLock => say.text(key!("supervise-lost-lock"), &[("role", r)]),
        // t-15525: operational log, not UI text.
        Event::UpdateRestart { version } if role == Role::Standby => format!(
            "supervisor: the local service runs release {version}; the standby copy starts again now to go on with it"
        ),
        Event::PutBack { version } if role == Role::Standby => format!(
            "supervisor: the standby copy did not start with release {version} in time; it is started again, from the program before that release where one is kept beside it (.previous), until this supervisor starts anew"
        ),
        Event::UpdateRestart { version } => say.text(
            key!("supervise-update-restart"),
            &[("role", r), ("version", version.clone().into())],
        ),
        Event::Updated { version } => say.text(
            key!("supervise-updated"),
            &[("role", r), ("version", version.clone().into())],
        ),
        Event::PutBack { version } => say.text(
            key!("supervise-put-back"),
            &[("role", r), ("version", version.clone().into())],
        ),
        // Operational log, not UI text.
        Event::NotRecorded { version, error } => format!(
            "supervisor: that release {version} failed could not be written down, tried again: {error}"
        ),
        Event::NotPutBack { version, error } => format!(
            "supervisor: the program before release {version} could not be put back, tried again: {error}"
        ),
        Event::NotStarted { error } => {
            format!("supervisor: the program could not be started, tried again: {error}")
        }
        Event::WentBack { version } => say.text(
            key!("supervise-went-back"),
            &[("role", r), ("version", version.clone().into())],
        ),
        Event::AskedRestart => say.text(key!("supervise-asked-restart"), &[("role", r)]),
    }
}

/// `agora supervise hub|node [--handoff PID:START]`.
/// How `agora supervise` was started.
pub struct Start<'a> {
    /// `--handoff PID:START`: the front door that started it.
    pub handoff: Option<&'a str>,
    /// `--home`: the Agora folder, instead of `AGORA_HOME` or `~/.agora`.
    pub home: Option<PathBuf>,
    /// `--log`: write its notes and the child's output to the role's log itself.
    pub log: bool,
    /// `--resume auto|ask` (ADR-0062 item 4): the front door's choice for this run, instead of the machine file's.
    pub resume: Option<&'a str>,
}

/// The exit code of an end the supervisor decided itself (a give-up, a refusal, a lock held or lost, a clean stop, a log it will not
/// write): under a service (`--log`) always 0, so the service manager's "restart on failure" means only a crash of the supervisor
/// itself (a signal, a panic); the reason stays in the log, in `run/<role>.restarts` and in `agora status`. Started by the front door,
/// the code is kept: the front door reads it to say at once that the role did not start.
fn planned_exit(service: bool, code: u8) -> u8 {
    if service {
        0
    } else {
        code
    }
}

pub fn supervise(say: &Say, word: &str, start: &Start) -> ExitCode {
    let handoff = start.handoff;
    let planned = |code: u8| ExitCode::from(planned_exit(start.log, code));
    let Some(role) = Role::from_name(word) else {
        say.bad_arguments();
        return ExitCode::from(2);
    };
    let handoff = match handoff.map(parse_handoff) {
        None => None,
        Some(Some(h)) => Some(h),
        Some(None) => {
            say.bad_arguments();
            return ExitCode::from(2);
        }
    };
    // A service passes the folder; a relative one would depend on where the service manager runs it from.
    if start.home.as_ref().is_some_and(|h| !h.is_absolute()) {
        say.bad_arguments();
        return ExitCode::from(2);
    }
    let h = start.home.clone().unwrap_or_else(home);
    let Some(mut m) = frontdoor::load(&h) else {
        frontdoor::settings_error(say, &h);
        return planned(1);
    };
    match start.resume {
        None => {}
        Some("auto") => m.resume = Some(true),
        Some("ask") => m.resume = Some(false),
        Some(_) => {
            say.bad_arguments();
            return planned(2);
        }
    }
    // ADR-0086 step 4: the standby runs only while the machine lists it. A login service left registered after `disable` could not remove
    // it must not keep starting it: refused as a planned exit (0 under a service, which none of the platforms starts again: systemd
    // `Restart=on-failure`, launchd `KeepAlive { SuccessfulExit = false }`, a Windows task without a restart).
    if role == Role::Standby && !m.has("standby") {
        say.err(key!("supervise-standby-not-listed"), &[]);
        return planned(1);
    }
    let fail = |e: &dyn std::fmt::Display| {
        say.err(
            key!("frontdoor-failed"),
            &[("reason", e.to_string().into())],
        );
        ExitCode::from(1)
    };
    // Started by a service manager rather than the front door, the folders may not exist yet. t-5219 F2560: Agora's folder is made (or
    // closed) as the person's only before anything is put in it.
    crate::private_home(&h);
    let no_space = || {
        say.err(
            key!("supervise-no-space"),
            &[("role", role.label(say).into())],
        );
    };
    // Before the stop requests are caught (below), one simply ends this process.
    for d in ["run", "logs"] {
        let made = once_there_is_room(start.log, SPACE_LOOK, &|| false, no_space, || {
            std::fs::create_dir_all(h.join(d))
        });
        if let Err(e) = made {
            return frontdoor::start_failed(say, &h, &e);
        }
    }
    let lock = role.lock(&h);
    let taken = once_there_is_room(start.log, SPACE_LOOK, &|| false, no_space, || {
        take_lock(&lock, handoff)
    });
    match taken {
        Ok(true) => {}
        Ok(false) => {
            match frontdoor::read_lock(&lock).filter(LockInfo::alive) {
                Some(l) => say.err(
                    key!("supervise-lock-held"),
                    &[
                        ("role", role.label(say).into()),
                        ("pid", i64::from(l.pid).into()),
                    ],
                ),
                None => say.err(
                    key!("supervise-handoff-lost"),
                    &[("role", role.label(say).into())],
                ),
            }
            return planned(1);
        }
        Err(e) => return frontdoor::lock_failed(say, &lock, &e),
    }
    if let Err(e) = agora_platform::catch_stop_requests() {
        return fail(&e);
    }
    if !agora_platform::children_can_be_bound() {
        say.err(
            key!("supervise-not-bound"),
            &[
                ("role", role.label(say).into()),
                ("role_id", role.name().into()),
            ],
        );
        return planned(1);
    }
    // The command line is made once: every restart runs exactly what the front door asked for.
    let mut cmd = match frontdoor::command(&h, &m, role) {
        Ok(c) => c,
        Err(e) => return fail(&e),
    };
    // ADR-0019 Amendment A: a node under this supervisor may update from its hub. It is told so, and which program it runs (resolved
    // here, once: what a release replaces); what earlier updates left is cleaned first.
    let mut node_updates = None;
    let mut not_renewed = None;
    if matches!(role, Role::Node) {
        let program = PathBuf::from(cmd.get_program());
        cmd.env(
            agora_node::updates::SUPERVISOR_ENV,
            agora_node::updates::SUPERVISOR_UPDATE,
        )
        .env(agora_node::updates::PROGRAM_ENV, &program);
        let u = NodeUpdater::new(program, h.join("run"));
        not_renewed = u.clean_leftovers();
        node_updates = Some(u);
    }
    // ADR-0019 Amendment C, C3 (t-5509): the hub may restart into its machine's new release on its owner's word; it is told so, and
    // which program it runs, the same way (`hub.restart.v1` is offered only then).
    let mut hub_updates = None;
    if matches!(role, Role::Hub) {
        let program = PathBuf::from(cmd.get_program());
        cmd.env(
            agora_node::updates::SUPERVISOR_ENV,
            agora_node::updates::SUPERVISOR_UPDATE,
        )
        .env(agora_node::updates::PROGRAM_ENV, &program);
        let u = HubUpdater::new(program, &h, &m.hub_dir);
        u.clean_leftovers();
        hub_updates = Some(u);
    }
    let back = std::rc::Rc::new(std::cell::Cell::new(false));
    let mut standby_updates = StandbyUpdater {
        run: h.join("run"),
        previous: agora_node::updates::beside(Path::new(cmd.get_program()), ".previous"),
        back: std::rc::Rc::clone(&back),
    };
    let standby_before = standby_updates.previous.clone();
    let updater: &mut dyn Updater = match (node_updates.as_mut(), hub_updates.as_mut()) {
        (Some(u), _) => u,
        (None, Some(u)) => u,
        (None, None) => &mut standby_updates,
    };
    // Where the notes go: the role's log opened here (`--log`), or this process's error output, which the front door already points
    // at that log.
    let mut role_log = None;
    let mut out: Box<dyn Write> = if start.log {
        let log = role.log(&h);
        // Rotation renames by path: never inside a `logs` folder that is a link (the open below refuses it too).
        if log.parent().is_some_and(|dir| {
            std::fs::symlink_metadata(dir).is_ok_and(|m| m.file_type().is_symlink() || !m.is_dir())
        }) {
            say.err(
                key!("supervise-log-link"),
                &[("log", log.display().to_string().into())],
            );
            return planned(1);
        }
        frontdoor::rotate(&log);
        let opened = once_there_is_room(
            true,
            SPACE_LOOK,
            &agora_platform::stop_requested,
            no_space,
            || agora_platform::open_append_private(&log),
        );
        let file = match opened {
            Ok(f) => f,
            Err(_) if agora_platform::stop_requested() => return planned(0),
            Err(e)
                if matches!(
                    e.kind(),
                    std::io::ErrorKind::InvalidInput | std::io::ErrorKind::PermissionDenied
                ) =>
            {
                say.err(
                    key!("supervise-log-link"),
                    &[("log", log.display().to_string().into())],
                );
                return planned(1);
            }
            Err(e) => return fail(&e),
        };
        role_log = file.try_clone().ok();
        match (file.try_clone(), file.try_clone()) {
            (Ok(o), Ok(e)) => {
                cmd.stdout(o).stderr(e);
            }
            (Err(e), _) | (_, Err(e)) => return fail(&e),
        }
        Box::new(file)
    } else {
        Box::new(std::io::stderr())
    };
    // In a log file each note starts with its time, as the role's own lines do.
    let timed = start.log || agora_platform::log_needs_time();
    let mut note = |line: std::fmt::Arguments<'_>| {
        let at = if timed {
            agora_platform::log_time(std::time::SystemTime::now()) + " "
        } else {
            String::new()
        };
        let _ = writeln!(out, "{at}{line}");
    };
    if let Some(e) = not_renewed {
        // Operational log, not UI text; the start goes on.
        note(format_args!(
            "supervisor: the second name of the program could not be renewed, the next start tries again: {e}"
        ));
    }
    // t-13371: at a log off or shutdown (Windows) the node's supervisor is ended last: it hears nothing itself, and the node it holds in
    // its job would end with it before the node heard of the session's end.
    if role == Role::Node {
        if let Err(e) = agora_platform::end_with_session_last() {
            // Operational log, not UI text; the start goes on.
            note(format_args!(
                "supervisor: not set to end last at the session's end: {e}"
            ));
        }
    }
    let record = record_path(&h, role);
    // A new supervisor starts a new history.
    let _ = std::fs::remove_file(&record);
    let rule = RestartRule::default();
    let me = LockInfo::of(std::process::id());
    let folder = role.folder(&h, &m);
    let code = run(
        &rule,
        || {
            if !back.get() {
                return agora_platform::spawn_bound(&mut cmd);
            }
            let mut before = with_program(&cmd, &standby_before);
            if let Some(log) = &role_log {
                before.stdout(log.try_clone()?).stderr(log.try_clone()?);
            }
            agora_platform::spawn_bound(&mut before)
        },
        || {
            let mine = frontdoor::read_lock(&lock).is_some_and(|l| {
                me.as_ref()
                    .is_some_and(|me| l.pid == me.pid && l.start == me.start)
            });
            if !mine {
                Some(Event::LostLock)
            } else if frontdoor::role_answers(&h, &m, role) {
                Some(Event::AlreadyRunning)
            } else {
                None
            }
        },
        |e| {
            note(format_args!("{}", text(say, role, &rule, e)));
            if let Some(r) = Record::of(e, unix_ms()) {
                append_record(&record, &r);
            }
        },
        updater,
        UPDATE_START_WAIT,
        &Space {
            from_start: start.log,
            full: &|| crate::storagecheck::is_full(&folder),
            look: SPACE_LOOK,
        },
        &agora_platform::stop_requested,
    );
    match code {
        Ok(c) => planned(u8::try_from(c).unwrap_or(1)),
        Err(e) => fail(&e),
    }
}

/// The crash after which the role's supervisor is waiting to start it again, when that is where it is (the last thing recorded is a
/// restart). Only meaningful while the supervisor is alive and the role does not answer.
pub(crate) fn waiting_restart(home: &Path, role: Role) -> Option<Record> {
    read_record(home, role)
        .pop()
        .filter(|r| r.kind == "restart")
}

/// The header `agora status` shows instead of "running" while the supervisor (`pid`) waits to start the role again.
pub(crate) fn restarting_line(say: &Say, role: Role, pid: u32, r: &Record) -> String {
    let rule = RestartRule::default();
    say.text(
        key!("status-restarting"),
        &[
            ("role", role.label(say).into()),
            ("pid", i64::from(pid).into()),
            ("end", end_text(say, r.end).into()),
            ("count", i64::try_from(r.count).unwrap_or(i64::MAX).into()),
            (
                "max",
                i64::try_from(rule.max_restarts).unwrap_or(i64::MAX).into(),
            ),
        ],
    )
}

/// The lines `agora status` adds under a role about its supervisor's restarts, if any.
pub(crate) fn status_lines(
    say: &Say,
    home: &Path,
    role: Role,
    supervisor_alive: bool,
    answers: bool,
) -> Vec<String> {
    let rule = RestartRule::default();
    let records = read_record(home, role);
    let Some(last) = records.last() else {
        return Vec::new();
    };
    let now = unix_ms();
    let minutes = |at: u64| i64::try_from(now.saturating_sub(at) / 60_000).unwrap_or(i64::MAX);
    let max = i64::try_from(rule.max_restarts).unwrap_or(i64::MAX);
    let recent = records
        .iter()
        .filter(|r| r.kind == "restart" && now.saturating_sub(r.at) < rule.window_ms)
        .count();
    let role_arg = || -> Arg { role.label(say).into() };
    match last.kind.as_str() {
        // The header says it (`restarting_line`).
        "restart" if supervisor_alive && !answers => Vec::new(),
        "restart" | "stopped" if recent > 0 => {
            let crash = records.iter().rev().find(|r| r.kind == "restart");
            crash.map_or_else(Vec::new, |c| {
                vec![say.text(
                    key!("status-restarts"),
                    &[
                        ("count", i64::try_from(recent).unwrap_or(i64::MAX).into()),
                        (
                            "window",
                            i64::try_from(rule.window_ms / 60_000)
                                .unwrap_or(i64::MAX)
                                .into(),
                        ),
                        ("end", end_text(say, c.end).into()),
                        ("minutes", minutes(c.at).into()),
                    ],
                )]
            })
        }
        "gave-up" if !supervisor_alive && !answers => vec![say.text(
            key!("status-gave-up"),
            &[
                ("role", role_arg()),
                ("end", end_text(say, last.end).into()),
                ("max", max.into()),
                ("minutes", minutes(last.at).into()),
            ],
        )],
        "refused" if !supervisor_alive && !answers => vec![say.text(
            key!("status-refused"),
            &[
                ("role", role_arg()),
                ("end", end_text(say, last.end).into()),
                ("minutes", minutes(last.at).into()),
            ],
        )],
        _ => Vec::new(),
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests {
    use super::*;

    #[test]
    fn manual_start_hint_keeps_the_literal_command_for_each_role() {
        for locale in ["en", "tr"] {
            let say = Say(agora_i18n::Catalog::for_locale(locale));
            for (role, command) in [
                (Role::Hub, "agora hub run"),
                (Role::Node, "agora wing run"),
                (Role::Standby, "agora hub standby run"),
            ] {
                let hint = text(&say, role, &RestartRule::default(), &Event::NotBound);
                assert!(hint.contains(command), "{locale}: {hint}");
            }
        }
    }

    /// The child the tests start: this test binary again, running only `child_helper`, which exits after a while with a code.
    fn child(after_ms: u64, code: i32) -> std::process::Command {
        let mut c = std::process::Command::new(std::env::current_exe().unwrap());
        c.args([
            "--exact",
            "supervise::tests::child_helper",
            "--nocapture",
            "--test-threads=1",
        ])
        .env("AGORA_TEST_CHILD", format!("{after_ms} {code}"))
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null());
        c
    }

    /// Not a test: the body of the child above (a plain run of the suite passes through it).
    #[test]
    fn child_helper() {
        let Ok(spec) = std::env::var("AGORA_TEST_CHILD") else {
            return;
        };
        let mut w = spec.split_whitespace();
        let after: u64 = w.next().unwrap().parse().unwrap();
        let code: i32 = w.next().unwrap().parse().unwrap();
        std::thread::sleep(Duration::from_millis(after));
        std::process::exit(code);
    }

    fn fast_rule() -> RestartRule {
        RestartRule {
            wait_ms: 0,
            refusal_ms: 300,
            max_restarts: 2,
            window_ms: 60_000,
        }
    }

    /// Any end soon after the start is final.
    const NO_WAIT: Space<'static> = Space {
        from_start: false,
        full: &|| false,
        look: Duration::ZERO,
    };

    /// Children that end with `ends` (after, code), one after the other, under a supervisor whose role's folder is full for the first
    /// `full` looks. Gives the exit code, the starts, the looks and the events.
    fn supervise_ends(
        rule: &RestartRule,
        from_start: bool,
        full: usize,
        ends: &[(u64, i32)],
    ) -> (i32, usize, usize, Vec<Event>) {
        let looks = std::cell::Cell::new(0);
        let mut starts = 0;
        let mut events = Vec::new();
        let rc = run(
            rule,
            || {
                let (after, code) = ends[starts];
                starts += 1;
                agora_platform::spawn_bound(&mut child(after, code))
            },
            || None,
            |e| events.push(e.clone()),
            &mut NoUpdates,
            UPDATE_START_WAIT,
            &Space {
                from_start,
                full: &|| {
                    looks.set(looks.get() + 1);
                    looks.get() <= full
                },
                look: Duration::from_millis(1),
            },
            &|| false,
        )
        .unwrap();
        (rc, starts, looks.get(), events)
    }

    fn slow_refusals() -> RestartRule {
        // As in `a_child_failing_at_once_is_a_refusal_and_is_not_restarted`: a slow start of the child still counts as soon.
        RestartRule {
            refusal_ms: 120_000,
            ..fast_rule()
        }
    }

    /// One child that fails at once, under `rule`, with the stop looked at through `stop`: the exit code and the events.
    fn supervise_with_stop(rule: &RestartRule, stop: &dyn Fn() -> bool) -> (i32, Vec<Event>) {
        let mut events = Vec::new();
        let rc = run(
            rule,
            || agora_platform::spawn_bound(&mut child(0, 1)),
            || None,
            |e| events.push(e.clone()),
            &mut NoUpdates,
            UPDATE_START_WAIT,
            &Space {
                from_start: false,
                full: &|| false,
                look: Duration::ZERO,
            },
            stop,
        )
        .unwrap();
        (rc, events)
    }

    /// A service whose disk is full at the start waits as long as it takes, says so once, and goes on by itself.
    #[test]
    fn a_role_without_room_is_started_once_there_is_some() {
        let full = i32::from(crate::storagecheck::EXIT_NO_SPACE);
        let (rc, starts, looks, events) =
            supervise_ends(&slow_refusals(), true, 7, &[(0, full), (0, 0)]);
        assert_eq!((rc, starts, looks), (0, 2, 8), "{events:?}");
        assert_eq!(
            events,
            [Event::NoSpace, Event::SpaceAgain, Event::Stopped],
            "one line when the wait begins and one when it ends"
        );
    }

    /// More often than the restarts a crash is given: a full disk is not counted.
    #[test]
    fn a_disk_that_fills_again_and_again_never_makes_the_supervisor_give_up() {
        let full = i32::from(crate::storagecheck::EXIT_NO_SPACE);
        let mut ends = vec![(0, full); fast_rule().max_restarts + 3];
        ends.push((0, 0));
        let (rc, starts, _, events) = supervise_ends(&slow_refusals(), true, 0, &ends);
        assert_eq!((rc, starts), (0, ends.len()), "{events:?}");
    }

    /// The front door's first start: the person who typed `agora` hears at once that the disk is full.
    #[test]
    fn a_first_start_without_room_ends_at_once_for_the_front_door() {
        let full = i32::from(crate::storagecheck::EXIT_NO_SPACE);
        let (rc, starts, looks, events) = supervise_ends(&slow_refusals(), false, 1, &[(0, full)]);
        assert_eq!((rc, starts, looks), (full, 1, 0));
        assert!(matches!(events[..], [Event::Refused { .. }]), "{events:?}");
    }

    /// The same supervisor once its role had run: a crash on a full disk waits.
    #[test]
    fn a_role_that_ran_before_waits_for_room_under_the_front_door_too() {
        let full = i32::from(crate::storagecheck::EXIT_NO_SPACE);
        let (rc, starts, looks, events) =
            supervise_ends(&fast_rule(), false, 2, &[(600, 3), (0, full), (600, 0)]);
        assert_eq!((rc, starts, looks), (0, 3, 3), "{events:?}");
        assert!(
            matches!(
                events[..],
                [
                    Event::Restarting { .. },
                    Event::NoSpace,
                    Event::SpaceAgain,
                    Event::Stopped
                ]
            ),
            "{events:?}"
        );
    }

    /// #563 stays: any other end soon after a start is final under a service too.
    #[test]
    fn another_refusal_is_final_where_a_full_disk_waits() {
        let (rc, starts, looks, events) = supervise_ends(&slow_refusals(), true, 1, &[(0, 1)]);
        assert_eq!((rc, starts, looks), (1, 1, 0));
        assert!(matches!(events[..], [Event::Refused { .. }]), "{events:?}");
    }

    /// The look interval is a minute; a stop does not wait for it.
    #[test]
    fn a_stop_ends_the_wait_for_room_at_once() {
        let asked = std::sync::atomic::AtomicBool::new(false);
        let mut events = Vec::new();
        let began = Instant::now();
        let rc = run(
            &slow_refusals(),
            || {
                let full = i32::from(crate::storagecheck::EXIT_NO_SPACE);
                agora_platform::spawn_bound(&mut child(0, full))
            },
            || None,
            |e| {
                if *e == Event::NoSpace {
                    asked.store(true, std::sync::atomic::Ordering::SeqCst);
                }
                events.push(e.clone());
            },
            &mut NoUpdates,
            UPDATE_START_WAIT,
            &Space {
                from_start: true,
                full: &|| true,
                look: Duration::from_secs(600),
            },
            &|| asked.load(std::sync::atomic::Ordering::SeqCst),
        )
        .unwrap();
        assert_eq!(rc, 0);
        assert_eq!(events, [Event::NoSpace, Event::StopRequest]);
        assert!(began.elapsed() < Duration::from_secs(300));
    }

    /// t-15581: a stop asked in the instant after the child ended, between the supervisor's look at the stop and the rule's verdict,
    /// is still the person's stop: the supervisor ends stopped, 0, and not as a refusal with the child's code. The stop is asked at the
    /// look after the child's end (the first look is the loop's, the second the one after the start, the third the one after the end).
    /// Without a stop the same end is a refusal, the control.
    #[test]
    fn a_stop_asked_between_the_childs_end_and_the_verdict_ends_stopped() {
        let asked_after = |looks: usize| {
            let seen = std::cell::Cell::new(0);
            move || {
                seen.set(seen.get() + 1);
                seen.get() > looks
            }
        };
        let (rc, events) = supervise_with_stop(&slow_refusals(), &asked_after(usize::MAX));
        assert!(
            matches!(&events[..], [Event::Refused { end, .. }] if end.code == 1),
            "{events:?}"
        );
        assert_eq!(rc, 1, "no stop asked: the refusal stands");
        let (rc, events) = supervise_with_stop(&slow_refusals(), &asked_after(3));
        assert_eq!(
            events,
            [Event::StopRequest],
            "the person's stop, not a refusal"
        );
        assert_eq!(rc, 0);
    }

    /// A release handed over whose node says it is up from its child number `up_from` on, and after `up_after`.
    struct OnFullDisk {
        left_unchecked: bool,
        handed: bool,
        up_from: usize,
        up_after: Duration,
        pids: Vec<u32>,
        since: Option<Instant>,
        put_back: usize,
        done: usize,
        kept: usize,
    }

    impl OnFullDisk {
        fn new(up_from: usize) -> Self {
            OnFullDisk {
                left_unchecked: false,
                handed: false,
                up_from,
                up_after: Duration::ZERO,
                pids: Vec::new(),
                since: None,
                put_back: 0,
                done: 0,
                kept: 0,
            }
        }
    }

    impl Updater for OnFullDisk {
        fn handed_over(&mut self, end: End) -> Option<String> {
            (end.code == agora_node::updates::EXIT_UPDATE
                && !std::mem::replace(&mut self.handed, true))
            .then(|| "0.3.50".to_string())
        }
        fn started(&mut self, pid: u32) -> bool {
            if self.pids.last() != Some(&pid) {
                self.pids.push(pid);
                self.since = Some(Instant::now());
            }
            self.pids.len() >= self.up_from
                && self.since.is_some_and(|s| s.elapsed() >= self.up_after)
        }
        fn put_back(&mut self) -> std::io::Result<Option<std::io::Error>> {
            self.put_back += 1;
            Ok(None)
        }
        fn done(&mut self) {
            self.done += 1;
        }
        fn keep_unchecked(&mut self) {
            self.kept += 1;
        }
        fn unchecked(&mut self) -> Option<String> {
            self.left_unchecked.then(|| "0.3.50".to_string())
        }
    }

    /// Children that end with `ends` under `updater`, their folder full for the first `full` looks; `stop_at_wait` asks for a stop once
    /// the wait for room begins.
    fn update_on_full_disk(
        updater: &mut OnFullDisk,
        ends: &[(u64, i32)],
        from_start: bool,
        full: usize,
        stop_at_wait: bool,
    ) -> (i32, usize, Vec<Event>) {
        let (looks, asked) = (std::cell::Cell::new(0), std::cell::Cell::new(false));
        let mut starts = 0;
        let mut events = Vec::new();
        let rc = run(
            &slow_refusals(),
            || {
                let (after, code) = ends[starts];
                starts += 1;
                agora_platform::spawn_bound(&mut child(after, code))
            },
            || None,
            |e| {
                asked.set(asked.get() || stop_at_wait && *e == Event::NoSpace);
                events.push(e.clone());
            },
            updater,
            Duration::from_millis(400),
            &Space {
                from_start,
                full: &|| {
                    looks.set(looks.get() + 1);
                    looks.get() <= full
                },
                look: Duration::from_millis(if stop_at_wait { 600_000 } else { 1 }),
            },
            &|| asked.get(),
        )
        .unwrap();
        (rc, starts, events)
    }

    /// The update itself filled the disk: its release is not put back for a program that would find no room either, it is started and
    /// checked anew once there is some. Under the front door too: a role that hands over had run.
    #[test]
    fn an_update_that_finds_no_room_is_started_again_and_not_put_back() {
        let full = i32::from(crate::storagecheck::EXIT_NO_SPACE);
        let handed = agora_node::updates::EXIT_UPDATE;
        let version = || "0.3.50".to_string();
        for from_start in [true, false] {
            let mut u = OnFullDisk::new(3);
            let ends = [(0, handed), (0, full), (0, full), (600, 0)];
            let (rc, starts, events) = update_on_full_disk(&mut u, &ends, from_start, 2, false);
            assert_eq!((rc, starts), (0, 4), "{events:?}");
            assert_eq!((u.put_back, u.done, u.kept), (0, 1, 0));
            assert_eq!(
                events,
                [
                    Event::UpdateRestart { version: version() },
                    Event::NoSpace,
                    Event::SpaceAgain,
                    Event::NoSpace,
                    Event::SpaceAgain,
                    Event::Updated { version: version() },
                    Event::Stopped
                ]
            );
        }
    }

    /// A stop while an update waits for room: the next supervisor finishes the check.
    #[test]
    fn a_stop_while_an_update_waits_for_room_keeps_its_check() {
        let full = i32::from(crate::storagecheck::EXIT_NO_SPACE);
        let mut u = OnFullDisk::new(9);
        let ends = [(0, agora_node::updates::EXIT_UPDATE), (0, full)];
        let (rc, starts, events) = update_on_full_disk(&mut u, &ends, true, 9, true);
        assert_eq!((rc, starts), (0, 2), "{events:?}");
        assert_eq!((u.put_back, u.done, u.kept), (0, 0, 1));
        assert_eq!(events.last(), Some(&Event::StopRequest));
    }

    /// An update a stopped supervisor left unchecked, started by the front door on a full disk: the person hears it at once, and the
    /// check is still owed.
    #[test]
    fn an_unchecked_update_on_a_full_disk_ends_at_once_for_the_front_door() {
        let full = i32::from(crate::storagecheck::EXIT_NO_SPACE);
        let mut u = OnFullDisk::new(9);
        u.left_unchecked = true;
        let (rc, starts, events) = update_on_full_disk(&mut u, &[(0, full)], false, 9, false);
        assert_eq!((rc, starts), (full, 1));
        assert_eq!((u.put_back, u.done, u.kept), (0, 0, 1));
        assert!(matches!(events[..], [Event::Refused { .. }]), "{events:?}");
    }

    /// The new node runs but its note that it is up finds no room: it is not ended for that.
    #[test]
    fn an_update_that_runs_on_a_full_disk_has_until_there_is_room_to_say_so() {
        let mut u = OnFullDisk::new(1);
        u.up_after = Duration::from_millis(1000);
        let ends = [(0, agora_node::updates::EXIT_UPDATE), (2500, 0)];
        let (rc, starts, events) = update_on_full_disk(&mut u, &ends, true, 99, false);
        assert_eq!((rc, starts), (0, 2), "{events:?}");
        assert_eq!((u.put_back, u.done, u.kept), (0, 1, 0));
    }

    /// The other side: one that hangs is ended and put back once the disk has room and its time is over, however full it was before.
    #[test]
    fn an_update_that_hangs_with_room_on_the_disk_is_put_back() {
        for full in [0, 2] {
            let mut u = OnFullDisk::new(9);
            let ends = [(0, agora_node::updates::EXIT_UPDATE), (600_000, 0), (0, 0)];
            let began = Instant::now();
            let (rc, starts, events) = update_on_full_disk(&mut u, &ends, true, full, false);
            assert_eq!((rc, starts), (0, 3), "{events:?}");
            assert_eq!((u.put_back, u.done, u.kept), (1, 0, 0));
            // Its time began anew at each look at the full disk.
            assert!(began.elapsed() >= Duration::from_millis(400) * (full as u32 + 1));
            assert!(began.elapsed() < Duration::from_secs(300));
        }
    }

    /// The note itself: written once there is room, and given up on for any other error.
    #[test]
    fn a_role_says_it_is_up_once_there_is_room() {
        use std::io::{Error, ErrorKind};
        for (kind, more) in [(ErrorKind::StorageFull, true), (ErrorKind::NotFound, false)] {
            let (tx, rx) = std::sync::mpsc::channel();
            let tried = std::sync::atomic::AtomicUsize::new(0);
            say_started(move || {
                let n = tried.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
                let _ = tx.send(n);
                if n == 0 {
                    Err(Error::from(kind))
                } else {
                    Ok(())
                }
            });
            assert_eq!(rx.recv(), Ok(0));
            // The sender goes with the last try.
            assert_eq!(rx.recv().is_ok(), more);
            assert!(rx.recv().is_err());
        }
    }

    /// What the supervisor writes before it starts its role: tried again only under a service, and only for a full disk.
    #[test]
    fn a_supervisor_without_room_for_its_own_files_tries_again_under_a_service() {
        use std::io::{Error, ErrorKind};
        let tries = |service: bool, kind: ErrorKind| {
            let (mut tried, mut said) = (0, 0);
            let r = once_there_is_room(
                service,
                Duration::from_millis(1),
                &|| false,
                || said += 1,
                || {
                    tried += 1;
                    if tried < 4 {
                        Err(Error::from(kind))
                    } else {
                        Ok(())
                    }
                },
            );
            (r.is_ok(), tried, said)
        };
        assert_eq!(tries(true, ErrorKind::StorageFull), (true, 4, 1));
        assert_eq!(tries(true, ErrorKind::QuotaExceeded), (true, 4, 1));
        assert_eq!(tries(false, ErrorKind::StorageFull), (false, 1, 0));
        assert_eq!(tries(true, ErrorKind::PermissionDenied), (false, 1, 0));
    }

    fn supervise_child(after_ms: u64, code: i32) -> (i32, usize, Vec<Event>) {
        supervise_child_under(&fast_rule(), after_ms, code)
    }

    fn supervise_child_under(
        rule: &RestartRule,
        after_ms: u64,
        code: i32,
    ) -> (i32, usize, Vec<Event>) {
        let mut starts = 0;
        let mut events = Vec::new();
        let rc = run(
            rule,
            || {
                starts += 1;
                agora_platform::spawn_bound(&mut child(after_ms, code))
            },
            || None,
            |e| events.push(e.clone()),
            &mut NoUpdates,
            UPDATE_START_WAIT,
            &NO_WAIT,
            &agora_platform::stop_requested,
        )
        .unwrap();
        (rc, starts, events)
    }

    #[test]
    fn a_crashing_child_is_restarted_until_the_supervisor_gives_up() {
        let (rc, starts, events) = supervise_child(600, 3);
        assert_eq!(rc, 3);
        assert_eq!(starts, 3, "{events:?}");
        let kinds: Vec<_> = events
            .iter()
            .filter(|e| !matches!(e, Event::NotBound))
            .map(|e| match e {
                Event::Restarting { end, count, .. } => format!("restart {} {count}", end.code),
                Event::GaveUp { end } => format!("gave up {}", end.code),
                other => format!("{other:?}"),
            })
            .collect();
        assert_eq!(kinds, ["restart 3 1", "restart 3 2", "gave up 3"]);
    }

    #[test]
    fn a_child_exiting_with_code_0_is_not_restarted() {
        let (rc, starts, events) = supervise_child(600, 0);
        assert_eq!((rc, starts), (0, 1));
        assert_eq!(events.last(), Some(&Event::Stopped));
    }

    #[test]
    fn a_child_failing_at_once_is_a_refusal_and_is_not_restarted() {
        // The child is a real process: on a starved core its start-up alone passes `fast_rule`'s 300 ms, and it would no longer be "at
        // once". The window is wide here, so the end counts as soon however slow the start is.
        let rule = RestartRule {
            refusal_ms: 120_000,
            ..fast_rule()
        };
        let (rc, starts, events) = supervise_child_under(&rule, 0, 4);
        assert_eq!((rc, starts), (4, 1));
        assert!(
            matches!(
                events.last(),
                Some(Event::Refused {
                    end: End { code: 4, signal: 0 },
                    ..
                })
            ),
            "{events:?}"
        );
    }

    /// An updater as the tests script it: the first end with the update's code hands release 0.3.50 over; whether the node of
    /// that release says it started; what was done.
    struct Scripted {
        starts_up: bool,
        handed: bool,
        put_back: usize,
        done: usize,
        /// The release the first ended child ran when the hub's supervisor ended it (Q4), once.
        back: Option<String>,
        /// D3: the first child that ends with the update code asked to start again as it is, once.
        restart: bool,
    }

    impl Updater for Scripted {
        fn handed_over(&mut self, end: End) -> Option<String> {
            (end.code == agora_node::updates::EXIT_UPDATE
                && !std::mem::replace(&mut self.handed, true))
            .then(|| "0.3.50".to_string())
        }
        fn started(&mut self, _: u32) -> bool {
            self.starts_up
        }
        fn put_back(&mut self) -> std::io::Result<Option<std::io::Error>> {
            self.put_back += 1;
            Ok(None)
        }
        fn done(&mut self) {
            self.done += 1;
        }
        fn went_back(&mut self, _: u32) -> Option<String> {
            self.back.take()
        }
        fn asked_restart(&mut self, _: u32) -> bool {
            std::mem::take(&mut self.restart)
        }
    }

    /// Runs children `plan` (each: how long, which code) under `updater`, with a short wait for an update's start.
    fn supervise_plan(plan: &[(u64, i32)], updater: &mut Scripted) -> (usize, Vec<Event>) {
        let mut starts = 0;
        let mut events = Vec::new();
        // A child is a real process of the test binary: its start-up counts in the time it was up, and on a starved core that took
        // more than the 300 ms of `fast_rule`, so a child meant to end "soon" was no longer refused. The plans below all end within
        // a second of their start; the refusal window is far above that, so "ended soon" holds however slow the start is.
        let rule = RestartRule {
            refusal_ms: 120_000,
            ..fast_rule()
        };
        run(
            &rule,
            || {
                let (after, code) = plan[starts.min(plan.len() - 1)];
                starts += 1;
                agora_platform::spawn_bound(&mut child(after, code))
            },
            || None,
            |e| events.push(e.clone()),
            updater,
            Duration::from_millis(400),
            &NO_WAIT,
            &agora_platform::stop_requested,
        )
        .unwrap();
        (starts, events)
    }

    /// ADR-0019 Amendment A: a node that ends to hand over a release starts again at once (no wait, no restart counted); once it
    /// says it is up, the update is done.
    #[test]
    fn a_handed_over_update_restarts_at_once_and_is_done_once_up() {
        let mut u = Scripted {
            starts_up: true,
            handed: false,
            put_back: 0,
            done: 0,
            back: None,
            restart: false,
        };
        let (starts, events) =
            supervise_plan(&[(100, agora_node::updates::EXIT_UPDATE), (300, 0)], &mut u);
        assert_eq!(starts, 2);
        assert_eq!(
            events,
            [
                Event::UpdateRestart {
                    version: "0.3.50".into()
                },
                Event::Updated {
                    version: "0.3.50".into()
                },
                Event::Stopped
            ]
        );
        assert_eq!((u.done, u.put_back), (1, 0));
    }

    /// ADR-0019 Amendment C, C3 (Q4): a node the hub's supervisor ended because its release went back with the hub starts again at
    /// once, although it ended soon after its start (which the rule alone takes for a refusal) and not cleanly.
    #[test]
    fn a_node_ended_because_its_release_went_back_starts_again_at_once() {
        let mut u = Scripted {
            starts_up: true,
            handed: false,
            put_back: 0,
            done: 0,
            back: Some("0.3.70".into()),
            restart: false,
        };
        let (starts, events) = supervise_plan(&[(100, 1), (300, 0)], &mut u);
        assert_eq!(starts, 2);
        assert_eq!(
            events,
            [
                Event::WentBack {
                    version: "0.3.70".into()
                },
                Event::Stopped
            ]
        );
        // The control: the same end with nothing named is a refusal, and the node stays stopped.
        let mut u = Scripted {
            starts_up: true,
            handed: false,
            put_back: 0,
            done: 0,
            back: None,
            restart: false,
        };
        let (starts, events) = supervise_plan(&[(100, 1), (300, 0)], &mut u);
        assert_eq!(starts, 1);
        assert!(matches!(events[..], [Event::Refused { .. }]), "{events:?}");
    }

    /// t-15525: a standby ended for its machine's release starts again at once, though killed and soon after its start; one that opens
    /// its copy goes on with it, and one that does not runs the program before it, never replacing the program on disk.
    #[test]
    fn a_standby_ended_for_a_release_starts_again_and_goes_back_alone() {
        for comes_up in [true, false] {
            let dir = std::env::temp_dir().join(format!(
                "agora-standby-updater-{comes_up}-{}",
                std::process::id()
            ));
            std::fs::create_dir_all(&dir).unwrap();
            let previous = dir.join("agora.previous");
            std::fs::write(&previous, b"before").unwrap();
            let back = std::rc::Rc::new(std::cell::Cell::new(false));
            let mut u = StandbyUpdater {
                run: dir.clone(),
                previous,
                back: std::rc::Rc::clone(&back),
            };
            let rule = RestartRule {
                refusal_ms: 120_000,
                ..fast_rule()
            };
            let (mut from_previous, mut events) = (Vec::new(), Vec::new());
            run(
                &rule,
                || {
                    from_previous.push(back.get());
                    let started = from_previous.len();
                    let b = agora_platform::spawn_bound(&mut match (started, comes_up) {
                        (1, _) => child(100, 1),
                        (2, false) => child(60_000, 0),
                        _ => child(600, 0),
                    })?;
                    let pid = b.child.id();
                    if started == 1 {
                        std::fs::write(
                            dir.join(crate::standbymove::MOVE_FILE),
                            format!("0.3.103 {pid}\n"),
                        )?;
                    } else if comes_up {
                        crate::standbymove::write_started(&dir, "0.3.103", pid)?;
                    }
                    Ok(b)
                },
                || None,
                |e| events.push(e.clone()),
                &mut u,
                Duration::from_millis(400),
                &NO_WAIT,
                &agora_platform::stop_requested,
            )
            .unwrap();
            let version = "0.3.103".to_string();
            let restart = Event::UpdateRestart {
                version: version.clone(),
            };
            if comes_up {
                assert_eq!(
                    events,
                    [restart, Event::Updated { version }, Event::Stopped]
                );
                assert_eq!(from_previous, [false, false]);
            } else {
                assert_eq!(
                    events,
                    [restart, Event::PutBack { version }, Event::Stopped]
                );
                assert_eq!(from_previous, [false, false, true]);
            }
            std::fs::remove_dir_all(&dir).unwrap();
        }
    }

    /// t-15597: a standby moved on that ends for want of room is checked again once there is room, as one handed over: the move is not
    /// refused, the check is not lost, and a release that still does not come up goes back.
    #[test]
    fn a_standby_moved_on_that_loses_room_is_checked_again_when_there_is_room() {
        for comes_up in [true, false] {
            let dir = std::env::temp_dir().join(format!(
                "agora-standby-room-{comes_up}-{}",
                std::process::id()
            ));
            let _ = std::fs::remove_dir_all(&dir);
            std::fs::create_dir_all(&dir).unwrap();
            let previous = dir.join("agora.previous");
            std::fs::write(&previous, b"before").unwrap();
            let back = std::rc::Rc::new(std::cell::Cell::new(false));
            let mut u = StandbyUpdater {
                run: dir.clone(),
                previous,
                back: std::rc::Rc::clone(&back),
            };
            // Full for the first look, then room again within the run.
            let looks = std::cell::Cell::new(0u32);
            let full = || {
                looks.set(looks.get() + 1);
                looks.get() == 1
            };
            let space = Space {
                from_start: false,
                full: &full,
                look: Duration::from_millis(10),
            };
            let (mut from_previous, mut events) = (Vec::new(), Vec::new());
            run(
                &fast_rule(),
                || {
                    from_previous.push(back.get());
                    let started = from_previous.len();
                    let b = agora_platform::spawn_bound(&mut match started {
                        1 => child(100, 1),
                        2 => child(100, i32::from(crate::storagecheck::EXIT_NO_SPACE)),
                        _ => child(600, 0),
                    })?;
                    let pid = b.child.id();
                    if started == 1 {
                        std::fs::write(
                            dir.join(crate::standbymove::MOVE_FILE),
                            format!("0.3.103 {pid}\n"),
                        )?;
                    } else if comes_up && started == 3 {
                        crate::standbymove::write_started(&dir, "0.3.103", pid)?;
                    }
                    Ok(b)
                },
                || None,
                |e| events.push(e.clone()),
                &mut u,
                Duration::from_millis(400),
                &space,
                &agora_platform::stop_requested,
            )
            .unwrap();
            let version = "0.3.103".to_string();
            if comes_up {
                assert_eq!(
                    events,
                    [
                        Event::UpdateRestart {
                            version: version.clone()
                        },
                        Event::NoSpace,
                        Event::SpaceAgain,
                        Event::Updated {
                            version: version.clone()
                        },
                        Event::Stopped,
                    ],
                    "{events:?}"
                );
                assert_eq!(from_previous, [false, false, false]);
            } else {
                assert_eq!(
                    events,
                    [
                        Event::UpdateRestart {
                            version: version.clone()
                        },
                        Event::NoSpace,
                        Event::SpaceAgain,
                        Event::PutBack { version },
                        Event::Stopped,
                    ],
                    "{events:?}"
                );
                assert_eq!(from_previous, [false, false, false, true]);
            }
            std::fs::remove_dir_all(&dir).unwrap();
        }
    }

    /// The program before is started exactly as the one on disk is.
    #[test]
    fn another_program_takes_the_same_command_line() {
        let mut cmd = std::process::Command::new("/new/agora");
        cmd.args(["hub", "standby", "run"])
            .env("AGORA_HOME", "/h")
            .env_remove("AGORA_PANE")
            .current_dir("/h");
        let other = with_program(&cmd, Path::new("/new/agora.previous"));
        assert_eq!(other.get_program(), "/new/agora.previous");
        assert!(other.get_args().eq(cmd.get_args()));
        assert!(other.get_envs().eq(cmd.get_envs()));
        assert_eq!(other.get_current_dir(), cmd.get_current_dir());
    }

    /// ADR-0019 Amendment D, D3: a child that ended with the update code only to restart (its marker named it) starts again at once,
    /// though it ended soon after its start; the same end without the marker is a refusal, as is a marker after another end, and an
    /// update's hand-off goes first.
    #[test]
    fn a_child_that_asked_to_restart_starts_again_at_once() {
        let scripted = |handed, restart| Scripted {
            starts_up: true,
            handed,
            put_back: 0,
            done: 0,
            back: None,
            restart,
        };
        let code = agora_node::updates::EXIT_UPDATE;
        let mut u = scripted(true, true);
        let (starts, events) = supervise_plan(&[(100, code), (300, 0)], &mut u);
        assert_eq!(starts, 2);
        assert_eq!(events, [Event::AskedRestart, Event::Stopped]);
        let mut u = scripted(true, false);
        let (starts, events) = supervise_plan(&[(100, code), (300, 0)], &mut u);
        assert_eq!(starts, 1);
        assert!(matches!(events[..], [Event::Refused { .. }]), "{events:?}");
        let mut u = scripted(true, true);
        let (starts, events) = supervise_plan(&[(100, 1), (300, 0)], &mut u);
        assert_eq!(starts, 1, "only after the update code");
        assert!(matches!(events[..], [Event::Refused { .. }]), "{events:?}");
        let mut u = scripted(false, true);
        let (_, events) = supervise_plan(&[(100, code), (300, 0)], &mut u);
        assert_eq!(
            events[0],
            Event::UpdateRestart {
                version: "0.3.50".into()
            }
        );
    }

    /// D3 on real files: each supervisor's updater takes its own role's marker for that child only.
    #[test]
    fn the_node_and_hub_updaters_take_their_own_restart_markers() {
        let home = std::env::temp_dir().join(format!("agora-sv-restart-{}", std::process::id()));
        let run = home.join("run");
        std::fs::create_dir_all(&run).unwrap();
        let mut node = NodeUpdater::new(home.join("bin/agora"), run.clone());
        let mut hub = HubUpdater::new(home.join("bin/agora"), &home, &home.join("hub"));
        agora_node::updates::mark_restart(&run, 41).unwrap();
        assert!(!hub.asked_restart(41));
        assert!(node.asked_restart(41));
        assert!(!node.asked_restart(41), "taken once");
        agora_node::updates::mark_hub_restart(&run, 42).unwrap();
        assert!(!node.asked_restart(42));
        assert!(!hub.asked_restart(43), "another pid");
        assert!(!run.join(agora_node::updates::HUB_RESTART_FILE).exists());
        agora_node::updates::mark_hub_restart(&run, 42).unwrap();
        assert!(hub.asked_restart(42));
        let _ = std::fs::remove_dir_all(&home);
    }

    /// The node of the new release never says it is up: it is ended, the previous program put back and started at once.
    #[test]
    fn an_update_that_does_not_start_is_put_back() {
        let mut u = Scripted {
            starts_up: false,
            handed: false,
            put_back: 0,
            done: 0,
            back: None,
            restart: false,
        };
        let (starts, events) = supervise_plan(
            &[
                (100, agora_node::updates::EXIT_UPDATE),
                (5_000, 0),
                (300, 0),
            ],
            &mut u,
        );
        assert_eq!(starts, 3);
        assert_eq!(
            events,
            [
                Event::UpdateRestart {
                    version: "0.3.50".into()
                },
                Event::PutBack {
                    version: "0.3.50".into()
                },
                Event::Stopped
            ]
        );
        assert_eq!((u.done, u.put_back), (0, 1));
    }

    /// t-15487: an updater whose swap and record fail as told, and what it was asked.
    #[derive(Default)]
    struct Failing {
        /// So many put-backs fail before one works.
        swaps: usize,
        unwritten: bool,
        handed: usize,
        put_back: usize,
    }

    impl Updater for Failing {
        fn handed_over(&mut self, end: End) -> Option<String> {
            (end.code == agora_node::updates::EXIT_UPDATE).then(|| {
                self.handed += 1;
                "0.3.50".to_string()
            })
        }
        fn started(&mut self, _: u32) -> bool {
            false
        }
        fn put_back(&mut self) -> std::io::Result<Option<std::io::Error>> {
            self.put_back += 1;
            let error = || std::io::Error::other("held");
            if self.put_back <= self.swaps {
                return Err(error());
            }
            Ok(self.unwritten.then(error))
        }
        fn failed_here(&self) -> bool {
            self.unwritten && self.put_back > 0
        }
        fn done(&mut self) {}
    }

    /// Runs `plan` under `updater`; `None`: that start fails. The names of what the supervisor did, and how it ended.
    fn supervise_failing(
        plan: &[Option<(u64, i32)>],
        updater: &mut Failing,
    ) -> (usize, Vec<&'static str>, i32) {
        let (mut starts, mut events) = (0, Vec::new());
        let rule = RestartRule {
            refusal_ms: 120_000,
            ..fast_rule()
        };
        let code = run(
            &rule,
            || {
                let one = plan[starts.min(plan.len() - 1)];
                starts += 1;
                let (after, code) = one.ok_or_else(|| std::io::Error::other("held"))?;
                agora_platform::spawn_bound(&mut child(after, code))
            },
            || None,
            |e| {
                events.push(match e {
                    Event::UpdateRestart { .. } => "update",
                    Event::PutBack { .. } => "back",
                    Event::NotRecorded { .. } => "not recorded",
                    Event::NotPutBack { .. } => "not back",
                    Event::NotStarted { .. } => "not started",
                    Event::Stopped => "stopped",
                    _ => "other",
                });
            },
            updater,
            Duration::from_millis(400),
            &NO_WAIT,
            &|| false,
        );
        (starts, events, code.unwrap())
    }

    /// t-15487: from the end of a release that does not start until the previous program runs, nothing ends the supervisor: a sign-in task
    /// (Windows) would not start it again, and the machine would be without its node.
    #[test]
    fn a_put_back_that_meets_a_held_file_still_ends_with_the_previous_program_running() {
        const UPDATE: Option<(u64, i32)> = Some((100, agora_node::updates::EXIT_UPDATE));
        const HANGS: Option<(u64, i32)> = Some((5_000, 0));
        const OLD: Option<(u64, i32)> = Some((100, 0));
        // The record cannot be written: the previous program starts all the same.
        let mut u = Failing {
            unwritten: true,
            ..Failing::default()
        };
        assert_eq!(
            supervise_failing(&[UPDATE, HANGS, OLD], &mut u),
            (3, vec!["update", "back", "not recorded", "stopped"], 0)
        );
        // Meanwhile the previous program puts the same release in place again: back at once, without a start of it.
        let mut u = Failing {
            unwritten: true,
            ..Failing::default()
        };
        let (starts, events, _) = supervise_failing(&[UPDATE, HANGS, UPDATE, OLD], &mut u);
        assert_eq!((starts, u.handed, u.put_back), (4, 2, 2), "{events:?}");
        // The program cannot be put back at first: the release runs on and is checked again.
        let mut u = Failing {
            swaps: 1,
            ..Failing::default()
        };
        assert_eq!(
            supervise_failing(&[UPDATE, HANGS, HANGS, OLD], &mut u),
            (4, vec!["update", "not back", "back", "stopped"], 0)
        );
        // The release cannot even be started, and then the previous program not at once.
        assert_eq!(
            supervise_failing(&[UPDATE, None, None, OLD], &mut Failing::default()),
            (
                4,
                vec!["update", "not started", "back", "not started", "stopped"],
                0
            )
        );
    }

    /// t-15487: the node's own updater, its record held (a folder in the file's place): the program is back, the release is known as
    /// failed here, and the record is written once the file is free.
    #[test]
    fn a_failed_release_that_cannot_be_written_down_is_remembered_and_written_later() {
        use agora_node::updates::{beside, failed_before, Handoff, EXIT_UPDATE, FAILED_FILE};
        let dir = std::env::temp_dir().join(format!("agora-unrecorded-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let (run_dir, data) = (dir.join("run"), dir.join("data"));
        std::fs::create_dir_all(&run_dir).unwrap();
        std::fs::create_dir_all(data.join(FAILED_FILE)).unwrap();
        let program = dir.join("agora");
        let sha = "e".repeat(64);
        let update = End {
            code: EXIT_UPDATE,
            signal: 0,
        };
        let mut u = NodeUpdater::new(program.clone(), run_dir.clone());
        for round in 0..2 {
            std::fs::write(&program, b"new").unwrap();
            std::fs::write(beside(&program, ".previous"), b"old").unwrap();
            let handoff = Handoff {
                version: "0.3.50".into(),
                sha256: sha.clone(),
                previous: beside(&program, ".previous"),
                data_dir: data.clone(),
            };
            handoff.write(&run_dir).unwrap();
            assert_eq!(u.handed_over(update), Some("0.3.50".into()));
            assert_eq!(u.failed_here(), round == 1);
            assert!(u.put_back().unwrap().is_some());
            assert_eq!(std::fs::read(&program).unwrap(), b"old");
        }
        let failed = FailedReleases::default();
        let again = Duration::from_millis(20);
        assert!(failed.record(&data, "0.3.50", &sha, again).is_some());
        assert!(failed.has("0.3.50", &sha));
        std::fs::remove_dir(data.join(FAILED_FILE)).unwrap();
        let end = Instant::now() + Duration::from_secs(20);
        while failed.has("0.3.50", &sha) && Instant::now() < end {
            std::thread::sleep(Duration::from_millis(20));
        }
        assert!(!failed.has("0.3.50", &sha));
        assert!(failed_before(&data, "0.3.50", &sha));
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// ADR-0188 (S3): `wing.exe` beside a release that did not know it is the program of before after that release's own update; the new
    /// one's first start makes it the program again, before what the update moved aside goes. Only where it is a file (Windows).
    #[test]
    fn a_start_renews_the_second_name_an_older_release_left_behind() {
        let dir = std::env::temp_dir().join(format!("agora-start-renews-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("run")).unwrap();
        let exe = std::env::consts::EXE_SUFFIX;
        let program = dir.join(format!("agora{exe}"));
        let old = dir.join(format!("agora{exe}.old"));
        let wing = dir.join(format!("wing{exe}"));
        std::fs::write(&program, b"0.3.99").unwrap();
        std::fs::write(&old, b"0.3.98").unwrap();
        std::fs::write(&wing, b"0.3.98").unwrap();
        let updater = NodeUpdater::new(program, dir.join("run"));
        if !agora_platform::SECOND_NAME_IS_LINK {
            // A folder in the way of the new copy: not renewed, said, and what it is compared with stays for the next start.
            let in_the_way = agora_node::updates::beside(&wing, ".new");
            std::fs::create_dir(&in_the_way).unwrap();
            assert!(updater.clean_leftovers().is_some());
            assert_eq!(std::fs::read(&wing).unwrap(), b"0.3.98");
            assert!(old.exists());
            std::fs::remove_dir(&in_the_way).unwrap();
        }
        assert!(updater.clean_leftovers().is_none());
        assert!(!old.exists(), "what the update moved aside is gone");
        let renewed: &[u8] = if agora_platform::SECOND_NAME_IS_LINK {
            b"0.3.98" // Another program's there: a plain file is never ours where the second name is a link.
        } else {
            b"0.3.99"
        };
        assert_eq!(std::fs::read(&wing).unwrap(), renewed);
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// ADR-0188 (S3): what updates left of the second name is to be removed when `wing` is this program; another program's `wing` and the
    /// files beside it stay.
    #[test]
    fn leftovers_of_the_second_name_are_found_only_when_it_is_ours() {
        use agora_node::updates::beside;
        let dir = std::env::temp_dir().join(format!("agora-second-left-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let exe = std::env::consts::EXE_SUFFIX;
        let (program, wing) = (
            dir.join(format!("agora{exe}")),
            dir.join(format!("wing{exe}")),
        );
        std::fs::write(&program, b"program").unwrap();
        let files = [".old", ".old-12-0", ".new"].map(|l| beside(&wing, l));
        for l in &files {
            std::fs::write(l, b"x").unwrap();
        }
        std::fs::write(&wing, b"another").unwrap();
        assert!(second_name_leftovers(&program).is_empty());
        std::fs::remove_file(&wing).unwrap();
        std::fs::hard_link(&program, &wing).unwrap();
        let mut found = second_name_leftovers(&program);
        found.sort();
        let mut wanted = files.to_vec();
        wanted.sort();
        assert_eq!(found, wanted);
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// The node's updater on real files: the hand-off is taken only with the update's exit code, the start is the new release's
    /// version from that child, a put-back renames the previous program over the program and records the release as failed, and
    /// Windows' leftovers are cleaned.
    #[test]
    fn the_node_updater_reads_the_handoff_and_puts_the_previous_program_back() {
        use agora_node::updates::{beside, write_started, Handoff, EXIT_UPDATE, HANDOFF_FILE};
        let dir = std::env::temp_dir().join(format!("agora-node-updater-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let (run_dir, data) = (dir.join("run"), dir.join("data"));
        std::fs::create_dir_all(&run_dir).unwrap();
        std::fs::create_dir_all(&data).unwrap();
        let program = dir.join("agora");
        std::fs::write(&program, b"new").unwrap();
        std::fs::write(beside(&program, ".previous"), b"old").unwrap();
        for leftover in [".old", ".old-12-0", ".new"] {
            std::fs::write(beside(&program, leftover), b"x").unwrap();
        }
        let handoff = Handoff {
            version: "0.3.50".into(),
            sha256: "e".repeat(64),
            previous: beside(&program, ".previous"),
            data_dir: data.clone(),
        };
        let mut u = NodeUpdater::new(program.clone(), run_dir.clone());
        handoff.write(&run_dir).unwrap();
        u.clean_leftovers();
        for leftover in [".old", ".old-12-0", ".new"] {
            assert!(!beside(&program, leftover).exists(), "{leftover}");
        }
        assert!(
            !run_dir.join(HANDOFF_FILE).exists(),
            "a hand-off nothing waits on is forgotten"
        );
        // A crash is not a hand-over, even with a hand-off on disk.
        handoff.write(&run_dir).unwrap();
        assert_eq!(u.handed_over(End { code: 1, signal: 0 }), None);
        handoff.write(&run_dir).unwrap();
        assert_eq!(
            u.handed_over(End {
                code: EXIT_UPDATE,
                signal: 0
            }),
            Some("0.3.50".into())
        );
        // Up only when that release's node, this child, says so.
        write_started(&run_dir, "0.3.49", 7).unwrap();
        assert!(!u.started(7));
        write_started(&run_dir, "0.3.50", 8).unwrap();
        assert!(!u.started(7) && u.started(8));
        assert!(u.put_back().unwrap().is_none());
        assert_eq!(std::fs::read(&program).unwrap(), b"old");
        assert!(agora_node::updates::failed_before(
            &data,
            "0.3.50",
            &"e".repeat(64)
        ));
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// ADR-0019 Amendment C, C3 (t-5509): the hub's updater on real files. The hand-off is taken only with the update's end and only
    /// when its previous program is this program's; the start is that release's hub, this child; a put-back renames the previous
    /// program over the program, records the release as failed in the home's node's data folder, and ends that node only when it runs
    /// the release put back.
    #[test]
    fn the_hub_updater_puts_the_previous_program_back_and_the_node_with_it() {
        use crate::hubrestart::{write_started, Handoff, HANDOFF_FILE};
        use agora_node::updates::{beside, failed_before, EXIT_UPDATE};
        use std::sync::{Arc, Mutex};
        let dir = std::env::temp_dir().join(format!("agora-hub-updater-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let (run_dir, data) = (dir.join("run"), dir.join("data"));
        std::fs::create_dir_all(&run_dir).unwrap();
        std::fs::create_dir_all(&data).unwrap();
        let program = dir.join("agora");
        std::fs::write(&program, b"new").unwrap();
        std::fs::write(beside(&program, ".previous"), b"old").unwrap();
        let sha = "e".repeat(64);
        let handoff = Handoff {
            version: "0.3.70".into(),
            sha256: sha.clone(),
            previous: beside(&program, ".previous"),
        };
        let ended = Arc::new(Mutex::new(Vec::new()));
        let mut u = HubUpdater::new(program.clone(), &dir, &dir.join("hub"));
        let e = Arc::clone(&ended);
        u.end_node = Box::new(move |pid| e.lock().unwrap().push(pid));
        u.settle = Duration::from_millis(600);
        let restart = End {
            code: EXIT_UPDATE,
            signal: 0,
        };
        handoff.write(&run_dir).unwrap();
        u.clean_leftovers();
        assert!(
            !run_dir.join(HANDOFF_FILE).exists(),
            "a hand-off nothing waits on is forgotten"
        );
        // A crash is not a hand-over, even with a hand-off on disk; nor is a hand-off naming another previous program.
        handoff.write(&run_dir).unwrap();
        assert_eq!(u.handed_over(End { code: 1, signal: 0 }), None);
        Handoff {
            previous: dir.join("elsewhere"),
            ..handoff.clone()
        }
        .write(&run_dir)
        .unwrap();
        assert_eq!(u.handed_over(restart), None);
        handoff.write(&run_dir).unwrap();
        assert_eq!(u.handed_over(restart), Some("0.3.70".into()));
        assert!(!run_dir.join(HANDOFF_FILE).exists());
        // Up only when that release's hub, this child, says so.
        write_started(&run_dir, "0.3.69", 7).unwrap();
        assert!(!u.started(7));
        write_started(&run_dir, "0.3.70", 8).unwrap();
        assert!(!u.started(7) && u.started(8));
        // Put back while the home's node runs another release: the program and the record, and that node is left alone.
        agora_node::updates::write_started(&run_dir, "0.3.69", 41).unwrap();
        assert!(u.put_back().unwrap().is_none());
        assert_eq!(std::fs::read(&program).unwrap(), b"old");
        assert!(failed_before(&data, "0.3.70", &sha));
        assert!(ended.lock().unwrap().is_empty());
        assert!(!run_dir.join(NODE_BACK_FILE).exists());
        // Put back while the home's node runs the release: that node is ended, so its supervisor starts the program put back.
        std::fs::write(&program, b"new").unwrap();
        std::fs::write(beside(&program, ".previous"), b"old").unwrap();
        handoff.write(&run_dir).unwrap();
        assert_eq!(u.handed_over(restart), Some("0.3.70".into()));
        // Timed from before that node says it started (the file's time is when it ran from; its clock is coarse).
        let at = Instant::now();
        agora_node::updates::write_started(&run_dir, "0.3.70", 42).unwrap();
        assert!(u.put_back().unwrap().is_none());
        assert_eq!(std::fs::read(&program).unwrap(), b"old");
        assert_eq!(*ended.lock().unwrap(), vec![42]);
        // Only once it has run longer than a node supervisor's refusal time (here 600 ms), as an older one reads no `node.back`.
        assert!(
            at.elapsed() >= Duration::from_millis(500),
            "{:?}",
            at.elapsed()
        );
        // ...and names it to that node's supervisor, which starts it again at once: only for that child, and only once.
        let mut node = NodeUpdater::new(program.clone(), run_dir.clone());
        assert_eq!(node.went_back(42), Some("0.3.70".into()));
        assert_eq!(node.went_back(42), None);
        write_node_back(&run_dir, "0.3.70", 42).unwrap();
        assert_eq!(node.went_back(43), None);
        assert!(
            !run_dir.join(NODE_BACK_FILE).exists(),
            "a stale name is taken too"
        );
        // Nothing handed over: a put-back does nothing.
        assert!(u.put_back().unwrap().is_none());
        assert_eq!(ended.lock().unwrap().len(), 1);
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// ADR-0019 Amendment C: a new hub that raised the database and did not come up. The database of before is back when the program is;
    /// while the database is held, neither goes back; a raise that was cut short is remembered as the reason.
    #[test]
    fn a_put_back_brings_the_hubs_database_of_before_first() {
        use crate::hubrestart::Handoff;
        use agora_hub::store::SqliteStore;
        use agora_node::updates::{beside, EXIT_UPDATE};
        let dir = std::env::temp_dir().join(format!("agora-hub-database-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let (run_dir, hub) = (dir.join("run"), dir.join("hub"));
        for d in [&run_dir, &hub, &dir.join("data")] {
            std::fs::create_dir_all(d).unwrap();
        }
        let db = hub.join("hub.db");
        let version = || -> i64 {
            rusqlite::Connection::open(&db)
                .unwrap()
                .pragma_query_value(None, "user_version", |r| r.get(0))
                .unwrap()
        };
        drop(SqliteStore::open(&db).unwrap());
        rusqlite::Connection::open(&db)
            .unwrap()
            .execute_batch(
                "ALTER TABLE plugin_grants DROP COLUMN package_sha256; PRAGMA user_version = 28;",
            )
            .unwrap();
        let program = dir.join("agora");
        let mut u = HubUpdater::new(program.clone(), &dir, &hub);
        let mut handed = || {
            std::fs::write(&program, b"new").unwrap();
            std::fs::write(beside(&program, ".previous"), b"old").unwrap();
            Handoff {
                version: "0.3.70".into(),
                sha256: "e".repeat(64),
                previous: beside(&program, ".previous"),
            }
            .write(&run_dir)
            .unwrap();
            let end = End {
                code: EXIT_UPDATE,
                signal: 0,
            };
            assert_eq!(u.handed_over(end), Some("0.3.70".into()));
        };
        // Killed after the swap; first something still holds the database.
        handed();
        let store = SqliteStore::open(&db).unwrap();
        assert!(version() > 28);
        assert!(u.put_back().is_err());
        assert_eq!(std::fs::read(&program).unwrap(), b"new");
        drop(store);
        assert!(u.put_back().unwrap().is_none());
        assert_eq!(std::fs::read(&program).unwrap(), b"old");
        assert_eq!(version(), 28);
        assert_eq!(slow_raise(&run_dir, "0.3.69"), None);
        // The same release, started once more after that: the first hub had said it is up (never read), the second hangs. A new
        // supervisor knows of neither.
        let mut u = HubUpdater::new(program.clone(), &dir, &hub);
        let again = || {
            std::fs::write(&program, b"new").unwrap();
            std::fs::write(beside(&program, ".previous"), b"old").unwrap();
            Some(Handoff {
                version: "0.3.70".into(),
                sha256: "e".repeat(64),
                previous: beside(&program, ".previous"),
            })
        };
        u.handoff = again();
        for _hub in 0..2 {
            let store = SqliteStore::open(&db).unwrap();
            agora_hub::store::raise::stands(&db, "0.3.70").unwrap();
            assert!(u.put_back().is_err(), "held");
            drop(store);
        }
        // Its `run/hub.version` was written: it ran, so neither the database nor the program goes back.
        crate::hubrestart::write_started(&run_dir, "0.3.70", 1).unwrap();
        assert!(u.put_back().is_err());
        assert_eq!(std::fs::read(&program).unwrap(), b"new");
        assert!(version() > 28);
        crate::hubrestart::write_started(&run_dir, "0.3.69", 1).unwrap();
        let mut u = HubUpdater::new(program.clone(), &dir, &hub);
        u.handoff = again();
        assert!(u.put_back().unwrap().is_none());
        assert_eq!(std::fs::read(&program).unwrap(), b"old");
        assert_eq!(version(), 28);
        // Killed while it still copied.
        let mut u = HubUpdater::new(program.clone(), &dir, &hub);
        u.handoff = Some(Handoff {
            version: "0.3.70".into(),
            sha256: "e".repeat(64),
            previous: beside(&program, ".previous"),
        });
        std::fs::write(beside(&program, ".previous"), b"old").unwrap();
        std::fs::write(hub.join("hub.db.raising"), b"half").unwrap();
        assert!(u.put_back().unwrap().is_none());
        assert_eq!(version(), 28);
        assert!(!hub.join("hub.db.raising").exists());
        assert_eq!(slow_raise(&run_dir, "0.3.69"), Some("0.3.70".into()));
        // Said only as long as an older hub runs.
        assert_eq!(slow_raise(&run_dir, "0.3.70"), None);
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// A stop that comes while the new hub has not said it is up leaves the check to the next supervisor, only while the program is
    /// still that release (its SHA-256) with its previous program beside it.
    #[test]
    fn a_stop_during_a_hubs_check_leaves_it_to_the_next_start() {
        use crate::hubrestart::{program_sha256, Handoff, UNCHECKED_FILE};
        use agora_node::updates::beside;
        let dir = std::env::temp_dir().join(format!("agora-hub-unchecked-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let run_dir = dir.join("run");
        std::fs::create_dir_all(&run_dir).unwrap();
        let program = dir.join("agora");
        std::fs::write(&program, b"new").unwrap();
        std::fs::write(beside(&program, ".previous"), b"old").unwrap();
        let handoff = Handoff {
            version: "0.3.70".into(),
            sha256: program_sha256(&program).unwrap(),
            previous: beside(&program, ".previous"),
        };
        let mut u = HubUpdater::new(program.clone(), &dir, &dir.join("hub"));
        u.handoff = Some(handoff.clone());
        u.keep_unchecked();
        assert!(run_dir.join(UNCHECKED_FILE).exists());
        let mut next = HubUpdater::new(program.clone(), &dir, &dir.join("hub"));
        assert_eq!(next.unchecked(), Some("0.3.70".into()));
        assert!(!run_dir.join(UNCHECKED_FILE).exists(), "taken");
        // The program changed since (put in place by hand): forgotten.
        handoff.keep_unchecked(&run_dir).unwrap();
        std::fs::write(&program, b"other").unwrap();
        assert_eq!(
            HubUpdater::new(program.clone(), &dir, &dir.join("hub")).unchecked(),
            None
        );
        // No previous program beside it: forgotten.
        std::fs::write(&program, b"new").unwrap();
        std::fs::remove_file(beside(&program, ".previous")).unwrap();
        handoff.keep_unchecked(&run_dir).unwrap();
        assert_eq!(
            HubUpdater::new(program, &dir, &dir.join("hub")).unchecked(),
            None
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// ADR-0019 Amendment C's build note: a hub's restart, its wait included, ends within the 90 s after which a standby asks for votes.
    #[test]
    fn a_hubs_restart_and_put_back_end_before_a_standby_takes_over() {
        let bound = UPDATE_START_WAIT + Duration::from_secs(10);
        assert!(bound < Duration::from_millis(agora_core::auto_takeover::HUB_SILENCE_MS));
    }

    /// follow-ups.md (t-601, agora-ac's review of N3b-2): a stop that comes while the new release's node has not said it is up leaves
    /// that release unchecked. The next supervisor finishes the check: when that node does not say it is up either, the previous
    /// program is put back (ADR-0019 Amendment A decision 6), as if no stop had come between.
    #[test]
    fn a_stop_during_a_releases_check_leaves_the_check_to_the_next_start() {
        use agora_node::updates::{beside, failed_before, Handoff, EXIT_UPDATE};
        use std::cell::Cell;
        let dir = std::env::temp_dir().join(format!("agora-node-unchecked-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let (run_dir, data) = (dir.join("run"), dir.join("data"));
        std::fs::create_dir_all(&run_dir).unwrap();
        std::fs::create_dir_all(&data).unwrap();
        let program = dir.join("agora");
        std::fs::write(&program, b"new").unwrap();
        std::fs::write(beside(&program, ".previous"), b"old").unwrap();
        let sha256: String = ring::digest::digest(&ring::digest::SHA256, b"new")
            .as_ref()
            .iter()
            .map(|b| format!("{b:02x}"))
            .collect();
        let handoff = Handoff {
            version: "0.3.50".into(),
            sha256: sha256.clone(),
            previous: beside(&program, ".previous"),
            data_dir: data.clone(),
        };

        // The first supervisor: its node hands 0.3.50 over, and the stop comes 200 ms into that release's check.
        let mut u = NodeUpdater::new(program.clone(), run_dir.clone());
        u.clean_leftovers();
        handoff.write(&run_dir).unwrap();
        let (starts, checked_from) = (Cell::new(0), Cell::new(None::<Instant>));
        let mut events = Vec::new();
        let plan = [(100, EXIT_UPDATE), (1_500, 0)];
        run(
            &fast_rule(),
            || {
                let (after, code) = plan[starts.get().min(plan.len() - 1)];
                starts.set(starts.get() + 1);
                if starts.get() == 2 {
                    checked_from.set(Some(Instant::now()));
                }
                agora_platform::spawn_bound(&mut child(after, code))
            },
            || None,
            |e| events.push(e.clone()),
            &mut u,
            Duration::from_secs(30),
            &NO_WAIT,
            &|| {
                checked_from
                    .get()
                    .is_some_and(|t| t.elapsed() >= Duration::from_millis(200))
            },
        )
        .unwrap();
        assert_eq!(
            events,
            [
                Event::UpdateRestart {
                    version: "0.3.50".into()
                },
                Event::StopRequest
            ]
        );
        assert_eq!(
            std::fs::read(&program).unwrap(),
            b"new",
            "a stop puts nothing back"
        );

        // The next supervisor: the release's node does not say it is up this time either.
        let mut u = NodeUpdater::new(program.clone(), run_dir.clone());
        u.clean_leftovers();
        let mut events = Vec::new();
        run(
            &fast_rule(),
            || agora_platform::spawn_bound(&mut child(300, 0)),
            || None,
            |e| events.push(e.clone()),
            &mut u,
            Duration::from_millis(400),
            &NO_WAIT,
            &|| false,
        )
        .unwrap();
        assert_eq!(
            std::fs::read(&program).unwrap(),
            b"old",
            "the next start did not finish the release's check: {events:?}"
        );
        assert_eq!(
            events,
            [
                Event::PutBack {
                    version: "0.3.50".into()
                },
                Event::Stopped
            ]
        );
        assert!(failed_before(&data, "0.3.50", &sha256));
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// The check a stopped supervisor left is finished only while the program is still that release and its previous program is
    /// `<program>.previous`: a program put in place since is never put back, and no other file is ever put in its place. It is taken
    /// once (t-601).
    #[test]
    fn an_unchecked_release_is_checked_only_while_the_program_is_that_release() {
        use agora_node::updates::{beside, Handoff, UNCHECKED_FILE};
        let dir =
            std::env::temp_dir().join(format!("agora-node-unchecked-sha-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let run_dir = dir.join("run");
        std::fs::create_dir_all(&run_dir).unwrap();
        let program = dir.join("agora");
        std::fs::write(&program, b"put in place by hand").unwrap();
        std::fs::write(beside(&program, ".previous"), b"old").unwrap();
        let handoff = |sha256: String| Handoff {
            version: "0.3.50".into(),
            sha256,
            previous: beside(&program, ".previous"),
            data_dir: dir.join("data"),
        };
        let mut u = NodeUpdater::new(program.clone(), run_dir.clone());
        handoff("e".repeat(64)).keep_unchecked(&run_dir).unwrap();
        assert_eq!(u.unchecked(), None);
        assert!(!run_dir.join(UNCHECKED_FILE).exists(), "it is forgotten");
        let sha256: String = ring::digest::digest(&ring::digest::SHA256, b"put in place by hand")
            .as_ref()
            .iter()
            .map(|b| format!("{b:02x}"))
            .collect();
        // Its previous program named elsewhere, even an existing file: forgotten (agora-ac's n1 on t-3969).
        let elsewhere = dir.join("elsewhere");
        std::fs::write(&elsewhere, b"another program").unwrap();
        Handoff {
            previous: elsewhere,
            ..handoff(sha256.clone())
        }
        .keep_unchecked(&run_dir)
        .unwrap();
        assert_eq!(u.unchecked(), None);
        assert!(!run_dir.join(UNCHECKED_FILE).exists(), "it is forgotten");
        handoff(sha256).keep_unchecked(&run_dir).unwrap();
        assert_eq!(u.unchecked(), Some("0.3.50".into()));
        assert_eq!(u.unchecked(), None, "taken once");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn nothing_starts_when_the_role_already_runs_or_the_lock_is_gone() {
        for blocker in [Event::AlreadyRunning, Event::LostLock] {
            let mut starts = 0;
            let mut events = Vec::new();
            let rc = run(
                &fast_rule(),
                || {
                    starts += 1;
                    agora_platform::spawn_bound(&mut child(0, 0))
                },
                || Some(blocker.clone()),
                |e| events.push(e.clone()),
                &mut NoUpdates,
                UPDATE_START_WAIT,
                &NO_WAIT,
                &agora_platform::stop_requested,
            )
            .unwrap();
            assert_eq!((rc, starts), (0, 0));
            assert_eq!(events, [blocker]);
        }
    }

    /// Linux's decision on #563: under a service every end the supervisor decided is exit 0 (the service manager restarts only a crash
    /// of the supervisor itself); started by the front door, the code is kept.
    #[test]
    fn planned_ends_exit_0_only_under_a_service() {
        for code in [0, 1, 3, 255] {
            assert_eq!(planned_exit(true, code), 0, "{code}");
            assert_eq!(planned_exit(false, code), code, "{code}");
        }
    }

    #[test]
    fn a_failure_code_is_never_0() {
        let code = |code| End { code, signal: 0 }.failure();
        assert_eq!(code(3), 3);
        assert_eq!(code(255), 255);
        assert_eq!(code(-1), 1);
        assert_eq!(code(0), 1);
        assert_eq!(code(-1073741510), 1);
        assert_eq!(
            End {
                code: -1,
                signal: 9
            }
            .failure(),
            1
        );
    }

    #[test]
    fn a_handoff_names_a_pid_and_a_start_time() {
        assert_eq!(parse_handoff("12:345"), Some((12, 345)));
        assert_eq!(parse_handoff("12"), None);
        assert_eq!(parse_handoff("x:1"), None);
    }

    /// Linux's M1 on #543: a supervisor started by the front door must not take a lock that is gone (freed by `agora down`) or held by
    /// someone other than that front door; one started without a handoff takes a missing lock but never a live holder's.
    #[test]
    fn a_handed_off_supervisor_takes_only_its_own_lock() {
        let dir = std::env::temp_dir().join(format!("agora-handoff-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let lock = dir.join("node.lock");
        let me = LockInfo::of(std::process::id()).unwrap();
        let from = (me.pid, me.start);
        // Missing (freed by `agora down` meanwhile): refused, and still missing.
        assert!(!take_lock(&lock, Some((1, 1))).unwrap());
        assert!(!lock.exists());
        // Held by another live process: refused at once, with a handoff naming someone else or without one.
        let mut other = child(20_000, 0).spawn().unwrap();
        let held = LockInfo::of(other.id()).unwrap();
        std::fs::write(&lock, held.text()).unwrap();
        let started = Instant::now();
        assert!(!take_lock(&lock, Some((1, 1))).unwrap());
        assert!(!take_lock(&lock, None).unwrap());
        assert!(started.elapsed() < Duration::from_secs(5), "at once");
        // Held by the front door handing over, which then ends without writing this supervisor's id: refused once it is gone.
        let from_other = (held.pid, held.start);
        let _ = other.kill();
        let _ = other.wait();
        assert!(!take_lock(&lock, Some(from_other)).unwrap());
        // Without a handoff, a missing lock is taken.
        std::fs::remove_file(&lock).unwrap();
        assert!(take_lock(&lock, None).unwrap());
        assert_eq!(
            frontdoor::read_lock(&lock).map(|l| (l.pid, l.start)),
            Some(from)
        );
        // A lock naming this process is its own, with or without a handoff.
        assert!(take_lock(&lock, Some((1, 1))).unwrap());
        let _ = std::fs::remove_dir_all(dir);
    }

    /// F518964: a front door whose write of the lock takes long (a busy disk) is waited for as long as it lives.
    #[test]
    fn a_slow_handoff_is_waited_for_while_the_front_door_lives() {
        let dir = std::env::temp_dir().join(format!("agora-slow-handoff-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let lock = dir.join("hub.lock");
        let me = LockInfo::of(std::process::id()).unwrap();
        let mut door = child(20_000, 0).spawn().unwrap();
        let held = LockInfo::of(door.id()).unwrap();
        std::fs::write(&lock, held.text()).unwrap();
        let writer = {
            let (lock, text) = (lock.clone(), me.text());
            std::thread::spawn(move || {
                std::thread::sleep(Duration::from_millis(5_500));
                agora_platform::write_private_quick(&lock, text.as_bytes()).unwrap();
            })
        };
        let taken = take_lock(&lock, Some((held.pid, held.start))).unwrap();
        let _ = door.kill();
        let _ = door.wait();
        writer.join().unwrap();
        assert!(taken, "it gave up on a front door that was still writing");
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn the_record_keeps_the_last_lines_and_reads_back() {
        let dir = std::env::temp_dir().join(format!("agora-record-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("node.restarts");
        for i in 0..25 {
            let e = Event::Restarting {
                end: End { code: i, signal: 0 },
                up_ms: 1000,
                wait_ms: 30_000,
                count: 1,
            };
            append_record(&path, &Record::of(&e, 1_000 + i as u64).unwrap());
        }
        let lines: Vec<Record> = std::fs::read_to_string(&path)
            .unwrap()
            .lines()
            .filter_map(Record::parse)
            .collect();
        assert_eq!(lines.len(), RECORD_LINES);
        assert_eq!(lines[0].end.code, 5);
        assert_eq!(lines.last().unwrap().kind, "restart");
        assert_eq!(Record::of(&Event::AlreadyRunning, 0), None);
        let _ = std::fs::remove_dir_all(dir);
    }
}
