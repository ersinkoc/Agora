//! ADR-0160 Amendments C and D (t-11636 slice 4b B+C): a confined terminal agent's start that the holder keeps on Windows. The node
//! makes the agent's confinement and its token; the holder starts the agent suspended under that token and keeps it once the node
//! checked it and granted its hook settings. It outlives the node, as a held agent does.
//!
//! On since t-11636 step D (a real node restart on WHITE, 2026-12-21), and only where the holder keeps a start: Windows with its
//! confinement switched on (`AGORA_WINDOWS_CONFINEMENT=1`, [`agora_platform::holder_keeps_start`]). Everywhere else nothing changes.

use super::lifecycle::HeldConfined;
use super::*;
use crate::kept::{KeptAgent, KeptEnd, KeptJobName};

/// On since step D (a real run) checked the kept start and its take-up through a real node restart; slice 5b's take-up arm
/// (`daemon::workers::take_up_held`) reads it too. A system whose holder keeps no start asks for none whatever it says
/// (`kept_start_wanted`'s `system`). Pinned by `the_kept_start_is_on_only_where_the_holder_keeps_a_start`.
pub(super) const KEPT_START: bool = true;

/// [`KEPT_START`], for the take-up (`daemon::workers`): a node whose switch is off takes a kept agent up as before (unconfined, a fresh
/// identity) and reads no token.
pub(crate) fn kept_start_on() -> bool {
    KEPT_START
}

/// The node's share of the holder's 30 s for a kept start, from its `SpawnedKept` to the node's `Keep` (the holder's clock starts when
/// it writes `SpawnedKept`, so the node's 20 s, counted from reading it, end first). `Instant` may not count a machine's sleep; a resume
/// can then only fail the start closed: the holder's own clock ended it, and `Keep` is refused.
const KEPT_DEADLINE: Duration = Duration::from_secs(20);

/// How long a start the node ended is waited for to be confirmed gone before the node's own start may run instead (agent-249's M2).
const GONE_WAIT: Duration = Duration::from_secs(5);

/// Why a confined start was not asked of the holder as a kept start: logged once per reason ([`log_not_kept_once`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum NotKept {
    /// The agent is not confined: nothing to keep (never logged).
    Unconfined,
    /// [`KEPT_START`] is false.
    Off,
    /// This system's holder keeps no confined start, or its confinement is off ([`agora_platform::holder_keeps_start`]).
    System,
    /// The holder speaks a link older than version 8.
    LinkTooOld,
    /// An id the link cannot carry.
    IdTooLong,
    /// The selected folder moved: the node's own start reports it.
    FolderMoved,
    /// A login on a descriptor (ADR-0162 (b)): not carried by a kept start yet.
    Login,
    /// The environment holds a variable that is not text: the link cannot carry it.
    EnvNotText,
    /// [`crate::kept::KEPT_ENDS_MAX`] kept agents' grants wait already (agent-249's M2): never one more.
    Full,
}

/// What [`kept_start_wanted`] reads, each read at the moment of the start (agent-249's S3: `cfg.sandbox` is the one the start uses).
#[derive(Debug, Clone, Copy)]
pub(super) struct Wanted {
    pub kept_start: bool,
    pub system: bool,
    pub confined: bool,
    pub link_version: u16,
    pub id_fits: bool,
    pub folder_in_place: bool,
    pub login: bool,
    pub room: bool,
}

/// Whether a confined start is asked of the holder as a kept start (decided before any frame is sent, so `NotTried` is safe here).
pub(super) fn kept_start_wanted(w: Wanted) -> Result<(), NotKept> {
    if !w.confined {
        return Err(NotKept::Unconfined);
    }
    if !w.kept_start {
        return Err(NotKept::Off);
    }
    if !w.system {
        return Err(NotKept::System);
    }
    if !w.id_fits {
        return Err(NotKept::IdTooLong);
    }
    if w.link_version < crate::holder_link::LINK_VERSION_KEPT {
        return Err(NotKept::LinkTooOld);
    }
    if !w.folder_in_place {
        return Err(NotKept::FolderMoved);
    }
    if w.login {
        return Err(NotKept::Login);
    }
    if !w.room {
        return Err(NotKept::Full);
    }
    Ok(())
}

/// Whether a reason is worth a warning: not when nothing would be kept on this node anyway (an agent not confined, the switch off, or
/// a system whose holder keeps no start): the start then goes on as before, through `launch_held_confined` on Linux and macOS.
fn worth_logging(why: NotKept) -> bool {
    !matches!(why, NotKept::Unconfined | NotKept::Off | NotKept::System)
}

/// One warning per reason for the node's run, naming the agent it first happened to (operational log, not UI text).
fn log_not_kept_once(why: NotKept, agent: &str) {
    use std::sync::atomic::{AtomicU32, Ordering};
    static LOGGED: AtomicU32 = AtomicU32::new(0);
    if !worth_logging(why) {
        return;
    }
    let bit = 1u32 << (why as u32);
    if LOGGED.fetch_or(bit, Ordering::Relaxed) & bit == 0 {
        crate::log_line!(
            "holder.kept_start: warn: {agent} starts on the node, not kept by the holder ({why:?})"
        );
    }
}

/// One line per kind for the node's run when a kept agent's grants are left to the sweep at the holder's end (never the job's name).
pub(super) fn log_kept_left_once(kind: std::io::ErrorKind) {
    static LOGGED: Mutex<Vec<std::io::ErrorKind>> = Mutex::new(Vec::new());
    let mut logged = LOGGED.lock().unwrap_or_else(|e| e.into_inner());
    if !logged.contains(&kind) {
        logged.push(kind);
        crate::log_line!(
            "holder.kept_end: a kept agent's grants are left to the holder's end ({kind:?})"
        );
    }
}

