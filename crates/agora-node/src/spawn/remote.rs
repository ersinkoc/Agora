//! ADR-0119 step 2: the target node's side of a helper another machine asks for.
//!
//! A forwarded `HelperStart` (only ever from the hub link, never from a local client) is checked against this node's own policy,
//! manifests and limits, then either started at once under a live standing grant or put to the person as an `agent.start.remote`
//! card bound to the asking machine and agent. The decision is verified over `agora-approval-start-v4` (`crate::approvals`); an
//! approved one launches the helper as any helper is launched here, with its parent on the other machine, and may leave a standing
//! grant bounded by what was signed. Every outcome is queued as a `HelperStartResult` for the hub to carry back.

use super::*;
use crate::approvals::{remote_grant_end, RemoteBinding};
use crate::daemon::RemoteParent;

/// An asker this deep may not ask (the person's agent is 0; its helper 1; down to 3).
pub const MAX_REMOTE_DEPTH: u32 = 3;
/// Cards waiting at once per asking machine, and helpers running per asking machine and per asking run, without a grant.
pub const CARDS_PER_ORIGIN: usize = 2;
pub const RUNNING_PER_ORIGIN: usize = 6;
pub const RUNNING_PER_RUN: usize = 3;
/// Starts a standing grant covers in any hour.
pub const GRANT_STARTS_PER_HOUR: usize = 30;
/// The longest one `HelperFollow` waits, so its answer fits in a forwarded command's deadline.
pub const MAX_FOLLOW_WAIT_MS: u32 = 20_000;
/// Follows of one asking machine answered at once (each may hold a blocking thread for up to 20 s).
pub const FOLLOWS_PER_ORIGIN: usize = 8;

/// Who asked, as the hub carried it: the machine (`origin`, the hub's word), its agent and run, and the chain's root (the hub's word).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(super) struct Asker {
    origin: String,
    agent: String,
    run: Vec<u8>,
    kind: String,
    depth: u32,
    root_node: String,
    root_agent: String,
    root_run: Vec<u8>,
}

impl Asker {
    fn from(h: &v1::HelperStart) -> Self {
        Self {
            origin: h.origin.clone(),
            agent: h.from_agent.clone(),
            run: h.from_run_id.clone(),
            kind: h.from_agent_kind.clone(),
            depth: h.depth,
            root_node: h.root_node.clone(),
            root_agent: h.root_agent.clone(),
            root_run: h.root_run_id.clone(),
        }
    }

    /// The name the asker goes by on this node's records (`<origin>/<agent>`).
    fn id(&self) -> AgentId {
        AgentId::new(format!("{}/{}", self.origin, self.agent))
    }

    fn same_run(&self, other: &Asker) -> bool {
        self.origin == other.origin && self.agent == other.agent && self.run == other.run
    }

    fn same_root(&self, other: &Asker) -> bool {
        self.root_node == other.root_node
            && self.root_agent == other.root_agent
            && self.root_run == other.root_run
    }
}

/// A card waiting for the person.
pub(super) struct Waiting {
    start_id: Vec<u8>,
    asker: Asker,
    req: Request,
}

/// A helper started here for another machine.
pub(super) struct Started {
    asker: Asker,
    grant: String,
}

/// A standing grant the person gave on a card.
pub(super) struct Grant {
    id: String,
    signer: String,
    /// The decision as signed and its signature, so each use checks again that the signer still vouches for it (review of step 2,
    /// finding 1), and the trust term it was made in.
    message: Vec<u8>,
    signature: Vec<u8>,
    since: Option<u64>,
    /// Starts this grant covered that are launching now (counted with the running ones, so starts that arrive together cannot pass
    /// `max_running`: review of step 2, finding 2).
    launching: u32,
    asker: Asker,
    chain: bool,
    kind: String,
    any_kind: bool,
    folder: String,
    below_folder: bool,
    max_running: u32,
    end_ms: u64,
    starts: VecDeque<Instant>,
}

/// ADR-0119 decision 6: how long the asking node waits for a start's result after its first answer, beyond the card's own time.
const RESULT_GRACE: Duration = Duration::from_secs(120);
/// How long the first answer may take (a forward's deadline is 30 s).
const FIRST_ANSWER: Duration = Duration::from_secs(45);
/// How long a result the target could not hand to the hub is offered again.
const RESEND_FOR: Duration = Duration::from_secs(15 * 60);

/// A start this node's agent asked another machine for.
pub(super) struct Asked {
    ticket: u64,
    target: String,
    caller: AgentId,
    /// The run the caller asked from (a release names it).
    run: Vec<u8>,
    deadline: Instant,
}

/// How often the asking side asks a remote helper's state again while an agent waits on it, and how long one output request waits.
const FOLLOW_EVERY: Duration = Duration::from_secs(2);

#[cfg(test)]
impl Spawner {
    /// A start `caller` asked of `target`, waiting, for a test of what settles it; its ticket.
    pub(super) fn ask_for_test(&self, caller: &AgentId, target: &str) -> u64 {
        let mut st = self.st();
        let ticket = Spawner::new_ticket(&mut st, None);
        st.remote.asked.insert(
            vec![7],
            Asked {
                ticket,
                target: target.to_string(),
                caller: caller.clone(),
                run: Vec::new(),
                deadline: Instant::now() + Duration::from_secs(60),
            },
        );
        ticket
    }
}
/// Short, since it holds the agent's mesh connection while it waits (review of the follow: a waiting call is a follow-up).
const OUTPUT_WAIT: Duration = Duration::from_secs(10);
/// `agent_output` calls for helpers on other machines waiting at once on this node (each connection has its own cap of waiting
/// calls too); more is refused with `mesh.helper_limit`.
const OUTPUTS_MAX: usize = 256;

/// An `agent_output` for a helper on another machine, waiting for that machine's answer ([`Spawner::remote_output_begin`]).
pub(super) struct PendingOutput {
    until: Instant,
    node: String,
    answer: Option<Result<Value, Error>>,
}

/// The waiting `agent_output` calls by ticket: a leaf lock, taken alone, also by the link's thread when an answer comes.
pub(super) type Outputs = HashMap<u64, PendingOutput>;
/// The most helpers on other machines one caller is remembered to have started (for following them); the oldest go first.
const REMOTE_CHILDREN_MAX: usize = 256;

/// What the asking side last heard of a helper on another machine.
#[derive(Default)]
pub(super) struct Followed {
    state: String,
    at: Option<Instant>,
    asking: bool,
}

/// What came back from the hub link (its callbacks run on the link's thread; [`Spawner::tick`] applies them).
pub(super) enum FromLink {
    /// The state a remote helper's machine answered (`exited` when it no longer knows it for this caller).
    Followed(String, String),
    /// The target's first answer to a start (the card's id and time, or a grant covered it), or why it was not carried.
    Accepted(Vec<u8>, Result<v1::CommandOk, Error>),
    /// A result this node could not hand to the hub: offered again until [`RESEND_FOR`] passed.
    Unsent(v1::HelperStartResult, Instant),
}

#[derive(Default)]
pub(super) struct RemoteState {
    /// The hub link, for this node's own requests (ADR-0119): starts, results, follows and releases.
    link: Option<Arc<crate::uplink_client::MeshOut>>,
    /// Starts this node's agents asked other machines for, by start id.
    asked: HashMap<Vec<u8>, Asked>,
    /// The helpers on other machines each local agent started (`<machine>/<agent>`), oldest first, which it may follow.
    children: HashMap<AgentId, VecDeque<String>>,
    /// What was last heard of each such helper's state.
    followed: HashMap<String, Followed>,
    /// The machines each local agent asked.
    /// The machines each local agent asked, with the run it asked from (a release must name that run, also once it ended).
    targets: HashMap<AgentId, (Vec<u8>, HashSet<String>)>,
    /// Results to send, with when they were first made.
    unsent: Vec<(v1::HelperStartResult, Instant)>,
    /// Whether this node takes starts from other machines (`mesh.remote_helpers`, and `mesh.remote`).
    on: bool,
    waiting: HashMap<String, Waiting>,
    started: HashMap<AgentId, Started>,
    grants: Vec<Grant>,
    /// Follows being answered now, per asking machine.
    following: HashMap<String, usize>,
}

