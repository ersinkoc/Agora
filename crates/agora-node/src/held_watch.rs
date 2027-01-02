//! ADR-0173 (t-5974 step 2a): the node looks for work a shared folder holds too long.
//!
//! A *shared folder* is a selected folder (ADR-0052, never a worktree the node made) in which two or more agents run now, or ran at
//! some time in the last 2 hours ([`agora_core::held::SharedFolders`]). Every [`LOOK_EVERY_MS`] the node looks at each one through its
//! bounded git runner ([`crate::git::held_look_until`]) and asks for the live leases of its projects the way an agent's own
//! `workspace_status` is routed ([`crate::mesh_server::MeshServer::held_leases`]); the clocks are [`agora_core::held::FolderClocks`].
//! A look that cannot be told (git out of time, the hub not asked, a lease view the hub may have cut) changes no clock.
//!
//! - **The event** `WorkspaceHeldChanged` is recorded only while the connected hub agreed on `workspace.held_notice.v1`; a newly
//!   agreeing hub hears each folder's state again, and a folder no longer looked at says once that it holds nothing.
//! - **The notice** for a project that lives on this machine only goes into this node's broker as the hub's would for a shared one
//!   (origin `hub`, from `workspace`, a JSON body), to the project's running leader, else to every agent running in that folder
//!   ([`agora_core::held::NoticeTracker`]). A shared project's notice is the hub's (step 2b).
//!
//! Policy: `workspace.held_notice = off` keeps the whole look off and the capability unoffered; `workspace.held_after` sets the
//! threshold.

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use agora_core::held::{FolderClocks, Held, LeaseCover, NoticeTracker, SharedFolders};
use agora_core::AgentId;
use agora_protocol::v1;

use crate::git::HeldLook;

/// How often the watch notes which folders are shared and whether a look or an event is due.
pub const TICK: Duration = Duration::from_secs(15);

/// t-5974 step 4: how far the end-to-end check moved the watch's clock forward. Built only into this crate's own tests and the
/// `test-clock` feature (turned on by its integration tests alone), so a program never has it.
#[cfg(any(test, feature = "test-clock"))]
static SKEW_MS: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

/// The watch's clock: the node's own (ms since the epoch), moved forward only by [`advance_clock_for_tests`] where that exists.
pub fn now_ms() -> u64 {
    #[cfg(any(test, feature = "test-clock"))]
    {
        crate::grants::now_ms().saturating_add(SKEW_MS.load(std::sync::atomic::Ordering::Acquire))
    }
    #[cfg(not(any(test, feature = "test-clock")))]
    {
        crate::grants::now_ms()
    }
}

/// Moves the watch's clock `ms` forward, for the end-to-end check of held work aged past its threshold (t-5974 step 4).
#[doc(hidden)]
#[cfg(feature = "test-clock")]
pub fn advance_clock_for_tests(ms: u64) {
    SKEW_MS.fetch_add(ms, std::sync::atomic::Ordering::AcqRel);
}

/// The end-to-end check's tick in ms (0: [`TICK`]), so it waits seconds, not minutes.
#[cfg(any(test, feature = "test-clock"))]
static TICK_MS: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

/// How long the watch waits between ticks: [`TICK`], or the end-to-end check's own where that exists.
pub fn tick() -> Duration {
    #[cfg(any(test, feature = "test-clock"))]
    {
        match TICK_MS.load(std::sync::atomic::Ordering::Acquire) {
            0 => TICK,
            ms => Duration::from_millis(ms),
        }
    }
    #[cfg(not(any(test, feature = "test-clock")))]
    {
        TICK
    }
}

/// Sets the watch's tick for the end-to-end check (t-5974 step 4).
#[doc(hidden)]
#[cfg(feature = "test-clock")]
pub fn set_tick_for_tests(tick: Duration) {
    TICK_MS.store(
        u64::try_from(tick.as_millis()).unwrap_or(u64::MAX).max(1),
        std::sync::atomic::Ordering::Release,
    );
}
/// ADR-0173 decision 3: each shared folder is looked at this often.
pub const LOOK_EVERY_MS: u64 = 5 * 60 * 1000;
/// The sender a notice names (origin `hub`), as the hub's own notice for a shared project does.
pub const NOTICE_FROM: &str = "workspace";

/// One running agent of this node, as the watch needs it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Running {
    pub id: AgentId,
    pub folder: PathBuf,
    pub project: String,
    /// It runs in a selected folder (ADR-0052), not a worktree the node made.
    pub directory: bool,
}