/// The steps of a kept start, so the sequence and its failure paths (agent-249's M1 and M2, the advisor's R3) are tested with a fake: the
/// real ones are [`SessionSteps`].
pub(super) trait KeptSteps {
    /// The agent's confinement (`KeptConfinement`): dropping one not kept takes everything back.
    type Conf;
    /// What the holder answered: the suspended agent's copies and its terminal.
    type Spawn;
    /// The hook settings grant (`KeptGrant`): dropping it changes nothing.
    type Grant;
    /// 1. The grants, the ledger and the window station entry; the token from the pinned holder's.
    fn confine(&mut self) -> std::io::Result<Self::Conf>;
    /// 2. The request, with the confinement's Git file variables: false when it cannot travel (a variable that is not text).
    fn request(&mut self, conf: &Self::Conf) -> bool;
    /// 3. `StartKept`.
    fn start(&mut self, conf: &Self::Conf) -> Result<Self::Spawn, LinkError>;
    /// 4. Decision 2's check on the node's copies, and the kept job's name: `None` when either fails.
    fn check(&mut self, conf: &Self::Conf, spawn: &Self::Spawn) -> Option<KeptJobName>;
    /// 5. The hook settings grant while the agent is suspended: `None` when it has no hook settings.
    fn grant(
        &mut self,
        conf: &Self::Conf,
        spawn: &Self::Spawn,
        job: &KeptJobName,
    ) -> Option<std::io::Result<Self::Grant>>;
    /// 6. Closes the node's copies of the process and the job (agent-249's S1 N4); the terminal stays.
    fn close_copies(&mut self, spawn: &mut Self::Spawn);
    /// 7. The ledger names the holder.
    fn set_owner(&mut self, conf: &Self::Conf) -> std::io::Result<()>;
    /// A start not kept after step 7: the ledger names this node again, as far as it can (agent-249's M2 of the B+C diff read): the
    /// grants are then this node's to take back, and the next node's recovery takes them back if it dies first. A failure leaves the
    /// holder named: its end takes them back.
    fn clear_owner(&mut self, conf: &Self::Conf);
    /// 9. `Keep`.
    fn keep(&mut self) -> Result<(), LinkError>;
    /// After `Keep` (or its lost answer): dropping `conf` takes nothing back from now on.
    fn kept(&mut self, conf: &mut Self::Conf);
    /// M2: ends what the holder may have started and tells whether it is confirmed gone.
    fn gone(&mut self) -> bool;
    /// Parks a confinement and grant until their job is over ([`crate::kept::KeptEnds`]).
    fn park(&mut self, conf: Self::Conf, grant: Option<Self::Grant>, job: KeptJobName);
    /// After a lost answer to `Keep`: a fresh session, which ends an agent this node does not track.
    fn reopen(&mut self);
    fn now(&self) -> Instant;
}

/// What [`kept_sequence`] ended with.
pub(super) enum KeptOutcome<S: KeptSteps> {
    /// Nothing runs: the caller starts it as before.
    NotTried,
    /// The start failed; nothing of it is started again (a hook grant's refusal is passed on only once it is confirmed gone).
    Failed(std::io::Error),
    /// The holder keeps it.
    Kept {
        conf: S::Conf,
        grant: Option<S::Grant>,
        job: KeptJobName,
        spawn: S::Spawn,
    },
}

/// The kept start (ADR-0160 Amendments C and D, agent-249's read of the 4b B+C plan). `NotTried` only before a frame was sent or once
/// what the holder may have started is confirmed gone; every other failure is `Failed`.
pub(super) fn kept_sequence<S: KeptSteps>(s: &mut S) -> KeptOutcome<S> {
    let failed = |why: &str| KeptOutcome::Failed(std::io::Error::other(why.to_string()));
    let conf = match s.confine() {
        Ok(c) => c,
        Err(e) => return KeptOutcome::Failed(e),
    };
    if !s.request(&conf) {
        return KeptOutcome::NotTried;
    }
    let mut spawn = match s.start(&conf) {
        Ok(spawn) => spawn,
        // Nothing was sent, or the holder cannot: nothing started, and dropping `conf` takes everything back.
        Err(LinkError::NotSent(_)) | Err(LinkError::Refused(HolderRefusal::NotHere, _)) => {
            return KeptOutcome::NotTried;
        }
        // `AgentExists` included (agent-249's M1): the holder's `Stop` cannot tell a starting entry from a running agent of the id, so
        // nothing is ended and no second start is asked. `Failed`: its spawn failed, nothing runs. Every other refusal fails the start
        // too, as `launch_held_confined` does (agent-249's S3): the link's version was agreed at its hello, so a refusal here is about
        // this request, and the node's own start would not do better.
        Err(LinkError::Refused(code, _)) => {
            return failed(&format!("the holder refused the kept start: {code:?}"));
        }
        // The frame may have been served: what the holder started is ended first.
        Err(_) => {
            drop(conf);
            return gone_or_failed(s, None, "kept start: link");
        }
    };
    let deadline = s.now() + KEPT_DEADLINE;
    let Some(job) = s.check(&conf, &spawn) else {
        drop((spawn, conf));
        return gone_or_failed(
            s,
            None,
            "the agent the holder started is not confined as planned",
        );
    };
    let grant = match s.grant(&conf, &spawn, &job) {
        None => None,
        Some(Ok(grant)) => Some(grant),
        Some(Err(e)) => {
            drop((spawn, conf));
            // The advisor's R3: the refusal the caller's hook fallback starts again on is passed on only once this start is confirmed
            // gone; otherwise a plain failure, so a second process never runs beside it.
            return gone_or_failed(s, Some(e), "kept start: hook grant");
        }
    };
    s.close_copies(&mut spawn);
    // Not kept from here on (owner, deadline, a refused `Keep`): ended, and its grants parked, never dropped here (agent-249's M1 of
    // the diff read). Whether the end is confirmed does not change that: a start still running keeps its grants until its job is
    // proven over (`KeptEnd::settle`), and the holder ends a start nobody kept within its own 30 s. The start fails either way.
    if s.set_owner(&conf).is_err() || s.now() > deadline {
        drop(spawn);
        let _ = s.gone();
        s.clear_owner(&conf);
        s.park(conf, grant, job);
        return failed("kept start: owner or deadline");
    }
    match s.keep() {
        Ok(()) => {}
        Err(LinkError::Refused(..)) => {
            drop(spawn);
            let _ = s.gone();
            s.clear_owner(&conf);
            s.park(conf, grant, job);
            return failed("kept start: Keep refused");
        }
        // agent-249's M1: the answer was lost; the holder may keep it. Its grants stay the agent's (owner: the holder) and wait in the
        // list; a fresh session ends an agent this node does not track, so it is ended, not orphaned, and its job's end then takes the
        // grants back.
        Err(_) => {
            let mut conf = conf;
            s.kept(&mut conf);
            drop(spawn);
            s.park(conf, grant, job);
            s.reopen();
            return failed("kept start: the answer to Keep was lost");
        }
    }
    let mut conf = conf;
    s.kept(&mut conf);
    KeptOutcome::Kept {
        conf,
        grant,
        job,
        spawn,
    }
}