/// Whether `folder` is a full path on some machine (t-834): the asker cannot know the target's system, so a POSIX path (`/x`), a
/// Windows drive path (`D:\x`, `D:/x`) and a UNC or device path (`\\server\share`, `//server/share`) all pass here. The target
/// checks it again against its own system (`remote_check`: `is_absolute` there and its own canonical path), so nothing is
/// widened: a relative path is still refused on both sides.
fn absolute_on_some_system(folder: &str) -> bool {
    let b = folder.as_bytes();
    folder.starts_with('/')
        || folder.starts_with(r"\\")
        || (b.len() >= 3
            && b[0].is_ascii_alphabetic()
            && b[1] == b':'
            && matches!(b[2], b'\\' | b'/'))
}

/// The folder a start on another machine names. There is no default there (ADR-0119 decision 1), so leaving it out is a missing argument
/// and not a folder that was refused; one that is no full path, or hides characters, is refused.
fn asked_folder(folder: Option<&str>) -> Result<String, Error> {
    let folder = folder.unwrap_or_default();
    if folder.is_empty() {
        return Err(Error::new(ErrorCode::MeshBadArgument).with("name", "folder"));
    }
    if !absolute_on_some_system(folder) || folder.chars().any(|c| c.is_control() || invisible(c)) {
        return Err(
            Error::new(ErrorCode::MeshFolderNotAllowed).with("folder", cut(folder, MAX_FIELD))
        );
    }
    Ok(folder.to_owned())
}

fn policy_off(node: &str) -> Error {
    Error::new(ErrorCode::NodePolicyDenied)
        .with("node_id", node)
        .with("rule", "mesh.remote_helpers")
}

impl Spawner {
    /// ADR-0119: whether this node takes starts from other machines (`mesh.remote_helpers` and `mesh.remote` in its policy).
    pub fn set_remote_helpers(&self, on: bool) {
        self.st().remote.on = on;
    }

    /// Whether the policy allows it now: the node offers `mesh.spawn.remote` to its hub only then.
    pub fn remote_helpers_on(&self) -> bool {
        self.st().remote.on
    }

    /// The helpers on other machines `agent` started since this node runs, as `<machine>/<agent>`: the last ones it may still follow. Whether
    /// each still runs is that machine's to say.
    pub fn helpers_elsewhere(&self, agent: &AgentId) -> Vec<String> {
        let st = self.st();
        let of = st.remote.children.get(agent);
        of.map(|c| c.iter().cloned().collect()).unwrap_or_default()
    }

    /// The helpers started here for other machines that still run, by asker.
    fn remote_running(&self, st: &State, views: &[AgentView]) -> Vec<(AgentId, Asker, String)> {
        views
            .iter()
            .filter(|v| v.running)
            .filter_map(|v| {
                st.remote
                    .started
                    .get(&v.id)
                    .map(|s| (v.id.clone(), s.asker.clone(), s.grant.clone()))
            })
            .collect()
    }

    /// Everything decided before the person is asked, as for a local start, from the target's own manifests and policy.
    fn remote_check(&self, h: &v1::HelperStart, asker: &Asker) -> Result<Request, Error> {
        if asker.origin.is_empty() {
            return Err(invalid("origin"));
        }
        if asker.depth >= MAX_REMOTE_DEPTH {
            return Err(helper_limit("depth", MAX_REMOTE_DEPTH as usize));
        }
        check_prompt(&h.prompt)?;
        let (kinds, confined, trusted, markers) = {
            let sup = self.sup();
            // ADR-0047 decision 1: whether any agent is confined here, by default or by a project's or kind's line.
            let sandboxes = sup.sandboxes();
            (
                sup.kinds(),
                sandboxes.any_confined(),
                sandboxes.trusted_kinds().to_vec(),
                sup.typed_markers(&h.kind),
            )
        };
        if carries_marker(&h.prompt, &markers) {
            return Err(invalid("prompt"));
        }
        if !kinds.iter().any(|k| k.kind == h.kind) {
            return Err(
                Error::new(ErrorCode::AgentKindUnknown).with("kind", cut(&h.kind, MAX_FIELD))
            );
        }
        let pairs: Vec<(String, String)> = h
            .settings
            .iter()
            .map(|s| (s.id.clone(), s.value.clone()))
            .collect();
        // The ceiling on confinement: the asker's kind cannot be compared across machines, so a kind whose manifest the owner trusts to
        // widen confinement is never started for another machine while agents are confined here.
        if confined && trusted.contains(&h.kind) {
            return Err(Error::new(ErrorCode::NodePolicyDenied)
                .with("node_id", self.node_id.as_str())
                .with("rule", "sandbox.trust_manifest"));
        }
        let folder_refused =
            |f: &str| Error::new(ErrorCode::MeshFolderNotAllowed).with("folder", cut(f, MAX_FIELD));
        // A full path on this machine: the asker's folder means nothing here.
        if h.folder.is_empty()
            || !Path::new(&h.folder).is_absolute()
            || h.folder.chars().any(|c| c.is_control() || invisible(c))
        {
            return Err(folder_refused(&h.folder));
        }
        let folder = agora_platform::canonicalize_plain(Path::new(&h.folder))
            .map_err(|_| folder_refused(&h.folder))?;
        let text = folder
            .to_str()
            .ok_or_else(|| folder_refused(&folder.to_string_lossy()))?;
        let (info, project) = crate::directory::inspect(text, &self.node_id, false)?;
        if info.path.chars().any(|c| c.is_control() || invisible(c)) {
            return Err(folder_refused(&info.path));
        }
        if h.worktree && info.git_root.is_empty() {
            return Err(invalid("directory.git_root"));
        }
        // Against this machine's manifest and policy for the helper's own project and kind (ADR-0047 decision 1).
        let project = project.to_string();
        let settings = self
            .sup()
            .checked_settings(&project, &h.kind, &pairs)
            .map_err(|e| e.to_protocol())?;
        let options = self
            .sup()
            .checked_options(&project, &h.kind, &h.launch_options)
            .map_err(|e| e.to_protocol())?;
        let grantable = self.sup().grantable(&h.kind);
        Ok(Request {
            caller: asker.id(),
            kind: h.kind.clone(),
            folder: info.path,
            inside: false,
            worktree: h.worktree,
            prompt: h.prompt.clone(),
            settings,
            options,
            depth: u8::try_from(asker.depth + 1).unwrap_or(u8::MAX),
            grantable,
            ticket: 0,
            grant_id: String::new(),
            grant_project: String::new(),
        })
    }