/// What a tick asks to be done.
#[derive(Debug, Clone, PartialEq)]
pub enum Out {
    Event(v1::WorkspaceHeldChanged),
    Notice { to: AgentId, body: String },
}

/// What the watch reads from the node: git, the leases, the leader.
pub trait World {
    /// A drive still waiting for its turn has not used its five-minute Git look.
    fn ready(&self, _folder: &Path) -> bool {
        true
    }

    /// One look at `folder` ([`crate::git::held_look_until`]); `None` when it could not be made in time or failed.
    fn look(&mut self, folder: &Path, prefix: Option<&str>) -> Option<(HeldLook, String)>;
    /// The live lease paths of `project` asked as `asker` that may cover `changed` (every live lease for a project of this machine),
    /// and whether the project is shared; `None` when that cannot be told.
    fn leases(
        &mut self,
        asker: &AgentId,
        project: &str,
        changed: &[String],
        now_ms: u64,
    ) -> Option<(Vec<String>, bool)>;
    /// `project`'s bound leader when it is one of `running` (an agent of this node running now).
    fn leader(&mut self, project: &str, running: &[Running]) -> Option<AgentId>;
}

#[derive(Debug, Default)]
struct Folder {
    clocks: FolderClocks,
    /// `rev-parse --show-prefix`, kept from the first look.
    prefix: Option<String>,
    last_look: Option<u64>,
    /// The projects of the agents that ran in it (kept while it is shared with none running).
    projects: BTreeSet<String>,
    /// What the last look that could be told said: every project lives on this machine only.
    local: Option<bool>,
}

/// The watch's memory: in memory only, so a node restart starts every clock again (ADR-0173 decision 3).
#[derive(Debug)]
pub struct HeldWatch {
    threshold_ms: u64,
    shared: SharedFolders,
    folders: BTreeMap<String, Folder>,
    tracker: NoticeTracker,
    agreement: u64,
}

impl HeldWatch {
    /// Keep the agents of a silent drive in the watch so their clocks survive. Only a fresh
    /// answer lets Git read the folder this round. Check each project sharing it separately.
    pub(crate) fn held_folders(
        &self,
        places: &crate::folder_place::Places,
        running: &mut Vec<Running>,
        turns: &mut crate::folder_place::SlowTurns,
        stop: &AtomicBool,
    ) -> std::collections::HashSet<PathBuf> {
        let mut groups = BTreeMap::<&Path, Vec<usize>>::new();
        for (i, agent) in running.iter().enumerate() {
            groups.entry(&agent.folder).or_default().push(i);
        }
        // The folder stays shared for two hours after its last pair left. An agent
        // elsewhere in the project can still ask for its leases and see a commit.
        for folder in self.folders.keys() {
            groups.entry(Path::new(folder)).or_default();
        }
        let mut paths: Vec<_> = groups.into_iter().collect();
        turns.round(&mut paths, |path| places.slow(path));
        let mut ready = std::collections::HashSet::new();
        let mut keep = vec![true; running.len()];
        for (path, agents) in paths {
            if stop.load(Ordering::Acquire) {
                break;
            }
            let slow = places.slow(path);
            let Some(wait) = turns.wait(slow) else {
                continue;
            };
            let began = Instant::now();
            let projects = agents.iter().map(|&i| running[i].project.as_str());
            let answer = places.held_projects(path, projects, wait);
            if slow.is_some() {
                turns.had(path, began.elapsed());
            }
            if let Some(ours) = answer {
                if agents.is_empty() || ours.iter().any(|&yes| yes) {
                    ready.insert(path.to_owned());
                }
                for (i, yes) in agents.into_iter().zip(ours) {
                    keep[i] = yes;
                }
            }
        }
        let mut keep = keep.into_iter();
        running.retain(|_| keep.next() == Some(true));
        ready
    }

    pub fn new(threshold_ms: u64) -> Self {
        Self {
            threshold_ms,
            shared: SharedFolders::new(),
            folders: BTreeMap::new(),
            tracker: NoticeTracker::new(),
            agreement: 0,
        }
    }