/// M2 before any grant of hook settings: `NotTried` (or `refused`, a hook grant's refusal) only once what the holder started is
/// confirmed gone; otherwise the start fails.
fn gone_or_failed<S: KeptSteps>(
    s: &mut S,
    refused: Option<std::io::Error>,
    why: &str,
) -> KeptOutcome<S> {
    if !s.gone() {
        return KeptOutcome::Failed(std::io::Error::other(why.to_string()));
    }
    match refused {
        Some(e) => KeptOutcome::Failed(e),
        None => KeptOutcome::NotTried,
    }
}

/// What the holder answered, with the node's copies until step 6 closes them.
pub(super) struct SessionSpawn {
    pid: u32,
    copies: Option<agora_platform::KeptCopies>,
    job_name: String,
    terminal: agora_platform::TerminalHandle,
}

/// The real [`KeptSteps`]: the holder session and the platform's kept confinement.
struct SessionSteps<'a> {
    hub: &'a Arc<HolderHub>,
    session: &'a HolderSession,
    id: &'a AgentId,
    cfg: &'a PtyConfig,
    sandbox: &'a agora_platform::Sandbox,
    request: Option<crate::holder::StartRequest>,
}

impl KeptSteps for SessionSteps<'_> {
    type Conf = agora_platform::KeptConfinement;
    type Spawn = SessionSpawn;
    type Grant = agora_platform::KeptGrant;

    fn confine(&mut self) -> std::io::Result<Self::Conf> {
        agora_platform::KeptConfinement::new(
            self.sandbox,
            self.cfg.identity.as_deref(),
            self.session.watch(),
            self.session.start,
        )
    }

    fn request(&mut self, conf: &Self::Conf) -> bool {
        self.request = Supervisor::held_request(self.id, self.cfg, &conf.git_config_env());
        if self.request.is_none() {
            log_not_kept_once(NotKept::EnvNotText, self.id.as_str());
        }
        self.request.is_some()
    }

    fn start(&mut self, conf: &Self::Conf) -> Result<Self::Spawn, LinkError> {
        let Some(request) = self.request.as_ref() else {
            return Err(LinkError::NotSent(std::io::Error::other("no request")));
        };
        let spawn = self.session.start_kept(request, None, conf.token())?;
        Ok(SessionSpawn {
            pid: spawn.pid,
            copies: Some(spawn.copies),
            job_name: spawn.job_name,
            terminal: spawn.terminal,
        })
    }

    fn check(&mut self, conf: &Self::Conf, spawn: &Self::Spawn) -> Option<KeptJobName> {
        let copies = spawn.copies.as_ref()?;
        copies.check(conf.token().planned()).ok()?;
        KeptJobName::new(&spawn.job_name)
    }

    fn grant(
        &mut self,
        conf: &Self::Conf,
        spawn: &Self::Spawn,
        job: &KeptJobName,
    ) -> Option<std::io::Result<Self::Grant>> {
        let settings = self.sandbox.hook_settings.as_ref()?;
        let copies = spawn.copies.as_ref()?;
        Some(conf.grant_hook_settings(
            settings,
            copies,
            (self.session.pid, self.session.start),
            job.as_str(),
        ))
    }

    fn close_copies(&mut self, spawn: &mut Self::Spawn) {
        spawn.copies = None;
    }

    fn set_owner(&mut self, conf: &Self::Conf) -> std::io::Result<()> {
        conf.set_owner(Some((self.session.pid, self.session.start)))
    }

    fn clear_owner(&mut self, conf: &Self::Conf) {
        let _ = conf.set_owner(None);
    }

    fn keep(&mut self) -> Result<(), LinkError> {
        self.session.keep_kept(self.id.as_str())
    }

    fn kept(&mut self, conf: &mut Self::Conf) {
        conf.keep();
    }

    fn gone(&mut self) -> bool {
        if !self.session.gone() {
            return self.session.end_starting(self.id.as_str()).is_ok();
        }
        // On a session that broke, a fresh one opens only once every agent this node does not track was ended
        // (`HolderHub::end_unadopted_all`).
        let until = Instant::now() + GONE_WAIT;
        loop {
            if self.hub.reopen(self.session) {
                return true;
            }
            if Instant::now() >= until {
                return false;
            }
            std::thread::sleep(Duration::from_millis(100));
        }
    }

    fn park(&mut self, conf: Self::Conf, grant: Option<Self::Grant>, job: KeptJobName) {
        self.hub.kept_ends().park(KeptEnd::Started {
            confinement: Box::new(conf),
            grant: grant.map(Box::new),
            job,
        });
    }

    fn reopen(&mut self) {
        self.hub.reopen(self.session);
    }

    fn now(&self) -> Instant {
        Instant::now()
    }
}