    /// The live grant that covers this start, if any (its id). Ended grants are dropped on the way.
    fn covering_grant(
        st: &mut State,
        running: &[(AgentId, Asker, String)],
        asker: &Asker,
        req: &Request,
        now_ms: u64,
    ) -> Option<String> {
        st.remote.grants.retain(|g| now_ms < g.end_ms);
        // Settings and launch options are always asked, as locally (a grant approved a start as shown).
        if !req.settings.is_empty() || !req.options.is_empty() {
            return None;
        }
        let now = Instant::now();
        for g in &mut st.remote.grants {
            let who = if g.chain {
                !g.asker.root_node.is_empty()
                    && !g.asker.root_run.is_empty()
                    && g.asker.same_root(asker)
            } else {
                g.asker.same_run(asker)
            };
            let what = if g.any_kind {
                req.grantable
            } else {
                g.kind == req.kind
            };
            let place = if g.below_folder {
                within(Path::new(&req.folder), Path::new(&g.folder))
            } else {
                req.folder == g.folder
            };
            if !(who && what && place) {
                continue;
            }
            while g
                .starts
                .front()
                .is_some_and(|t| now.duration_since(*t) >= Duration::from_secs(3600))
            {
                g.starts.pop_front();
            }
            let in_use =
                running.iter().filter(|(_, _, id)| *id == g.id).count() + g.launching as usize;
            if in_use >= g.max_running as usize || g.starts.len() >= GRANT_STARTS_PER_HOUR {
                continue;
            }
            g.starts.push_back(now);
            g.launching += 1;
            return Some(g.id.clone());
        }
        None
    }

    /// ADR-0119 decision 3: a forwarded `HelperStart`. Answered with the card's id, or with the grant it started under; the outcome
    /// follows as a `HelperStartResult` ([`Self::take_remote_results`]).
    pub fn remote_start(
        &self,
        h: &v1::HelperStart,
        now_ms: u64,
    ) -> Result<v1::HelperStartAccepted, Error> {
        self.stopping()?;
        if !self.st().remote.on {
            return Err(policy_off(&self.node_id));
        }
        if h.start_id.len() != 16 {
            return Err(invalid("start_id"));
        }
        let asker = Asker::from(h);
        let req = self.remote_check(h, &asker)?;
        // ADR-0170 (t-5861 2b-3): the regime is chosen once. A start grant in force here for the asker's project decides the start:
        // never a card, never a standing grant of ADR-0119.
        if let Some(g) = self.granting.as_ref() {
            let in_force = !h.from_project_id.is_empty()
                && g.grants
                    .lock()
                    .unwrap_or_else(|e| e.into_inner())
                    .in_force(&h.from_project_id, now_ms);
            if in_force {
                return self.remote_granted(g, h, &asker, req);
            }
        }
        let granted = if self.recheck_remote_grants(now_ms) {
            // The view of the node is taken under this lock, so starts covered at once by one grant each see the others.
            let mut st = self.st();
            let views = self.sup().list();
            let running = self.remote_running(&st, &views);
            Self::covering_grant(&mut st, &running, &asker, &req, now_ms)
        } else {
            None
        };
        if let Some(grant_id) = granted {
            let parent = RemoteParent {
                node: asker.origin.clone(),
                agent: asker.agent.clone(),
                grant_id: grant_id.clone(),
            };
            let may_start = self.grant_allows_chain(&grant_id);
            let outcome = self.launch_as(&req, may_start, Some(&parent));
            self.finish_remote(&h.start_id, &asker, &grant_id, outcome);
            if let Some(g) = self
                .st()
                .remote
                .grants
                .iter_mut()
                .find(|g| g.id == grant_id)
            {
                g.launching = g.launching.saturating_sub(1);
            }
            return Ok(v1::HelperStartAccepted {
                approval_id: String::new(),
                ttl_ms: 0,
                granted: true,
                grant_id,
            });
        }
        {
            let st = self.st();
            let views = self.sup().list();
            let running = self.remote_running(&st, &views);
            let cards = st
                .remote
                .waiting
                .values()
                .filter(|w| w.asker.origin == asker.origin)
                .count();
            if cards >= CARDS_PER_ORIGIN {
                return Err(helper_limit("pending", CARDS_PER_ORIGIN));
            }
            if running
                .iter()
                .filter(|(_, a, _)| a.origin == asker.origin)
                .count()
                >= RUNNING_PER_ORIGIN
            {
                return Err(helper_limit("helpers", RUNNING_PER_ORIGIN));
            }
            if running
                .iter()
                .filter(|(_, a, _)| a.same_run(&asker))
                .count()
                >= RUNNING_PER_RUN
            {
                return Err(helper_limit("helpers", RUNNING_PER_RUN));
            }
        }
        let detail = self.remote_detail(&req, &asker);
        // As for a local start (#1150): the card enters the approval queue and is filed here under this lock, so a decision or an
        // expiry that comes at once waits for the filing and always finds it.
        let mut st = self.st();
        let Some(p) = self.approvals.request_remote_start(
            &detail,
            RemoteBinding {
                origin_node: asker.origin.clone(),
                origin_agent: asker.agent.clone(),
                grant_allowed: req.settings.is_empty() && req.options.is_empty() && req.grantable,
            },
            now_ms,
        ) else {
            return Err(Error::new(ErrorCode::Internal).with("incident_id", "approval-id"));
        };
        let ttl = p.expires_ms.saturating_sub(now_ms);
        st.remote.waiting.insert(
            p.id.clone(),
            Waiting {
                start_id: h.start_id.clone(),
                asker,
                req,
            },
        );
        drop(st);
        if let Some(ev) = &self.events {
            ev.approval_requested(&p);
        }
        Ok(v1::HelperStartAccepted {
            approval_id: p.id,
            ttl_ms: ttl,
            granted: false,
            grant_id: String::new(),
        })
    }

    /// ADR-0170 (t-5861 2b-3): a start carried from another machine under this machine's start grant for the asker's project
    /// (`HelperStart.from_project_id`, the asking machine's word: who it lets through is checked against the team's bound leader run,
    /// and the grant's own machine, kinds, folders and limits are the boundary, T130). The grant's limits replace ADR-0119's per-origin
    /// and per-run limits. Covered: started, answered `granted` with the start grant's id, its outcome sent as for any carried start.
    /// Not covered: the grant's code is the answer.
    fn remote_granted(
        &self,
        g: &super::Granting,
        h: &v1::HelperStart,
        asker: &Asker,
        mut req: Request,
    ) -> Result<v1::HelperStartAccepted, Error> {
        let caller = asker.id();
        let project = h.from_project_id.as_str();
        let slot = self.granted_slot(&caller, &req.kind, &req.folder)?;
        // An asker whose run is not 16 bytes is no leader's.
        let leader = <[u8; 16]>::try_from(asker.run.as_slice())
            .is_ok_and(|run| (g.leader)(project, &asker.origin, &AgentId::new(&asker.agent), run));
        let (kind, folder) = (req.kind.clone(), req.folder.clone());
        let skips = self
            .grant_decides(g, project, caller.as_str(), leader, &mut req)
            .map_err(|e| self.granted_refusal(&caller, &kind, &folder, e))?;
        let parent = RemoteParent {
            node: asker.origin.clone(),
            agent: asker.agent.clone(),
            // Not a standing grant of ADR-0119: the start grant is the request's own (`req.grant_id`).
            grant_id: String::new(),
        };
        let outcome = self.launch_as(&req, false, Some(&parent));
        self.granted_launched(g, &req, skips, &outcome);
        drop(slot);
        let grant_id = req.grant_id.clone();
        self.finish_remote(&h.start_id, asker, "", outcome);
        Ok(v1::HelperStartAccepted {
            approval_id: String::new(),
            ttl_ms: 0,
            granted: true,
            grant_id,
        })
    }

    /// Ends every standing grant whose signer no longer vouches for it, in the term it was made in (revoked, out of its term, or now
    /// limited to some projects). Checked without holding the spawner's lock. `false`: the trusted devices cannot be read now (t-13471,
    /// `NodeApprovals::trust_look`): none has ended, and none may be used.
    fn recheck_remote_grants(&self, now_ms: u64) -> bool {
        let look = self.approvals.trust_look();
        let check: Vec<Vouch> = self
            .st()
            .remote
            .grants
            .iter()
            .map(|g| {
                (
                    g.id.clone(),
                    g.signer.clone(),
                    g.message.clone(),
                    g.signature.clone(),
                    g.since,
                )
            })
            .collect();
        let ended: Vec<String> = check
            .into_iter()
            .filter(|(_, signer, message, signature, since)| {
                self.approvals
                    .remote_grant_term(signer, message, signature, now_ms)
                    != Some(*since)
            })
            .map(|(id, ..)| id)
            .collect();
        if ended.is_empty() {
            return true;
        }
        let known = look.is_some() && self.approvals.trust_look() == look;
        if known {
            self.st().remote.grants.retain(|g| !ended.contains(&g.id));
        }
        known
    }