    /// One tick at `now_ms` (the node's clock): `running` are this node's running agents, `agreement` the hub's word on
    /// `workspace.held_notice.v1` (0: no agreeing hub now; another number: a new agreeing Welcome).
    pub fn tick(
        &mut self,
        now_ms: u64,
        running: &[Running],
        agreement: u64,
        world: &mut impl World,
    ) -> Vec<Out> {
        let mut out = Vec::new();
        let mut here: BTreeMap<String, Vec<&Running>> = BTreeMap::new();
        for r in running.iter().filter(|r| r.directory) {
            here.entry(r.folder.to_string_lossy().into_owned())
                .or_default()
                .push(r);
        }
        let mut shared = BTreeSet::new();
        for (folder, agents) in &here {
            if self.shared.note(now_ms, folder, agents.len()) {
                shared.insert(folder.clone());
            }
        }
        for folder in self.folders.keys() {
            if !here.contains_key(folder) && self.shared.note(now_ms, folder, 0) {
                shared.insert(folder.clone());
            }
        }
        self.shared.forget_old(now_ms);
        let agents_in = |folder: &str| -> Vec<String> {
            let mut ids: Vec<String> = here
                .get(folder)
                .into_iter()
                .flatten()
                .map(|r| r.id.as_str().to_string())
                .collect();
            ids.sort();
            ids
        };
        // A folder no longer shared: it says once that it holds nothing, when its last event said it held something.
        let gone: Vec<String> = self
            .folders
            .keys()
            .filter(|f| !shared.contains(*f))
            .cloned()
            .collect();
        for folder in gone {
            if let Some(mut f) = self.folders.remove(&folder) {
                if let (Some(held), true) = (f.clocks.end(), agreement != 0) {
                    out.push(Out::Event(self.event(&folder, &held, agents_in(&folder))));
                }
            }
        }
        self.tracker.keep_only(&shared);
        if agreement != self.agreement {
            self.agreement = agreement;
            for f in self.folders.values_mut() {
                f.clocks.forget_reported();
            }
        }
        for folder in &shared {
            let f = self.folders.entry(folder.clone()).or_default();
            if let Some(agents) = here.get(folder) {
                f.projects.extend(
                    agents
                        .iter()
                        .map(|r| r.project.clone())
                        .filter(|p| !p.is_empty()),
                );
            }
            if f.last_look
                .is_none_or(|at| now_ms.saturating_sub(at) >= LOOK_EVERY_MS)
                && world.ready(Path::new(folder))
            {
                f.last_look = Some(now_ms);
                look(f, Path::new(folder), now_ms, running, world);
            }
            if agreement != 0 {
                if let Some(held) = f.clocks.due(now_ms, self.threshold_ms) {
                    let e = Self::event_with(self.threshold_ms, folder, &held, agents_in(folder));
                    out.push(Out::Event(e));
                }
            }
            if f.local != Some(true) {
                continue;
            }
            let held = f.clocks.held(now_ms, self.threshold_ms);
            let leaders = f
                .projects
                .iter()
                .filter_map(|p| world.leader(p, running))
                .map(|id| id.as_str().to_owned())
                .collect();
            let to =
                self.tracker
                    .recipients(now_ms, folder, &held, self.threshold_ms, leaders, || {
                        agents_in(folder).into_iter().collect()
                    });
            if to.is_empty() {
                continue;
            }
            let body = notice_body(folder, &held, self.threshold_ms, &agents_in(folder));
            out.extend(to.into_iter().map(|to| Out::Notice {
                to: AgentId::new(to),
                body: body.clone(),
            }));
        }
        out
    }

    fn event(&self, folder: &str, held: &Held, agent_ids: Vec<String>) -> v1::WorkspaceHeldChanged {
        Self::event_with(self.threshold_ms, folder, held, agent_ids)
    }

    fn event_with(
        threshold_ms: u64,
        folder: &str,
        held: &Held,
        agent_ids: Vec<String>,
    ) -> v1::WorkspaceHeldChanged {
        v1::WorkspaceHeldChanged {
            // The id `watch_git` gives the folder's `WorkspaceStatusChanged`, so the window puts both on one row.
            workspace_id: format!("directory:{folder}"),
            held_paths: held.held_paths,
            first_paths: held.first_paths.clone(),
            oldest_held_ms: held.oldest_held_ms,
            ahead_commits: held.ahead_commits,
            ahead_since_ms: held.ahead_since_ms,
            threshold_ms,
            agent_ids,
        }
    }
}