/// Drops kept agents' confinements that left the list on a thread of their own: taking a finished agent's folder permissions back
/// takes seconds on a large worktree (about 6 s to make and drop on 8,586 files), never under the supervisor's or the list's lock.
pub(super) fn drop_away(gone: Vec<KeptEnd>) {
    if gone.is_empty() {
        return;
    }
    // A thread that cannot be made drops them here: late, never lost.
    let _ = std::thread::Builder::new()
        .name("kept-end".into())
        .spawn(move || drop(gone));
}

impl Supervisor {
    /// ADR-0160 Amendments C and D (t-11636 slice 4b): a confined terminal agent's start that `hub`'s holder keeps (Windows). `NotTried`
    /// is answered only before a frame was sent, or once what the holder may have started is confirmed gone (agent-249's M2): the
    /// caller then starts it as before, owning the folder, the hook fallback and the error mapping. Every other failure is
    /// `Here(Err)`: a start the holder may still run is never followed by a second one.
    pub(super) fn launch_kept_confined(
        hub: &Arc<HolderHub>,
        terminal_options: TerminalOptions,
        id: &AgentId,
        cfg: &PtyConfig,
        folder: Option<&agora_platform::HeldFolder>,
    ) -> HeldConfined {
        // `cfg.sandbox` is the one the start uses (agent-249's S3); the switches are read before a session is opened.
        let Some(sandbox) = cfg.sandbox.as_ref() else {
            return HeldConfined::NotTried;
        };
        let mut wanted = Wanted {
            kept_start: KEPT_START,
            system: agora_platform::holder_keeps_start(),
            confined: true,
            link_version: crate::holder_link::LINK_VERSION_KEPT,
            id_fits: crate::holder_link::agent_id_fits(id.as_str()),
            folder_in_place: folder.is_none_or(|f| f.in_place()),
            login: cfg.pass.is_some(),
            room: hub.kept_ends().has_room(),
        };
        if let Err(why) = kept_start_wanted(wanted) {
            log_not_kept_once(why, id.as_str());
            return HeldConfined::NotTried;
        }
        let Some(session) = hub.session() else {
            return HeldConfined::NotTried;
        };
        wanted.link_version = session.link_version;
        if let Err(why) = kept_start_wanted(wanted) {
            log_not_kept_once(why, id.as_str());
            return HeldConfined::NotTried;
        }
        let mut steps = SessionSteps {
            hub,
            session: &session,
            id,
            cfg,
            sandbox,
            request: None,
        };
        let (conf, grant, job, spawn) = match kept_sequence(&mut steps) {
            KeptOutcome::NotTried => return HeldConfined::NotTried,
            KeptOutcome::Failed(e) => return HeldConfined::Here(Err(e)),
            KeptOutcome::Kept {
                conf,
                grant,
                job,
                spawn,
            } => (conf, grant, job, spawn),
        };
        let kept = KeptAgent::new(
            KeptEnd::Started {
                confinement: Box::new(conf),
                grant: grant.map(Box::new),
                job,
            },
            Arc::downgrade(hub),
        );
        let made =
            agora_platform::held_pty(spawn.terminal, spawn.pid, session.control_of(id.as_str()))
                .and_then(|pty| {
                    TerminalHandle::start_held(
                        pty,
                        terminal_options,
                        &[],
                        None,
                        session.supports_vt(),
                        // A fresh start: no kept modes (t-12031). A take-up reads them in `adopt_held` (`kept_for_take_up`).
                        None,
                    )
                });
        match made {
            Ok(t) => HeldConfined::Kept(Box::new(t.kept_by(kept))),
            Err(_) => {
                // Kept, but unread: ended; the dropped `kept` waits in the list for its job's end.
                let _ = session.end_starting(id.as_str());
                drop(kept);
                HeldConfined::Here(Err(std::io::Error::other(
                    "the kept agent's terminal could not be read",
                )))
            }
        }
    }
}

/// t-11636 slice 5b (ADR-0160 Amendment C decisions 4 and 5): the take-up of a kept agent an earlier node started, the parts that need
/// the supervisor. The checks themselves are the caller's (`daemon::workers`), with the platform's.
impl Supervisor {
    /// The program a launch of `kind` in `project` starts with now: the kind's launch command (as a restart without a session gives it)
    /// for a confined launch, through the launch resolver (`launch_program`). A tool that moved since gives another program, whose
    /// grants the agent's ledger does not hold the same way: its check then refuses (follow-ups: measured in step D).
    fn take_up_program(&self, project: &str, kind: &str) -> Option<String> {
        let confined = self.sandbox.level_for(project, kind) != crate::sandbox::Level::Off;
        let (argv, ..) = self.argv_for_resume(kind, None, false, false);
        let argv = self.terminal_argv(kind, &argv, confined);
        argv.first().map(|p| self.launch_program(kind, p))
    }