    fn grant_allows_chain(&self, grant_id: &str) -> bool {
        self.st()
            .remote
            .grants
            .iter()
            .any(|g| g.id == grant_id && g.chain)
    }

    /// ADR-0119 decision 4: the card's detail, what the person reads and signs (by hash).
    fn remote_detail(&self, r: &Request, asker: &Asker) -> String {
        let mut detail = json!({
            "node": self.node_id,
            "origin_node": asker.origin,
            "origin_agent": asker.agent,
            "origin_agent_kind": asker.kind,
            "kind": r.kind,
            "folder": self.chat.redact_text(&r.folder),
            "worktree": r.worktree,
            "depth": asker.depth,
            "root_node": asker.root_node,
            "root_agent": asker.root_agent,
            "grant_allowed": r.settings.is_empty() && r.options.is_empty() && r.grantable,
            "prompt": self.chat.redact_text(&r.prompt),
        });
        if !r.settings.is_empty() {
            detail["settings"] = r
                .settings
                .iter()
                .map(|(id, label, value)| json!({"id": id, "label": label, "value": value}))
                .collect();
        }
        if !r.options.is_empty() {
            detail["launch_options"] = r
                .options
                .iter()
                .map(|(id, label, skips)| json!({"id": id, "label": label, "skips_permissions": skips}))
                .collect();
        }
        detail.to_string()
    }

    /// The person's verified decision on an `agent.start.remote` card (called after the v4 signature was verified).
    pub fn remote_decided(
        &self,
        request: &Pending,
        r: &v1::ApprovalResolve,
        now_ms: u64,
    ) -> Result<(), Error> {
        let Some(w) = self.st().remote.waiting.remove(&request.id) else {
            return Err(
                Error::new(ErrorCode::MeshStartDenied).with("approval_id", request.id.as_str())
            );
        };
        let grant = r.remote_grant.unwrap_or_default();
        let end = remote_grant_end(&grant, now_ms).ok().flatten();
        let mut grant_id = String::new();
        let outcome = if r.approved {
            let parent = RemoteParent {
                node: w.asker.origin.clone(),
                agent: w.asker.agent.clone(),
                grant_id: String::new(),
            };
            // The decision as signed, so each later use checks again that its signer still vouches for it.
            let message = request.remote.as_ref().map(|b| {
                crate::approvals::start_signed_message_v4(
                    &self.node_id,
                    b,
                    &request.id,
                    r.approved,
                    &crate::approvals::detail_settings(&request.detail),
                    &crate::approvals::detail_launch_options(&request.detail),
                    &grant,
                    &request.detail,
                )
            });
            let since = message.as_ref().and_then(|m| {
                self.approvals
                    .remote_grant_term(&r.signer_device_id, m, &r.signature, now_ms)
            });
            let end = end.filter(|_| since.is_some());
            let chain = end.is_some() && grant.chain;
            let outcome = self.launch_as(&w.req, chain, Some(&parent));
            if let (Ok(_), Some(end_ms), Some(message), Some(since)) =
                (&outcome, end, message, since)
            {
                grant_id = request.id.clone();
                self.st().remote.grants.push(Grant {
                    id: request.id.clone(),
                    signer: r.signer_device_id.clone(),
                    message,
                    signature: r.signature.clone(),
                    since,
                    launching: 0,
                    asker: w.asker.clone(),
                    chain: grant.chain,
                    kind: w.req.kind.clone(),
                    any_kind: grant.any_kind,
                    folder: w.req.folder.clone(),
                    below_folder: grant.below_folder,
                    max_running: grant.max_running,
                    end_ms,
                    starts: VecDeque::from([Instant::now()]),
                });
            }
            outcome
        } else {
            Err(Error::new(ErrorCode::MeshStartDenied).with("approval_id", request.id.as_str()))
        };
        if let Some(ev) = &self.events {
            ev.approval_resolved(&request.id, r.approved, &r.signer_device_id);
        }
        // The helper itself carries no grant: the grant it may have created covers later starts.
        self.finish_remote(&w.start_id, &w.asker, &grant_id, outcome);
        Ok(())
    }

    /// Records a remote start's outcome and queues its result for the asking machine.
    fn finish_remote(&self, start_id: &[u8], asker: &Asker, grant_id: &str, outcome: StartOutcome) {
        let mut st = self.st();
        let result = match outcome {
            Ok(id) => {
                let agent = AgentId::new(id.clone());
                st.remote.started.insert(
                    agent.clone(),
                    Started {
                        asker: asker.clone(),
                        grant: grant_id.to_string(),
                    },
                );
                v1::HelperStartResult {
                    start_id: start_id.to_vec(),
                    to_node: asker.origin.clone(),
                    terminal_id: crate::control::terminal_id_of(&agent),
                    agent_id: id,
                    error: None,
                    from_node: String::new(),
                }
            }
            Err(e) => v1::HelperStartResult {
                start_id: start_id.to_vec(),
                to_node: asker.origin.clone(),
                agent_id: String::new(),
                terminal_id: String::new(),
                error: Some(e.to_info()),
                from_node: String::new(),
            },
        };
        st.remote.unsent.push((result, Instant::now()));
        drop(st);
        self.send_results();
    }

    /// Hands the results waiting to be sent to the hub link; one it cannot hand over comes back through [`FromLink::Unsent`] and is
    /// offered again on a later tick, until [`RESEND_FOR`] passed.
    fn send_results(&self) {
        let (link, unsent) = {
            let mut st = self.st();
            let Some(link) = st.remote.link.clone() else {
                return;
            };
            (link, std::mem::take(&mut st.remote.unsent))
        };
        for (result, since) in unsent {
            if since.elapsed() >= RESEND_FOR {
                continue;
            }
            let back = Arc::clone(&self.from_link);
            let again = result.clone();
            link.request(
                v1::command_request::Command::HelperStartResult(result),
                "",
                Box::new(move |r| {
                    if r.is_err() {
                        back.lock()
                            .unwrap_or_else(|e| e.into_inner())
                            .push(FromLink::Unsent(again, since));
                    }
                }),
            );
        }
    }

    /// A card that ran out of time: its asker hears `approval.expired`. `false` if it was not a remote card.
    pub fn remote_expired(&self, approval_id: &str) -> bool {
        let Some(w) = self.st().remote.waiting.remove(approval_id) else {
            return false;
        };
        if let Some(ev) = &self.events {
            ev.approval_resolved(approval_id, false, "");
        }
        self.finish_remote(
            &w.start_id,
            &w.asker,
            "",
            Err(Error::new(ErrorCode::ApprovalExpired).with("approval_id", approval_id)),
        );
        true
    }

    /// The results not yet handed to the hub (each is taken once). Without a hub link they stay here.
    pub fn take_remote_results(&self) -> Vec<v1::HelperStartResult> {
        std::mem::take(&mut self.st().remote.unsent)
            .into_iter()
            .map(|(r, _)| r)
            .collect()
    }

    /// ADR-0119: the hub link this node sends its own requests on (starts, results, follows, releases).
    pub fn set_link(&self, link: Arc<crate::uplink_client::MeshOut>) {
        self.st().remote.link = Some(link);
    }