/// One look at a shared folder: git first, then the leases of each of its projects that may cover the changed paths (asked as an agent of this node in that project). A part
/// that cannot be told leaves the clocks as they were.
fn look(f: &mut Folder, folder: &Path, now_ms: u64, running: &[Running], world: &mut impl World) {
    if f.projects.is_empty() {
        return;
    }
    // The changed paths first: a shared project's leases are asked for those paths (t-6692), so any number of leases can be told.
    let Some((seen, prefix)) = world.look(folder, f.prefix.as_deref()) else {
        return;
    };
    f.prefix = Some(prefix);
    let mut leases = Vec::new();
    let mut local = true;
    for project in &f.projects {
        // Asked as an agent of that project, one running in the folder first.
        let Some(asker) = running
            .iter()
            .filter(|r| r.project == *project)
            .min_by_key(|r| r.folder.as_path() != folder)
        else {
            return;
        };
        let Some((paths, shared)) = world.leases(&asker.id, project, &seen.paths, now_ms) else {
            return;
        };
        leases.extend(paths);
        local &= !shared;
    }
    let cover = LeaseCover::new(leases.iter().map(String::as_str));
    f.clocks.look(
        now_ms,
        seen.paths.iter().map(String::as_str),
        |p| cover.covers(p),
        seen.ahead,
    );
    f.local = Some(local);
}