    /// agent-249's condition 1 of the 5b design: the agent SID of the kept agent the holder runs as `pid`, read by `read` (the
    /// platform's [`agora_platform::kept_agent_sid`]) against this node's profile for it now (only its program readers file is read).
    /// The caller has checked that `pid` is the process the ledger recorded. Its mesh endpoint is made again for this SID: its token
    /// holds it, whether or not the rest checks out. `None` when the node confines it no more (no profile) or `read` finds none.
    pub(crate) fn kept_agent_sid(
        &self,
        r: &Restore,
        read: impl FnOnce(&agora_platform::Sandbox) -> Option<String>,
    ) -> Option<String> {
        let project = r.project.to_string();
        let program = self.take_up_program(&project, &r.kind)?;
        // Only a look: the private temp folder the profile makes, if it was not there, is taken back.
        let temp = crate::sandbox::TempBefore::of(&r.folder);
        let profile = self.sandbox_for(&project, &r.kind, &r.folder, &program);
        temp.take_back();
        read(&profile?)
    }

    /// agent-249's condition 2 of the 5b design: the profile a launch of the taken-up agent `id` is given now, looked at
    /// ([`ProfileMode::Look`]): its kind, project and folder as adopted, its account through the node's registry (one it cannot use
    /// now: `None`), the extras its take-up made, and the Git file `git_config` its record names when that is this node's own launch
    /// file. `None`: not confined now, or refused; the agent then counts as unconfined.
    pub(crate) fn kept_take_up_profile(
        &self,
        id: &AgentId,
        git_config: Option<&std::path::Path>,
    ) -> Option<agora_platform::Sandbox> {
        let e = self.agents.get(id)?;
        let (kind, project) = (e.agent.kind.clone(), e.agent.project.to_string());
        let program = self.take_up_program(&project, &kind)?;
        let account = self
            .account_launch(&project, &kind, &self.account_choice(Some(id)))
            .ok()?;
        let temp = crate::sandbox::TempBefore::of(&e.worktree);
        let profile = self.terminal_profile(
            id,
            &project,
            &kind,
            &e.worktree,
            Some(&program),
            account.as_ref(),
            &e.extras,
            super::lifecycle::ProfileMode::Look { git_config },
        );
        temp.take_back();
        profile.ok().flatten()
    }

    /// t-11636 slice 5c: a taken-up kept agent whose check failed counts as unconfined; its terminal keeps only its kept job's name,
    /// for the session ledger's record that the next node start's sweep reads (`TerminalHandle::in_unconfined_kept_job`).
    pub(crate) fn note_unconfined_kept(&mut self, id: &AgentId, job: KeptJobName) {
        if let Some(e) = self.agents.get_mut(id) {
            e.terminal = e.terminal.take().map(|t| t.in_unconfined_kept_job(job));
        }
    }