    /// ADR-0119 decision 1: `caller` asks machine `target` to start a helper. Checked here first (the asker runs, may ask, names a
    /// full folder, a prompt that passes the rules, within its limits), then carried by the hub; the answer fills the start's ticket
    /// when the target's result comes back ([`Self::remote_result`]).
    pub(super) fn remote_ask(
        &self,
        caller: &AgentId,
        a: &StartArgs,
        target: &str,
    ) -> Result<u64, Error> {
        let Some(link) = self.st().remote.link.clone() else {
            return Err(Error::new(ErrorCode::ProtocolCapabilityMissing)
                .with("capability", agora_protocol::handshake::MESH_SPAWN_REMOTE));
        };
        let folder = asked_folder(a.folder.as_deref())?;
        check_prompt(&a.prompt)?;
        let views = self.sup().list();
        let me = views
            .iter()
            .find(|v| v.id == *caller && v.running)
            .ok_or_else(|| not_found(caller.as_str()))?
            .clone();
        let depth = {
            let st = self.st();
            // A helper still needs permission to ask. Its recorded depth also gives the hub a floor (ADR-0119 Amendment A).
            let depth = match st.lineage.get(caller) {
                Some(l) if l.may_start => u32::from(l.depth),
                None if me.parent.is_none() => 0,
                _ => {
                    return Err(helper_limit("depth", MAX_REMOTE_DEPTH as usize));
                }
            };
            // Starts still on their way count here; helpers running on other machines are counted by those machines, which hold each
            // asking run to its own limit (review of step 4: this node cannot see when one ends there).
            let pending = st
                .remote
                .asked
                .values()
                .filter(|x| x.caller == *caller)
                .count();
            if Self::running_children(&st, &views, caller) + pending >= MAX_HELPERS {
                return Err(helper_limit("helpers", MAX_HELPERS));
            }
            depth
        };
        if let Err((e, _)) = self.reserve(caller) {
            return Err(e);
        }
        let mut start_id = vec![0u8; 16];
        if getrandom::getrandom(&mut start_id).is_err() {
            self.release(caller);
            return Err(Error::new(ErrorCode::Internal).with("incident_id", "start-id"));
        }
        let run = me.run_id.map(Vec::from).unwrap_or_default();
        let (ticket, stale) = {
            let mut st = self.st();
            let ticket = Self::new_ticket(&mut st, None);
            st.remote.asked.insert(
                start_id.clone(),
                Asked {
                    ticket,
                    target: target.to_string(),
                    caller: caller.clone(),
                    run: run.clone(),
                    deadline: Instant::now() + FIRST_ANSWER,
                },
            );
            // The caller's process was replaced since it last asked (a restart, a resume): the machines the earlier run asked hear that
            // run is gone, and this run's asks are recorded under its own id (review of step 4).
            let stale = replace_run(st.remote.targets.get(caller), &run).map(|machines| {
                let old = st
                    .remote
                    .targets
                    .get(caller)
                    .map(|(old, _)| old.clone())
                    .unwrap_or_default();
                (old, machines)
            });
            if stale.is_some() {
                st.remote.targets.remove(caller);
                // The right to follow ends with the run that asked (ADR-0119 decision 8): the new process does not follow the old run's
                // helpers.
                for h in st.remote.children.remove(caller).unwrap_or_default() {
                    st.remote.followed.remove(&h);
                }
            }
            st.remote
                .targets
                .entry(caller.clone())
                .or_insert_with(|| (run.clone(), HashSet::new()))
                .1
                .insert(target.to_string());
            (ticket, stale)
        };
        if let Some((old_run, targets)) = stale {
            for t in targets {
                self.send_release(&t, caller, old_run.clone(), Vec::new(), false);
            }
        }
        let back = Arc::clone(&self.from_link);
        let id = start_id.clone();
        link.request_refusal(
            v1::command_request::Command::HelperStart(v1::HelperStart {
                start_id,
                target_node: target.to_string(),
                kind: a.kind.clone(),
                folder,
                prompt: a.prompt.clone(),
                worktree: a.worktree,
                settings: a
                    .settings
                    .iter()
                    .map(|(id, value)| v1::LaunchSetting {
                        id: id.clone(),
                        value: value.clone(),
                    })
                    .collect(),
                launch_options: a.options.clone(),
                from_agent: caller.as_str().to_string(),
                from_run_id: me.run_id.map(Vec::from).unwrap_or_default(),
                from_agent_kind: me.kind.clone(),
                depth,
                // ADR-0170 (t-5861 2b-3): the asker's project, which a start grant of the target machine is for.
                from_project_id: me.project.clone(),
                ..Default::default()
            }),
            "",
            Box::new(move |r| {
                back.lock()
                    .unwrap_or_else(|e| e.into_inner())
                    .push(FromLink::Accepted(id, r));
            }),
        );
        Ok(ticket)
    }

    /// Releases a caller's in-flight remote start when its ticket is abandoned.
    pub(super) fn abandon_remote(&self, ticket: u64) {
        let remote = {
            let mut st = self.st();
            st.remote
                .asked
                .iter()
                .find(|(_, a)| a.ticket == ticket)
                .map(|(id, _)| id.clone())
                .and_then(|id| {
                    st.remote.asked.remove(&id).map(|a| {
                        st.busy.remove(&a.caller);
                        (a.target, a.caller, a.run, id)
                    })
                })
        };
        if let Some((target, caller, run, start_id)) = remote {
            self.send_release(&target, &caller, run, start_id, false);
        }
    }

    /// ADR-0119 decision 6: the result of a start this node asked for, carried by the hub (`from_node` is the hub's word). It fills
    /// the start's ticket: the helper as `<machine>/<agent>`, or the target's error. Anything else is ignored.
    pub fn remote_result(&self, r: &v1::HelperStartResult) {
        let found = {
            let mut st = self.st();
            match st.remote.asked.get(&r.start_id) {
                Some(x) if x.target == r.from_node => st.remote.asked.remove(&r.start_id),
                _ => None,
            }
        };
        let Some(x) = found else {
            return;
        };
        let outcome = match &r.error {
            Some(e) => Err(error_of(e)),
            None if r.agent_id.is_empty() => Err(Error::new(ErrorCode::Internal)),
            None => Ok(format!("{}/{}", x.target, r.agent_id)),
        };
        let mut st = self.st();
        if let Ok(helper) = &outcome {
            let mine = st.remote.children.entry(x.caller.clone()).or_default();
            mine.push_back(helper.clone());
            let mut dropped = Vec::new();
            while mine.len() > REMOTE_CHILDREN_MAX {
                if let Some(old) = mine.pop_front() {
                    dropped.push(old);
                }
            }
            for old in dropped {
                st.remote.followed.remove(&old);
            }
        }
        if let Some(t) = st.tickets.get_mut(&x.ticket) {
            *t = Some(outcome);
        }
        st.busy.remove(&x.caller);
    }