/// The notice's body: data only (ADR-0173 decision 7), the words of it are the reader's.
pub fn notice_body(folder: &str, held: &Held, threshold_ms: u64, agents: &[String]) -> String {
    serde_json::json!({
        "workspace": "held",
        "folder": folder,
        "held_paths": held.held_paths,
        "first_paths": held.first_paths,
        "oldest_held_ms": held.oldest_held_ms,
        "ahead_commits": held.ahead_commits,
        "ahead_since_ms": held.ahead_since_ms,
        "threshold_ms": threshold_ms,
        "agents_working_here": agents,
    })
    .to_string()
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    const MIN: u64 = 60 * 1000;
    const H: u64 = 60 * MIN;
    const T: u64 = 2 * H;

    #[derive(Default)]
    struct Fake {
        deferred: bool,
        paths: Vec<String>,
        ahead: u32,
        leases: Vec<String>,
        shared: bool,
        /// The hub cannot be asked.
        unknown: bool,
        leader: Option<String>,
        looks: u32,
        asked_as: Vec<String>,
    }

    impl World for Fake {
        fn ready(&self, _: &Path) -> bool {
            !self.deferred
        }
        fn look(&mut self, _: &Path, prefix: Option<&str>) -> Option<(HeldLook, String)> {
            self.looks += 1;
            Some((
                HeldLook {
                    paths: self.paths.clone(),
                    ahead: self.ahead,
                },
                prefix.unwrap_or("").to_string(),
            ))
        }

        fn leases(
            &mut self,
            asker: &AgentId,
            _: &str,
            _: &[String],
            _: u64,
        ) -> Option<(Vec<String>, bool)> {
            self.asked_as.push(asker.as_str().to_string());
            (!self.unknown).then(|| (self.leases.clone(), self.shared))
        }

        fn leader(&mut self, _: &str, running: &[Running]) -> Option<AgentId> {
            let l = self.leader.as_deref()?;
            running
                .iter()
                .find(|r| r.id.as_str() == l)
                .map(|r| r.id.clone())
        }
    }

    fn agent(id: &str, folder: &str) -> Running {
        Running {
            id: AgentId::new(id),
            folder: PathBuf::from(folder),
            project: "p".into(),
            directory: true,
        }
    }

    fn events(out: &[Out]) -> Vec<&v1::WorkspaceHeldChanged> {
        out.iter()
            .filter_map(|o| match o {
                Out::Event(e) => Some(e),
                Out::Notice { .. } => None,
            })
            .collect()
    }

    fn notices(out: &[Out]) -> Vec<&str> {
        out.iter()
            .filter_map(|o| match o {
                Out::Notice { to, .. } => Some(to.as_str()),
                Out::Event(_) => None,
            })
            .collect()
    }

    #[test]
    fn a_folder_one_agent_has_to_itself_is_never_looked_at() {
        let mut w = HeldWatch::new(T);
        let mut fake = Fake {
            paths: vec!["a.rs".into()],
            ..Fake::default()
        };
        let one = [agent("a1", "/w"), agent("a2", "/v")];
        for i in 0..40 {
            assert!(w.tick(i * 10 * MIN, &one, 1, &mut fake).is_empty());
        }
        assert_eq!(fake.looks, 0);
    }

    #[test]
    fn a_commit_after_both_agents_left_clears_the_held_count() {
        let places = crate::folder_place::Places::asking(
            "n",
            None,
            |_, _, _| crate::folder_place::Place::Another,
            |_| Ok("same".into()),
        );
        let mut turns = crate::folder_place::SlowTurns::default();
        let mut w = HeldWatch::new(T);
        let mut fake = Fake {
            paths: vec!["a".into()],
            leader: Some("lead".into()),
            ..Fake::default()
        };
        let mut agents = vec![
            agent("a1", "/w"),
            agent("a2", "/w"),
            agent("lead", "/elsewhere"),
        ];
        let folder = Path::new("/w");
        assert!(w
            .held_folders(&places, &mut agents, &mut turns, &AtomicBool::new(false))
            .contains(folder));
        w.tick(0, &agents, 1, &mut fake);
        assert_eq!(events(&w.tick(T, &agents, 1, &mut fake))[0].held_paths, 1);

        agents.drain(..2);
        fake.paths.clear();
        fake.deferred = !w
            .held_folders(&places, &mut agents, &mut turns, &AtomicBool::new(false))
            .contains(folder);
        let out = w.tick(T + LOOK_EVERY_MS, &agents, 1, &mut fake);
        assert_eq!(fake.asked_as.last().map(String::as_str), Some("lead"));
        assert_eq!(events(&out).first().map(|e| e.held_paths), Some(0));
        assert!(notices(&out).is_empty());
    }

    #[test]
    fn a_deferred_drive_is_due_as_soon_as_it_answers() {
        let mut w = HeldWatch::new(T);
        let mut fake = Fake {
            deferred: true,
            ..Fake::default()
        };
        let two = [agent("a1", "/w"), agent("a2", "/w")];
        w.tick(0, &two, 1, &mut fake);
        assert_eq!(fake.looks, 0);
        fake.deferred = false;
        w.tick(MIN, &two, 1, &mut fake);
        w.tick(2 * MIN, &two, 1, &mut fake);
        assert_eq!(fake.looks, 1);
    }

    #[test]
    fn a_shared_folder_is_looked_at_every_five_minutes_and_its_held_work_recorded_while_the_hub_agreed(
    ) {
        let mut w = HeldWatch::new(T);
        let mut fake = Fake {
            paths: vec!["src/a.rs".into(), "src/b.rs".into()],
            leases: vec!["src/b.rs".into()],
            ..Fake::default()
        };
        let two = [agent("a1", "/w"), agent("a2", "/w")];
        assert!(w.tick(0, &two, 1, &mut fake).is_empty());
        assert_eq!(fake.looks, 1);
        assert!(w.tick(MIN, &two, 1, &mut fake).is_empty());
        assert_eq!(fake.looks, 1, "not before five minutes");
        let mut out = Vec::new();
        let mut now = 0;
        while out.is_empty() {
            now += TICK.as_millis() as u64;
            out = w.tick(now, &two, 1, &mut fake);
        }
        assert_eq!(now, T, "held once its clock passed the threshold");
        let e = events(&out)[0];
        assert_eq!(e.workspace_id, "directory:/w");
        assert_eq!(
            (e.held_paths, e.first_paths.clone()),
            (1, vec!["src/a.rs".to_string()])
        );
        assert_eq!((e.oldest_held_ms, e.threshold_ms), (0, T));
        assert_eq!(e.agent_ids, ["a1", "a2"]);
        // A local project: the folder's agents are told (no leader runs).
        assert_eq!(notices(&out), ["a1", "a2"]);
    }

    #[test]
    fn nothing_is_recorded_without_an_agreeing_hub_and_a_new_one_hears_the_state_at_once() {
        let mut w = HeldWatch::new(T);
        let mut fake = Fake {
            paths: vec!["a".into()],
            shared: true,
            ..Fake::default()
        };
        let two = [agent("a1", "/w"), agent("a2", "/w")];
        w.tick(0, &two, 0, &mut fake);
        let out = w.tick(T, &two, 0, &mut fake);
        assert!(out.is_empty(), "{out:?}");
        // A shared project: the hub tells, so the node posts nothing; it records once a hub agrees.
        let out = w.tick(T + MIN, &two, 7, &mut fake);
        assert_eq!((events(&out).len(), notices(&out).len()), (1, 0));
        assert!(w.tick(T + 2 * MIN, &two, 7, &mut fake).is_empty());
        // Another agreeing Welcome: said again at once.
        assert_eq!(events(&w.tick(T + 3 * MIN, &two, 8, &mut fake)).len(), 1);
    }

    #[test]
    fn a_look_that_cannot_be_told_changes_no_clock() {
        let mut w = HeldWatch::new(T);
        let mut fake = Fake {
            paths: vec!["a".into()],
            ..Fake::default()
        };
        let two = [agent("a1", "/w"), agent("a2", "/w")];
        w.tick(0, &two, 1, &mut fake);
        // The hub cannot be asked for a while, the work meanwhile committed: the clock is not started over by an unknown look.
        fake.unknown = true;
        fake.paths.clear();
        w.tick(LOOK_EVERY_MS, &two, 1, &mut fake);
        // t-6692: git is read first (a shared project's leases are asked for the changed paths), so it is asked; its answer alone
        // changes nothing while the leases are unknown.
        assert_eq!(fake.looks, 2);
        let out = w.tick(T, &two, 1, &mut fake);
        assert_eq!(events(&out)[0].held_paths, 1);
    }

    #[test]
    fn a_local_folder_notifies_a_replacement_leader_during_the_quiet_interval() {
        let mut w = HeldWatch::new(T);
        let mut fake = Fake {
            paths: vec!["a".into()],
            leader: Some("lead".into()),
            ..Fake::default()
        };
        let mut lead = agent("lead", "/elsewhere");
        lead.directory = false;
        let all = [agent("a1", "/w"), agent("a2", "/w"), lead];
        w.tick(0, &all, 0, &mut fake);
        assert_eq!(notices(&w.tick(T, &all, 0, &mut fake)), ["lead"]);
        assert!(notices(&w.tick(T + 10 * MIN, &all, 0, &mut fake)).is_empty());
        assert!(notices(&w.tick(2 * T, &all, 0, &mut fake)).is_empty());
        fake.leader = Some("a2".into());
        assert_eq!(notices(&w.tick(2 * T + MIN, &all, 0, &mut fake)), ["a2"]);
        assert!(notices(&w.tick(4 * T, &all, 0, &mut fake)).is_empty());
        assert_eq!(notices(&w.tick(5 * T, &all, 0, &mut fake)), ["a2"]);
    }

    #[test]
    fn a_folder_no_longer_shared_says_once_it_holds_nothing() {
        let mut w = HeldWatch::new(T);
        let mut fake = Fake {
            paths: vec!["a".into()],
            ..Fake::default()
        };
        let two = [agent("a1", "/w"), agent("a2", "/w")];
        w.tick(0, &two, 1, &mut fake);
        assert_eq!(events(&w.tick(T, &two, 1, &mut fake)).len(), 1);
        // Both agents leave; the folder stays shared for two hours and is still looked at (its project's agent asks).
        let other = [agent("a3", "/v")];
        w.tick(T + LOOK_EVERY_MS, &other, 1, &mut fake);
        assert_eq!(fake.looks, 3);
        assert_eq!(fake.asked_as.last().map(String::as_str), Some("a3"));
        let out = w.tick(
            T + agora_core::held::SHARED_FOR_MS + MIN,
            &other,
            1,
            &mut fake,
        );
        let e = events(&out);
        assert_eq!(e.len(), 1);
        assert_eq!((e[0].held_paths, e[0].ahead_commits), (0, 0));
        assert!(w
            .tick(
                T + agora_core::held::SHARED_FOR_MS + 2 * MIN,
                &other,
                1,
                &mut fake
            )
            .is_empty());
    }

    #[test]
    fn the_notice_body_is_data_only() {
        let held = Held {
            held_paths: 1,
            first_paths: vec!["a\u{1b}".into()],
            ..Held::default()
        };
        let v: serde_json::Value =
            serde_json::from_str(&notice_body("/w", &held, T, &["a1".into()])).unwrap();
        assert_eq!(v["workspace"], "held");
        assert_eq!(v["first_paths"][0], "a\u{1b}");
        assert_eq!(v["agents_working_here"][0], "a1");
    }

    #[test]
    fn the_policy_words_turn_the_look_off_and_set_the_threshold_and_a_typo_never_widens() {
        use crate::daemon::{policy_of, Policy};
        let d = Policy::default();
        assert!(d.held_notice && d.held_after_ms == T && d.problems.is_empty());
        let p = policy_of("workspace.held_notice = off\nworkspace.held_after = \"90m\"\n");
        assert!(!p.held_notice && p.problems.is_empty());
        assert_eq!(p.held_after_ms, 90 * MIN);
        let p = policy_of("workspace.held_notice = maybe\nworkspace.held_after = 10m\n");
        assert!(!p.held_notice);
        assert_eq!((p.held_after_ms, p.problems.len()), (T, 2));
    }
}
