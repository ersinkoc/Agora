//! The event sink: what the node reports to the hub and buffers while the hub is away (agents, chat, approvals, usage, git).

use super::*;

/// t-6196 (#1274): the name `NodeOnline` gives this machine. `HOSTNAME` (or `COMPUTERNAME`) when its environment names one, whole, as
/// before (a shell exports it, and the browser tests name their machines with it); else its host name now, as the system says it, up
/// to its first dot (`mac` for `mac.lan`, as its id was made from it); else its id. A service started without `HOSTNAME` (systemd's,
/// so the hub's own node) used to say only its id, so a machine whose host name changed after its first start showed its old one.
pub(super) fn host_name(env: Option<String>, system: Option<String>, node: &str) -> String {
    if let Some(named) = env.filter(|h| !h.trim().is_empty()) {
        return named;
    }
    system
        .as_deref()
        .map(str::trim)
        .and_then(|h| h.split('.').next())
        .filter(|h| !h.is_empty())
        .map_or_else(|| node.to_string(), str::to_string)
}

/// How a write takes part in what the node knows of its folders and agents (`Reported`) and in the session ledger (t-17991).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Known {
    /// A fact of now: noted, and learned by the ledger.
    Learned,
    /// Said again (an announcement): the ledger does not learn it, and a folder's registration is the one known now.
    Restated,
    /// A folder's branch, read just now: the registration known now with only its branch changed; learned once decided.
    Branch,
}

impl EventSink {
    pub(crate) fn redact_task_text(&self, text: &mut String, cap: usize) {
        if let Some(store) = self.secrets.get() {
            let secrets = store.current();
            if !secrets.is_empty() {
                *text = crate::transcript::redact_text(text, &secrets);
            }
        }
        text.truncate(text.floor_char_boundary(cap));
    }

    /// The ID the hub projects for this workspace, hashed under the task-anchor domain.
    pub(crate) fn task_workspace_digest(&self, view: &AgentView) -> String {
        use ring::digest::{Context, SHA256};
        let path = view.worktree.to_string_lossy();
        let known = self.reported.lock().unwrap_or_else(|e| e.into_inner());
        let id = match known.bound.get(view.id.as_str()) {
            Some(id)
                if known.workspaces.get(id).is_some_and(|w| {
                    w.path == path && agora_core::same_project(&w.project_id, &view.project)
                }) =>
            {
                id.as_str()
            }
            None if !view.directory => path.as_ref(),
            _ => return String::new(),
        };
        let mut hash = Context::new(&SHA256);
        hash.update(b"task-workspace-v1\0");
        hash.update(self.producer.as_bytes());
        hash.update(b"/");
        hash.update(id.as_bytes());
        hash.finish()
            .as_ref()
            .iter()
            .map(|byte| format!("{byte:02x}"))
            .collect()
    }

    /// ADR-0039 Amendment D: 128 random bits as 32 lowercase hexadecimal characters; nothing of the host, process or time. Empty when the
    /// system gives no random bits (the hub then keeps the fences an unknown run keeps).
    fn new_process_run_id() -> String {
        let mut bits = [0u8; 16];
        match getrandom::getrandom(&mut bits) {
            Ok(()) => bits.iter().map(|b| format!("{b:02x}")).collect(),
            Err(_) => String::new(),
        }
    }

    /// This node's id: the producer of its events.
    pub(crate) fn node_id(&self) -> &str {
        &self.producer
    }

    pub fn open(dir: &Path, producer: &str) -> io::Result<Self> {
        Self::open_with_cap(dir, producer, EVENT_BUFFER_BYTES)
    }