    /// Whether `helper` names a helper on another machine (`<machine>/<agent>`, another machine than this one).
    pub(super) fn remote_id<'a>(&self, helper: &'a str) -> Option<(&'a str, &'a str)> {
        helper
            .split_once('/')
            .filter(|(node, agent)| !node.is_empty() && !agent.is_empty() && *node != self.node_id)
    }

    /// The caller's run and whether it started `helper` (a remote helper it may follow).
    fn follows(&self, caller: &AgentId, helper: &str) -> Option<Vec<u8>> {
        let st = self.st();
        let mine = st.remote.children.get(caller)?;
        if !mine.iter().any(|h| h == helper) {
            return None;
        }
        Some(
            st.remote
                .targets
                .get(caller)
                .map(|(run, _)| run.clone())
                .unwrap_or_default(),
        )
    }

    /// ADR-0119 decision 7: the state of a helper `caller` started on another machine, as last heard; asked again (at most every
    /// [`FOLLOW_EVERY`]) in the background, so a wait never blocks on the network. `None`: `helper` is not on another machine.
    pub(super) fn remote_state(
        &self,
        caller: &AgentId,
        helper: &str,
    ) -> Option<Result<String, Error>> {
        let (node, agent) = self.remote_id(helper)?;
        let Some(run) = self.follows(caller, helper) else {
            return Some(Err(not_found(cut(helper, MAX_FIELD))));
        };
        let (link, ask, state) = {
            let mut st = self.st();
            let link = st.remote.link.clone();
            let f = st.remote.followed.entry(helper.to_string()).or_default();
            let stale = f.at.is_none_or(|at| at.elapsed() >= FOLLOW_EVERY);
            let ask = stale && !f.asking && link.is_some();
            if ask {
                f.asking = true;
            }
            let state = if f.state.is_empty() {
                "unknown".to_string()
            } else {
                f.state.clone()
            };
            (link, ask, state)
        };
        if let (true, Some(link)) = (ask, link) {
            let back = Arc::clone(&self.from_link);
            let key = helper.to_string();
            link.request(
                v1::command_request::Command::HelperFollow(v1::HelperFollow {
                    agent_id: agent.to_string(),
                    from_agent: caller.as_str().to_string(),
                    from_run_id: run,
                    origin: String::new(),
                    wait_state: String::new(),
                    wait_ms: 0,
                    lines: 0,
                }),
                node,
                Box::new(move |r| {
                    let state = match r.map(|ok| ok.result) {
                        Ok(Some(v1::command_ok::Result::HelperFollowResult(f))) => f.state,
                        // The machine no longer knows it for this caller (released, restarted): it is over as far as this wait goes.
                        Err(code) if code == "agent.not_found" => "exited".to_string(),
                        _ => String::new(),
                    };
                    back.lock()
                        .unwrap_or_else(|e| e.into_inner())
                        .push(FromLink::Followed(key, state));
                }),
            );
        }
        Some(Ok(state))
    }

    /// ADR-0119 decision 7: asks the machine a helper `caller` started there for its last lines; `done` gets the tool result's JSON or
    /// why there is none, on the link's thread. `None`: `helper` is not on another machine; `Some(Err)`: nothing was asked.
    fn remote_output_ask(
        &self,
        caller: &AgentId,
        helper: &str,
        lines: usize,
        done: Box<dyn FnOnce(Result<Value, Error>) + Send>,
    ) -> Option<Result<String, Error>> {
        let (node, agent) = self.remote_id(helper)?;
        let Some(run) = self.follows(caller, helper) else {
            return Some(Err(not_found(cut(helper, MAX_FIELD))));
        };
        let Some(link) = self.st().remote.link.clone() else {
            return Some(Err(Error::new(ErrorCode::NodeOffline).with("node_id", node)));
        };
        let name = helper.to_string();
        link.request(
            v1::command_request::Command::HelperFollow(v1::HelperFollow {
                agent_id: agent.to_string(),
                from_agent: caller.as_str().to_string(),
                from_run_id: run,
                origin: String::new(),
                wait_state: String::new(),
                wait_ms: 0,
                lines: u32::try_from(lines.min(200)).unwrap_or(200),
            }),
            node,
            Box::new(move |r| {
                done(match r {
                    Ok(ok) => match ok.result {
                        Some(v1::command_ok::Result::HelperFollowResult(f)) => Ok(json!({
                            "agent_id": name,
                            "source": f.source,
                            "lines": tail_within(f.lines, MAX_OUTPUT_BYTES),
                        })),
                        _ => Err(Error::new(ErrorCode::Internal)),
                    },
                    Err(code) => Err(Error::new(ErrorCode::parse(&code))),
                })
            }),
        );
        Some(Ok(node.to_string()))
    }

    /// [`Self::remote_output_ask`], waited for here (at most [`OUTPUT_WAIT`]); for a caller that cannot wait elsewhere. The mesh
    /// tool waits with [`Self::remote_output_begin`] instead, so the agent's connection is never held.
    pub(super) fn remote_output(
        &self,
        caller: &AgentId,
        helper: &str,
        lines: usize,
    ) -> Option<Result<Value, Error>> {
        let (tx, rx) = std::sync::mpsc::channel();
        let node = match self.remote_output_ask(
            caller,
            helper,
            lines,
            Box::new(move |r| {
                let _ = tx.send(r);
            }),
        )? {
            Ok(node) => node,
            Err(e) => return Some(Err(e)),
        };
        Some(rx.recv_timeout(OUTPUT_WAIT).unwrap_or_else(|_| {
            Err(Error::new(ErrorCode::NodeTimeout).with("node_id", node.as_str()))
        }))
    }

    /// The `agent_output` of a helper on another machine as a waiting call (the follow-up of a383d034's review): the request goes
    /// out now and its answer is kept under the returned ticket for [`Self::remote_output_ready`]. `None`: `helper` is not on another
    /// machine.
    pub(super) fn remote_output_begin(
        &self,
        caller: &AgentId,
        helper: &str,
        lines: usize,
    ) -> Option<Result<u64, Error>> {
        self.remote_id(helper)?;
        let ticket = self.names.fetch_add(1, Ordering::Relaxed);
        {
            let mut outs = self.outputs.lock().unwrap_or_else(|e| e.into_inner());
            if outs.len() >= OUTPUTS_MAX {
                return Some(Err(helper_limit("outputs", OUTPUTS_MAX)));
            }
            outs.insert(
                ticket,
                PendingOutput {
                    until: Instant::now() + OUTPUT_WAIT,
                    node: String::new(),
                    answer: None,
                },
            );
        }
        let outputs = Arc::clone(&self.outputs);
        let asked = self.remote_output_ask(
            caller,
            helper,
            lines,
            Box::new(move |r| {
                // Kept only while the call still waits: an abandoned or timed-out one is gone and the late answer is dropped.
                if let Some(p) = outputs
                    .lock()
                    .unwrap_or_else(|e| e.into_inner())
                    .get_mut(&ticket)
                {
                    p.answer = Some(r);
                }
            }),
        );
        let mut outs = self.outputs.lock().unwrap_or_else(|e| e.into_inner());
        match asked {
            Some(Ok(node)) => {
                if let Some(p) = outs.get_mut(&ticket) {
                    p.node = node;
                }
                Some(Ok(ticket))
            }
            Some(Err(e)) => {
                outs.remove(&ticket);
                Some(Err(e))
            }
            None => {
                outs.remove(&ticket);
                None
            }
        }
    }

    /// The answer kept for `ticket`, once it came or its time ran out (`node.timeout`); `None` while it is still on its way.
    pub(super) fn remote_output_ready(&self, ticket: u64) -> Option<Result<Value, Error>> {
        let mut outs = self.outputs.lock().unwrap_or_else(|e| e.into_inner());
        let p = outs.get_mut(&ticket)?;
        let answer = match p.answer.take() {
            Some(a) => a,
            None if Instant::now() >= p.until => {
                Err(Error::new(ErrorCode::NodeTimeout).with("node_id", p.node.as_str()))
            }
            None => return None,
        };
        outs.remove(&ticket);
        Some(answer)
    }

    /// The call waiting on `ticket` went away (cancelled, or its connection ended): its answer, if it comes, is dropped.
    pub(super) fn remote_output_abandon(&self, ticket: u64) {
        self.outputs
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .remove(&ticket);
    }

    /// Applies what the hub link answered, ends starts whose answer never came, and offers unsent results again. From [`Self::tick`].
    pub(super) fn remote_tick(&self) {
        let came: Vec<FromLink> =
            std::mem::take(&mut *self.from_link.lock().unwrap_or_else(|e| e.into_inner()));
        let mut release: Vec<(String, Vec<u8>, AgentId, Vec<u8>)> = Vec::new();
        {
            let mut st = self.st();
            for c in came {
                match c {
                    FromLink::Unsent(r, since) => st.remote.unsent.push((r, since)),
                    FromLink::Followed(helper, state) => {
                        if let Some(f) = st.remote.followed.get_mut(&helper) {
                            f.asking = false;
                            f.at = Some(Instant::now());
                            if !state.is_empty() {
                                f.state = state;
                            }
                        }
                    }
                    FromLink::Accepted(id, Ok(ok)) => {
                        if let Some(v1::command_ok::Result::HelperStartAccepted(a)) = ok.result {
                            if let Some(x) = st.remote.asked.get_mut(&id) {
                                let total =
                                    Duration::from_millis(a.ttl_ms).saturating_add(RESULT_GRACE);
                                x.deadline =
                                    Instant::now().checked_add(total).unwrap_or_else(|| {
                                        Instant::now() + Duration::from_secs(86_400 * 365)
                                    });
                            }
                        }
                    }
                    FromLink::Accepted(id, Err(e)) => {
                        if let Some(x) = st.remote.asked.remove(&id) {
                            // As the target said it: a start grant's `reason` or `limit` goes to the asking agent (ADR-0170).
                            if let Some(t) = st.tickets.get_mut(&x.ticket) {
                                *t = Some(Err(e));
                            }
                            st.busy.remove(&x.caller);
                        }
                    }
                }
            }
            let now = Instant::now();
            let late: Vec<Vec<u8>> = st
                .remote
                .asked
                .iter()
                .filter(|(_, x)| now >= x.deadline)
                .map(|(id, _)| id.clone())
                .collect();
            for id in late {
                if let Some(x) = st.remote.asked.remove(&id) {
                    if let Some(t) = st.tickets.get_mut(&x.ticket) {
                        *t =
                            Some(Err(Error::new(ErrorCode::NodeTimeout)
                                .with("node_id", x.target.as_str())));
                    }
                    st.busy.remove(&x.caller);
                    release.push((x.target, id, x.caller, x.run));
                }
            }
        }
        // A start given up on here withdraws its card there, so nothing starts that nobody tracks.
        for (target, start_id, caller, run) in release {
            self.send_release(&target, &caller, run, start_id, false);
        }
        self.send_results();
    }

    fn send_release(
        &self,
        target: &str,
        caller: &AgentId,
        run: Vec<u8>,
        start_id: Vec<u8>,
        stop_helpers: bool,
    ) {
        let Some(link) = self.st().remote.link.clone() else {
            return;
        };
        link.request(
            v1::command_request::Command::HelperRelease(v1::HelperRelease {
                from_agent: caller.as_str().to_string(),
                from_run_id: run,
                start_id,
                stop_helpers,
                origin: String::new(),
            }),
            target,
            Box::new(|_| {}),
        );
    }

    /// ADR-0119 decision 8: `caller` is gone (or a person stopped it with its helpers): every machine it asked hears it, its waiting
    /// starts are withdrawn there, and with `stop_helpers` its helpers there stop too.
    pub fn release_remote(&self, caller: &AgentId, stop_helpers: bool) {
        let targets = {
            let mut st = self.st();
            let (run, targets) = st.remote.targets.remove(caller).unwrap_or_default();
            for h in st.remote.children.remove(caller).unwrap_or_default() {
                st.remote.followed.remove(&h);
            }
            let waiting: Vec<Vec<u8>> = st
                .remote
                .asked
                .iter()
                .filter(|(_, x)| x.caller == *caller)
                .map(|(id, _)| id.clone())
                .collect();
            for id in &waiting {
                if let Some(x) = st.remote.asked.remove(id) {
                    if let Some(t) = st.tickets.get_mut(&x.ticket) {
                        *t = Some(Err(
                            Error::new(ErrorCode::MeshStartDenied).with("approval_id", "")
                        ));
                    }
                }
            }
            // The one who settles a start gives its mark back: only when a start waiting on another machine was withdrawn here. A
            // start still waiting on this machine keeps its mark when this runs before a stop that may fail (`AgentStop` with its
            // helpers); `agent_ended` gives it back once the agent is gone.
            if !waiting.is_empty() {
                st.busy.remove(caller);
            }
            (run, targets, waiting)
        };
        let (run, targets, _waiting) = (targets.0, targets.1, targets.2);
        for target in targets {
            self.send_release(&target, caller, run.clone(), Vec::new(), stop_helpers);
        }
    }

    /// ADR-0119 decision 7: `agent_wait` and `agent_output` from the asking machine, for a helper whose record names this origin, asking
    /// agent and run (anything else is `agent.not_found`). Waits at most 20 s for `wait_state`, so each answer fits in a forward.
    pub fn remote_follow(&self, f: &v1::HelperFollow) -> Result<v1::HelperFollowResult, Error> {
        let id = AgentId::new(f.agent_id.clone());
        let mine = self.st().remote.started.get(&id).is_some_and(|s| {
            s.asker.origin == f.origin
                && s.asker.agent == f.from_agent
                && s.asker.run == f.from_run_id
        });
        if !mine || f.origin.is_empty() {
            return Err(not_found(&f.agent_id));
        }
        // At most a few follows of one machine at once: each may hold a thread for up to 20 s.
        {
            let mut st = self.st();
            let n = st.remote.following.entry(f.origin.clone()).or_insert(0);
            if *n >= FOLLOWS_PER_ORIGIN {
                return Err(
                    Error::new(ErrorCode::MeshTooManyAsks).with("limit", FOLLOWS_PER_ORIGIN as i64)
                );
            }
            *n += 1;
        }
        let _done = Following {
            spawner: self,
            origin: f.origin.clone(),
        };
        let state = || {
            self.sup()
                .list()
                .iter()
                .find(|v| v.id == id)
                .map_or("exited", state_word)
                .to_string()
        };
        let wanted = f.wait_state.as_str();
        if !wanted.is_empty() && !["idle", "working", "blocked", "done", "exited"].contains(&wanted)
        {
            return Err(invalid("wait_state"));
        }
        let until =
            Instant::now() + Duration::from_millis(u64::from(f.wait_ms.min(MAX_FOLLOW_WAIT_MS)));
        let mut now = state();
        while !wanted.is_empty() && now != wanted && now != "exited" && Instant::now() < until {
            std::thread::sleep(Duration::from_millis(100));
            now = state();
        }
        let (source, lines) = if f.lines == 0 {
            (String::new(), Vec::new())
        } else {
            let lines = (f.lines as usize).min(200);
            let screen = {
                let sup = self.sup();
                sup.terminal(&id)
                    .map(|t| t.inspect(|term| term.bottom_non_empty_lines(lines)))
            };
            let (source, text) = match screen {
                Some(text) => ("screen", text),
                None => (
                    "transcript",
                    self.chat
                        .snapshot(&id)
                        .into_iter()
                        .rev()
                        .take(lines)
                        .rev()
                        .flat_map(|e| e.text.lines().map(str::to_string).collect::<Vec<_>>())
                        .collect::<Vec<_>>(),
                ),
            };
            let start = text.len().saturating_sub(lines);
            // G010 (t-580): these lines go to an agent on another machine, through the hub: the node's secret values are replaced
            // (a transcript's lines already are; a screen's are not). The same node's `agent_output` reads them as they are.
            let lines: Vec<String> = text[start..]
                .iter()
                .map(|l| self.chat.redact_text(l))
                .collect();
            (source.to_string(), tail_within(lines, MAX_OUTPUT_BYTES))
        };
        Ok(v1::HelperFollowResult {
            state: now,
            lines,
            source,
        })
    }

    /// ADR-0119 decision 8: the asking machine says its agent's call ended (`start_id`: that card is withdrawn) or the agent is gone
    /// (no `start_id`: its cards are withdrawn, its right to follow ends and the grants rooted in that run end; with `stop_helpers`, a
    /// person stopped it with its helpers, so its helpers here stop too). Only for this origin's records. Returns the helpers to stop;
    /// the caller stops each as `AgentStop { stop_helpers: true }` does, through the node's own stop path.
    pub fn remote_release(&self, r: &v1::HelperRelease) -> Result<Vec<String>, Error> {
        if r.origin.is_empty() {
            return Err(invalid("origin"));
        }
        let run =
            |a: &Asker| a.origin == r.origin && a.agent == r.from_agent && a.run == r.from_run_id;
        let (withdrawn, stop): (Vec<String>, Vec<AgentId>) = {
            let mut st = self.st();
            let ids: Vec<String> = st
                .remote
                .waiting
                .iter()
                .filter(|(_, w)| {
                    run(&w.asker) && (r.start_id.is_empty() || w.start_id == r.start_id)
                })
                .map(|(id, _)| id.clone())
                .collect();
            for id in &ids {
                st.remote.waiting.remove(id);
            }
            let mut stop = Vec::new();
            if r.start_id.is_empty() {
                st.remote.grants.retain(|g| {
                    !(g.asker.root_node == r.origin
                        && g.asker.root_agent == r.from_agent
                        && g.asker.root_run == r.from_run_id)
                        && !run(&g.asker)
                });
                let mine: Vec<AgentId> = st
                    .remote
                    .started
                    .iter()
                    .filter(|(_, s)| run(&s.asker))
                    .map(|(id, _)| id.clone())
                    .collect();
                for id in mine {
                    st.remote.started.remove(&id);
                    if r.stop_helpers {
                        stop.push(id);
                    }
                }
            }
            (ids, stop)
        };
        for id in withdrawn {
            self.approvals.withdraw(&id);
            if let Some(ev) = &self.events {
                ev.approval_resolved(&id, false, "");
            }
        }
        Ok(stop.into_iter().map(|id| id.as_str().to_string()).collect())
    }

    /// The live standing grants, for `GrantList`.
    pub fn remote_grants(&self, now_ms: u64) -> Vec<v1::RemoteGrantInfo> {
        let views = self.sup().list();
        let mut st = self.st();
        st.remote.grants.retain(|g| now_ms < g.end_ms);
        let running = self.remote_running(&st, &views);
        let now = Instant::now();
        st.remote
            .grants
            .iter()
            .map(|g| v1::RemoteGrantInfo {
                grant_id: g.id.clone(),
                signer_device_id: g.signer.clone(),
                origin_node: g.asker.origin.clone(),
                origin_agent: g.asker.agent.clone(),
                root_node: g.asker.root_node.clone(),
                root_agent: g.asker.root_agent.clone(),
                kind: g.kind.clone(),
                folder: g.folder.clone(),
                any_kind: g.any_kind,
                below_folder: g.below_folder,
                chain: g.chain,
                max_running: g.max_running,
                running: u32::try_from(running.iter().filter(|(_, _, id)| *id == g.id).count())
                    .unwrap_or(u32::MAX),
                starts_this_hour: u32::try_from(
                    g.starts
                        .iter()
                        .filter(|t| now.duration_since(**t) < Duration::from_secs(3600))
                        .count(),
                )
                .unwrap_or(u32::MAX),
                until_ms: g.end_ms,
            })
            .collect()
    }

    /// t-3777 (agora-ac): whether a live standing grant holds `id` (a typing or command grant may not take it, [`crate::grants::Grants`]).
    pub fn holds_remote_grant(&self, id: &str, now_ms: u64) -> bool {
        self.st()
            .remote
            .grants
            .iter()
            .any(|g| g.id == id && now_ms < g.end_ms)
    }

    /// Ends a standing grant by id; whether there was one.
    pub fn revoke_remote_grant(&self, id: &str) -> bool {
        let mut st = self.st();
        let before = st.remote.grants.len();
        st.remote.grants.retain(|g| g.id != id);
        before != st.remote.grants.len()
    }
}