    /// A taken-up agent whose check passed: its terminal holds its kept end (`KeptEnd::TakenUp`), parked in `hub` (the holder hub of
    /// the take-up, this node's) when the terminal goes, so the tick takes its ledgers back once its job is over. `false` when the agent
    /// or its terminal is gone; the caller then counts it unconfined.
    ///
    /// The hub is given, not read from [`Supervisor::set_holder`]'s: the node start takes up its held agents before it sets its holder
    /// (`daemon::workers::take_up_held`, whose sweep relies on that order), so reading it there found none and every kept agent was
    /// counted unconfined (t-11636 step D's real run on WHITE, 2026-12-21).
    pub(crate) fn take_up_kept(
        &mut self,
        id: &AgentId,
        end: KeptEnd,
        hub: &Arc<HolderHub>,
    ) -> bool {
        let hub = Arc::downgrade(hub);
        let Some(e) = self.agents.get_mut(id) else {
            return false;
        };
        let Some(t) = e.terminal.take() else {
            return false;
        };
        e.terminal = Some(t.kept_by(KeptAgent::new(end, hub)));
        true
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests {
    use super::*;
    use std::cell::Cell;
    use std::rc::Rc;

    /// t-11636 slice 5b (agent-249's condition 1): a kept agent's endpoint admits the SID read from its token, whatever the node's level
    /// now, and no fresh identity is made for it; without one, the identity is as before.
    #[test]
    fn a_kept_agents_endpoint_admits_its_own_sid_and_otherwise_as_before() {
        use super::super::config::take_up_identity;
        let made = Cell::new(0);
        let fresh = || {
            made.set(made.get() + 1);
            Some("S-1-5-21-fresh".to_string())
        };
        let sid = "S-1-5-21-1-2-3-4".to_string();
        assert_eq!(
            take_up_identity(Some(sid.clone()), false, fresh),
            Some(sid.clone())
        );
        assert_eq!(take_up_identity(Some(sid.clone()), true, fresh), Some(sid));
        assert_eq!(made.get(), 0);
        assert_eq!(take_up_identity(None, true, fresh), None);
        assert_eq!(made.get(), 0);
        assert_eq!(
            take_up_identity(None, false, fresh),
            Some("S-1-5-21-fresh".to_string())
        );
        assert_eq!(made.get(), 1);
    }

    /// t-11636 slice 5b (agent-249's condition 5): a taken-up agent's end is parked in its holder hub when its terminal goes, so the
    /// tick asks its job; it is the taken-up kind, holding its ledgers and holder; a full list takes it all the same; a hub that is
    /// gone leaves it to the sweep.
    #[test]
    fn a_taken_up_agents_end_is_parked_when_its_terminal_goes() {
        let hub = Arc::new(HolderHub::new(crate::holder::HolderSetup {
            home: std::env::temp_dir(),
            exe: std::env::temp_dir(),
        }));
        let job = KeptJobName::new("Local\\agora-keep-0123456789abcdef0123456789abcdef").unwrap();
        let end = || KeptEnd::TakenUp {
            ledgers: vec![std::path::PathBuf::from("ledger.acl")],
            holder: (7, 8),
            job: job.clone(),
        };
        let kept = KeptAgent::new(end(), Arc::downgrade(&hub));
        assert_eq!(kept.job(), &job);
        assert!(hub.kept_ends().is_empty());
        drop(kept);
        assert_eq!(hub.kept_ends().len(), 1);
        // A full list (agent-249's S2 of 5b): a taken-up end is parked past the bound, never dropped and none dropped for it.
        while hub.kept_ends().has_room() {
            hub.kept_ends().park(end());
        }
        let full = hub.kept_ends().len();
        drop(KeptAgent::new(end(), Arc::downgrade(&hub)));
        assert_eq!(hub.kept_ends().len(), full + 1);
        let weak = Arc::downgrade(&hub);
        drop(hub);
        // No hub: nothing to park in, and nothing is taken back (dropping a taken-up end does nothing).
        drop(KeptAgent::new(end(), weak));
        assert_eq!(format!("{:?}", end()), "KeptEnd::TakenUp");
    }

    fn all_yes() -> Wanted {
        Wanted {
            kept_start: true,
            system: true,
            confined: true,
            link_version: crate::holder_link::LINK_VERSION_KEPT,
            id_fits: true,
            folder_in_place: true,
            login: false,
            room: true,
        }
    }

    /// agent-249's pin of the 4b B+C plan, turned at step D: the kept start is on, a switch that is off asks for none, and a system
    /// whose holder keeps no start never asks for one, whatever the switch says (S4).
    #[test]
    fn the_kept_start_is_on_only_where_the_holder_keeps_a_start() {
        // Read as a value (clippy refuses an assertion on a constant), so turning the switch off again fails this test.
        assert!(
            std::hint::black_box(KEPT_START),
            "on since step D (t-11636, 2026-12-21)"
        );
        let w = Wanted {
            kept_start: false,
            ..all_yes()
        };
        assert_eq!(kept_start_wanted(w), Err(NotKept::Off));
        if !agora_platform::HOLDER_KEEPS_START {
            assert!(!agora_platform::holder_keeps_start());
            let w = Wanted {
                system: agora_platform::holder_keeps_start(),
                ..all_yes()
            };
            assert_eq!(kept_start_wanted(w), Err(NotKept::System));
        }
    }

    /// `all_yes()` with one field changed.
    fn but(change: impl FnOnce(&mut Wanted)) -> Wanted {
        let mut w = all_yes();
        change(&mut w);
        w
    }

    /// Each reason, and whether it is said: nothing is said where nothing would be kept anyway (every Linux and macOS start, while the
    /// switch is off; the advisor's read). One row at a time: an array of these struct literals overflows rustc's stack on Windows.
    #[test]
    fn each_reason_not_to_keep_a_start_is_its_own() {
        assert_eq!(kept_start_wanted(all_yes()), Ok(()));
        let row = |w: Wanted, why: NotKept| {
            assert_eq!(kept_start_wanted(w), Err(why));
            let quiet = matches!(why, NotKept::Unconfined | NotKept::Off | NotKept::System);
            assert_eq!(worth_logging(why), !quiet, "{why:?}");
        };
        row(but(|w| w.confined = false), NotKept::Unconfined);
        row(but(|w| w.kept_start = false), NotKept::Off);
        row(but(|w| w.system = false), NotKept::System);
        row(but(|w| w.id_fits = false), NotKept::IdTooLong);
        row(
            but(|w| w.link_version = crate::holder_link::LINK_VERSION_KEPT - 1),
            NotKept::LinkTooOld,
        );
        row(but(|w| w.folder_in_place = false), NotKept::FolderMoved);
        row(but(|w| w.login = true), NotKept::Login);
        row(but(|w| w.room = false), NotKept::Full);
    }

    /// The advisor's read of the plan: a kept request carries the confinement's Git file variables last, over the launch's own, as the
    /// node's own confined start adds them; without them it is the held start's request as before.
    #[test]
    fn a_kept_request_carries_the_git_file_variables_last() {
        let cfg = PtyConfig {
            argv: vec!["tool".into()],
            cwd: Some(std::env::temp_dir()),
            env: vec![
                ("GIT_CONFIG_GLOBAL".into(), "launch".into()),
                ("AGORA_TEST_KEPT".into(), "1".into()),
            ],
            cols: 80,
            rows: 24,
            limits: Default::default(),
            sandbox: None,
            identity: None,
            env_remove: Vec::new(),
            pass: None,
            spawned: None,
        };
        let id = AgentId::new("agent-1");
        let git = |r: &crate::holder::StartRequest| -> Vec<String> {
            r.env
                .iter()
                .filter(|(k, _)| k == "GIT_CONFIG_GLOBAL")
                .map(|(_, v)| v.clone())
                .collect()
        };
        let extra = vec![("GIT_CONFIG_GLOBAL".to_string(), "kept".to_string())];
        let kept = Supervisor::held_request(&id, &cfg, &extra).unwrap();
        assert_eq!(git(&kept), ["kept"]);
        assert!(kept.env.contains(&("AGORA_TEST_KEPT".into(), "1".into())));
        let plain = Supervisor::held_request(&id, &cfg, &[]).unwrap();
        assert_eq!(git(&plain), ["launch"]);
        assert_eq!(plain.argv, cfg.argv);
    }

    /// What the fake saw: processes the holder started and still runs, confinements taken back, what was parked.
    #[derive(Default)]
    struct World {
        live: Cell<u32>,
        taken_back: Cell<u32>,
        parked: Cell<u32>,
        parked_kept: Cell<u32>,
        parked_with_grant: Cell<u32>,
        starts: Cell<u32>,
        keeps: Cell<u32>,
        gone_asked: Cell<u32>,
        reopened: Cell<u32>,
        copies_open: Cell<u32>,
        owner_cleared: Cell<u32>,
    }

    struct FakeConf {
        kept: bool,
        world: Rc<World>,
    }

    impl Drop for FakeConf {
        fn drop(&mut self) {
            if !self.kept {
                self.world.taken_back.set(self.world.taken_back.get() + 1);
            }
        }
    }

    struct FakeSpawn;

    #[derive(Clone, Copy)]
    enum Start {
        Ok,
        NotSent,
        Refused(HolderRefusal),
        /// The frame was served and the holder started it, then the link failed.
        Io,
    }

    #[derive(Clone, Copy)]
    enum Keep {
        Ok,
        Refused,
        Lost,
    }

    struct Fake {
        world: Rc<World>,
        start: Start,
        check: bool,
        /// The grant is refused, as the platform answers a refusal ([`agora_platform::hook_grant_refusal`]).
        grant_refused: bool,
        hooks: bool,
        keep: Keep,
        confirm_gone: bool,
        now: Cell<Instant>,
        late: Duration,
    }

    impl Fake {
        fn new(world: &Rc<World>) -> Self {
            Self {
                world: Rc::clone(world),
                start: Start::Ok,
                check: true,
                grant_refused: false,
                hooks: true,
                keep: Keep::Ok,
                confirm_gone: true,
                now: Cell::new(Instant::now()),
                late: Duration::ZERO,
            }
        }
    }

    impl KeptSteps for Fake {
        type Conf = FakeConf;
        type Spawn = FakeSpawn;
        type Grant = ();

        fn confine(&mut self) -> std::io::Result<FakeConf> {
            Ok(FakeConf {
                kept: false,
                world: Rc::clone(&self.world),
            })
        }
        fn request(&mut self, _conf: &FakeConf) -> bool {
            true
        }
        fn start(&mut self, _conf: &FakeConf) -> Result<FakeSpawn, LinkError> {
            let w = &self.world;
            w.starts.set(w.starts.get() + 1);
            match self.start {
                Start::Ok => {
                    w.live.set(w.live.get() + 1);
                    w.copies_open.set(1);
                    Ok(FakeSpawn)
                }
                Start::NotSent => Err(LinkError::NotSent(std::io::Error::other("x"))),
                Start::Refused(code) => Err(LinkError::Refused(code, 8)),
                Start::Io => {
                    w.live.set(w.live.get() + 1);
                    Err(LinkError::Io(std::io::Error::other("x")))
                }
            }
        }
        fn check(&mut self, _conf: &FakeConf, _spawn: &FakeSpawn) -> Option<KeptJobName> {
            // The deadline is read once the check is made: a slow check passes the time here.
            self.now.set(self.now.get() + self.late);
            self.check
                .then(|| KeptJobName::new("Local\\agora-keep-0123456789abcdef0123456789abcdef"))
                .flatten()
        }
        fn grant(
            &mut self,
            _conf: &FakeConf,
            _spawn: &FakeSpawn,
            _job: &KeptJobName,
        ) -> Option<std::io::Result<()>> {
            self.hooks.then(|| match self.grant_refused {
                false => Ok(()),
                true => Err(agora_platform::hook_grant_refusal(std::io::Error::other(
                    "refused",
                ))),
            })
        }
        fn close_copies(&mut self, _spawn: &mut FakeSpawn) {
            self.world.copies_open.set(0);
        }
        fn set_owner(&mut self, _conf: &FakeConf) -> std::io::Result<()> {
            Ok(())
        }
        fn clear_owner(&mut self, _conf: &FakeConf) {
            self.world
                .owner_cleared
                .set(self.world.owner_cleared.get() + 1);
        }
        fn keep(&mut self) -> Result<(), LinkError> {
            self.world.keeps.set(self.world.keeps.get() + 1);
            match self.keep {
                Keep::Ok => Ok(()),
                Keep::Refused => Err(LinkError::Refused(HolderRefusal::UnknownAgent, 8)),
                Keep::Lost => Err(LinkError::Io(std::io::Error::other("lost"))),
            }
        }
        fn kept(&mut self, conf: &mut FakeConf) {
            conf.kept = true;
        }
        fn gone(&mut self) -> bool {
            let w = &self.world;
            w.gone_asked.set(w.gone_asked.get() + 1);
            if self.confirm_gone {
                w.live.set(0);
            }
            self.confirm_gone
        }
        fn park(&mut self, mut conf: FakeConf, grant: Option<()>, _job: KeptJobName) {
            let w = &self.world;
            w.parked.set(w.parked.get() + 1);
            if conf.kept {
                w.parked_kept.set(w.parked_kept.get() + 1);
            }
            if grant.is_some() {
                w.parked_with_grant.set(w.parked_with_grant.get() + 1);
            }
            // Parked: the list takes it back once its job is over, not now.
            conf.kept = true;
        }
        fn reopen(&mut self) {
            // A fresh session ends an agent this node does not track.
            self.world.reopened.set(self.world.reopened.get() + 1);
            self.world.live.set(0);
        }
        fn now(&self) -> Instant {
            self.now.get()
        }
    }

    fn run(f: &mut Fake) -> KeptOutcome<Fake> {
        kept_sequence(f)
    }

    /// What the caller does next: `NotTried` starts the node's own process, so it must leave nothing running.
    fn at_most_one_runs(world: &World, outcome: &KeptOutcome<Fake>) {
        match outcome {
            KeptOutcome::NotTried => {
                assert_eq!(world.live.get(), 0, "a fallback beside a live start")
            }
            _ => assert!(world.live.get() <= 1),
        }
    }

    #[test]
    fn a_kept_start_the_holder_keeps_closes_the_node_copies_and_keeps_the_grants() {
        let world = Rc::new(World::default());
        let mut f = Fake::new(&world);
        let out = run(&mut f);
        let KeptOutcome::Kept { conf, grant, .. } = out else {
            panic!("not kept");
        };
        assert!(conf.kept && grant.is_some());
        assert_eq!(
            world.copies_open.get(),
            0,
            "the node keeps no copy of the job"
        );
        assert_eq!(
            (
                world.keeps.get(),
                world.gone_asked.get(),
                world.taken_back.get()
            ),
            (1, 0, 0)
        );
    }

    #[test]
    fn nothing_sent_or_a_holder_that_cannot_is_not_tried_and_takes_everything_back() {
        for start in [Start::NotSent, Start::Refused(HolderRefusal::NotHere)] {
            let world = Rc::new(World::default());
            let mut f = Fake::new(&world);
            f.start = start;
            let out = run(&mut f);
            assert!(matches!(out, KeptOutcome::NotTried));
            assert_eq!((world.taken_back.get(), world.gone_asked.get()), (1, 0));
            at_most_one_runs(&world, &out);
        }
    }

    /// agent-249's M1: `AgentExists` ends nothing (the holder's `Stop` would end a running agent of the id) and asks no second start.
    #[test]
    fn an_id_the_holder_runs_already_is_neither_ended_nor_started_again() {
        let world = Rc::new(World::default());
        world.live.set(1);
        let mut f = Fake::new(&world);
        f.start = Start::Refused(HolderRefusal::AgentExists);
        let out = run(&mut f);
        assert!(matches!(out, KeptOutcome::Failed(_)));
        assert_eq!(
            world.live.get(),
            1,
            "the running agent of that id was ended"
        );
        assert_eq!((world.starts.get(), world.gone_asked.get()), (1, 0));
    }

    /// agent-249's M2: after a frame the holder may have served, the node's own start runs only once that start is confirmed gone.
    #[test]
    fn a_start_that_may_run_falls_back_only_once_it_is_confirmed_gone() {
        for confirm in [true, false] {
            for (start, check) in [(Start::Io, true), (Start::Ok, false)] {
                let world = Rc::new(World::default());
                let mut f = Fake::new(&world);
                (f.start, f.check, f.confirm_gone) = (start, check, confirm);
                let out = run(&mut f);
                assert_eq!(matches!(out, KeptOutcome::NotTried), confirm);
                assert_eq!(world.gone_asked.get(), 1);
                at_most_one_runs(&world, &out);
                drop(out);
                assert_eq!(
                    world.taken_back.get(),
                    1,
                    "the confinement of a start not kept stays"
                );
            }
        }
    }

    /// The advisor's R3: a refused hook grant is passed on (the caller then starts without the hooks file) only once the suspended start
    /// is confirmed gone; otherwise the start fails with another error, which never starts a second process.
    #[test]
    fn a_refused_hook_grant_is_passed_on_only_once_its_start_is_gone() {
        for confirm in [true, false] {
            let world = Rc::new(World::default());
            let mut f = Fake::new(&world);
            (f.grant_refused, f.confirm_gone) = (true, confirm);
            let out = run(&mut f);
            let KeptOutcome::Failed(e) = &out else {
                panic!("a refused grant kept the start");
            };
            // What `spawn_planned`'s hook fallback reads.
            let passed_on = agora_platform::hook_grant_refused(e);
            assert_eq!(passed_on, confirm);
            assert_eq!(world.keeps.get(), 0);
            at_most_one_runs(&world, &out);
        }
    }

    /// agent-249's M1: a refused `Keep` parks the grants not kept (taken back once the job is over); a lost answer parks them kept, the
    /// holder as their owner, and opens a fresh session, which ends the agent this node does not track.
    #[test]
    fn a_refused_keep_and_a_lost_answer_both_park_the_grants_but_only_a_lost_one_keeps_them() {
        for (keep, kept) in [(Keep::Refused, 0), (Keep::Lost, 1)] {
            let world = Rc::new(World::default());
            let mut f = Fake::new(&world);
            f.keep = keep;
            let out = run(&mut f);
            assert!(matches!(out, KeptOutcome::Failed(_)));
            assert_eq!(
                (
                    world.parked.get(),
                    world.parked_kept.get(),
                    world.parked_with_grant.get()
                ),
                (1, kept, 1)
            );
            assert_eq!(world.taken_back.get(), 0, "parked, not dropped");
            assert_eq!(world.reopened.get(), kept);
            // Only a start that was not kept names this node again (agent-249's M2 of the diff read).
            assert_eq!(world.owner_cleared.get(), 1 - kept);
            assert_eq!(world.live.get(), 0, "the agent is ended, not orphaned");
        }
    }

    /// agent-249's M1 of the diff read: a refused `Keep` whose end is not confirmed parks the grants all the same: the start that may
    /// still run keeps them until its job is proven over, and they are never dropped here.
    #[test]
    fn a_refused_keep_not_confirmed_gone_keeps_its_grants_parked_until_the_job_is_over() {
        let world = Rc::new(World::default());
        let mut f = Fake::new(&world);
        (f.keep, f.confirm_gone) = (Keep::Refused, false);
        let out = run(&mut f);
        assert!(matches!(out, KeptOutcome::Failed(_)));
        assert_eq!(world.live.get(), 1, "its end was not confirmed");
        assert_eq!(
            (
                world.parked.get(),
                world.parked_kept.get(),
                world.parked_with_grant.get()
            ),
            (1, 0, 1)
        );
        assert_eq!(
            world.taken_back.get(),
            0,
            "parked, not dropped: its grants wait for the job's end"
        );
        assert_eq!(world.owner_cleared.get(), 1);
    }

    #[test]
    fn a_start_past_its_deadline_is_never_kept() {
        let world = Rc::new(World::default());
        let mut f = Fake::new(&world);
        f.late = KEPT_DEADLINE + Duration::from_secs(1);
        let out = run(&mut f);
        assert!(matches!(out, KeptOutcome::Failed(_)));
        assert_eq!((world.keeps.get(), world.parked.get()), (0, 1));
    }
}