    /// Like [`open`](Self::open) with an explicit size cap for the buffer, in bytes.
    ///
    /// One log holds the events of one producer. When events not yet acknowledged name another producer (the node ran as
    /// `local` before it was enrolled, or under another name), they must never be replayed: the hub refuses events that name
    /// another node than the certificate. The old log is set aside (renamed, never deleted, see [`DiskEventLog::set_aside`]) and
    /// a fresh one starts; [`set_aside`](Self::set_aside) says so.
    pub fn open_with_cap(dir: &Path, producer: &str, max_bytes: u64) -> io::Result<Self> {
        let secs = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_or(0, |d| d.as_secs());
        // Shutdown safety: a log that cannot be read is set aside, so the node still starts (operational log, not UI text).
        let (mut log, unreadable) = DiskEventLog::open_or_set_aside(dir, max_bytes, secs)?;
        if let Some(path) = unreadable {
            crate::log_line!(
                "events: the event log could not be read; set aside as {} and started again",
                path.display()
            );
        }
        // Whose log this is: the `producer` file says so (its events may all be acknowledged and compacted away, but the numbering
        // still belongs to that name); a log from before the file existed is judged by any event it still holds.
        let recorded = fs::read_to_string(dir.join(PRODUCER_FILE))
            .ok()
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty() && s != producer);
        let foreign = match recorded {
            Some(old) => Some(old),
            None => log
                .find_retained(|p| v1::Event::decode(p).is_ok_and(|e| e.producer_id != producer))?
                .and_then(|p| v1::Event::decode(p.as_slice()).ok())
                .map(|e| e.producer_id),
        };
        let mut set_aside = None;
        if let Some(old_id) = foreign.filter(|_| !log.is_pristine()) {
            let path = log.set_aside(&old_id, secs)?;
            log = DiskEventLog::open(dir, max_bytes)?;
            set_aside = Some(SetAside { old_id, path });
        }
        // Replaced whole and synced: a power loss never leaves it empty.
        agora_platform::write_private(&dir.join(PRODUCER_FILE), producer.as_bytes())?;
        Ok(Self {
            producer: producer.to_string(),
            marks: log.marks(),
            log: Mutex::new(EventLog::new(log)),
            ack_unkept: AtomicBool::new(false),
            acking: Mutex::new(()),
            announcer: Mutex::new(None),
            reported: Mutex::new(Reported::default()),
            last_online: AtomicU64::new(0),
            unread_link: std::sync::atomic::AtomicBool::new(false),
            unread_keys_link: std::sync::atomic::AtomicBool::new(false),
            reach_link: std::sync::atomic::AtomicBool::new(false),
            resources_link: std::sync::atomic::AtomicBool::new(false),
            browsers_kept_link: std::sync::atomic::AtomicBool::new(false),
            browsers_again: std::sync::atomic::AtomicBool::new(false),
            job_resources_link: std::sync::atomic::AtomicBool::new(false),
            started: Mutex::new(std::collections::BTreeSet::new()),
            process_run_id: Self::new_process_run_id(),
            set_aside,
            hub: Mutex::new(LogHub::open(dir)),
            wake: std::sync::OnceLock::new(),
            finished_cards: std::sync::OnceLock::new(),
            ended_before: Mutex::new(Some(Default::default())),
            life: AtomicU64::new(0),
            ledger: std::sync::OnceLock::new(),
            shared: std::sync::OnceLock::new(),
            quota_routes: std::sync::OnceLock::new(),
            held_notice: std::sync::OnceLock::new(),
            github_receipts: std::sync::OnceLock::new(),
            hooks_dir: std::sync::OnceLock::new(),
            attachments: std::sync::OnceLock::new(),
            usage: Mutex::new(crate::usage_merge::UsageMerge::default()),
            host_values: Mutex::default(),
            secrets: std::sync::OnceLock::new(),
            activity: std::sync::OnceLock::new(),
            self_update_lines: crate::self_updates::OutputQueue::default(),
            clone_link: AtomicBool::new(false),
            clone_lines: Mutex::new(std::collections::VecDeque::new()),
            clone_waiting: AtomicBool::new(false),
            hub_link: std::sync::atomic::AtomicU8::new(HubLinkState::None.byte()),
            trusted: Mutex::new(None),
            typing: Mutex::new(None),
            standby_ready: Mutex::new(None),
            update_channel: Mutex::new(String::new()),
            update_auto: Mutex::new((String::new(), String::new())),
            missing_projects: Mutex::new(Vec::new()),
            root_step: Mutex::new(None),
            github: Mutex::new(Default::default()),
            github_thread: std::sync::OnceLock::new(),
            github_pending: Mutex::new(Default::default()),
            github_reload: std::sync::atomic::AtomicBool::new(false),
        })
    }

    /// Shutdown safety: makes the events recorded so far last through a power loss (each append only reaches the system). The node calls
    /// it when it stops, as an OS shutdown or reboot may follow.
    pub fn sync(&self) -> io::Result<()> {
        // t-13332: the last try for what waits for room; what the disk still refuses ends with this node.
        let mut log = self.log.lock().unwrap_or_else(|e| e.into_inner());
        if log.unwritten() > 0 {
            log.write_waiting();
        }
        if log.unwritten() > 0 {
            crate::log_line!(
                "events: {} could not be written and are lost: the disk has no room",
                log.unwritten()
            );
        }
        log.sync()
    }

    /// #1147 (audit of #1157): the store whose secret values are replaced in the agent's words an event carries. Set once.
    pub fn set_secrets(&self, store: Arc<crate::transcript::Store>) {
        let _ = self.secrets.set(store);
    }

    /// #1147 (audit of #1157): the text an agent chose in `body`, with the node's secret values replaced (whole, and pieces of 4 bytes
    /// or more at the text's ends), so the hub never records them: a mesh message's body, a task's title, a handoff's summary, and the
    /// names, descriptions and hints of the agent's modes, options and commands, and the folder of a helper start refused before asking
    /// anyone. Ids are kept (they are answered back). An approval's
    /// action and detail are replaced before the request is queued (the always signature binds what the card shows), not here.
    pub(super) fn redact_body(&self, body: Body) -> Body {
        let Some(store) = self.secrets.get() else {
            return body;
        };
        let sec = store.current();
        if sec.is_empty() {
            return body;
        }
        let r = |s: &mut String| *s = crate::transcript::redact_text(s, &sec);
        let mut body = body;
        match &mut body {
            Body::MessagePosted(m) => r(&mut m.body),
            Body::TaskChanged(t) => r(&mut t.title),
            Body::LocalTaskBoardChanged(change) => {
                if let Some(v1::local_task_board_changed::Task::Upsert(row)) = &mut change.task {
                    r(&mut row.title);
                    let max = agora_mesh::broker::Limits::default().max_title_bytes;
                    row.title.truncate(row.title.floor_char_boundary(max));
                    if let Some(fields) = &mut row.fields {
                        agora_mesh::broker::redact_agent_task_fields(fields, |text, cap| {
                            r(text);
                            text.truncate(text.floor_char_boundary(cap));
                        });
                    }
                    if let Some(context) = row
                        .anchor
                        .as_mut()
                        .and_then(|anchor| anchor.context.as_mut())
                    {
                        r(&mut context.branch);
                        context
                            .branch
                            .truncate(context.branch.floor_char_boundary(256));
                    }
                }
            }
            // G011 (t-580): the folder an agent asked a refused helper start for, as the start card's folder is replaced.
            Body::AgentStartRefused(a) => r(&mut a.folder),
            // G023 (t-580): the note an agent writes in a preview suggestion, as the start card's folder is replaced.
            Body::PreviewSuggested(p) => r(&mut p.note),
            // ADR-0196 (B): an offered address's path, which a sign-in link can carry a code in (its query never leaves the node).
            Body::OpenUrlOffered(o) => r(&mut o.path),
            Body::HandoffCreated(h) => {
                r(&mut h.summary);
                h.refs.iter_mut().for_each(r);
            }
            Body::AgentSessionOptions(o) => {
                for x in o.modes.iter_mut().chain(o.models.iter_mut()) {
                    r(&mut x.name);
                    r(&mut x.description);
                }
            }
            Body::AgentSessionConfig(c) => {
                for o in &mut c.options {
                    r(&mut o.name);
                    r(&mut o.description);
                    for x in &mut o.choices {
                        r(&mut x.name);
                        r(&mut x.description);
                    }
                }
            }
            Body::AgentCommands(c) => {
                for x in &mut c.commands {
                    r(&mut x.description);
                    r(&mut x.input_hint);
                }
            }
            _ => {}
        }
        body
    }

    /// G009 (t-580): an answer on its way to the hub, with the node's secret values replaced in every text parameter of an error (an
    /// adapter's reason carries its agent's stderr, which may print a key the node gave it).
    pub(crate) fn answer_for_hub(
        &self,
        mut answer: agora_protocol::v1::CommandResponse,
    ) -> agora_protocol::v1::CommandResponse {
        use agora_protocol::v1::{command_ok, command_response, param_value};
        if let Some(command_response::Result::Ok(ok)) = &mut answer.result {
            if let Some(command_ok::Result::BoardJoin(join)) = &mut ok.result {
                let limits = agora_mesh::broker::Limits::default();
                for task in &mut join.tasks {
                    self.redact_task_text(&mut task.title, limits.max_title_bytes);
                    self.redact_task_text(&mut task.detail, limits.max_body_bytes);
                    if let Some(fields) = &mut task.fields {
                        agora_mesh::broker::redact_agent_task_fields(fields, |text, max| {
                            self.redact_task_text(text, max)
                        });
                    }
                }
            }
        }

        let Some(command_response::Result::Err(e)) = answer.result.as_mut() else {
            return answer;
        };
        let Some(store) = self.secrets.get() else {
            return answer;
        };
        let sec = store.current();
        if sec.is_empty() {
            return answer;
        }
        for p in e.params.values_mut() {
            if let Some(param_value::Value::Str(s)) = p.value.as_mut() {
                *s = crate::transcript::redact_text(s, &sec);
            }
        }
        answer
    }

    /// ADR-0060: the session ledger that learns from what this sink records. Set once; a second call is ignored.
    pub fn set_ledger(&self, ledger: Arc<crate::ledger::Ledger>) {
        let _ = self.ledger.set(ledger);
    }

    /// An agent's run is over and not started again: its file of shared servers, its skills, its pictures and its hooks file go.
    pub(crate) fn agent_files_go(&self, agent: &str) {
        if let Some(shared) = self.shared.get() {
            shared.agent_ended(agent);
        }
        if let Some(store) = self.attachments.get() {
            store.ended(agent);
        }
        if let Some(dir) = self.hooks_dir.get() {
            crate::supervisor::remove_hooks_files(dir, agent);
        }
    }

    /// ADR-0122: where an agent's `AgentStarted.shared_items` come from. Set once; a second call is ignored.
    /// ADR-0118 step 4: where the agents' hooks files are (the supervisor's `set_hooks_root`).
    pub fn set_hooks_dir(&self, dir: PathBuf) {
        let _ = self.hooks_dir.set(dir);
    }

    /// ADR-0156 slice 1: the hub agreement route rows wait for, set once by a node whose `quota.share_to_projects` is on. The hub link
    /// offers `usage.quota_routes.v1` only then, and records each Welcome's answer in it. A second call is ignored.
    pub fn set_quota_routes(&self, agreement: Arc<crate::quota_routes::HubAgreement>) {
        let _ = self.quota_routes.set(agreement);
    }

    /// See [`Self::set_quota_routes`]; `None` while the machine does not share its plan limits.
    pub fn quota_routes(&self) -> Option<&Arc<crate::quota_routes::HubAgreement>> {
        self.quota_routes.get()
    }

    /// ADR-0173 (t-5974): the hub agreement a folder's held state waits for, set once by a node whose `workspace.held_notice` is on.
    /// The hub link offers `workspace.held_notice.v1` only then, and records each Welcome's answer in it. A second call is ignored.
    pub fn set_held_notice(&self, agreement: Arc<crate::quota_routes::HubAgreement>) {
        let _ = self.held_notice.set(agreement);
    }

    /// See [`Self::set_held_notice`]; `None` while the machine's policy has the look off.
    pub fn held_notice(&self) -> Option<&Arc<crate::quota_routes::HubAgreement>> {
        self.held_notice.get()
    }

    /// ADR-0146 (t-6185): the hub agreement GitHub's prepared comments and reviews wait for before carrying a receipt marker. The hub
    /// link offers `github.action-receipts.v1` only when it is set, and records each Welcome's answer in it. A second call is ignored.
    pub fn set_github_receipts(&self, agreement: Arc<crate::quota_routes::HubAgreement>) {
        let _ = self.github_receipts.set(agreement);
    }

    /// See [`Self::set_github_receipts`].
    pub fn github_receipts(&self) -> Option<&Arc<crate::quota_routes::HubAgreement>> {
        self.github_receipts.get()
    }

    pub(crate) fn prompt_store(&self) -> Option<&crate::shared_items::SharedItems> {
        self.shared.get().map(AsRef::as_ref)
    }

    pub fn set_shared(&self, shared: Arc<crate::shared_items::SharedItems>) {
        let _ = self.shared.set(shared);
    }

    /// The shared items `agent` was given at its launch, then those in its scope it was not given, each with why (ADR-0122 Amendment B
    /// decision 7).
    pub(super) fn shared_given(&self, agent: &str) -> Vec<v1::SharedItemRef> {
        self.shared
            .get()
            .map(|s| s.started_with(agent))
            .unwrap_or_default()
    }

    /// The log this sink found at open and set aside because its events name another producer, if it did.
    pub fn set_aside(&self) -> Option<&SetAside> {
        self.set_aside.as_ref()
    }

    /// What this node says about itself when the hub's record of it cannot be continued (see [`announce`](Self::announce)).
    pub fn set_announcer(&self, f: Announcer) {
        *self.announcer.lock().unwrap_or_else(|e| e.into_inner()) = Some(f);
    }

    /// Says again, at the tail of the buffer, what the hub must know about this node now, led by `NodeOnline`: who it is, its
    /// checkouts and folders, the agents running with their state, session and terminal, and the approvals waiting (ADR-0054
    /// section 3, [`Announce::Restart`]). Used when the hub cannot have what was recorded before: an empty data directory under a
    /// known name, or (see [`resync`](Self::resync)) a start of this process the hub lost. Without an announcer (a bare sink in
    /// tests) it says nothing.
    ///
    /// Lock order: the announcer runs under the `announcer` lock and takes the supervisor's lock alone to read it, then `reported`
    /// and `log` one at a time to write. The waiting approvals are recorded under the approval queue's lock (announcer, queue, then
    /// the sink's own locks: the order is spawner, routes, queue, event sink, and nothing in this sink takes an approvals lock), so
    /// a request decided meanwhile is never restated after its `ApprovalResolved`. Nothing that holds the supervisor's or an
    /// approvals lock ever waits for the `announcer` lock. `log` is held while taking another lock only for `reported` (t-17991: a
    /// kind an announcement repeats is noted in the same step as its write), and nothing holds `reported` while it takes `log`.
    pub fn announce(&self) {
        self.announce_as(Announce::Restart);
    }

    pub(super) fn announce_as(&self, how: Announce) {
        let announcer = self.announcer.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(f) = &*announcer {
            // t-2866: the size cap keeps the announcement until the hub acknowledges it (`DiskEventLog::hold_from`), so one larger than
            // the cap (many running agents) is never pushed out by itself before it is sent. `log` is taken alone, as everywhere.
            {
                let mut log = self.log.lock().unwrap_or_else(|e| e.into_inner());
                let first = log.next_seq();
                log.hold_from(first);
            }
            f(self, how);
            let mut log = self.log.lock().unwrap_or_else(|e| e.into_inner());
            let last = log.next_seq().saturating_sub(1);
            log.hold_through(last);
        }
    }

    /// The hub cannot have `from_seq..oldest_retained` (ADR-0054): say what is true now at the tail (ADR-0055). The announcement
    /// begins with `NodeOnline` only when this process's start is in that lost range; otherwise it states facts and leaves what the
    /// hub knows of running agents (and their work on a shared board) in place. If the announcement itself pushes the start out of
    /// the buffer under the size cap, a full one led by `NodeOnline` follows.
    pub fn resync(&self, from_seq: u64, oldest_retained: u64) {
        let lost = |oldest: u64| {
            let start = self.last_online.load(Ordering::Acquire);
            start != 0 && start >= from_seq && start < oldest
        };
        if lost(oldest_retained) {
            self.announce_as(Announce::Restart);
            return;
        }
        self.announce_as(Announce::Present);
        if lost(self.oldest_retained()) {
            self.announce_as(Announce::Restart);
        }
    }

    /// ADR-0161: the agents' activity lines, read from the node's chat board. Set once.
    pub fn set_activity(&self, activity: Arc<crate::activity::Activity>) {
        let _ = self.activity.set(activity);
    }

    /// ADR-0161: what the hub link sends as the agents' activity lines, once the node set it.
    pub fn activity(&self) -> Option<Arc<crate::activity::Activity>> {
        self.activity.get().cloned()
    }

    /// ADR-0166 step 3: the running updaters' output lines waiting for the hub link (memory only, bounded, never blocking).
    pub fn self_update_lines(&self) -> &crate::self_updates::OutputQueue {
        &self.self_update_lines
    }

    /// ADR-0171 (t-5890 step 2b): the hub link's welcome said whether both sides agreed on `git.clone.v1`. Lines kept for a link
    /// that did not are dropped.
    pub fn set_clone_link(&self, agreed: bool) {
        self.clone_link.store(agreed, Ordering::Release);
        if !agreed {
            self.clone_lines
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .clear();
            self.clone_waiting.store(false, Ordering::Release);
        }
    }

    /// ADR-0171: a clone's progress line for the hub link: kept only while the link agreed on `git.clone.v1`, at most
    /// [`super::CLONE_LINES`] (a newer line past that is dropped; its `seq` shows the gap).
    pub fn push_clone_line(&self, line: v1::RepoCloneProgress) {
        if !self.clone_link.load(Ordering::Acquire) {
            return;
        }
        let mut lines = self.clone_lines.lock().unwrap_or_else(|e| e.into_inner());
        if lines.len() < super::CLONE_LINES {
            lines.push_back(line);
            self.clone_waiting.store(true, Ordering::Release);
            self.marks.wake();
        }
    }

    /// ADR-0171: the clones' progress lines waiting for the hub link, oldest first. Takes the lock only when there are any.
    pub fn take_clone_lines(&self) -> Vec<v1::RepoCloneProgress> {
        if !self.clone_waiting.swap(false, Ordering::AcqRel) {
            return Vec::new();
        }
        self.clone_lines
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .drain(..)
            .collect()
    }

    /// t-16620 step 2: register the node's supervision wakeup signal on the event sink.
    pub(crate) fn set_wake(&self, wake: Arc<crate::wake::SuperviseWake>) {
        if self.wake.set(Arc::clone(&wake)).is_ok()
            && self
                .log
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .unwritten()
                > 0
        {
            wake.notify();
        }
    }

    /// ADR-0200 layer 1 (D1): the uplink loop says where its link is ([`HubLinkState`]). Called by that loop only.
    pub fn set_hub_link(&self, state: HubLinkState) {
        let prev = self.hub_link.swap(state.byte(), Ordering::AcqRel);
        if prev != state.byte() {
            if let Some(w) = self.wake.get() {
                w.notify();
            }
        }
    }

    /// ADR-0200 layer 1 (D1): the hub link as the uplink loop last said it.
    pub fn hub_link(&self) -> HubLinkState {
        HubLinkState::of(self.hub_link.load(Ordering::Acquire))
    }

    /// ADR-0147 Amendment A: the hub link's welcome said whether both sides agreed on `mesh.unread.v1` (see `unread_link`).
    pub fn set_unread_link(&self, agreed: bool) {
        self.unread_link.store(agreed, Ordering::Release);
    }

    /// ADR-0147 Amendment A: whether the node records `AgentUnreadChanged` now: only for a hub that agreed on `mesh.unread.v1`.
    pub fn unread_link(&self) -> bool {
        self.unread_link.load(Ordering::Acquire)
    }

    /// ADR-0197 (t-11275): the hub link's welcome said whether both sides agreed on `agent.resources.v1` (see `resources_link`).
    pub fn set_resources_link(&self, agreed: bool) {
        self.resources_link.store(agreed, Ordering::Release);
    }

    /// ADR-0197: whether the node reads and records what its agents use now: only for a hub that agreed on `agent.resources.v1` (the
    /// link strips the body for any other, `agora_protocol::gated_events::for_link`).
    pub fn resources_link(&self) -> bool {
        self.resources_link.load(Ordering::Acquire)
    }

    /// t-11594: the hub link's welcome said whether both sides agreed on `browser.seen.kept.v1`.
    pub fn set_browsers_kept_link(&self, agreed: bool) {
        if !self.browsers_kept_link.swap(agreed, Ordering::AcqRel) && agreed {
            self.browsers_again.store(true, Ordering::Release);
        }
    }

    /// t-11594: when the round that runs now says an unchanged browser again. What is asked for while it runs waits for the next one.
    pub(crate) fn browsers_renew(&self) -> crate::browser_notice::Renew {
        use crate::browser_notice::Renew;
        if !self.browsers_kept_link.load(Ordering::Acquire) {
            Renew::Late
        } else if self.browsers_again.swap(false, Ordering::AcqRel) {
            Renew::Now
        } else {
            Renew::Never
        }
    }

    /// ADR-0197: what one running agent uses, said when it moved ([`crate::agent_resources::Sampler`]).
    pub fn agent_resources(&self, r: v1::AgentResources) {
        self.record(Body::AgentResources(r));
    }

    /// t-12005: the same three for a running job's figures, `job.resources.v1`.
    pub fn set_job_resources_link(&self, agreed: bool) {
        self.job_resources_link.store(agreed, Ordering::Release);
    }

    pub fn job_resources_link(&self) -> bool {
        self.job_resources_link.load(Ordering::Acquire)
    }

    pub fn job_resources(&self, r: v1::JobResources) {
        self.record(Body::JobResources(r));
    }

    /// ADR-0175 decision 6: the hub link's welcome said whether both sides agreed on `mesh.reach.v1` (see `reach_link`).
    pub fn set_reach_link(&self, agreed: bool) {
        self.reach_link.store(agreed, Ordering::Release);
    }

    /// ADR-0175 decision 6 (t-6332 node step): whether the node records `AgentReachChanged` now: only for a hub that agreed on
    /// `mesh.reach.v1` (the link strips its body for any other, `agora_protocol::gated_events::for_link`).
    pub fn reach_link(&self) -> bool {
        self.reach_link.load(Ordering::Acquire)
    }

    /// ADR-0147 Amendment B: the hub link's welcome said whether both sides agreed on `mesh.unread_keys.v1`.
    pub fn set_unread_keys_link(&self, agreed: bool) {
        self.unread_keys_link.store(agreed, Ordering::Release);
    }

    /// ADR-0147 Amendment B: whether the unread counts the node records carry their keys: only for a hub that agreed on
    /// `mesh.unread_keys.v1` (the link strips them for any other, `agora_protocol::gated_events::for_link`).
    pub fn unread_keys_link(&self) -> bool {
        self.unread_keys_link.load(Ordering::Acquire)
    }

    /// The `seq` of the last `NodeOnline` this sink recorded, 0 for none.
    pub fn last_online(&self) -> u64 {
        self.last_online.load(Ordering::Acquire)
    }

    /// The hub has acknowledged numbers this buffer never produced (this machine came back under a known name with an empty data
    /// directory): skip our numbering forward to `next` and say again who we are, since what we recorded before the skip is gone.
    pub fn catch_up_with_hub(&self, next: u64) -> io::Result<()> {
        {
            let _one = self.acking.lock().unwrap_or_else(|e| e.into_inner());
            let mut log = self.log.lock().unwrap_or_else(|e| e.into_inner());
            log.advance_to(next)?;
        }
        self.announce();
        Ok(())
    }

    /// ADR-0212: the hub about to be dialled is the one whose CA is `ca_pem`. Called before every dial, off the runtime. A log that
    /// belongs to another hub is set aside with its ack, never deleted, and a new one begins with what is true now; nothing of the old
    /// one reaches this hub. `follows(from)` says whether the owner signed that the hub with the CA `from` went on as this one (a
    /// takeover, ADR-0086): then the log goes on. The hub itself is never asked.
    ///
    /// An error means: do not dial (the old log could not be set aside, or whose it is cannot be read or written down).
    ///
    /// A log without a fingerprint beside it (from a version before this) is taken as this hub's: nothing is set aside.
    pub fn belong_to(&self, ca_pem: &str, follows: impl FnOnce(&str) -> bool) -> io::Result<()> {
        // No CA at all (a `ws://` hub of a local test): there is nothing to tell hubs apart by.
        let Some(ca) = crate::hub_record::fingerprints(ca_pem).into_iter().next() else {
            return Ok(());
        };
        let mut hub = self.hub.lock().unwrap_or_else(|e| e.into_inner());
        // What this start said before the file could be read may name a card it must not, so that log is not sent either.
        let mut anew = false;
        if hub.unread {
            hub.read()?;
            hub.unread = false;
            anew = !hub.cards.is_empty();
        }
        let mut began = false;
        match hub.known.clone() {
            Some(known) if known == ca && !anew => {}
            None => hub.owed = Owed::Later,
            Some(known) if known != ca && !anew && follows(&known) => {
                crate::log_line!(
                    "events: the hub was taken over, signed by its owner; the event log goes on"
                );
                hub.owed = Owed::Later;
            }
            Some(known) => {
                let finished = self.finished_cards.get().map(|f| f()).unwrap_or_default();
                if let Err(e) = self.begin_anew(&known) {
                    hub.unread |= anew;
                    return Err(e);
                }
                if known != ca {
                    hub.cards = finished.into_iter().collect();
                }
                hub.owed = Owed::First;
                began = true;
            }
        }
        hub.known = Some(ca);
        let mut written = Ok(());
        if hub.owed != Owed::Nothing {
            match hub.write() {
                Ok(()) => hub.owed = Owed::Nothing,
                Err(e) => {
                    crate::log_line!("events: whose log this is could not be written down: {e}");
                    if hub.owed == Owed::First {
                        written = Err(e);
                    }
                }
            }
        }
        drop(hub);
        if began {
            self.announce();
        }
        written
    }

    /// ADR-0212: whether the hub hears of this change of a card or a flow. One finished before the log began is not said, however often
    /// the whole board is stated, until the card is opened again or the flow is in force again: from then on it is one like the others.
    fn says_card(&self, body: &Body) -> bool {
        use v1::local_task_board_changed::Task;
        // The board's team goes along as it stands: this is the one place that decides it.
        let (id, says, gone) = match body {
            Body::LocalTaskBoardChanged(change) => match &change.task {
                Some(Task::Upsert(row)) => (row.task_id.clone(), !row.done, false),
                Some(Task::RemoveTaskId(id)) => (id.clone(), false, true),
                None => return true,
            },
            Body::FlowChanged(change) => {
                let on = matches!(
                    change.state(),
                    v1::FlowState::Enabled | v1::FlowState::BudgetSpent
                );
                (crate::mesh_server::flow_id(&change.flow_sha256), on, false)
            }
            _ => return true,
        };
        let mut hub = self.hub.lock().unwrap_or_else(|e| e.into_inner());
        if !hub.cards.contains(&id) {
            return true;
        }
        if says || gone {
            hub.cards.remove(&id);
            // Kept only for the next start. What cannot be written now is written with the next change, or before the next dial.
            if hub.write().is_err() && hub.owed == Owed::Nothing {
                hub.owed = Owed::Later;
            }
        }
        says
    }

    /// ADR-0212: where [`belong_to`](Self::belong_to) learns which cards and flows are finished when another hub's log begins. Set
    /// once.
    pub(crate) fn set_finished_cards(&self, cards: FinishedCards) {
        let _ = self.finished_cards.set(cards);
    }

    /// The log of the hub whose CA was `known` set aside, and a new one in its place. On an error the old one goes on.
    fn begin_anew(&self, known: &str) -> io::Result<()> {
        let secs = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_or(0, |d| d.as_secs());
        // A file that holds no fingerprint names no hub, so it is not this one's either; what it holds is never part of a name.
        let label = if known.len() == 64 && known.bytes().all(|b| b.is_ascii_hexdigit()) {
            known
        } else {
            "unknown"
        };
        self.flush_all_usage();
        let _one = self.acking.lock().unwrap_or_else(|e| e.into_inner());
        let mut log = self.log.lock().unwrap_or_else(|e| e.into_inner());
        // t-13332: what waits for room is the old log's too, and goes nowhere else.
        if log.unwritten() > 0 {
            let _ = log.write_waiting();
            if !log.nothing_waits() {
                return Err(io::ErrorKind::StorageFull.into());
            }
            let _ = log.take_lost();
        }
        let _ = log.sync();
        let path = log.begin_anew(label, secs)?;
        self.life.fetch_add(1, Ordering::AcqRel);
        self.last_online.store(0, Ordering::Release);
        self.ack_unkept.store(false, Ordering::Relaxed);
        drop(log);
        // What an announcement would say again of the time before.
        {
            let mut reported = self.reported.lock().unwrap_or_else(|e| e.into_inner());
            reported.resolved.clear();
            reported.exits.clear();
        }
        *self.ended_before.lock().unwrap_or_else(|e| e.into_inner()) = None;
        crate::log_line!(
            "events: this machine belongs to another hub now; its event log so far is kept as {} and a new one begins",
            path.display()
        );
        Ok(())
    }

    /// ADR-0212: which log this is, for [`ack_of`](Self::ack_of).
    pub(crate) fn life(&self) -> u64 {
        self.life.load(Ordering::Acquire)
    }

    /// The present part of an announcement (see [`announce`](Self::announce) and [`resync`](Self::resync)): the folders this node
    /// registered, the devices it last said it trusts (F2041), then every agent in `views` that is running, in the order a launch
    /// reports it, then `waiting` approvals. For [`Announce::Present`] also every agent in `views` that ended (`AgentExited` with the last exit code recorded for it, or the
    /// stop convention `i32::MIN`, and `TerminalClosed` if it had a terminal) and the last [`RESOLVED_KEPT`] resolved approvals.
    /// The callers' locks are already released: `views` and `waiting` are copies. The node passes no `waiting` and records its
    /// waiting approvals after this, under the queue's lock (see `node_announcer`): a copy can hold a request decided since.
    pub fn announce_present(
        &self,
        views: &[AgentView],
        waiting: &[crate::approvals::Pending],
        how: Announce,
    ) {
        let known = self
            .reported
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .clone();
        for w in known.workspaces.values() {
            self.restate(Body::WorkspaceRegistered(w.clone()));
        }
        // F2041: the devices this machine trusts. The hub keeps the last set it got (a `NodeOnline` does not clear it), and the node says
        // it again only when it changes: one lost with the rest would stay wrong in every window until then.
        {
            let last = self.trusted.lock().unwrap_or_else(|e| e.into_inner());
            if let Some(t) = &*last {
                self.restate(Body::NodeTrustedDevices(t.clone()));
            }
        }
        // ADR-0041 Amendment C (t-3922): how this machine gates typing, restated as the trusted devices are, so one lost with the rest
        // is not wrong until the next change.
        {
            let last = self.typing.lock().unwrap_or_else(|e| e.into_inner());
            if let Some(t) = &*last {
                self.restate(Body::NodeTyping(t.clone()));
            }
        }
        self.restate_standby_ready();
        {
            let github = self.github.lock().unwrap_or_else(|e| e.into_inner());
            for report in github.values() {
                self.restate(Body::GithubStateReported(report.clone()));
            }
        }
        // ADR-0212: an agent that had ended before this log began is none of this hub's.
        let ended_before = {
            let mut ended = self.ended_before.lock().unwrap_or_else(|e| e.into_inner());
            ended
                .get_or_insert_with(|| {
                    let ended = views.iter().filter(|v| !v.running);
                    ended.map(|v| v.id.as_str().to_string()).collect()
                })
                .clone()
        };
        for v in views {
            let id = v.id.as_str();
            if !v.running {
                if how == Announce::Present && !ended_before.contains(id) {
                    let offer = self.ledger.get().and_then(|l| l.restart_offer(id));
                    let pause = self.pause_of(id);
                    self.restate(Body::AgentExited(v1::AgentExited {
                        agent_id: id.to_string(),
                        exit_code: known.exits.get(id).copied().unwrap_or(i32::MIN),
                        restartable: offer.is_some(),
                        resumable: offer == Some(true) && v.resumable_kind,
                        paused: pause.is_some(),
                        pause_id: pause.unwrap_or_default(),
                    }));
                    if known.terminals.contains(id) {
                        self.restate(Body::TerminalClosed(v1::TerminalClosed {
                            terminal_id: crate::control::terminal_id_of(&v.id),
                        }));
                    }
                }
                continue;
            }
            if v.directory {
                if let Some(ws) = known.bound.get(id) {
                    self.restate(Body::AgentWorkspaceBound(v1::AgentWorkspaceBound {
                        agent_id: id.to_string(),
                        workspace_id: ws.clone(),
                    }));
                }
            }
            // ADR-0104: this node announced the process that runs now under this id before (its start, a resume or a take-up), so the
            // hub keeps the counters it summed for it.
            self.agent_up(v, known.sessions.get(id), false, true);
            // `AgentStarted` leaves the hub with no session options: what an adapter agent last reported of its session follows it
            // (#932: a kept agent's adapter does not report it again by itself).
            if let Some(ledger) = self.ledger.get() {
                for b in ledger.kept_session(id).bodies() {
                    self.restate(b);
                }
            }
        }
        for p in known.pauses {
            self.restate(Body::AgentsPauseChanged(p));
        }
        if how == Announce::Present {
            for r in known.resolved {
                self.restate(Body::ApprovalResolved(r));
            }
        }
        for p in waiting {
            self.approval_requested(p);
        }
    }

    /// ADR-0079/0093: an agent the holder kept running, taken up by this node at its start. The node's `NodeOnline` told the hub that
    /// everything it ran before is gone, so the agent is said up again after it (started, its state, its session if known, its terminal
    /// if it has one), as an announcement says it. Re-stated: the ledger already holds the agent and took it back (`Ledger::reclaim`).
    /// What an adapter agent last reported of its session follows from the supervisor (`Supervisor::session_events`, #932).
    /// ADR-0104: its `AgentStarted` says `same_process`, so the hub keeps the counters it summed for it before the node restarted.
    pub fn agent_taken_up(&self, view: &AgentView, session: Option<&String>) {
        self.agent_up(view, session, false, true);
    }

    /// An agent in `view` is up: started, its state, its session if known, and its terminal if it has one. `learn` false: an
    /// announcement re-stating it from a copy of the supervisor's list (see [`restate`](Self::restate)). `same_process` (ADR-0104):
    /// this re-states a process this node announced before under this id (a take-up or an announcement); never for a new start, a
    /// resume or a restart after a crash, whose counters start again from 0.
    pub(super) fn agent_up(
        &self,
        view: &AgentView,
        session: Option<&String>,
        learn: bool,
        same_process: bool,
    ) {
        let agent = view.id.as_str();
        let record = |body| self.record_as(body, learn);
        // ADR-0119 decision 10: a helper another machine asked for keeps naming it through a restart, a resume or a take-up (the
        // ledger kept it from its first start). The ledger's lock is taken alone.
        let kept = self.ledger.get().and_then(|l| l.get(agent));
        let (parent_node_id, parent_node_agent_id) = kept
            .as_ref()
            .map(|e| (e.parent_node_id.clone(), e.parent_node_agent_id.clone()))
            .unwrap_or_default();
        // ADR-0122 decision 7: a run the holder kept is taken up before this node's shared items are open; it was given what its
        // start said, and not given what it said it was not (Amendment B decision 7), which the ledger kept.
        let shared_items = match (self.shared.get(), kept) {
            (None, Some(e)) if same_process => ledger_started_with(&e),
            _ => self.shared_given(agent),
        };
        // t-577: a run this node launched says its own level; one taken up (the same process, ADR-0104) says what the node before
        // it wrote in the ledger. Nothing else falls back, so a fresh launch never re-states an earlier run's level.
        let launched = view.confinement.map(str::to_string).or_else(|| {
            if !same_process {
                return None;
            }
            self.ledger
                .get()
                .and_then(|l| l.get(agent))
                .and_then(|e| e.confinement)
        });
        let (confinement, confinement_on_restart) =
            crate::launch_options::confinement_words(launched.as_deref(), view.confinement_next);
        // ADR-0134 decision 4 (M3.10): the account the run started with; one taken up says what the node before it wrote.
        let account_id = view
            .account
            .clone()
            .or_else(|| {
                if !same_process {
                    return None;
                }
                self.ledger
                    .get()
                    .and_then(|l| l.get(agent))
                    .and_then(|e| e.account)
            })
            .unwrap_or_default();
        record(Body::AgentStarted(v1::AgentStarted {
            account_id,
            confinement,
            confinement_on_restart,
            shared_items,
            launch_settings: settings_of(&view.launch_settings),
            run_id: view.run_id.map(Vec::from).unwrap_or_default(),
            first_run_id: Vec::new(),
            // ADR-0170: a re-stated agent keeps the grant it was started under, as the ledger kept it.
            // t-5916: as the ledger kept it from the start an agent asked for.
            parent_run_id: self
                .ledger
                .get()
                .and_then(|l| l.get(agent))
                .and_then(|e| e.parent_run)
                .map(Vec::from)
                .unwrap_or_default(),
            start_grant_id: self
                .ledger
                .get()
                .and_then(|l| l.get(agent))
                .map(|e| e.start_grant_id)
                .unwrap_or_default(),
            agent_id: agent.into(),
            project_id: view.project.clone(),
            node_id: self.producer.clone(),
            kind: view.kind.clone(),
            worktree_id: if view.directory {
                String::new()
            } else {
                view.worktree.to_string_lossy().into_owned()
            },
            level: match view.level {
                agora_core::IntegrationLevel::L0Generic => v1::IntegrationLevel::L0Generic,
                agora_core::IntegrationLevel::L1Manifest => v1::IntegrationLevel::L1Manifest,
                agora_core::IntegrationLevel::L2Acp => v1::IntegrationLevel::L2Acp,
                agora_core::IntegrationLevel::L3Adapter => v1::IntegrationLevel::L3Adapter,
            } as i32,
            parent_agent_id: view
                .parent
                .as_ref()
                .map(|p| p.as_str().to_string())
                .unwrap_or_default(),
            same_process,
            launch_options: view.launch_options.clone(),
            skips_permissions: view.skips_permissions,
            resume_permission_reason: view.resume_permission_reason.map(str::to_owned),
            grant_id: String::new(),
            parent_node_id,
            parent_node_agent_id,
            kept: crate::launch_options::kept_word(Some(view.held)),
        }));
        record(Body::AgentStateChanged(v1::AgentStateChanged {
            agent_id: agent.into(),
            state: proto_state(view.state) as i32,
            reported: view.reported,
        }));
        if let Some(session) = session {
            record(Body::AgentSessionReported(v1::AgentSessionReported {
                agent_id: agent.into(),
                session_id: session.clone(),
            }));
        }
        // ADR-0094: the hub cleared what runs inside a plain terminal on the `AgentStarted` above; said again while it runs.
        if let Some(kind) = &view.runs_inside {
            record(Body::AgentRunsInside(v1::AgentRunsInside {
                agent_id: agent.into(),
                kind: kind.clone(),
            }));
        }
        if view.terminal {
            record(Body::TerminalOpened(v1::TerminalOpened {
                terminal_id: crate::control::terminal_id_of(&view.id),
                node_id: self.producer.clone(),
                purpose: v1::TerminalPurpose::Agent as i32,
                agent_id: agent.into(),
            }));
        }
    }

    /// Job events contain only the public view. As for task titles, redact the
    /// free-form note before the event enters the durable log.
    pub(crate) fn report_job(&self, mut job: v1::JobChanged) {
        self.redact_task_text(&mut job.note, crate::jobs::MAX_NOTE);
        self.record(Body::JobChanged(job));
    }

    pub(super) fn record(&self, body: Body) {
        self.record_as(body, true);
    }

    /// F870: an announcement re-states what this node recorded before, from a copy of the supervisor's list taken before it records
    /// (the supervision tick records meanwhile). It goes to the log for the hub, but the session ledger, which learned every fact it
    /// re-states when it happened, does not learn from it: a stale copy would end a restarted agent there, or bring back a finished one.
    pub(super) fn restate(&self, body: Body) {
        self.record_as(body, false);
    }

    pub(super) fn record_as(&self, body: Body, learn: bool) {
        let body = self.redact_body(body);
        let ended = match &body {
            // Gathered for a few seconds and logged as one (see `crate::usage_merge`).
            Body::AgentUsageReported(u) => {
                let back = self
                    .usage
                    .lock()
                    .unwrap_or_else(|e| e.into_inner())
                    .add(now_ms(), u.clone());
                if let Some(u) = back {
                    self.write(Body::AgentUsageReported(u));
                }
                return;
            }
            Body::AgentExited(e) => Some(e.agent_id.clone()),
            Body::AgentInterrupted(e) => Some(e.agent_id.clone()),
            _ => None,
        };
        // An agent that ended: what it used is logged before its end.
        if let Some(agent) = ended {
            let gathered = self
                .usage
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .take_agent(&agent);
            for u in gathered {
                self.write(Body::AgentUsageReported(u));
            }
        }
        self.write_as(body, learn);
    }

    /// Logs the usage reports whose gathering window has passed. Called on every supervision tick.
    /// ADR-0064: a worktree the node made was removed (by its own clean-up or a person's), said under each id it may be known by
    /// (`crate::workspaces::removed_ids`).
    pub fn worktree_removed(&self, path: &Path, root: &Path) {
        for worktree_id in crate::workspaces::removed_ids(path, root) {
            self.record(Body::WorktreeRemoved(v1::WorktreeRemoved { worktree_id }));
        }
    }

    /// ADR-0190 Amendment A: `agent`'s run `run` in host mode said its provider, model or effort (`said`, already checked). What it
    /// runs now is recorded at once, or when its gap has passed ([`Self::flush_host_values`]).
    pub fn host_values(
        &self,
        agent: &AgentId,
        run: Option<[u8; 16]>,
        said: crate::host_values::Said<'_>,
    ) {
        let now = self
            .host_values
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .said(agent.as_str(), run, said, std::time::Instant::now());
        if let Some(values) = now {
            self.record_host_values(agent.as_str(), &values);
        }
    }

    /// ADR-0190 Amendment A: records the host values whose gap has passed. Called on every supervision tick.
    pub fn flush_host_values(&self) {
        let due = self
            .host_values
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .due(std::time::Instant::now());
        for (agent, values) in due {
            self.record_host_values(&agent, &values);
        }
    }

    /// ADR-0190 Amendment A point 3: what a host-mode run runs, as the session events the window already reads: the model as
    /// `AgentSessionOptions.current_model` (no modes, no models listed), the effort and the provider as `AgentSessionConfig` options
    /// `effort` (`THOUGHT_LEVEL`) and `provider` (`MODEL_CONFIG`), with no choices and no names (the window labels them). A value not
    /// known now is an empty model, or no option.
    fn record_host_values(&self, agent: &str, values: &crate::host_values::Values) {
        self.record(Body::AgentSessionOptions(v1::AgentSessionOptions {
            agent_id: agent.to_string(),
            current_model: values.model.clone(),
            ..Default::default()
        }));
        let option = |id: &str, category: v1::SessionConfigCategory, current: &str| {
            (!current.is_empty()).then(|| v1::SessionConfigOption {
                id: id.to_string(),
                category: category as i32,
                r#type: v1::SessionConfigType::Select as i32,
                current: current.to_string(),
                ..Default::default()
            })
        };
        let options = [
            option(
                "effort",
                v1::SessionConfigCategory::ThoughtLevel,
                &values.effort,
            ),
            option(
                "provider",
                v1::SessionConfigCategory::ModelConfig,
                &values.provider,
            ),
        ]
        .into_iter()
        .flatten()
        .collect();
        self.record(Body::AgentSessionConfig(v1::AgentSessionConfig {
            agent_id: agent.to_string(),
            options,
        }));
    }

    pub fn flush_usage(&self) {
        let due = self
            .usage
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .due(now_ms());
        for u in due {
            self.write(Body::AgentUsageReported(u));
        }
    }

    /// F519060: how many events wait for room in the log (a full disk).
    pub(crate) fn unwritten_events(&self) -> u64 {
        self.log
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .unwritten()
    }

    /// F519060: logs the usage still being gathered for these agents, due or not, before what was read of their files is kept.
    pub fn flush_usage_of(&self, agents: &[String]) {
        let taken: Vec<_> = {
            let mut usage = self.usage.lock().unwrap_or_else(|e| e.into_inner());
            agents.iter().flat_map(|a| usage.take_agent(a)).collect()
        };
        for u in taken {
            self.write(Body::AgentUsageReported(u));
        }
    }

    /// Logs all the usage still being gathered, due or not (a node that stops, ADR-0104 O2).
    pub fn flush_all_usage(&self) {
        let rest = self
            .usage
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .take_all();
        for u in rest {
            self.write(Body::AgentUsageReported(u));
        }
    }

    pub(super) fn write(&self, body: Body) {
        self.write_as(body, true);
    }

    pub(super) fn write_as(&self, body: Body, learn: bool) {
        let known = if learn {
            Known::Learned
        } else {
            Known::Restated
        };
        // A full disk must never stop agents: what it refuses waits for room (`EventLog`).
        let _ = self.try_write_as(body, known, true);
    }

    /// `keep`: an event the disk refuses waits for room; otherwise it is an error, and the caller's to give again. Whether it was
    /// written (or waits for room): a registration that [`Known`] leaves out is not.
    fn try_write_as(&self, body: Body, known: Known, keep: bool) -> io::Result<bool> {
        self.try_write_at(body, known, keep, now_ms())
    }

    /// [`Self::try_write_as`] for a fact of the time `at_ms`.
    fn try_write_at(
        &self,
        mut body: Body,
        known: Known,
        keep: bool,
        at_ms: u64,
    ) -> io::Result<bool> {
        if let Some(ledger) = self.ledger.get().filter(|_| known == Known::Learned) {
            ledger.observe(&body, now_ms());
        }
        // ADR-0155 (supplement, field 40): the first run is what the ledger kept from the agent's first start, read after it learned
        // this start, so a fresh agent's first `AgentStarted` already says it and a restart, resume, take-up or re-statement repeats
        // it unchanged. Never taken from the event itself: an entry from an older ledger (or no ledger) leaves it empty.
        if let Body::AgentStarted(started) = &mut body {
            started.first_run_id = self
                .ledger
                .get()
                .and_then(|l| l.get(&started.agent_id))
                .and_then(|e| e.first_run)
                .map(Vec::from)
                .unwrap_or_default();
        }
        let online = matches!(body, Body::NodeOnline(_));
        let started = match &body {
            Body::AgentStarted(e) => Some(AgentId::new(&e.agent_id)),
            _ => None,
        };
        // ADR-0212: one that had ended before this log began and runs again is this hub's from here on.
        if let Some(agent) = &started {
            if let Some(ended) = &mut *self.ended_before.lock().unwrap_or_else(|e| e.into_inner()) {
                ended.remove(agent.as_str());
            }
        }
        let mut log = self.log.lock().unwrap_or_else(|e| e.into_inner());
        // Only the few kinds a resync announcement repeats take this lock; every other event goes straight to the log.
        // t-17991: they are noted under the log's lock, in the same step as their write, so the log says them in the order the node
        // knew them. A folder's registration restated by an announcement is the one known now, not the copy the announcement took
        // before: a count or a branch the Git watcher recorded since is never put back. A folder removed since is not said again.
        // A branch repair takes the registration known now and changes only its branch; one for a folder removed since, or already on
        // that branch, records nothing.
        if Reported::keeps(&body) {
            let mut reported = self.reported.lock().unwrap_or_else(|e| e.into_inner());
            let taken = match (&body, known) {
                (Body::WorkspaceRegistered(w), Known::Restated) => {
                    Some(reported.workspaces.get(&w.workspace_id).cloned())
                }
                (Body::WorkspaceRegistered(w), Known::Branch) => Some(
                    reported
                        .workspaces
                        .get(&w.workspace_id)
                        .filter(|now| now.branch != w.branch)
                        .map(|now| v1::WorkspaceRegistered {
                            branch: w.branch.clone(),
                            ..now.clone()
                        }),
                ),
                // t-18240 (t-17991 follow-up): a restated binding for a folder removed since the announcement copied `reported`
                // records nothing and does not put the gone folder back into `reported.bound`.
                (Body::AgentWorkspaceBound(b), Known::Restated)
                    if !reported.workspaces.contains_key(&b.workspace_id) =>
                {
                    return Ok(false);
                }
                _ => None,
            };
            match taken {
                Some(Some(now)) => {
                    body = Body::WorkspaceRegistered(now);
                    if known == Known::Branch {
                        reported.note(&body);
                    }
                }
                Some(None) => return Ok(false),
                None => reported.note(&body),
            }
        }
        // The session ledger learns a branch repair once it is decided, after the write. A registration with another branch recorded in
        // between would be learned first and then overwritten by this one, and the ledger would keep the older branch until the folder's
        // next branch change or start; only the Git watcher and a start write branches (agent-36).
        let learn_after = (known == Known::Branch).then(|| body.clone());
        let mut ev = v1::Event {
            producer_id: self.producer.clone(),
            seq: 0,
            at_ms,
            body: Some(body),
        };
        // t-13332: what waits for room goes before it.
        let mut logged = Vec::new();
        if !log.nothing_waits() {
            let waited = log.write_waiting();
            logged = self.note_written(&waited);
        }
        let recorded = if log.nothing_waits() {
            log.write(&mut ev)
        } else {
            Err(io::ErrorKind::StorageFull.into())
        };
        let recorded = match recorded {
            Ok(seq) => {
                if online {
                    self.last_online.store(seq, Ordering::Release);
                }
                logged.extend(started);
                Ok(true)
            }
            Err(e) if keep => {
                log.keep(ev, &e);
                Ok(true)
            }
            Err(e) => Err(e),
        };
        drop(log);
        if let (Some(body), Some(ledger), Ok(true)) = (&learn_after, self.ledger.get(), &recorded) {
            ledger.observe(body, now_ms());
        }
        // t-10646: noted once the start is in the log, so a value the feeds tell after taking it comes after the start.
        if !logged.is_empty() {
            self.started
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .extend(logged);
            // t-11594: a start clears what the hub keeps of the agent's browsers.
            self.browsers_again.store(true, Ordering::Release);
        }
        recorded
    }

    /// Notes the last `NodeOnline` among events that waited and are written now (called with `log` held), and gives the agents whose
    /// start is among them.
    fn note_written(&self, written: &[(u64, v1::Event)]) -> Vec<AgentId> {
        let mut started = Vec::new();
        for (seq, ev) in written {
            match &ev.body {
                Some(Body::NodeOnline(_)) => self.last_online.store(*seq, Ordering::Release),
                Some(Body::AgentStarted(e)) => started.push(AgentId::new(&e.agent_id)),
                _ => {}
            }
        }
        started
    }

    /// t-13332: writes what waits for room on the disk, when there is some (called on every supervision tick). When some had to go for
    /// the bound, says afresh what is true now once the rest is written. Returns whether events still wait (under the same lock).
    pub fn write_waiting(&self) -> bool {
        let mut log = self.log.lock().unwrap_or_else(|e| e.into_inner());
        if log.unwritten() == 0 {
            return false;
        }
        let written = log.write_waiting();
        let started = self.note_written(&written);
        let afresh = log.take_lost();
        let still_waiting = log.unwritten() > 0;
        drop(log);
        if !started.is_empty() {
            self.started
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .extend(started);
        }
        if afresh {
            self.announce();
        }
        still_waiting
    }

    /// t-10646: the agents whose `AgentStarted` was logged since the last call, for [`forget_started`](super::workers::forget_started).
    pub(super) fn take_started(&self) -> std::collections::BTreeSet<AgentId> {
        std::mem::take(&mut *self.started.lock().unwrap_or_else(|e| e.into_inner()))
    }

    pub fn agent_started(
        &self,
        agent: &AgentId,
        project: &str,
        node: &str,
        worktree: &str,
        kind: &str,
    ) {
        self.agent_started_by(agent, project, node, worktree, kind, "");
    }

    /// [`Self::agent_started`] for a helper another agent started (ADR-0057); `parent` is empty when the user started it.
    pub fn agent_started_by(
        &self,
        agent: &AgentId,
        project: &str,
        node: &str,
        worktree: &str,
        kind: &str,
        parent: &str,
    ) {
        let none = crate::launch_options::LaunchChoice::default();
        self.agent_started_with(
            agent, project, node, worktree, kind, parent, &none, None, None,
        );
    }

    /// [`Self::agent_started_by`] with the launch options the agent was started with (ADR-0059).
    #[allow(clippy::too_many_arguments)]
    pub(super) fn agent_started_with(
        &self,
        agent: &AgentId,
        project: &str,
        node: &str,
        worktree: &str,
        kind: &str,
        parent: &str,
        launch: &crate::launch_options::LaunchChoice,
        run_id: Option<[u8; 16]>,
        remote: Option<&RemoteParent>,
    ) {
        self.record(Body::AgentStarted(v1::AgentStarted {
            account_id: launch.account.clone(),
            confinement: launch.confinement.clone(),
            confinement_on_restart: launch.confinement_on_restart.clone(),
            shared_items: self.shared_given(agent.as_str()),
            launch_settings: settings_of(&launch.settings),
            run_id: run_id.map(Vec::from).unwrap_or_default(),
            first_run_id: Vec::new(),
            start_grant_id: launch.start_grant.clone(),
            parent_run_id: launch.parent_run.clone(),
            agent_id: agent.as_str().to_string(),
            project_id: project.to_string(),
            node_id: node.to_string(),
            worktree_id: worktree.to_string(),
            kind: kind.to_string(),
            level: v1::IntegrationLevel::L1Manifest as i32,
            parent_agent_id: parent.to_string(),
            same_process: false,
            launch_options: launch.ids.clone(),
            skips_permissions: launch.skips_permissions,
            resume_permission_reason: launch.resume_permission_reason.map(str::to_owned),
            grant_id: remote.map(|r| r.grant_id.clone()).unwrap_or_default(),
            parent_node_id: remote.map(|r| r.node.clone()).unwrap_or_default(),
            parent_node_agent_id: remote.map(|r| r.agent.clone()).unwrap_or_default(),
            kept: crate::launch_options::kept_word(launch.kept),
        }));
        // t-16620 v3: wake supervision immediately (outside Supervisor lock) so the new process
        // is recorded in the ledger without waiting for the idle cap.
        if let Some(w) = self.wake.get() {
            w.notify();
        }
    }

    /// Publish lifecycle and reported events using the supervisor's current process/session facts.
    pub fn supervisor_events(&self, events: &[SupervisorEvent], views: &[AgentView]) {
        for e in events {
            // ADR-0122: an agent that ended, gave up or was stopped (by any path: the tick, a stop command) loses its file of shared
            // servers, which may hold secrets, and its skills. One that exits to be restarted keeps them: the restart is launched with
            // the same arguments, which name them.
            if let SupervisorEvent::Exited { agent, .. }
            | SupervisorEvent::GaveUp { agent, .. }
            | SupervisorEvent::Stopped { agent, .. } = e
            {
                let restarts =
                    matches!(e, SupervisorEvent::Exited { .. }) && starts_again(events, agent);
                if !restarts {
                    self.agent_files_go(agent.as_str());
                }
            }
            match e {
                SupervisorEvent::ImagesRead { agent, files } => {
                    if let Some(store) = self.attachments.get() {
                        store.free(agent.as_str(), files);
                    }
                }
                SupervisorEvent::Started { agent } | SupervisorEvent::Resumed { agent, .. } => {
                    if let Some(view) = views.iter().find(|v| v.id == *agent) {
                        self.agent_up(view, None, true, false);
                    }
                }
                SupervisorEvent::SessionReported { agent, session } => {
                    self.record(Body::AgentSessionReported(v1::AgentSessionReported {
                        agent_id: agent.as_str().into(),
                        session_id: session.clone(),
                    }));
                }
                // ADR-0094: the kind of the program a person runs by hand in a plain terminal, or that it ended.
                SupervisorEvent::RunsInside { agent, kind } => {
                    self.record(Body::AgentRunsInside(v1::AgentRunsInside {
                        agent_id: agent.as_str().into(),
                        kind: kind.clone().unwrap_or_default(),
                    }));
                }
                SupervisorEvent::StateChanged {
                    agent,
                    state,
                    reported,
                } => {
                    self.record(Body::AgentStateChanged(v1::AgentStateChanged {
                        agent_id: agent.as_str().to_string(),
                        state: proto_state(*state) as i32,
                        reported: *reported,
                    }));
                }
                SupervisorEvent::Exited { agent, status } => {
                    // t-13524: one that is started again after a wait is not an end for the ledger (it says Restarting in the same tick).
                    let restarting = starts_again(events, agent);
                    self.record_exit(
                        agent,
                        exit_code(status),
                        !is_chat(views, agent),
                        kind_resumes(views, agent),
                        restarting,
                    );
                }
                // t-13524: giving up on an agent that waited for its restart ends it (one whose exit already ended it stays so).
                SupervisorEvent::GaveUp { agent, .. } => {
                    if let Some(ledger) = self.ledger.get() {
                        ledger.end_in_wait(agent.as_str(), false, now_ms());
                    }
                }
                // t-13524: a stop of one that waited for its restart said its exit then (nothing is said twice); the ledger ends it now.
                SupervisorEvent::Stopped {
                    agent,
                    already_ended: true,
                } => {
                    if let Some(ledger) = self.ledger.get() {
                        ledger.end_in_wait(agent.as_str(), true, now_ms());
                    }
                }
                SupervisorEvent::Adapter { agent, event } => match event {
                    AdapterEvent::Usage {
                        model,
                        input_tokens,
                        output_tokens,
                        cost_micros,
                        currency,
                        context_tokens,
                        context_window,
                        ..
                    } => self.record(Body::AgentUsageReported(v1::AgentUsageReported {
                        agent_id: agent.as_str().to_string(),
                        model: model.clone(),
                        input_tokens: *input_tokens,
                        output_tokens: *output_tokens,
                        // ADR-0058: the agent's own cost, only with a currency the hub can tell apart (three letters).
                        cost_micros: cost_micros.filter(|_| currency_code(currency).is_some()),
                        currency: currency_code(currency).unwrap_or_default(),
                        context_tokens: *context_tokens,
                        context_window: *context_window,
                    })),
                    // ADR-0058: the supervisor passes these on checked and bounded, and only when they changed.
                    AdapterEvent::Options { options, .. } => {
                        let list = |l: &[agora_adapters::host::SessionOption]| {
                            l.iter()
                                .map(|o| v1::SessionOption {
                                    id: o.id.clone(),
                                    name: o.name.clone(),
                                    description: o.description.clone(),
                                    skips_permissions: o.skips_permissions,
                                })
                                .collect()
                        };
                        self.record(Body::AgentSessionOptions(v1::AgentSessionOptions {
                            agent_id: agent.as_str().to_string(),
                            modes: list(&options.modes),
                            models: list(&options.models),
                            current_mode: options.current_mode.clone(),
                            current_model: options.current_model.clone(),
                        }));
                    }
                    // ADR-0090: the config options and the commands, checked and bounded by the supervisor, only when they changed.
                    AdapterEvent::Config { options, .. } => {
                        self.record(Body::AgentSessionConfig(v1::AgentSessionConfig {
                            agent_id: agent.as_str().to_string(),
                            options: options.iter().map(config_option).collect(),
                        }));
                    }
                    AdapterEvent::Commands { commands, .. } => {
                        self.record(Body::AgentCommands(v1::AgentCommands {
                            agent_id: agent.as_str().to_string(),
                            commands: commands
                                .iter()
                                .map(|c| v1::AgentCommand {
                                    name: c.name.clone(),
                                    description: c.description.clone(),
                                    input_hint: c.input_hint.clone(),
                                })
                                .collect(),
                        }));
                    }
                    AdapterEvent::SessionReported {
                        native_session_id, ..
                    } => self.record(Body::AgentSessionReported(v1::AgentSessionReported {
                        agent_id: agent.as_str().to_string(),
                        session_id: native_session_id.clone(),
                    })),
                    // Approval requests go through the node's approvals queue (see `Node`), chat and log lines
                    // are not part of the event log.
                    _ => {}
                },
                SupervisorEvent::Stopped {
                    agent,
                    already_ended: false,
                } => {
                    // Stopped on request: the exit code is not known (same convention as the terminal exit frame). One whose process
                    // had ended already (a restart was pending) said its exit and its terminal's close then: nothing is said twice.
                    self.record_exit(
                        agent,
                        crate::ledger::STOPPED_ON_REQUEST,
                        !is_chat(views, agent),
                        kind_resumes(views, agent),
                        false,
                    );
                }
                _ => {}
            }
        }
    }

    /// A request that waits, raised now or said again: its event carries the time it was asked, so that it keeps its age and its place
    /// among the others when the node connects anew.
    pub fn approval_requested(&self, p: &crate::approvals::Pending) {
        let now = now_ms();
        // Unknown, or a clock that was set back since: now.
        let asked = match p.requested_ms {
            0 => now,
            at => at.min(now),
        };
        let body = self.redact_body(Body::ApprovalRequested(v1::ApprovalRequested {
            approval_id: p.id.clone(),
            agent_id: p.agent_id.clone(),
            action: p.action.clone(),
            detail: p.detail.clone(),
            expires_at_ms: p.expires_ms,
            scopes: p.offer.scopes(),
            always_label: p
                .offer
                .always
                .as_ref()
                .map(|a| a.label.clone())
                .unwrap_or_default(),
            always_option_id: p
                .offer
                .always
                .as_ref()
                .map(|a| a.option_id.clone())
                .unwrap_or_default(),
            // ADR-0028 Amendment A: every single decision is verified over `agora-approval-v2` here (v1 too, unless the policy
            // requires v2). The start, skip and remote-start cards have domains of their own and never read it.
            signed_detail: true,
        }));
        // As every record: what a full disk refuses waits for room.
        let _ = self.try_write_at(body, Known::Learned, true, asked);
    }

    pub fn approval_resolved(&self, approval_id: &str, approved: bool, signer_device_id: &str) {
        self.start_resolved(approval_id, approved, signer_device_id, 0, false);
    }

    /// ADR-0101: a person's decision on an adapter's request was delivered "always": the audit record says so, and, when `holder` is
    /// the agent whose current process was given it, the agent's `AgentAlwaysAllowed` follows (the hub derives the "Asks less" chip
    /// from it; the session ledger keeps it for a kept agent). `None`: the process it was delivered to was replaced meanwhile (Codex
    /// review of PR #1007), so nothing is said about the agent's current process.
    pub fn approval_resolved_always(
        &self,
        holder: Option<&AgentId>,
        approval_id: &str,
        action: &str,
        signer_device_id: &str,
    ) {
        self.record(Body::ApprovalResolved(v1::ApprovalResolved {
            approval_id: approval_id.to_string(),
            approved: true,
            signer_device_id: signer_device_id.to_string(),
            scope: v1::ApprovalScope::Always as i32,
            ..Default::default()
        }));
        let Some(agent) = holder else {
            return;
        };
        self.record(Body::AgentAlwaysAllowed(v1::AgentAlwaysAllowed {
            agent_id: agent.as_str().to_string(),
            approval_id: approval_id.to_string(),
            action: crate::approvals::card_text(action, crate::approvals::MAX_ALWAYS_LABEL_CHARS),
            signer_device_id: signer_device_id.to_string(),
            at_ms: now_ms(),
        }));
    }

    /// The decision on an `agent.start` request (ADR-0057), with the grant that was signed.
    pub fn start_resolved(
        &self,
        approval_id: &str,
        approved: bool,
        signer_device_id: &str,
        helper_grant: u32,
        helpers_may_start: bool,
    ) {
        self.record(Body::ApprovalResolved(v1::ApprovalResolved {
            approval_id: approval_id.to_string(),
            approved,
            signer_device_id: signer_device_id.to_string(),
            helper_grant,
            helpers_may_start,
            // ADR-0101: a person's decision is a single answer here; a request nobody decided has no scope.
            scope: if signer_device_id.is_empty() {
                v1::ApprovalScope::Unspecified as i32
            } else {
                v1::ApprovalScope::Once as i32
            },
        }));
    }

    /// ADR-0210: the pause that stopped this agent, or stops it now: its mark is in the ledger before its process ends.
    fn pause_of(&self, agent: &str) -> Option<String> {
        let entry = self.ledger.get().and_then(|l| l.get(agent))?;
        entry.pause.map(|p| p.id)
    }

    /// `kind_resumes`: the agent's kind can continue a session of its own (ADR-0060 Amendment C: what its exit offers a person).
    pub(crate) fn record_exit(
        &self,
        agent: &AgentId,
        exit_code: i32,
        terminal: bool,
        kind_resumes: bool,
        restarting: bool,
    ) {
        if terminal
            && self
                .ledger
                .get()
                .is_some_and(|l| l.defer_restart_exit(agent.as_str(), exit_code))
        {
            return;
        }
        let offer = self
            .ledger
            .get()
            .and_then(|l| l.restart_offer(agent.as_str()));
        let pause = self.pause_of(agent.as_str());
        let exited = Body::AgentExited(v1::AgentExited {
            agent_id: agent.as_str().into(),
            exit_code,
            restartable: offer.is_some(),
            resumable: offer == Some(true) && kind_resumes,
            paused: pause.is_some(),
            pause_id: pause.unwrap_or_default(),
        });
        // t-13524 (F518835): an agent the node starts again after a wait stays a running one in the ledger (its process fields go), so a
        // node that stops inside the wait offers it to Resume; the hub hears its exit as before.
        if restarting {
            if let Some(ledger) = self.ledger.get() {
                ledger.crash_wait(agent.as_str(), now_ms());
            }
            self.record_as(exited, false);
        } else {
            self.record(exited);
        }
        if terminal {
            self.record(Body::TerminalClosed(v1::TerminalClosed {
                terminal_id: crate::control::terminal_id_of(agent),
            }));
        }
    }

    /// Right after a start's `AgentStarted`: the agent's session id (ADR-0060: one the node chose at launch, or one an adapter agent
    /// reported since) and what the supervisor already holds of an adapter agent's session (modes and models, config options, commands;
    /// `Supervisor::session_events`, as a taken-up agent's are said, #932). The tick records an agent's first reports itself and may do
    /// so before the start records `AgentStarted` (nearly always under a policy that refuses skipping, as the start waits for the tick's
    /// judgement first, P2-16). The hub and the window drop a report about an agent they do not know yet, so the window never offered
    /// that agent's Mode and Model menus (2026-12-08). Each report replaces the one before, so one said twice changes nothing; one the
    /// tick has not taken yet, it says after this. Shared by the control starts and a helper's start through the mesh
    /// ([`crate::spawn::Spawner`]), which both release the supervisor's lock before they record the start.
    pub fn say_session_after_start(
        &self,
        supervisor: &std::sync::Mutex<crate::supervisor::Supervisor>,
        id: &AgentId,
        launched: Option<&String>,
    ) {
        let (session, events, views, held) = {
            let sup = supervisor.lock().unwrap_or_else(|e| e.into_inner());
            // t-9709: a held adapter's state for the ledger, in the same pass as the rest.
            let held = sup.held_adapter_snapshot(id);
            let events = sup.session_events(id);
            let views = if events.is_empty() {
                Vec::new()
            } else {
                sup.list()
            };
            let session = sup
                .session_of(id)
                .or_else(|| sup.reported_session_of(id))
                .or_else(|| launched.cloned());
            (session, events, views, held)
        };
        // t-9709: recorded right after its `AgentStarted` (the caller recorded it), before the start answers: what the supervision tick
        // would write, so a node that goes before that tick leaves a held adapter the next node takes up rather than ends.
        if let (Some(ledger), Some(held)) = (self.ledger.get(), held) {
            super::workers::record_held_adapter(ledger, id, held);
        }
        if let Some(session) = &session {
            self.session_reported(id, session);
        }
        if !events.is_empty() {
            self.supervisor_events(&events, &views);
        }
    }

    /// t-13860: called right before a start is recorded: the ledger writes what the holder runs for `id` with that start
    /// ([`crate::ledger::Ledger::held_at_start`]). The supervisor's lock is let go before the ledger's is taken.
    pub fn held_at_start(
        &self,
        supervisor: &std::sync::Mutex<crate::supervisor::Supervisor>,
        id: &AgentId,
    ) {
        let Some(ledger) = self.ledger.get() else {
            return;
        };
        let start = supervisor
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .held_terminal_start(id);
        if let Some(start) = start {
            ledger.held_at_start(id.as_str(), start);
        }
    }

    /// The agent's own session id (ADR-0060: chosen by the node at its first launch, or read from its session file).
    pub fn session_reported(&self, agent: &AgentId, session: &str) {
        self.record(Body::AgentSessionReported(v1::AgentSessionReported {
            agent_id: agent.as_str().to_string(),
            session_id: session.to_string(),
        }));
    }

    /// ADR-0060: an agent the ledger holds as interrupted (it ran when the node last stopped). `resumable`: the node has its own session
    /// id and its kind can continue one.
    pub fn agent_interrupted(&self, e: &crate::ledger::Entry, resumable: bool) {
        self.record(Body::AgentInterrupted(e.interrupted_event(resumable)));
    }

    /// The node refused an agent's `agent_start` before asking anyone (ADR-0057). `detail`: the param that decided it (t-5916), empty
    /// when none.
    pub fn agent_start_refused(
        &self,
        agent: &AgentId,
        kind: &str,
        folder: &str,
        code: &str,
        detail: &str,
    ) {
        self.record(Body::AgentStartRefused(v1::AgentStartRefused {
            agent_id: agent.as_str().to_string(),
            kind: kind.to_string(),
            folder: folder.to_string(),
            code: code.to_string(),
            detail: detail.to_string(),
        }));
    }

    /// Appends already-built events (mesh activity for the audit log).
    pub fn record_bodies(&self, bodies: Vec<Body>) {
        for b in bodies {
            self.record(b);
        }
    }

    pub(super) fn record_local_board_bodies(&self, bodies: Vec<Body>) -> io::Result<()> {
        for body in bodies {
            if !self.says_card(&body) {
                continue;
            }
            self.try_write_as(self.redact_body(body), Known::Restated, false)?;
        }
        Ok(())
    }

    /// ADR-0155: a change of a team this node's board writes. The uplink sends it without its body to a hub that did not agree
    /// `team.v1` (`agora_protocol::gated_events`).
    #[allow(dead_code)] // Recorded by the team writer once the hub keeps teams (t-2125 slice 2b).
    pub(crate) fn team_changed(&self, change: v1::TeamChanged) {
        self.record(Body::TeamChanged(change));
    }

    pub(crate) fn github_state(&self, report: v1::GitHubStateReported) {
        let mut github = self.github.lock().unwrap_or_else(|e| e.into_inner());
        let key = report.project_id.clone();
        self.record(Body::GithubStateReported(report.clone()));
        github.insert(key, report);
    }

    pub(crate) fn github_delivery(&self, delivery: v1::GitHubDeliveryObserved) -> io::Result<()> {
        let mut log = self.log.lock().unwrap_or_else(|e| e.into_inner());
        let event = v1::Event {
            producer_id: self.producer.clone(),
            seq: log.next_seq(),
            at_ms: now_ms(),
            body: Some(Body::GithubDeliveryObserved(delivery)),
        };
        log.append(&event.encode_to_vec())?;
        log.sync()
    }

    pub(crate) fn github_delivery_refresh(&self, project: String) {
        self.github_pending
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .on_delivery(project);
        if let Some(worker) = self.github_thread.get() {
            worker.unpark();
        }
    }

    pub(crate) fn github_poller(&self, thread: std::thread::Thread) {
        let _ = self.github_thread.set(thread);
    }

    /// ADR-0172: the gh bindings in `github.toml` changed (a connect or a disconnect); the poller picks them up at once. `false`
    /// when no poller runs (`github.gh_read = off` at start).
    pub(crate) fn github_bindings_changed(&self) -> bool {
        let Some(worker) = self.github_thread.get() else {
            return false;
        };
        self.github_reload
            .store(true, std::sync::atomic::Ordering::Release);
        worker.unpark();
        true
    }

    pub(crate) fn github_reload_take(&self) -> bool {
        self.github_reload
            .swap(false, std::sync::atomic::Ordering::AcqRel)
    }

    /// A binding this machine no longer holds: the hub drops its summary (`GitHubPollState::Removed`).
    pub(crate) fn github_removed(&self, project_id: &str, repository_id: u64) {
        let mut github = self.github.lock().unwrap_or_else(|e| e.into_inner());
        let project_id = agora_core::fold_project_id(project_id).into_owned();
        let mut report = v1::GitHubStateReported {
            project_id: project_id.clone(),
            repository_id,
            ..Default::default()
        };
        report.set_state(v1::GitHubPollState::Removed);
        self.record(Body::GithubStateReported(report));
        github.remove(&project_id);
    }

    pub(crate) fn github_refresh(
        &self,
        poll: &v1::GitHubPollNow,
    ) -> Result<(), agora_protocol::Error> {
        use agora_protocol::{Error, ErrorCode};
        let invalid =
            |field: &str| Error::new(ErrorCode::ProtocolInvalidMessage).with("field", field);
        if poll.project_id.len() > 512 || poll.repository_id == 0 {
            return Err(invalid("project_id"));
        }
        if poll.requested_by.is_empty()
            || poll.requested_by.len() > 128
            || poll.requested_by.chars().any(char::is_control)
        {
            return Err(invalid("requested_by"));
        }
        let worker = self.github_thread.get().ok_or_else(|| {
            Error::new(ErrorCode::ProtocolCapabilityMissing)
                .with("capability", agora_protocol::handshake::GITHUB_TRACKING_V1)
        })?;
        let project = agora_core::fold_project_id(&poll.project_id);
        let bound = self.github.lock().unwrap_or_else(|e| e.into_inner());
        if !bound
            .get(project.as_ref())
            .is_some_and(|state| state.repository_id == poll.repository_id)
        {
            return Err(invalid("project_id"));
        }
        let mut pending = self
            .github_pending
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        if !pending.admit(&poll.requested_by, &project, Instant::now()) {
            return Err(Error::new(ErrorCode::RateLimited).with("limit", 1_i64));
        }
        worker.unpark();
        Ok(())
    }

    pub(crate) fn github_pending(&self) -> std::collections::BTreeSet<String> {
        self.github_pending
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .take()
    }

    /// The node announces itself; the hub marks it online.
    pub fn node_online(&self, node: &str) {
        self.node_online_with_runs(node, std::iter::empty());
    }

    pub(super) fn node_online_with_runs<'a>(
        &self,
        node: &str,
        views: impl Iterator<Item = &'a AgentView>,
    ) {
        let retained_agent_runs = views
            .filter(|v| {
                v.running && v.id.as_str().len() <= agora_protocol::MAX_RETAINED_AGENT_ID_BYTES
            })
            .filter_map(|v| {
                Some(v1::RetainedAgentRun {
                    agent_id: v.id.as_str().to_string(),
                    run_id: v.run_id?.to_vec(),
                })
            })
            .take(agora_protocol::MAX_RETAINED_AGENT_RUNS)
            .collect();
        let auto = self
            .update_auto
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .clone();
        // ADR-0151 Amendment A (t-6046): the step left as administrator, read again at each start and resync (a few bytes from the
        // home folder, never on a hot path).
        // ADR-0151 (t-10724): whether confined agents get namespaces of their own here, and the fix when the node knows one.
        let (agent_namespaces, agent_namespaces_fix) = crate::agent_namespaces::now();
        // t-10728, ADR-0083 Amendment B: what confinement really closes here.
        let (confinement_sockets, confinement_offline) = crate::machine_confinement::now();
        let (root_step_build, root_step_command) = self
            .root_step
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .as_ref()
            .and_then(|source| source.step(env!("CARGO_PKG_VERSION")))
            .unwrap_or_default();
        let host = host_name(
            std::env::var("HOSTNAME")
                .or_else(|_| std::env::var("COMPUTERNAME"))
                .ok(),
            agora_platform::hostname(),
            node,
        );
        self.record(Body::NodeOnline(v1::NodeOnline {
            node_id: node.to_string(),
            hostname: host,
            os: std::env::consts::OS.to_string(),
            build: env!("CARGO_PKG_VERSION").to_string(),
            binary: binary_off_path(),
            retained_agent_runs,
            release_target: agora_protocol::release::this_target()
                .map(|(t, _)| t.to_string())
                .unwrap_or_default(),
            update_channel: self
                .update_channel
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .clone(),
            update_auto: auto.0,
            update_auto_off: auto.1,
            process_run_id: self.process_run_id.clone(),
            // ADR-0157 Amendment A: the project folders it could not open at this start.
            missing_projects: self
                .missing_projects
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .clone(),
            root_step_build,
            root_step_command,
            agent_namespaces,
            agent_namespaces_fix,
            confinement_sockets: confinement_sockets.into(),
            confinement_offline: confinement_offline.into(),
        }));
    }

    /// ADR-0039 Amendment D: this process's run ID, as every `NodeOnline` it records carries it.
    pub fn process_run_id(&self) -> &str {
        &self.process_run_id
    }

    /// ADR-0151 Amendment A (t-6046): where each `NodeOnline` from the next on reads the root step left after an update.
    pub fn set_root_step(&self, source: crate::root_step::Source) {
        *self.root_step.lock().unwrap_or_else(|e| e.into_inner()) = Some(source);
    }

    /// ADR-0157 Amendment A: the project folders this node was given but could not open at its start, said in each `NodeOnline` from
    /// the next on, as given and in that order, within [`agora_protocol::missing_projects_kept`]'s caps. A folder whose name is not
    /// UTF-8 is said with its unreadable bytes replaced.
    pub fn set_missing_projects(&self, folders: &[std::path::PathBuf]) {
        let names: Vec<String> = folders
            .iter()
            .map(|f| f.to_string_lossy().into_owned())
            .collect();
        *self
            .missing_projects
            .lock()
            .unwrap_or_else(|e| e.into_inner()) = agora_protocol::missing_projects_kept(&names);
    }

    /// ADR-0019 Amendment A (t-645): the update channel this node says it follows from its next `NodeOnline` on (empty: it takes no
    /// updates from its hub).
    pub fn set_update_channel(&self, channel: &str) {
        *self
            .update_channel
            .lock()
            .unwrap_or_else(|e| e.into_inner()) = channel.to_string();
    }

    /// ADR-0019 Amendment A decision 4 (t-645 step 4): `update.auto` as this node's policy says it and why it does nothing
    /// ([`crate::updates::auto_words`]), said from its next `NodeOnline` on.
    pub fn set_update_auto(&self, auto: &str, off: &str) {
        *self.update_auto.lock().unwrap_or_else(|e| e.into_inner()) =
            (auto.to_string(), off.to_string());
    }

    /// ADR-0061: the devices this node trusts now (ids only, sorted).
    pub fn node_trusted_devices(&self, device_ids: Vec<String>) {
        let mut last = self.trusted.lock().unwrap_or_else(|e| e.into_inner());
        let said = v1::NodeTrustedDevices { device_ids };
        *last = Some(said.clone());
        self.record(Body::NodeTrustedDevices(said));
    }

    /// ADR-0041 Amendment C (t-3922): how this node gates typing now (`crate::typing::report`), said at its start and when the mode it
    /// applies changes. A hub that did not agree on `node.typing.v1` gets it without its body (`gated_events::GATED`).
    pub fn node_typing(&self, said: v1::NodeTyping) {
        let mut last = self.typing.lock().unwrap_or_else(|e| e.into_inner());
        *last = Some(said.clone());
        self.record(Body::NodeTyping(said));
    }

    /// ADR-0041 Amendment C (t-3922, agora-ac): the last typing report again, for a new hub link that agreed on `node.typing.v1`. The
    /// hub clears a machine's report at each new link (a node that no longer says it then shows none), and a link that resumes with
    /// no resync gets no announcement. Nothing before the first report.
    pub fn restate_typing(&self) {
        let last = self.typing.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(t) = &*last {
            self.restate(Body::NodeTyping(t.clone()));
        }
    }

    /// t-13685: whether this machine, a standby, could take the hub over ([`crate::standby_ready`]).
    pub fn standby_ready(&self, said: v1::StandbyReadyChanged) {
        let mut last = self.standby_ready.lock().unwrap_or_else(|e| e.into_inner());
        *last = Some(said.clone());
        self.record(Body::StandbyReadyChanged(said));
    }

    /// t-13685: the same again, for the reason [`Self::restate_typing`] gives. Nothing before the first report.
    pub fn restate_standby_ready(&self) {
        let last = self.standby_ready.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(s) = &*last {
            self.restate(Body::StandbyReadyChanged(s.clone()));
        }
    }

    /// ADR-0210: a pause of this machine's agents, as it is now (`crate::pause_run::PauseRun::changes`).
    pub fn agents_pause_changed(&self, p: v1::AgentsPauseChanged) {
        self.record(Body::AgentsPauseChanged(p));
    }

    /// ADR-0210: the pauses again, for a new hub link that agreed on `agents.pause.v1`: one that had not got them without their body, and a
    /// link that resumes with no resync gets no announcement.
    pub fn restate_pauses(&self) {
        let known = self.reported.lock().unwrap_or_else(|e| e.into_inner());
        let pauses = known.pauses.clone();
        drop(known);
        for p in pauses {
            self.restate(Body::AgentsPauseChanged(p));
        }
    }

    /// ADR-0088: an agent says its app listens on `port` (a card with Open for the person; never an open, no authority).
    pub fn preview_suggested(&self, agent_id: &str, port: u32, note: &str) {
        self.record(Body::PreviewSuggested(v1::PreviewSuggested {
            agent_id: agent_id.to_string(),
            port,
            note: note.to_string(),
        }));
    }

    /// ADR-0088 Amendment B (`preview.suggest_gone.v1`): a port the node itself suggested for an agent stopped listening.
    pub fn preview_suggestion_gone(&self, agent_id: &str, port: u32) {
        self.record(Body::PreviewSuggestionGone(v1::PreviewSuggestionGone {
            agent_id: agent_id.to_string(),
            port,
        }));
    }

    /// ADR-0196 (B): an agent asked to open an address, offered in the window (its parts, never the full address).
    pub fn open_url_offered(&self, o: &crate::open_url::Offered) {
        self.record(Body::OpenUrlOffered(v1::OpenUrlOffered {
            agent_id: o.agent.clone(),
            offer_id: o.offer_id.clone(),
            scheme: o.scheme.to_string(),
            host: o.host.clone(),
            port: u32::from(o.port),
            path: o.path.clone(),
            loopback: o.loopback,
            callback_port: u32::from(o.callback_port),
            expires_at_ms: o.expires_at_ms,
        }));
    }

    /// ADR-0196 (D2): a browser's root process is in an agent's tree (or its reading changed: the same id again).
    pub fn browser_seen(&self, s: &crate::browser_notice::Seen) {
        use agora_platform::browsers::BrowserKind;
        self.record(Body::BrowserSeen(v1::BrowserSeen {
            agent_id: s.agent.as_str().to_string(),
            browser_id: s.browser_id.clone(),
            kind: match s.root.kind {
                BrowserKind::Chromium => v1::BrowserKind::Chromium,
                BrowserKind::Firefox => v1::BrowserKind::Firefox,
                BrowserKind::Webkit => v1::BrowserKind::Webkit,
            } as i32,
            headed: s.root.headed,
            devtools_port: u32::from(s.root.devtools_port),
            allow_origins: s.root.allow_origins.clone(),
        }));
    }

    /// ADR-0196 (D2): a browser of `browser_seen` ended.
    pub fn browser_gone(&self, agent: &agora_core::AgentId, browser_id: &str) {
        self.record(Body::BrowserGone(v1::BrowserGone {
            agent_id: agent.as_str().to_string(),
            browser_id: browser_id.to_string(),
        }));
    }

    /// ADR-0088: a preview forward opened or ended (the port and who opened it, never what went through it).
    pub fn preview_changed(&self, forward: v1::PreviewForward) {
        self.record(Body::PreviewChanged(v1::PreviewChanged {
            forward: Some(forward),
        }));
    }

    /// Recorded on a clean shutdown. A crash records nothing; the hub notices the dropped connection instead.
    pub fn node_offline(&self, node: &str) {
        self.record(Body::NodeOffline(v1::NodeOffline {
            node_id: node.to_string(),
        }));
    }

    pub fn node_resources(
        &self,
        node: &str,
        agents_running: u32,
        terminals_open: u32,
        memory_used_bytes: u64,
    ) {
        self.node_resources_with(
            node,
            agents_running,
            terminals_open,
            memory_used_bytes,
            &crate::machine::Figures::default(),
        );
    }

    /// ADR-0136: the report with the machine's figures (zero where not read).
    pub fn node_resources_with(
        &self,
        node: &str,
        agents_running: u32,
        terminals_open: u32,
        memory_used_bytes: u64,
        machine: &crate::machine::Figures,
    ) {
        self.record(Body::NodeResources(v1::NodeResources {
            node_id: node.to_string(),
            agents_running,
            terminals_open,
            memory_used_bytes,
            cpu_count: machine.cpu_count,
            cpu_busy_permille: machine.cpu_busy_permille,
            memory_total_bytes: machine.memory_total_bytes,
            memory_available_bytes: machine.memory_available_bytes,
            disks: machine.disks.clone(),
            workspaces_bytes: machine.workspaces_bytes,
        }));
    }

    /// t-17968: the branch git reads in the selected folder `folder` now. When it is not the branch of the folder's registration, the
    /// folder is registered again, as it was in every other field (its count included), with this branch: the hub and every window
    /// show it, and a later announcement and the session ledger keep it. Nothing is recorded for a folder this node did not register,
    /// or when the branch is the same. Whether it was recorded.
    pub fn follow_branch(&self, folder: &Path, branch: &str) -> bool {
        let id = format!("directory:{}", folder.to_string_lossy());
        // A first look without the log's lock: a calm folder costs one map read.
        let differs = self
            .reported
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .workspaces
            .get(&id)
            .is_some_and(|w| w.branch != branch);
        differs && self.record_branch(&id, branch)
    }

    /// [`Self::follow_branch`]'s registration, decided under the log's lock (t-17991): of the registration known at that moment, with
    /// only the branch changed. A folder removed since, or already on that branch, records nothing. Whether it was recorded.
    pub(super) fn record_branch(&self, workspace_id: &str, branch: &str) -> bool {
        let wanted = self.redact_body(Body::WorkspaceRegistered(v1::WorkspaceRegistered {
            workspace_id: workspace_id.to_string(),
            branch: branch.to_string(),
            ..Default::default()
        }));
        self.try_write_as(wanted, Known::Branch, true)
            .unwrap_or(false)
    }

    pub fn git_status_changed(&self, worktree_id: &str, st: &git::GitStatus) {
        self.record(Body::GitStatusChanged(v1::GitStatusChanged {
            worktree_id: worktree_id.to_string(),
            files_changed: st.files_changed,
            insertions: st.insertions,
            deletions: st.deletions,
            head_commit: st.head_commit.clone(),
        }));
    }

    pub fn checkout_discovered(&self, node: &str, project: &str, root: &Path) {
        self.record(Body::CheckoutDiscovered(v1::CheckoutDiscovered {
            checkout_id: checkout_id(root),
            node_id: node.to_string(),
            project_id: project.to_string(),
            path: root.to_string_lossy().into_owned(),
        }));
    }

    /// An agent is up: its workspace, the agent, and its terminal, in that order so a reader that builds a
    /// view from the events always sees the workspace before the agent that uses it.
    #[allow(clippy::too_many_arguments)]
    pub fn agent_launched(
        &self,
        agent: &AgentId,
        project: &str,
        node: &str,
        checkout: &Path,
        worktree: &Path,
        branch: &str,
        kind: &str,
        has_terminal: bool,
    ) {
        let none = crate::launch_options::LaunchChoice::default();
        self.agent_launched_with(
            agent,
            project,
            node,
            checkout,
            worktree,
            branch,
            kind,
            has_terminal,
            &none,
            None,
        );
    }

    /// [`Self::agent_launched`] with the launch options the agent was started with (ADR-0059).
    #[allow(clippy::too_many_arguments)]
    pub fn agent_launched_with(
        &self,
        agent: &AgentId,
        project: &str,
        node: &str,
        checkout: &Path,
        worktree: &Path,
        branch: &str,
        kind: &str,
        has_terminal: bool,
        launch: &crate::launch_options::LaunchChoice,
        run_id: Option<[u8; 16]>,
    ) {
        let worktree_id = worktree.to_string_lossy().into_owned();
        self.record(Body::WorktreeCreated(v1::WorktreeCreated {
            worktree_id: worktree_id.clone(),
            checkout_id: checkout_id(checkout),
            path: worktree_id.clone(),
            branch: branch.to_string(),
        }));
        self.agent_started_with(
            agent,
            project,
            node,
            &worktree_id,
            kind,
            "",
            launch,
            run_id,
            None,
        );
        if !has_terminal {
            return; // an adapter agent has no terminal
        }
        self.record(Body::TerminalOpened(v1::TerminalOpened {
            terminal_id: crate::control::terminal_id_of(agent),
            node_id: node.to_string(),
            purpose: v1::TerminalPurpose::Agent as i32,
            agent_id: agent.as_str().to_string(),
        }));
    }

    pub fn directory_agent_launched(
        &self,
        agent: &AgentId,
        workspace: &v1::WorkspaceRegistered,
        kind: &str,
        terminal: bool,
    ) {
        let none = crate::launch_options::LaunchChoice::default();
        self.helper_launched(agent, workspace, kind, terminal, "", &none, None);
    }

    /// [`Self::directory_agent_launched`] with the launch options the agent was started with (ADR-0059).
    pub fn directory_agent_launched_with(
        &self,
        agent: &AgentId,
        workspace: &v1::WorkspaceRegistered,
        kind: &str,
        terminal: bool,
        launch: &crate::launch_options::LaunchChoice,
        run_id: Option<[u8; 16]>,
    ) {
        self.workspace_agent_launched(agent, workspace, kind, terminal, "", launch, run_id, None);
    }

    /// [`Self::directory_agent_launched`] for a helper `parent` started (ADR-0057); `parent` empty means the user.
    #[allow(clippy::too_many_arguments)]
    pub fn helper_launched(
        &self,
        agent: &AgentId,
        workspace: &v1::WorkspaceRegistered,
        kind: &str,
        terminal: bool,
        parent: &str,
        launch: &crate::launch_options::LaunchChoice,
        run_id: Option<[u8; 16]>,
    ) {
        // ADR-0059 decision 5: a helper has launch options only when the user's signed decision named them (never inherited); the
        // event carries them, so every client shows the "does not ask" badge on it.
        self.workspace_agent_launched(
            agent, workspace, kind, terminal, parent, launch, run_id, None,
        );
    }

    /// ADR-0119: a helper another machine asked for: as [`Self::helper_launched`], with its parent on that machine and the grant it
    /// started under (if any) on its `AgentStarted`, and no local parent.
    #[allow(clippy::too_many_arguments)]
    pub fn remote_helper_launched(
        &self,
        agent: &AgentId,
        workspace: &v1::WorkspaceRegistered,
        kind: &str,
        terminal: bool,
        remote: &RemoteParent,
        launch: &crate::launch_options::LaunchChoice,
        run_id: Option<[u8; 16]>,
    ) {
        self.workspace_agent_launched(
            agent,
            workspace,
            kind,
            terminal,
            "",
            launch,
            run_id,
            Some(remote),
        );
    }

    #[allow(clippy::too_many_arguments)]
    pub(super) fn workspace_agent_launched(
        &self,
        agent: &AgentId,
        workspace: &v1::WorkspaceRegistered,
        kind: &str,
        terminal: bool,
        parent: &str,
        launch: &crate::launch_options::LaunchChoice,
        run_id: Option<[u8; 16]>,
        remote: Option<&RemoteParent>,
    ) {
        self.record(Body::WorkspaceRegistered(workspace.clone()));
        self.record(Body::AgentWorkspaceBound(v1::AgentWorkspaceBound {
            agent_id: agent.as_str().into(),
            workspace_id: workspace.workspace_id.clone(),
        }));
        self.agent_started_with(
            agent,
            &workspace.project_id,
            &workspace.node_id,
            "",
            kind,
            parent,
            launch,
            run_id,
            remote,
        );
        if terminal {
            self.record(Body::TerminalOpened(v1::TerminalOpened {
                terminal_id: crate::control::terminal_id_of(agent),
                node_id: workspace.node_id.clone(),
                purpose: v1::TerminalPurpose::Agent as i32,
                agent_id: agent.as_str().into(),
            }));
        }
    }

    /// Highest sequence number the hub has acknowledged (durable).
    pub fn acked(&self) -> u64 {
        self.marks.acked()
    }

    /// The log held as a slow disk holds it: nothing is recorded, read or acknowledged until the guard goes.
    #[cfg(test)]
    pub(crate) fn hold_log(&self) -> impl Drop + '_ {
        self.log.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// ADR-0166 step 3: a running updater's line for the hub link, which it wakes.
    pub fn push_self_update_line(&self, line: v1::AgentSelfUpdateOutput) {
        self.self_update_lines.push(line);
        self.marks.wake();
    }

    /// What the link to the hub sleeps on (t-19067): an event, a clone's or an updater's line, and the link's stop wake it.
    pub(crate) fn link_wake(&self) -> &Arc<crate::event_buffer::Marks> {
        &self.marks
    }

    /// The last recorded event's number, without the log's lock.
    pub fn last_seq(&self) -> u64 {
        self.marks.last()
    }

    /// The hub acknowledged everything up to `seq`: the buffer may drop it. t-13332: an acknowledgement the disk refuses is no failure
    /// of the link. The one before stays, the events after it stay with it, and the hub's next one is tried again; a node that starts
    /// meanwhile sends those events again, which the hub knows by their numbers.
    ///
    /// Waits for the disk, so never called on the uplink's thread; the log is free meanwhile (t-13496).
    pub fn ack(&self, seq: u64) {
        self.ack_of(self.life(), seq);
    }

    /// [`ack`](Self::ack) for the log that [`life`](Self::life) named: one that comes after another log began is not this log's.
    pub(crate) fn ack_of(&self, life: u64, seq: u64) {
        let _one = self.acking.lock().unwrap_or_else(|e| e.into_inner());
        if self.life() != life {
            return;
        }
        let log = || self.log.lock().unwrap_or_else(|e| e.into_inner());
        let due = log().ack_due(seq);
        let kept = match due {
            Some((dir, seq)) => {
                crate::event_buffer::write_ack(&dir, seq).and_then(|()| log().ack_written(seq))
            }
            None => Ok(()),
        };
        let unkept = self.ack_unkept.swap(kept.is_err(), Ordering::Relaxed);
        // Operational log, not UI text: once when it begins and once when it ends.
        match kept {
            Err(e) if !unkept => {
                crate::log_line!("events: the hub's acknowledgement was not kept: {e}");
            }
            Ok(()) if unkept => {
                crate::log_line!("events: the hub's acknowledgement is kept again");
            }
            _ => {}
        }
    }

    /// Lowest sequence number still retained.
    pub fn oldest_retained(&self) -> u64 {
        self.log
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .oldest_retained()
    }

    /// Encoded events after `after`, oldest first, for the uplink.
    pub fn payloads_after(
        &self,
        after: u64,
    ) -> Result<Vec<Vec<u8>>, crate::event_buffer::ReplayError> {
        self.log
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .replay_after(after)
    }

    /// Like [`payloads_after`](Self::payloads_after), at most `max` of them: one uplink batch.
    pub fn payloads_after_max(
        &self,
        after: u64,
        max: usize,
    ) -> Result<Vec<Vec<u8>>, crate::event_buffer::ReplayError> {
        self.log
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .replay_after_max(after, max)
    }

    /// Decoded events after `after` (exclusive), oldest first; what the uplink sends and tests inspect.
    pub fn events_after(&self, after: u64) -> Vec<v1::Event> {
        let log = self.log.lock().unwrap_or_else(|e| e.into_inner());
        log.replay_after(after)
            .unwrap_or_default()
            .iter()
            .filter_map(|b| v1::Event::decode(b.as_slice()).ok())
            .collect()
    }

    pub fn next_seq(&self) -> u64 {
        self.log
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .next_seq()
    }
}

/// Whether `agent`, whose exit is among `events`, is waited for: it starts again, or may ([`SupervisorEvent::MayRestart`]).
fn starts_again(events: &[SupervisorEvent], agent: &AgentId) -> bool {
    events.iter().any(|x| {
        matches!(x, SupervisorEvent::Restarting { agent: a, .. } | SupervisorEvent::MayRestart { agent: a } if a == agent)
    })
}