/// A grant's id, signer, signed decision, signature and trust term, checked again on each use.
type Vouch = (String, String, Vec<u8>, Vec<u8>, Option<u64>);

/// One follow of `origin` being answered: counted down when it ends, however it ends.
struct Following<'a> {
    spawner: &'a Spawner,
    origin: String,
}

impl Drop for Following<'_> {
    fn drop(&mut self) {
        let mut st = self.spawner.st();
        if let Some(n) = st.remote.following.get_mut(&self.origin) {
            *n = n.saturating_sub(1);
            if *n == 0 {
                st.remote.following.remove(&self.origin);
            }
        }
    }
}

/// The machines an earlier run of a caller asked, to be told that run is gone, when the caller now asks from another run (a restart,
/// a resume); `None` when it is the same run or it never asked.
fn replace_run(entry: Option<&(Vec<u8>, HashSet<String>)>, current: &[u8]) -> Option<Vec<String>> {
    match entry {
        Some((old, machines)) if old.as_slice() != current => {
            let mut v: Vec<String> = machines.iter().cloned().collect();
            v.sort();
            Some(v)
        }
        _ => None,
    }
}

/// An error the target or the hub answered with, as this node's own.
fn error_of(e: &v1::ErrorInfo) -> Error {
    let mut out = Error::new(ErrorCode::parse(&e.code));
    for (k, v) in &e.params {
        out = match &v.value {
            Some(v1::param_value::Value::Str(s)) => out.with(k, s.as_str()),
            Some(v1::param_value::Value::Int(i)) => out.with(k, *i),
            None => out,
        };
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Review of step 4: a caller asking from a new run releases what its earlier run asked, and only then.
    #[test]
    fn a_new_run_releases_the_machines_its_earlier_run_asked() {
        let entry = (
            vec![1u8],
            HashSet::from(["beta".to_string(), "alpha".to_string()]),
        );
        assert_eq!(replace_run(Some(&entry), &[1]), None);
        assert_eq!(
            replace_run(Some(&entry), &[2]),
            Some(vec!["alpha".to_string(), "beta".to_string()])
        );
        assert_eq!(replace_run(None, &[2]), None);
    }

    /// t-834: a helper asked from Linux for a Windows machine names a Windows folder (and the other way round); the asker passes a
    /// full path of either system and leaves the real check to the target, but still refuses a relative one.
    #[test]
    fn the_asker_takes_a_full_path_of_any_system() {
        for full in [
            "/home/x/project",
            r"D:\Codebox\PROJECTS\Agora",
            "d:/Codebox/Agora",
            r"\\server\share\Agora",
            "//server/share/Agora",
            r"\\?\D:\Agora",
        ] {
            assert!(absolute_on_some_system(full), "{full}");
        }
        for relative in ["", "project", "./x", r"..\x", "D:", "D:project", r"\x", "C"] {
            assert!(!absolute_on_some_system(relative), "{relative}");
        }
    }

    /// Left out or empty, the folder is named as the missing argument; a wrong one is a refused folder with its words.
    #[test]
    fn a_start_on_another_machine_says_that_the_folder_is_missing() {
        for none in [None, Some("")] {
            let missing = Error::new(ErrorCode::MeshBadArgument).with("name", "folder");
            assert_eq!(asked_folder(none), Err(missing), "{none:?}");
        }
        for wrong in ["work", " ", "/w/\u{202e}x", "/w/a\nb"] {
            let refused = Error::new(ErrorCode::MeshFolderNotAllowed).with("folder", wrong);
            assert_eq!(asked_folder(Some(wrong)), Err(refused), "{wrong:?}");
        }
        assert_eq!(asked_folder(Some("/w/p")), Ok("/w/p".to_owned()));
    }
}
