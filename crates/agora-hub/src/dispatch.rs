//! What the hub does with one client command (architecture review R9): the decision, apart from the transport that carries it.
//!
//! [`route`] is pure: it reads who asks ([`Access`]), what they may see ([`Scope`]) and the request, and says whether the command is
//! refused, answered by the hub itself, or forwarded to a node. `server.rs` then does only what the answer says (send the response,
//! call the hub, route). So a change to who may do what is reviewed and tested here, on plain requests, without frames or sockets.
//!
//! Not here yet: a person's own devices (`server.rs::device_command`, ADR-0061), which decides and answers in one place, and the
//! shared terminal size, which is the router's state rather than a rule about who may act.

use std::collections::{HashMap, VecDeque};
use std::time::{Duration, Instant};

use agora_protocol::v1::command_request::Command as C;
use agora_protocol::v1::{self, CommandRequest};
use agora_protocol::{Error, ErrorCode};

use crate::scope::Scope;
use crate::users::{viewer_may, Access, Role};

/// What happens to one client command.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Route {
    /// Refused before any node hears of it (ADR-0049): a viewer's command that changes something, or a member's outside their
    /// projects. `auth.forbidden` with `action`; the audit trail names `action` against the request's `target_node`.
    Forbidden {
        action: String,
    },
    /// A command the hub answers itself was sent with a `target_node`: `protocol.invalid_message` (`field: target_node`).
    TargetNotAllowed,
    CapabilityMissing(&'static str),
    /// ADR-0053: the hub forgets a closed agent, named by its hub-wide key `node/agent` (`node` is its first part, for the audit).
    ForgetAgent {
        agent_id: String,
        node: String,
    },
    /// ADR-0073: the hub forgets an offline machine.
    ForgetNode {
        node_id: String,
        refuse_return: bool,
    },
    /// ADR-0073 Amendment A (t-6196): the unscoped owner names a machine (the hub checks the name and the machine).
    RenameNode {
        node_id: String,
        display_name: String,
    },
    /// ADR-0157 Amendment B: the owner forgets a known folder of a machine; answered by the hub.
    ForgetKnownFolder {
        node_id: String,
        path: String,
    },
    /// ADR-0073: `node.forget` from anyone but the owner. `auth.forbidden`, audited against the named machine.
    ForgetNodeForbidden {
        node_id: String,
    },
    /// ADR-0033: the hub answers from its own view and prices.
    UsageReport,
    AcknowledgeTaskHandoff {
        delivery_id: String,
    },
    BoardEdit(v1::BoardEdit),
    TaskRead(v1::TaskRead),
    TaskTakeBack(v1::TaskTakeBack),
    /// ADR-0156 slice 3 (t-3205 S8b): the unscoped owner's transfer of a shared-board task, answered by the hub itself.
    TaskTransfer(v1::TaskTransfer),
    TaskReviewRead(v1::TaskReviewRead),
    TaskReviewDecide(v1::TaskReviewDecide),
    /// ADR-0130: the owner's channel-notice settings and the bounded read of the notices; the hub's own.
    ProjectNoticesSettingsSet(v1::ProjectNoticesSettingsSet),
    /// ADR-0125 Amendment C: the unscoped owner's switch of a shared board's Review, answered by the hub.
    TaskReviewSet(v1::TaskReviewSet),
    /// ADR-0156 slice 1 (t-2809): the owner's signed quota settings of a project, kept and answered by the hub.
    ProjectQuotaSettingsSet(v1::ProjectQuotaSettingsSet),
    ProjectQuotaSettingsGet(v1::ProjectQuotaSettingsGet),
    /// ADR-0156 slice 2 (t-2155): the hub answers a project's quota view, a task's route advice and the owner's group words itself.
    ProjectQuotaView(v1::ProjectQuotaViewGet),
    TaskRouteAdvice(v1::TaskRouteAdviceGet),
    QuotaGroups,
    ProjectNoticesSettingsGet(v1::ProjectNoticesSettingsGet),
    ProjectNoticesPage(v1::ProjectNoticesPage),
    TaskPickupSettingsSet(v1::TaskPickupSettingsSet),
    TaskPickupSettingsGet(v1::TaskPickupSettingsGet),
    TaskPickupEligibleSet(v1::TaskPickupEligibleSet),
    /// ADR-0113 decision 6: the hub answers from the community theme catalog it keeps (any signed-in person).
    ThemeCatalogList,
    ThemeCatalogGet {
        id: String,
    },
    /// ADR-0122: the owner publishes, changes or removes a shared item (a signed word), or lists them; the hub's own.
    ShareApply {
        /// The `ShareItemSigned` as it came, encoded (decoded where it is checked).
        signed: Vec<u8>,
        remove: bool,
    },
    ShareList {
        with_content: bool,
    },
    /// t-3741 (hub step): a person's Team chat post, handled by the hub ([`crate::hub::Hub::team_chat_post`]): the owner, or a person who
    /// holds the project on some machine (`Scope::command_allowed`); each recipient is checked there.
    TeamChatPost(v1::TeamChatPost),
    /// ADR-0192 (t-10593): the unscoped owner's message to every agent, handled by the hub ([`crate::hub::Hub::broadcast_post`]).
    BroadcastPost(v1::BroadcastPost),
    /// ADR-0169 Amendment A (t-6269 S3d-1a): the unscoped owner's `FlowEnable` or `FlowStop` that names no machine: the hub answers it
    /// for a project its shared board writes ([`crate::hub::Hub::shared_flow_command`]); any other project's is
    /// `protocol.capability_missing` `flow.v1`.
    SharedFlow,
    /// Everything else goes to the node the request names (the router still checks that it is known, connected and able).
    Forward,
}

/// The command's schema name (`AgentStop`), for an error that names what was refused and for the audit trail.
pub fn command_name(req: &CommandRequest) -> String {
    match &req.command {
        Some(C::AgentPromptBound(_)) => return "AgentPromptBound".into(),
        Some(C::AgentPromptBoundStatus(_)) => return "AgentPromptBoundStatus".into(),
        Some(C::Clipboard(_)) => return "Clipboard".into(),
        // Never expand image bytes or prompt content into a debug string.
        Some(C::AgentAttach(_)) => return "AgentAttach".into(),
        Some(C::AgentsPause(_)) => return "AgentsPause".into(),
        Some(C::JobCancel(_)) => return "JobCancel".into(),
        Some(C::JobTailRead(_)) => return "JobTailRead".into(),
        Some(C::AgentPrompt(_)) => return "AgentPrompt".into(),
        _ => {}
    }
    let dbg = format!("{:?}", req.command);
    let inner = dbg.strip_prefix("Some(").unwrap_or(&dbg);
    inner.split('(').next().unwrap_or("").to_string()
}

/// Decides what happens to `req` from `who` (with `scope` for a member or viewer limited to projects; `None` for the owner).
pub fn route(who: &Access, scope: Option<&Scope>, req: &CommandRequest) -> Route {
    let unscoped_owner = who.role == Role::Owner && who.projects.is_none() && scope.is_none();
    let scoped_reader = matches!(who.role, Role::Member | Role::Viewer) && scope.is_some();
    // ADR-0049: a viewer's commands stop here, before any node hears of them. (The node still decides what its devices may do.)
    let may = req.command.as_ref().is_some_and(|c| {
        // ADR-0109: only the hub can issue a durable handoff delivery.
        !matches!(c, C::DeliverTaskHandoff(_) | C::DeliverTaskAcceptanceNotice(_) | C::GithubPollNow(_) | C::BoardJoinV2(_) | C::BoardJoinCommit(_))
            && (!matches!(c, C::AcknowledgeTaskHandoff(_)) || unscoped_owner)
            && (!matches!(c, C::JobCancel(_)) || unscoped_owner)
            && (!matches!(c, C::JobTailRead(_)) || unscoped_owner || scope.is_some())
            // ADR-0153: only the unscoped owner may submit or look up reviewed feedback.
            && (!matches!(c, C::AgentPromptBound(_) | C::AgentPromptBoundStatus(_)) || unscoped_owner)
            // ADR-0155: setting a project role is reserved for the owner.
            && (!matches!(c, C::TeamRoleSet(_) | C::TeamUnbind(_) | C::TeamGrantSet(_) | C::SpecialistRequest(_)) || unscoped_owner)
            // ADR-0156: quota groups and a project's quota settings are the unscoped owner's (and signed by an owner device).
            && (!matches!(
                c,
                C::QuotaGroupSet(_)
                    | C::QuotaGroupClear(_)
                    | C::ProjectQuotaSettingsSet(_)
                    | C::ProjectQuotaSettingsGet(_)
                    // ADR-0156 slice 2: the owner's group words name the machines' accounts.
                    | C::QuotaGroupsGet(_)
            ) || unscoped_owner)
            // ADR-0156 slice 2: what a project may see of its plan limits, and where a task could go: the owner, or a person who holds
            // the project (`Scope::command_allowed`; open question 3, member windows see the same view).
            && (!matches!(c, C::ProjectQuotaViewGet(_) | C::TaskRouteAdviceGet(_))
                || unscoped_owner
                || scoped_reader)
            && (!matches!(c, C::TaskReviewDecide(_)) || unscoped_owner)
            // ADR-0125 Amendment C: a shared board's Review on or off is the unscoped owner's.
            && (!matches!(c, C::TaskReviewSet(_)) || unscoped_owner)
            && (!matches!(c, C::LocalTaskReviewDecide(_))
                || (who.role == Role::Owner && who.projects.is_none()))
            && (!matches!(c, C::LocalTaskReviewRead(_))
                || who.role == Role::Owner || scope.is_some())
            // ADR-0130: only the unscoped owner configures notices. Members may read notices for a granted project.
            && (!matches!(
                c,
                C::ProjectNoticesSettingsSet(_) | C::ProjectNoticesSettingsGet(_)
            ) || unscoped_owner)
            && (!matches!(c, C::ProjectNoticesPage(_))
                || unscoped_owner
                || (who.role == Role::Member && scope.is_some()))
            // ADR-0131: the automatic-pickup settings and marks are the unscoped owner's.
            && (!matches!(
                c,
                C::TaskPickupSettingsSet(_) | C::TaskPickupSettingsGet(_) | C::TaskPickupEligibleSet(_)
            ) || unscoped_owner)
            // ADR-0122: a shared item reaches every agent on every machine: the owner's alone (a node asks on its own connection).
            && (!matches!(c, C::ShareItemPublish(_) | C::ShareItemRemove(_) | C::ShareItemList(_)) || unscoped_owner)
            && !matches!(c, C::ShareItemGet(_))
            // ADR-0148: people edit the shared board through an unscoped owner session.
            && (!matches!(c, C::BoardEdit(_) | C::TaskTakeBack(_)) || unscoped_owner)
            // ADR-0156 slice 3 (t-3205): handing a task on is the owner's (a leader's goes through its node). A checkpoint probe is the
            // hub's own to send to a node: no client's is ever forwarded, the owner's included (agora-ac).
            && (!matches!(c, C::TaskTransfer(_)) || unscoped_owner)
            && !matches!(c, C::TaskCheckpointProbe(_))
            // ADR-0155 slice 2 supplement (t-2128): a team statement is the hub's own, to a node; no client's is ever forwarded. So is a
            // leader's give: only the hub fills `TaskDispatch.leader_give` on its own dispatch (S8), so a node never takes a run stamp a
            // client wrote (agora-ac F1).
            && !matches!(c, C::TeamStatement(_))
            // ADR-0169 (t-6001): enabling and stopping a flow are the unscoped owner's (members do not enable flows in this version). A
            // check request is the board's writer's own, to the task holder's machine: no client's is ever forwarded, so the writer's
            // budget counts every check.
            && (!matches!(c, C::FlowEnable(_) | C::SpecialistFlowEnable(_) | C::FlowStop(_)) || unscoped_owner)
            && !matches!(c, C::FlowCheckRun(_) | C::FlowCheckEnd(_))
            && !matches!(c, C::TaskDispatch(d) if d.leader_give.is_some())
            // t-3205 S11: nor a leader's hand-on, which only the hub fills on its own probe and dispatch (S11b).
            && !matches!(c, C::TaskDispatch(d) if d.leader_transfer.is_some())
            // ADR-0169 Amendment A (t-6269): nor a flow's give, which only the hub fills as a shared project's flow runner (S3d).
            && !matches!(c, C::TaskDispatch(d) if d.flow_give.is_some())
            && (!matches!(c, C::TaskDispatch(d) if d.replace_claim_revision != 0) || unscoped_owner)
            && (!matches!(c, C::TaskDispatch(_)) || unscoped_owner || (who.role == Role::Member && scope.is_some()))
            && (!matches!(c, C::TaskRead(_) | C::TaskReviewRead(_)) || unscoped_owner || scoped_reader)
            // ADR-0142 item 9: installing a program on a machine is the owner's (a member's scope refuses it too; said here outright).
            // t-606: signing an agent in acts for the account on the whole machine: the owner's, said outright.
            && (!matches!(c, C::AgentSignIn(_) | C::AgentDefaultLogin(_))
                || (who.role == Role::Owner && who.projects.is_none()))
            // ADR-0154: a kind's earlier conversations (their titles are conversation content) are the unscoped owner's.
            && (!matches!(c, C::AgentSessions(_) | C::AgentRestart(_) | C::AgentPromptLaunch(_) | C::AgentPromptReview(_)) || (who.role == Role::Owner && who.projects.is_none()))
            // ADR-0154: so is a start that picked one (a member's scope clears the id too; said here outright).
            && (!matches!(c, C::AgentLaunch(a) if !a.resume_session_id.is_empty())
                || (who.role == Role::Owner && who.projects.is_none()))
            && (!matches!(c, C::AgentPackageList(_) | C::AgentInstallPlan(_) | C::AgentInstall(_))
                || (who.role == Role::Owner && who.projects.is_none()))
            // ADR-0166 item 3: so is running an agent's own updater, planned or started.
            && (!matches!(c, C::AgentSelfUpdatePlan(_) | C::AgentSelfUpdate(_))
                || (who.role == Role::Owner && who.projects.is_none()))
            // ADR-0181: the machine's installed programs and update evidence are the unscoped owner's.
            && (!matches!(c, C::AgentVersions(_)) || unscoped_owner)
            // ADR-0067 Amendment A3 (t-6760): turning a way in on or off is the unscoped owner's; the node checks the device's signature.
            // Amendment B: so is the public name of a proxy.
            && (!matches!(c, C::RemoteAccess(_) | C::RemoteProxy(_)) || unscoped_owner)
            // ADR-0192: a message to every agent crosses projects: the unscoped owner's alone in version 1.
            && (!matches!(c, C::BroadcastPost(_)) || unscoped_owner)
            // ADR-0196 (t-11156, the schema step): an agent's offered address and a browser in its tree are for the person who started
            // that agent. Until the hub step checks that person (`Hub::started_by`), only the unscoped owner's are taken.
            && (!matches!(c, C::OpenUrlTake(_) | C::BrowserClose(_)) || unscoped_owner)
            // ADR-0170: a machine's start grant (setting, ending it, stopping what it started) is its owner's, unscoped; the node checks
            // the grant's signature against its own owner devices.
            && (!matches!(c, C::StartGrantSet(_) | C::StartGrantEnd(_) | C::StartedAgentsStop(_))
                || (who.role == Role::Owner && who.projects.is_none()))
            // ADR-0171 decision 5 (t-5890 step 3): making a folder or cloning on a machine is for the people who may start an agent
            // there: the unscoped owner anywhere the machine allows, a member (or an owner's device limited to projects) inside a folder
            // of their projects only (`Scope::command_allowed`; the machine checks the signer's device against its own records too). A
            // viewer never. A member stops only a clone they asked for, from any of their windows (`CloneWatch::asked_by`,
            // server/commands.rs).
            && (!matches!(c, C::FolderCreate(_) | C::RepoClone(_) | C::RepoCloneCancel(_))
                || (who.role == Role::Owner && who.projects.is_none())
                || (matches!(who.role, Role::Owner | Role::Member) && scope.is_some()))
            // ADR-0172 (t-6009): connecting a project to a machine's own GitHub login (or planning or removing it) is the unscoped
            // owner's, said outright: the binding reads with the person's whole `gh` account.
            && (!matches!(
                c,
                C::ProjectGithubConnectPlan(_) | C::ProjectGithubConnect(_) | C::ProjectGithubDisconnect(_)
            ) || (who.role == Role::Owner && who.projects.is_none()))
            // ADR-0019 Amendment A: replacing a machine's program (the one that enforces every limit) is the unscoped owner's, said
            // outright; the node refuses a device limited to projects too.
            && (!matches!(c, C::NodeUpdate(_)) || (who.role == Role::Owner && who.projects.is_none()))
            // ADR-0019 Amendment D and ADR-0073 Amendment A: restarting a machine's Agora and naming a machine are the unscoped owner's;
            // the node checks a restart's signer too.
            && (!matches!(c, C::NodeRestart(_) | C::NodeRename(_))
                || (who.role == Role::Owner && who.projects.is_none()))
            // The assignment link is available to the owner and project-scoped members.
            && (!matches!(c, C::TaskAnchorConversationRead(_))
                || who.role == Role::Owner || (who.role == Role::Member && scope.is_some()))
            && (!matches!(c, C::WorkspaceQuery(q) if q.operation == "history_at")
                || (who.role == Role::Owner && who.projects.is_none()))
            && (who.role != Role::Viewer || viewer_may(c))
            && scope.is_none_or(|s| s.command_allowed(&req.target_node, c))
    });
    if !may {
        return Route::Forbidden {
            action: command_name(req),
        };
    }
    let names_a_node = !req.target_node.is_empty();
    match &req.command {
        // ADR-0155 (t-2125 slice 2b-1): a team command goes to the machine of the agent it names, which writes that project's
        // node-local board; [`team_target`] names it and refuses a machine that did not agree on `team.v1`.
        Some(C::TeamRoleSet(_) | C::TeamUnbind(_)) => Route::Forward,
        // ADR-0155 slice 2 (t-2128 S5a): the leader's grant goes to the machine whose board writes the project's team
        // ([`team_target`]), only one that agreed on `team.leader_give.v1`.
        Some(C::TeamGrantSet(_) | C::SpecialistRequest(_)) => Route::Forward,
        // ADR-0156 slice 1 (t-2809): a project's quota settings are the hub's own; a quota group goes to the machine it names (which
        // checks the signature), and only to one that agreed on `usage.quota_routes.v1` (checked where it is forwarded).
        Some(C::ProjectQuotaSettingsSet(_) | C::ProjectQuotaSettingsGet(_)) if names_a_node => {
            Route::TargetNotAllowed
        }
        Some(C::ProjectQuotaSettingsSet(c)) => Route::ProjectQuotaSettingsSet(c.clone()),
        Some(C::ProjectQuotaSettingsGet(c)) => Route::ProjectQuotaSettingsGet(c.clone()),
        // ADR-0156 slice 2 (t-2155): the hub's own answers; none names a machine.
        Some(C::ProjectQuotaViewGet(_) | C::TaskRouteAdviceGet(_) | C::QuotaGroupsGet(_))
            if names_a_node =>
        {
            Route::TargetNotAllowed
        }
        Some(C::ProjectQuotaViewGet(c)) => Route::ProjectQuotaView(c.clone()),
        Some(C::TaskRouteAdviceGet(c)) => Route::TaskRouteAdvice(c.clone()),
        Some(C::QuotaGroupsGet(_)) => Route::QuotaGroups,
        Some(
            C::LocalTaskReviewRead(_)
            | C::LocalTaskReviewDecide(_)
            | C::AgentPromptBound(_)
            | C::AgentPromptBoundStatus(_),
        ) if !names_a_node => Route::TargetNotAllowed,
        Some(C::AgentForget(_)) if names_a_node => Route::TargetNotAllowed,
        Some(C::AgentForget(f)) => Route::ForgetAgent {
            agent_id: f.agent_id.clone(),
            node: f.agent_id.split('/').next().unwrap_or_default().to_string(),
        },
        // Machines belong to the owner, not to a project; the command names the machine, not a target.
        Some(C::NodeForget(_)) if names_a_node => Route::TargetNotAllowed,
        Some(C::NodeForget(f)) if !unscoped_owner => Route::ForgetNodeForbidden {
            node_id: f.node_id.clone(),
        },
        Some(C::NodeForget(f)) => Route::ForgetNode {
            node_id: f.node_id.clone(),
            refuse_return: f.refuse_return,
        },
        // ADR-0157 Amendment B (t-6195): the hub's own record of a machine's folder, the owner's to change; the command names the
        // machine, not a target, and is never forwarded.
        Some(C::KnownFolderForget(_)) if names_a_node => Route::TargetNotAllowed,
        Some(C::KnownFolderForget(_)) if !unscoped_owner => Route::Forbidden {
            action: command_name(req),
        },
        Some(C::KnownFolderForget(f)) => Route::ForgetKnownFolder {
            node_id: f.node_id.clone(),
            path: f.path.clone(),
        },
        // ADR-0073 Amendment A (t-6196): naming a machine is the hub's own, the unscoped owner's (checked above).
        Some(C::NodeRename(_)) if names_a_node => Route::TargetNotAllowed,
        Some(C::NodeRename(r)) => Route::RenameNode {
            node_id: r.node_id.clone(),
            display_name: r.display_name.clone(),
        },
        // ADR-0019 Amendment D (t-6297): a machine's restart goes to that machine (the unscoped owner's, checked above), which checks
        // the person's signature and its own policy; the router sends it only to a node that offers `node.restart.v1`.
        Some(C::NodeRestart(_)) => Route::Forward,
        Some(C::AcknowledgeTaskHandoff(_)) if names_a_node => Route::TargetNotAllowed,
        Some(C::AcknowledgeTaskHandoff(cmd)) => Route::AcknowledgeTaskHandoff {
            delivery_id: cmd.delivery_id.clone(),
        },
        // ADR-0156 slice 3 (t-3205 S5, S6): the owner's transfer and Take back of a card on a node's own board go to that node
        // (`transfer_target`); the shared board's transfer is the hub's (S8b), and names no node. A client's probe never gets here
        // (refused above); kept apart so no later arm can forward one.
        Some(C::TaskTransfer(t)) if !t.local_board_node_id.is_empty() => Route::Forward,
        Some(C::TaskTakeBack(take)) if !take.local_board_node_id.is_empty() => Route::Forward,
        Some(C::TaskTransfer(_)) if names_a_node => Route::TargetNotAllowed,
        Some(C::TaskTransfer(t)) => Route::TaskTransfer(t.clone()),
        Some(C::TaskCheckpointProbe(_)) => {
            Route::CapabilityMissing(agora_protocol::handshake::TASK_TRANSFER_V1)
        }
        // ADR-0155 slice 2 supplement (t-2128): refused above for every client; kept so no later arm can forward one.
        Some(C::TeamStatement(_)) => {
            Route::CapabilityMissing(agora_protocol::handshake::TEAM_LEADER_GIVE_V1)
        }
        // ADR-0169 (t-6001): a flow is enabled and stopped where the project's board is written: a node's own board goes to that node
        // (which names `flow.v1` as missing unless its broker runs flows); the shared board's writer is the hub (Amendment A, S3d-1a).
        // A client's check request never gets here (refused above); kept so no later arm can forward one.
        Some(C::FlowEnable(_) | C::SpecialistFlowEnable(_) | C::FlowStop(_)) if names_a_node => {
            Route::Forward
        }
        Some(C::FlowEnable(_) | C::SpecialistFlowEnable(_) | C::FlowStop(_)) => Route::SharedFlow,
        Some(C::FlowCheckRun(_)) => {
            Route::CapabilityMissing(agora_protocol::handshake::FLOW_CHECK_V1)
        }
        // ADR-0191: nor the writer's end of a check (refused above as a client's).
        Some(C::FlowCheckEnd(_)) => {
            Route::CapabilityMissing(agora_protocol::handshake::FLOW_CHECK_END_V1)
        }
        // t-3741: a person's Team chat post is the hub's to handle, window -> hub only, and never forwarded to a node as itself (the hub
        // hands it on as `MeshPost.from_person`). It names no machine.
        Some(C::TeamChatPost(_)) if names_a_node => Route::TargetNotAllowed,
        Some(C::TeamChatPost(c)) => Route::TeamChatPost(c.clone()),
        // ADR-0192 (t-10592): the owner's message to every agent is the hub's to handle, window -> hub only, never forwarded as itself;
        // it names no machine. The hub step (t-10593) answers it (`Hub::broadcast_post`).
        Some(C::BroadcastPost(_)) if names_a_node => Route::TargetNotAllowed,
        Some(C::BroadcastPost(c)) => Route::BroadcastPost(c.clone()),
        // ADR-0163 (t-6186): the owner's edit of a card on a machine's own board goes to that machine (the unscoped owner's, checked
        // above); the router sends it only to a node that offers `board.stage.v1`, and the node refuses what its board does not take.
        Some(C::BoardEdit(_)) if names_a_node => Route::Forward,
        // ADR-0163 (t-6381, #1279): a read of a card on a machine's own board goes to that machine (the unscoped owner's or a reader's
        // whose grant holds the project there, checked above), only one that writes that board and offers `task.read.local.v1`
        // ([`local_read_target`]).
        Some(C::TaskRead(_)) if names_a_node => Route::Forward,
        Some(C::TaskTakeBack(_)) if names_a_node => Route::TargetNotAllowed,
        Some(C::TaskRead(read)) => Route::TaskRead(read.clone()),
        Some(C::TaskTakeBack(take)) => Route::TaskTakeBack(take.clone()),
        Some(C::BoardEdit(edit)) => Route::BoardEdit(edit.clone()),
        Some(C::TaskReviewRead(_) | C::TaskReviewDecide(_)) if names_a_node => {
            Route::TargetNotAllowed
        }
        Some(C::TaskReviewRead(read)) => Route::TaskReviewRead(read.clone()),
        Some(C::TaskReviewSet(_)) if names_a_node => Route::TargetNotAllowed,
        Some(C::TaskReviewSet(set)) => Route::TaskReviewSet(set.clone()),
        Some(
            C::ProjectNoticesSettingsSet(_)
            | C::ProjectNoticesSettingsGet(_)
            | C::ProjectNoticesPage(_),
        ) if names_a_node => Route::TargetNotAllowed,
        Some(C::ProjectNoticesSettingsSet(c)) => Route::ProjectNoticesSettingsSet(c.clone()),
        Some(C::ProjectNoticesSettingsGet(c)) => Route::ProjectNoticesSettingsGet(c.clone()),
        Some(C::ProjectNoticesPage(c)) => Route::ProjectNoticesPage(c.clone()),
        Some(
            C::TaskPickupSettingsSet(_) | C::TaskPickupSettingsGet(_) | C::TaskPickupEligibleSet(_),
        ) if names_a_node => Route::TargetNotAllowed,
        Some(C::TaskPickupSettingsSet(c)) => Route::TaskPickupSettingsSet(c.clone()),
        Some(C::TaskPickupSettingsGet(c)) => Route::TaskPickupSettingsGet(c.clone()),
        Some(C::TaskPickupEligibleSet(c)) => Route::TaskPickupEligibleSet(c.clone()),
        Some(C::TaskReviewDecide(decision)) => Route::TaskReviewDecide(decision.clone()),
        Some(C::UsageReport(_)) if names_a_node => Route::TargetNotAllowed,
        Some(C::UsageReport(_)) => Route::UsageReport,
        Some(C::ThemeCatalogList(_) | C::ThemeCatalogGet(_)) if names_a_node => {
            Route::TargetNotAllowed
        }
        Some(C::ThemeCatalogList(_)) => Route::ThemeCatalogList,
        Some(C::ShareItemPublish(_) | C::ShareItemRemove(_) | C::ShareItemList(_))
            if names_a_node =>
        {
            Route::TargetNotAllowed
        }
        Some(C::ShareItemPublish(p)) => Route::ShareApply {
            signed: prost::Message::encode_to_vec(&p.signed.clone().unwrap_or_default()),
            remove: false,
        },
        Some(C::ShareItemRemove(r)) => Route::ShareApply {
            signed: prost::Message::encode_to_vec(&r.signed.clone().unwrap_or_default()),
            remove: true,
        },
        Some(C::ShareItemList(l)) => Route::ShareList {
            with_content: l.with_content,
        },
        Some(C::ThemeCatalogGet(g)) => Route::ThemeCatalogGet { id: g.id.clone() },
        _ => Route::Forward,
    }
}

/// ADR-0095: the most tasks one window may give to agents in [`DISPATCH_WINDOW`].
pub const MAX_DISPATCHES: usize = 8;
/// ADR-0095: the span [`MAX_DISPATCHES`] is counted over.
pub const DISPATCH_WINDOW: Duration = Duration::from_secs(60);

/// How a write was counted against its person's limit ([`WriteRates`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Admit {
    Yes,
    /// Over the limit, and the first refusal in this span: worth one audit row.
    First,
    /// Over the limit again in the same span: refused without a row, so a loop of refused writes cannot fill the audit trail.
    Again,
}

/// ADR-0113 step 4 (and the plugin grants of ADR-0114): each person's recent writes of one kind (their settings value, their plugin
/// grants), kept across all their windows, at most `max` in `window`. Only people who wrote in the last span are kept.
#[derive(Debug)]
pub struct WriteRates {
    max: usize,
    window: Duration,
    seen: std::sync::Mutex<HashMap<String, (VecDeque<Instant>, bool)>>,
}

impl WriteRates {
    pub fn new(max: usize, window: Duration) -> Self {
        Self {
            max,
            window,
            seen: std::sync::Mutex::default(),
        }
    }

    pub fn max(&self) -> usize {
        self.max
    }

    /// Counts one write of `user` at `now`, when it fits.
    pub fn admit(&self, user: &str, now: Instant) -> Admit {
        let mut g = self.seen.lock().unwrap_or_else(|e| e.into_inner());
        let window = self.window;
        g.retain(|_, (recent, _)| {
            while recent
                .front()
                .is_some_and(|t| now.saturating_duration_since(*t) >= window)
            {
                recent.pop_front();
            }
            !recent.is_empty()
        });
        let (recent, refused) = g.entry(user.to_string()).or_default();
        if recent.len() >= self.max {
            if std::mem::replace(refused, true) {
                return Admit::Again;
            }
            return Admit::First;
        }
        *refused = false;
        recent.push_back(now);
        Admit::Yes
    }
}

/// ADR-0113 step 4: the most writes of their own settings value one person may make in [`WRITE_WINDOW`] (a window writes once per
/// change after 1.5 s, and again after a stale refusal).
pub const MAX_SETTINGS_WRITES: usize = 60;
/// ADR-0114: the most plugin grant changes (set or remove) one person may make in [`WRITE_WINDOW`].
pub const MAX_GRANT_WRITES: usize = 30;
pub const WRITE_WINDOW: Duration = Duration::from_secs(60);

/// ADR-0095: the times of each person's recent dispatches, kept by the hub across all of that person's windows and connections (so
/// reconnecting or opening another window does not reset the count). Only people who dispatched in the last minute are kept.
#[derive(Debug, Default)]
pub struct DispatchRates(std::sync::Mutex<HashMap<String, VecDeque<Instant>>>);

impl DispatchRates {
    /// Counts one dispatch of `user` at `now`; false when [`MAX_DISPATCHES`] were already counted in the last [`DISPATCH_WINDOW`].
    pub(crate) fn admit(&self, user: &str, now: Instant) -> bool {
        let mut g = self.0.lock().unwrap_or_else(|e| e.into_inner());
        g.retain(|_, recent| {
            while recent
                .front()
                .is_some_and(|t| now.saturating_duration_since(*t) >= DISPATCH_WINDOW)
            {
                recent.pop_front();
            }
            !recent.is_empty()
        });
        let recent = g.entry(user.to_string()).or_default();
        if recent.len() >= MAX_DISPATCHES {
            return false;
        }
        recent.push_back(now);
        true
    }
}

/// ADR-0155 (t-2125 slice 2b-1): for a team command (`TeamRoleSet`, `TeamUnbind`), the machine it goes to: the one of the agent it
/// names, which writes that project's node-local board (it refuses a project the hub's board writes, `project_id`). An empty
/// `target_node` is filled with it; another one is refused (`agent`, as an identity of another machine), and so is a machine that is
/// not the writer of the project's node-local board when the hub has seen one (`writers`: an agent that moved to another machine). A
/// machine that did not agree on `team.v1` (`offers`) gets nothing (`protocol.capability_missing`). `None`: any other command, or a
/// team command now bound to its machine.
/// ADR-0155 slice 2 (t-2128 S5a): a `TeamGrantSet` goes to the one machine whose node-local board writes the project's team: the grant's
/// leader is that machine's agent (its node signs nothing, but the writer checks the leader against its own ledger); an end names no
/// agent and goes to that machine. A project the hub's shared board writes never reaches here: the hub answers its grant itself
/// (`Hub::shared_team_command`, t-2128 S7a). A project with no writer at all (`protocol.capability_missing` `team.leader_give.v1`) or a
/// machine that did not agree on the capability takes none.
fn grant_target(
    c: &v1::TeamGrantSet,
    offers: impl Fn(&str, &str) -> bool,
    writers: impl Fn(&str) -> Vec<String>,
    req: &mut CommandRequest,
) -> Option<Error> {
    let missing = || {
        Error::new(ErrorCode::ProtocolCapabilityMissing)
            .with("capability", agora_protocol::handshake::TEAM_LEADER_GIVE_V1)
    };
    let writers = writers(&c.project_id);
    let [writer] = writers.as_slice() else {
        return Some(missing());
    };
    let named = match &c.change {
        Some(v1::team_grant_set::Change::Grant(g)) => g
            .leader
            .as_ref()
            .map(|l| l.node_id.as_str())
            .unwrap_or_default(),
        _ => writer.as_str(),
    };
    if named != writer || (!req.target_node.is_empty() && req.target_node != *writer) {
        return Some(Error::new(ErrorCode::ProtocolInvalidMessage).with("field", "grant"));
    }
    if !offers(writer, agora_protocol::handshake::TEAM_LEADER_GIVE_V1) {
        return Some(missing());
    }
    req.target_node = writer.clone();
    None
}

pub fn team_target(
    req: &mut CommandRequest,
    offers: impl Fn(&str, &str) -> bool,
    writers: impl Fn(&str) -> Vec<String>,
) -> Option<Error> {
    if let Some(C::SpecialistRequest(c)) = &req.command {
        // Explicit board identity. A stale selection must never mutate a different writer.
        let cap = agora_protocol::handshake::TEAM_SPECIALISTS_V1;
        let local = writers(&c.project_id);
        if req.target_node.is_empty()
            || !local.contains(&req.target_node)
            || !offers(&req.target_node, cap)
        {
            return Some(Error::new(ErrorCode::ProtocolCapabilityMissing).with("capability", cap));
        }
        return None;
    }
    if let Some(C::TeamGrantSet(c)) = req.command.clone() {
        return grant_target(&c, offers, writers, req);
    }
    let (agent, project) = match req.command.as_ref() {
        Some(C::TeamRoleSet(c)) => (c.agent.as_ref(), c.project_id.as_str()),
        Some(C::TeamUnbind(c)) => (c.agent.as_ref(), c.project_id.as_str()),
        _ => return None,
    };
    let node = agent.map(|a| a.node_id.clone()).unwrap_or_default();
    let writers = writers(project);
    if node.is_empty()
        || (!req.target_node.is_empty() && req.target_node != node)
        || (!writers.is_empty() && !writers.contains(&node))
    {
        return Some(Error::new(ErrorCode::ProtocolInvalidMessage).with("field", "agent"));
    }
    if !offers(&node, agora_protocol::handshake::TEAM_V1) {
        return Some(
            Error::new(ErrorCode::ProtocolCapabilityMissing)
                .with("capability", agora_protocol::handshake::TEAM_V1),
        );
    }
    req.target_node = node;
    None
}

/// ADR-0156 slice 3 (t-3205 S5, S6): for the owner's `TaskTransfer` or `TaskTakeBack` of a card on a node's own board
/// (`local_board_node_id`), why the hub refuses it, or `None` to let it on with that node as its target (any other command too). The
/// target, when the request names one, and the agent a transfer hands the task to must be that node's; the node must have agreed on
/// `task.transfer.v1`; and when the hub has seen the project's node-local writers (`writers`), that node must be one.
pub fn transfer_target(
    req: &mut CommandRequest,
    offers: impl Fn(&str, &str) -> bool,
    writers: impl Fn(&str) -> Vec<String>,
) -> Option<Error> {
    let (node, project, target) = match req.command.as_ref() {
        Some(C::TaskTransfer(t)) => (
            t.local_board_node_id.clone(),
            t.project_id.clone(),
            Some(t.target.as_ref().map(|target| target.node_id.as_str())),
        ),
        Some(C::TaskTakeBack(take)) => (
            take.local_board_node_id.clone(),
            take.project_id.clone(),
            None,
        ),
        _ => return None,
    };
    if node.is_empty() {
        return None;
    }
    let invalid =
        |field: &str| Some(Error::new(ErrorCode::ProtocolInvalidMessage).with("field", field));
    if !req.target_node.is_empty() && req.target_node != node {
        return invalid("target_node");
    }
    // A transfer's target agent must be that node's; a Take back names no agent.
    if target.is_some_and(|target| target != Some(node.as_str())) {
        return invalid("target");
    }
    let writers = writers(&project);
    if !writers.is_empty() && !writers.contains(&node) {
        return invalid("local_board_node_id");
    }
    if !offers(&node, agora_protocol::handshake::TASK_TRANSFER_V1) {
        return Some(
            Error::new(ErrorCode::ProtocolCapabilityMissing)
                .with("capability", agora_protocol::handshake::TASK_TRANSFER_V1),
        );
    }
    req.target_node = node;
    None
}

/// ADR-0067 Amendment A3 (t-6760 step 3): for the owner's `RemoteAccess` (and Amendment B's `RemoteProxy`), why the hub refuses it, or `None` to let it on (any other
/// command too). Turning a way in on or off changes the machine that runs the hub, so the request must name exactly that machine
/// (`local_node`, the node of the hub's own home, `Hub::local_node`): another machine, an empty `target_node` and a hub with no machine
/// of its own are all `remote.not_hub_machine` (`node_id` names what the window asked, empty when it named none). The node still
/// checks the device's signature, its policy and the clock; this is only where the request may go.
pub fn remote_access_target(req: &CommandRequest, local_node: Option<&str>) -> Option<Error> {
    if !matches!(req.command, Some(C::RemoteAccess(_) | C::RemoteProxy(_))) {
        return None;
    }
    let named = req.target_node.as_str();
    match local_node {
        Some(local) if !named.is_empty() && named == local => None,
        _ => Some(Error::new(ErrorCode::RemoteNotHubMachine).with("node_id", named)),
    }
}

/// ADR-0163 (t-6381, #1279): for a `TaskRead` that names a machine (`target_node`), why the hub refuses it, or `None` to let it on (any
/// other command too). The machine must write that project's board (`writers`: the machines whose own board the hub folds for it), so a
/// grant on another machine never reads this one's, and must have agreed on `task.read.local.v1` (`offers`).
pub fn local_read_target(
    req: &CommandRequest,
    offers: impl Fn(&str, &str) -> bool,
    writers: impl Fn(&str) -> Vec<String>,
) -> Option<Error> {
    let Some(C::TaskRead(read)) = req.command.as_ref() else {
        return None;
    };
    let node = req.target_node.as_str();
    if node.is_empty() {
        return None;
    }
    if !writers(&read.project_id).iter().any(|w| w == node) {
        return Some(Error::new(ErrorCode::ProtocolInvalidMessage).with("field", "target_node"));
    }
    if !offers(node, agora_protocol::handshake::TASK_READ_LOCAL_V1) {
        return Some(
            Error::new(ErrorCode::ProtocolCapabilityMissing)
                .with("capability", agora_protocol::handshake::TASK_READ_LOCAL_V1),
        );
    }
    None
}

/// ADR-0095 Amendment A (t-2315): for a `TaskDispatch` bound to a node-local board's writer (`local_board_node_id`), why the hub
/// refuses it, or `None` to let it on (any other command too). The target machine must have agreed on
/// `task.dispatch.local_writer.v1` (`offers`: whether a machine agreed on a capability); the writer must be the command's target; an
/// agent named with its machine (`machine/agent`) must be of that machine; and it replaces no claim (that is the shared board's).
pub fn check_bound_writer(
    req: &CommandRequest,
    offers: impl Fn(&str, &str) -> bool,
) -> Option<Error> {
    let Some(C::TaskDispatch(d)) = req.command.as_ref() else {
        return None;
    };
    let writer = d.local_board_node_id.as_str();
    if writer.is_empty() {
        return None;
    }
    if !offers(
        &req.target_node,
        agora_protocol::handshake::TASK_DISPATCH_LOCAL_WRITER_V1,
    ) {
        return Some(Error::new(ErrorCode::ProtocolCapabilityMissing).with(
            "capability",
            agora_protocol::handshake::TASK_DISPATCH_LOCAL_WRITER_V1,
        ));
    }
    if writer != req.target_node {
        return Some(
            Error::new(ErrorCode::ProtocolInvalidMessage).with("field", "local_board_node_id"),
        );
    }
    if d.agent_id
        .split_once('/')
        .is_some_and(|(machine, _)| machine != writer)
    {
        return Some(Error::new(ErrorCode::MeshRecipientUnknown).with("to", d.agent_id.as_str()));
    }
    if d.replace_claim_revision != 0 {
        return Some(
            Error::new(ErrorCode::ProtocolInvalidMessage).with("field", "replace_claim_revision"),
        );
    }
    None
}

/// ADR-0095, for a command that [`route`] lets through: a `TaskDispatch` gets `by_user` from the person who asks (whatever the client
/// wrote there is replaced) and counts against that person's limit (`task.dispatch_limited`, nothing forwarded). Every try counts,
/// also one the node then refuses. Any other command is left as it is.
pub fn prepare_dispatch(
    who: &Access,
    req: &mut CommandRequest,
    rates: &DispatchRates,
    now: Instant,
) -> Result<(), Error> {
    let Some(C::TaskDispatch(d)) = req.command.as_mut() else {
        return Ok(());
    };
    if !rates.admit(&who.user, now) {
        return Err(Error::new(ErrorCode::TaskDispatchLimited).with("limit", MAX_DISPATCHES as i64));
    }
    d.by_user = who.user.clone();
    Ok(())
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;
    use agora_protocol::v1;

    /// ADR-0067 Amendment A3 (t-6760 step 3): a signed turn on or off of a way in goes only to the node of the hub's own machine; any
    /// other machine, a request naming none and a hub with no machine of its own are `remote.not_hub_machine` with what was named.
    #[test]
    fn remote_access_goes_only_to_the_hubs_own_machine() {
        let ask = |node: &str| CommandRequest {
            request_id: "r".into(),
            target_node: node.into(),
            command: Some(C::RemoteAccess(v1::RemoteAccess::default())),
            ..Default::default()
        };
        assert!(remote_access_target(&ask("home"), Some("home")).is_none());
        // Amendment B: so is the public name of a proxy.
        let mut proxy = ask("desk");
        proxy.command = Some(C::RemoteProxy(v1::RemoteProxy::default()));
        let e = remote_access_target(&proxy, Some("home")).unwrap();
        assert_eq!(e.code, ErrorCode::RemoteNotHubMachine);
        for (named, local) in [
            ("desk", Some("home")),
            ("", Some("home")),
            ("home", None),
            ("", None),
            ("Home", Some("home")),
        ] {
            let e = remote_access_target(&ask(named), local).unwrap();
            assert_eq!(
                e.code,
                ErrorCode::RemoteNotHubMachine,
                "{named:?} {local:?}"
            );
            assert!(e.params.contains_key("node_id"), "{e:?}");
        }
        // Any other command is not its business, whatever it names.
        let other = CommandRequest {
            target_node: "desk".into(),
            command: Some(C::AgentVersions(v1::AgentVersions::default())),
            ..Default::default()
        };
        assert!(remote_access_target(&other, Some("home")).is_none());
    }

    fn who(role: Role) -> Access {
        Access {
            role,
            user: "u".into(),
            projects: None,
            session: String::new(),
            session_key: None,
        }
    }

    /// M1.5 pile replay (hub scope): an owner limited to some projects (`Access.projects` is set) is not the hub's unscoped owner, so the
    /// hub-wide commands (forget a machine or one of its folders, a shared item, a task handoff's acknowledgement) are refused to it as they are
    /// to a member; the unscoped owner is not refused. Before, they checked only `role == Owner`.
    #[test]
    fn a_scoped_owner_cannot_use_the_hub_wide_owner_commands() {
        let scoped = Access {
            role: Role::Owner,
            user: "scoped".into(),
            projects: Some(["p1".to_string()].into_iter().collect()),
            session: String::new(),
            session_key: None,
        };
        let unscoped = who(Role::Owner);
        let scope = Scope::from_view(
            ["n1/p1".to_string()].into_iter().collect(),
            &crate::projection::View::default(),
        );
        let refused = |r: &Route| {
            matches!(
                r,
                Route::Forbidden { .. } | Route::ForgetNodeForbidden { .. }
            )
        };
        for command in [
            C::NodeForget(v1::NodeForget {
                node_id: "laptop".into(),
                ..Default::default()
            }),
            C::KnownFolderForget(v1::KnownFolderForget::default()),
            C::ShareItemPublish(v1::ShareItemPublish::default()),
            C::ShareItemRemove(v1::ShareItemRemove::default()),
            C::ShareItemList(v1::ShareItemList::default()),
            C::AcknowledgeTaskHandoff(v1::AcknowledgeTaskHandoff::default()),
        ] {
            let name = format!("{command:?}");
            let req = CommandRequest {
                command: Some(command),
                ..Default::default()
            };
            assert!(
                refused(&route(&scoped, None, &req)),
                "a scoped owner: {name}"
            );
            // The same through the connection's own scope (what a scoped owner's connection carries): a handoff's acknowledgement
            // and the rest are the unscoped owner's, since the hub-wide history they act on is the owner's alone (ADR-0121, T74).
            assert!(
                refused(&route(&scoped, Some(&scope), &req)),
                "a scoped owner with its scope: {name}"
            );
            assert!(
                !refused(&route(&unscoped, None, &req)),
                "the unscoped owner: {name}"
            );
        }
    }

    /// Review of the first change: the two owner reads that stayed `role == Owner || scope.is_some()` are held to the person's projects by
    /// the scope itself, so a scoped owner reaches its own project's review board and no other's.
    #[test]
    fn a_scoped_owner_is_held_to_its_projects_on_the_review_and_anchor_reads() {
        let scoped = Access {
            role: Role::Owner,
            user: "scoped".into(),
            projects: Some(["n1/p1".to_string()].into_iter().collect()),
            session: String::new(),
            session_key: None,
        };
        let scope = Scope::from_view(
            ["n1/p1".to_string()].into_iter().collect(),
            &crate::projection::View::default(),
        );
        let forbidden = |r: &Route| matches!(r, Route::Forbidden { .. });
        let review = |project: &str| CommandRequest {
            target_node: "n1".into(),
            command: Some(C::LocalTaskReviewRead(v1::LocalTaskReviewRead {
                project_id: project.into(),
                ..Default::default()
            })),
            ..Default::default()
        };
        assert!(
            !forbidden(&route(&scoped, Some(&scope), &review("p1"))),
            "its own project"
        );
        assert!(
            forbidden(&route(&scoped, Some(&scope), &review("p2"))),
            "another project"
        );
        let anchor = CommandRequest {
            target_node: "n1".into(),
            command: Some(C::TaskAnchorConversationRead(
                v1::TaskAnchorConversationRead {
                    agent_id: "n1/someone-else".into(),
                    ..Default::default()
                },
            )),
            ..Default::default()
        };
        assert!(
            forbidden(&route(&scoped, Some(&scope), &anchor)),
            "an agent it was not granted"
        );
    }

    /// ADR-0155 (t-2125 slice 2b-1): team commands are the unscoped owner's and go to a machine; [`team_target`] says which.
    #[test]
    fn team_commands_are_the_owners_and_go_to_a_machine() {
        let owner = who(Role::Owner);
        for command in [
            C::SpecialistRequest(v1::SpecialistRequest::default()),
            C::TeamRoleSet(v1::TeamRoleSet::default()),
            C::TeamUnbind(v1::TeamUnbind::default()),
        ] {
            let req = CommandRequest {
                command: Some(command),
                ..Default::default()
            };
            assert_eq!(route(&owner, None, &req), Route::Forward);
            let scoped = Access {
                projects: Some(["p".to_owned()].into()),
                ..who(Role::Owner)
            };
            assert!(matches!(
                route(&scoped, None, &req),
                Route::Forbidden { .. }
            ));
            for role in [Role::Member, Role::Viewer] {
                assert!(matches!(
                    route(&who(role), None, &req),
                    Route::Forbidden { .. }
                ));
            }
        }
    }

    #[test]
    fn specialist_commands_require_the_selected_writer_and_capability() {
        let mut req = CommandRequest {
            target_node: "n".into(),
            command: Some(C::SpecialistRequest(v1::SpecialistRequest {
                project_id: "p".into(),
                ..Default::default()
            })),
            ..Default::default()
        };
        let capable = |node: &str, cap: &str| {
            node == "n" && cap == agora_protocol::handshake::TEAM_SPECIALISTS_V1
        };
        let local = |_: &str| vec!["n".to_owned()];
        assert!(team_target(&mut req, capable, local).is_none());
        assert!(team_target(&mut req, |_, _| false, local).is_some());
        assert!(team_target(&mut req, capable, |_| vec!["other".into()]).is_some());
        req.target_node.clear();
        assert!(team_target(&mut req, capable, local).is_some());
    }

    /// A team command goes to the machine of the agent it names, and only to one that agreed on `team.v1` and, when the hub has seen
    /// the project's node-local board, writes it; any other command is left as it is.
    #[test]
    fn a_team_command_goes_to_its_agents_machine_when_that_machine_agreed_on_teams() {
        fn identity(node: &str) -> v1::TeamAgentIdentity {
            v1::TeamAgentIdentity {
                node_id: node.into(),
                agent_id: "a".into(),
                first_run_id: vec![1; 16],
            }
        }
        fn set(node: &str, target: &str) -> CommandRequest {
            CommandRequest {
                target_node: target.into(),
                command: Some(C::TeamRoleSet(v1::TeamRoleSet {
                    agent: Some(identity(node)),
                    ..Default::default()
                })),
                ..Default::default()
            }
        }
        fn unbind(node: &str, target: &str) -> CommandRequest {
            CommandRequest {
                target_node: target.into(),
                command: Some(C::TeamUnbind(v1::TeamUnbind {
                    agent: Some(identity(node)),
                    ..Default::default()
                })),
                ..Default::default()
            }
        }
        let none = |_: &str| Vec::new();
        let teams = |node: &str, capability: &str| {
            node == "n1" && capability == agora_protocol::handshake::TEAM_V1
        };
        let code = |e: Option<Error>| {
            e.map(|e| {
                let detail = ["field", "capability"]
                    .iter()
                    .find_map(|k| match e.params.get(*k) {
                        Some(agora_protocol::ParamValue::Str(v)) => Some(v.clone()),
                        _ => None,
                    });
                (e.code.as_str().to_string(), detail.unwrap_or_default())
            })
        };
        for make in [set as fn(&str, &str) -> CommandRequest, unbind] {
            for target in ["", "n1"] {
                let mut req = make("n1", target);
                assert_eq!(code(team_target(&mut req, teams, none)), None);
                assert_eq!(req.target_node, "n1");
            }
            let mut other = make("n1", "n2");
            assert_eq!(
                code(team_target(&mut other, teams, none)),
                Some(("protocol.invalid_message".into(), "agent".into()))
            );
            assert_eq!(other.target_node, "n2");
            let mut nameless = make("", "");
            assert_eq!(
                code(team_target(&mut nameless, teams, none)),
                Some(("protocol.invalid_message".into(), "agent".into()))
            );
            let mut older = make("n2", "");
            assert_eq!(
                code(team_target(&mut older, teams, none)),
                Some((
                    "protocol.capability_missing".into(),
                    agora_protocol::handshake::TEAM_V1.into()
                ))
            );
            assert_eq!(older.target_node, "");
        }
        // The project's node-local board is another machine's: an agent that moved there is not this machine's to name.
        let moved = |_: &str| vec!["n3".to_string()];
        let mut req = set("n1", "");
        assert_eq!(
            code(team_target(&mut req, teams, moved)),
            Some(("protocol.invalid_message".into(), "agent".into()))
        );
        let here = |_: &str| vec!["n3".to_string(), "n1".to_string()];
        let mut req = set("n1", "");
        assert_eq!(code(team_target(&mut req, teams, here)), None);
        let mut no_agent = CommandRequest {
            command: Some(C::TeamUnbind(v1::TeamUnbind::default())),
            ..Default::default()
        };
        assert!(team_target(&mut no_agent, teams, none).is_some());
        let mut other_command = CommandRequest {
            target_node: "n9".into(),
            command: Some(C::AgentStop(v1::AgentStop::default())),
            ..Default::default()
        };
        assert_eq!(
            code(team_target(&mut other_command, |_, _| false, none)),
            None
        );
        assert_eq!(other_command.target_node, "n9");
    }

    /// ADR-0155 slice 2 (t-2128 S5a): a grant goes to the one machine whose node-local board writes the project's team, when its leader
    /// is that machine's agent and the machine agreed on `team.leader_give.v1`; an end goes to that machine; a project with no such
    /// writer (shared) or two, and a machine that did not agree, take none.
    #[test]
    fn the_leaders_grant_goes_to_the_machine_that_writes_the_team() {
        let grant = |leader: &str, target: &str| CommandRequest {
            target_node: target.into(),
            command: Some(C::TeamGrantSet(v1::TeamGrantSet {
                project_id: "p".into(),
                expected_team_version: 1,
                change: Some(v1::team_grant_set::Change::Grant(v1::TeamGrant {
                    leader: Some(v1::TeamAgentIdentity {
                        node_id: leader.into(),
                        agent_id: "a".into(),
                        first_run_id: vec![1; 16],
                    }),
                    ..Default::default()
                })),
            })),
            ..Default::default()
        };
        let end = || CommandRequest {
            command: Some(C::TeamGrantSet(v1::TeamGrantSet {
                project_id: "p".into(),
                expected_team_version: 2,
                change: Some(v1::team_grant_set::Change::End(true)),
            })),
            ..Default::default()
        };
        let offers = |node: &str, capability: &str| {
            node == "n1" && capability == agora_protocol::handshake::TEAM_LEADER_GIVE_V1
        };
        let n1 = |_: &str| vec!["n1".to_string()];
        let code = |e: Option<Error>| e.map(|e| e.code.as_str().to_string());
        for target in ["", "n1"] {
            let mut req = grant("n1", target);
            assert_eq!(code(team_target(&mut req, offers, n1)), None);
            assert_eq!(req.target_node, "n1");
        }
        let mut req = end();
        assert_eq!(code(team_target(&mut req, offers, n1)), None);
        assert_eq!(req.target_node, "n1");
        // A leader on another machine, or a target that is not the writer.
        for mut req in [grant("n2", ""), grant("n1", "n2")] {
            assert_eq!(
                code(team_target(&mut req, offers, n1)).as_deref(),
                Some("protocol.invalid_message")
            );
        }
        // No node-local writer (a shared project: the hub writes its team), two of them, or a writer that did not agree.
        let missing = Some("protocol.capability_missing".to_string());
        let none = |_: &str| Vec::new();
        let two = |_: &str| vec!["n1".to_string(), "n2".to_string()];
        let n2 = |_: &str| vec!["n2".to_string()];
        assert_eq!(
            code(team_target(&mut grant("n1", ""), offers, none)),
            missing
        );
        assert_eq!(
            code(team_target(&mut grant("n1", ""), offers, two)),
            missing
        );
        assert_eq!(code(team_target(&mut grant("n2", ""), offers, n2)), missing);
        assert_eq!(code(team_target(&mut end(), offers, n2)), missing);
    }

    /// ADR-0156 slice 1 (t-2809): the quota commands are the unscoped owner's. A project's settings are the hub's own (refused with a
    /// target), and a quota group goes on to the machine it names.
    #[test]
    fn quota_commands_are_the_owners_settings_stay_on_the_hub_and_groups_go_to_their_machine() {
        let settings = [
            C::ProjectQuotaSettingsSet(v1::ProjectQuotaSettingsSet::default()),
            C::ProjectQuotaSettingsGet(v1::ProjectQuotaSettingsGet::default()),
        ];
        let groups = [
            C::QuotaGroupSet(v1::QuotaGroupSet::default()),
            C::QuotaGroupClear(v1::QuotaGroupClear::default()),
        ];
        for command in settings.iter().chain(&groups) {
            for target_node in ["", "laptop"] {
                let req = CommandRequest {
                    target_node: target_node.into(),
                    command: Some(command.clone()),
                    ..Default::default()
                };
                let routed = route(&who(Role::Owner), None, &req);
                match command {
                    C::ProjectQuotaSettingsSet(s) if target_node.is_empty() => {
                        assert_eq!(routed, Route::ProjectQuotaSettingsSet(s.clone()))
                    }
                    C::ProjectQuotaSettingsGet(g) if target_node.is_empty() => {
                        assert_eq!(routed, Route::ProjectQuotaSettingsGet(g.clone()))
                    }
                    C::ProjectQuotaSettingsSet(_) | C::ProjectQuotaSettingsGet(_) => {
                        assert_eq!(routed, Route::TargetNotAllowed)
                    }
                    _ => assert_eq!(routed, Route::Forward),
                }
                for role in [Role::Member, Role::Viewer] {
                    assert!(matches!(
                        route(&who(role), None, &req),
                        Route::Forbidden { .. }
                    ));
                }
            }
        }
    }

    /// ADR-0156 slice 2 (t-2155): the project's quota view and route advice are the owner's or a person's who holds the project, the
    /// group words the unscoped owner's; the hub answers each itself, and none names a machine.
    #[test]
    fn quota_view_commands_are_for_the_project_and_answered_by_the_hub() {
        let project = "github.com/acme/app#a1b2";
        let view = C::ProjectQuotaViewGet(v1::ProjectQuotaViewGet {
            project_id: project.into(),
        });
        let advice = C::TaskRouteAdviceGet(v1::TaskRouteAdviceGet {
            project_id: project.into(),
            task_id: "t-1".into(),
            ..Default::default()
        });
        let groups = C::QuotaGroupsGet(v1::QuotaGroupsGet {});
        let req = |c: &C| CommandRequest {
            command: Some(c.clone()),
            ..Default::default()
        };
        let answered = |c: &C| match c {
            C::ProjectQuotaViewGet(g) => Route::ProjectQuotaView(g.clone()),
            C::TaskRouteAdviceGet(g) => Route::TaskRouteAdvice(g.clone()),
            _ => Route::QuotaGroups,
        };
        for c in [&view, &advice, &groups] {
            assert_eq!(route(&who(Role::Owner), None, &req(c)), answered(c));
            let named = CommandRequest {
                target_node: "laptop".into(),
                ..req(c)
            };
            assert_eq!(
                route(&who(Role::Owner), None, &named),
                Route::TargetNotAllowed
            );
        }
        let grant = "n/github.com/acme/app#a1b2";
        let holds = Scope::from_view([grant.to_string()].into(), &Default::default());
        let other = Scope::from_view(["n/other".into()].into(), &Default::default());
        for role in [Role::Member, Role::Viewer] {
            let access = Access {
                projects: Some([grant.to_string()].into()),
                ..who(role)
            };
            for c in [&view, &advice] {
                assert_eq!(
                    route(&access, Some(&holds), &req(c)),
                    answered(c),
                    "{role:?}"
                );
                assert!(matches!(
                    route(&access, Some(&other), &req(c)),
                    Route::Forbidden { .. }
                ));
            }
            assert!(matches!(
                route(&access, Some(&holds), &req(&groups)),
                Route::Forbidden { .. }
            ));
        }
    }

    /// ADR-0155 slice 2 (t-2128 S5a): the leader's grant is the unscoped owner's, forwarded to the machine that writes the project's team
    /// ([`team_target`] picks it), with or without a machine named.
    #[test]
    fn the_leaders_grant_is_the_owners_and_goes_on_to_its_writer() {
        for change in [
            v1::team_grant_set::Change::Grant(v1::TeamGrant::default()),
            v1::team_grant_set::Change::End(true),
        ] {
            for target_node in ["", "laptop"] {
                let req = CommandRequest {
                    target_node: target_node.into(),
                    command: Some(C::TeamGrantSet(v1::TeamGrantSet {
                        project_id: "p".into(),
                        expected_team_version: 3,
                        change: Some(change.clone()),
                    })),
                    ..Default::default()
                };
                assert_eq!(route(&who(Role::Owner), None, &req), Route::Forward);
                for role in [Role::Member, Role::Viewer] {
                    assert!(matches!(
                        route(&who(role), None, &req),
                        Route::Forbidden { .. }
                    ));
                }
            }
        }
    }

    /// t-3741: a person's Team chat post is never forwarded to a node as itself, whatever the role or the machine named: the hub takes
    /// the owner's and a member's itself, refuses one that names a machine, and refuses a viewer's.
    #[test]
    fn a_team_chat_post_is_never_forwarded() {
        for target_node in ["", "laptop"] {
            let req = CommandRequest {
                target_node: target_node.into(),
                command: Some(C::TeamChatPost(v1::TeamChatPost {
                    project_id: "p".into(),
                    to_agent_id: "laptop/agent-1".into(),
                    body: "hello".into(),
                })),
                ..Default::default()
            };
            for role in [Role::Owner, Role::Member, Role::Viewer] {
                let routed = route(&who(role), None, &req);
                assert_ne!(routed, Route::Forward, "{role:?} {target_node:?}");
                let expected = match (role, target_node) {
                    (Role::Viewer, _) => Route::Forbidden {
                        action: "TeamChatPost".into(),
                    },
                    (_, "") => Route::TeamChatPost(v1::TeamChatPost {
                        project_id: "p".into(),
                        to_agent_id: "laptop/agent-1".into(),
                        body: "hello".into(),
                    }),
                    _ => Route::TargetNotAllowed,
                };
                assert_eq!(routed, expected, "{role:?} {target_node:?}");
            }
        }
    }

    /// ADR-0155 slice 2 supplement (t-2128 schema step): a team statement is the hub's own, to a node: a client's is refused whatever
    /// its role, with or without a machine named, so none is ever forwarded.
    #[test]
    fn a_clients_team_statement_and_leader_give_are_never_forwarded() {
        for target_node in ["", "laptop"] {
            let req = CommandRequest {
                target_node: target_node.into(),
                command: Some(C::TeamStatement(v1::TeamChanged {
                    project_id: "p".into(),
                    full: true,
                    ..Default::default()
                })),
                ..Default::default()
            };
            for role in [Role::Owner, Role::Member, Role::Viewer] {
                assert!(
                    matches!(route(&who(role), None, &req), Route::Forbidden { .. }),
                    "{role:?} {target_node:?}"
                );
            }
        }
        // A dispatch carrying a leader's give, whoever sends it; the same dispatch without one goes on for the owner as before.
        let dispatch = |give: bool| CommandRequest {
            target_node: "laptop".into(),
            command: Some(C::TaskDispatch(v1::TaskDispatch {
                project_id: "p".into(),
                task_id: "t-1".into(),
                agent_id: "agent-2".into(),
                leader_give: give.then(|| {
                    Box::new(v1::TeamLeaderGive {
                        team_version: 7,
                        from_run_id: vec![1; 16],
                        grant: Some(v1::TeamGrant::default()),
                    })
                }),
                ..Default::default()
            })),
            ..Default::default()
        };
        for role in [Role::Owner, Role::Member, Role::Viewer] {
            assert!(
                matches!(
                    route(&who(role), None, &dispatch(true)),
                    Route::Forbidden { .. }
                ),
                "{role:?}"
            );
        }
        assert!(!matches!(
            route(&who(Role::Owner), None, &dispatch(false)),
            Route::Forbidden { .. }
        ));
    }

    /// ADR-0169 (t-6001 schema step): enabling or stopping a flow is the unscoped owner's; one that names no machine is the hub's to
    /// answer (Amendment A, S3d-1a: a shared project's, or a missing `flow.v1`), and a node's own board's goes to that node. A client's check request is refused whatever its
    /// role, with or without a machine named, so none is ever forwarded.
    #[test]
    fn flows_are_the_owners_and_a_clients_check_request_is_never_forwarded() {
        let req = |target_node: &str, command: C| CommandRequest {
            target_node: target_node.into(),
            command: Some(command),
            ..Default::default()
        };
        let enable = || C::FlowEnable(v1::FlowEnable::default());
        let stop = || C::FlowStop(v1::FlowStop::default());
        for c in [
            enable(),
            C::SpecialistFlowEnable(v1::SpecialistFlowEnable::default()),
            stop(),
        ] {
            for role in [Role::Member, Role::Viewer] {
                assert!(matches!(
                    route(&who(role), None, &req("", c.clone())),
                    Route::Forbidden { .. }
                ));
            }
            assert!(matches!(
                route(&who(Role::Owner), None, &req("", c.clone())),
                Route::SharedFlow
            ));
            assert!(matches!(
                route(&who(Role::Owner), None, &req("laptop", c)),
                Route::Forward
            ));
        }
        for target_node in ["", "laptop"] {
            for role in [Role::Owner, Role::Member, Role::Viewer] {
                let check = req(target_node, C::FlowCheckRun(v1::FlowCheckRun::default()));
                assert!(
                    matches!(route(&who(role), None, &check), Route::Forbidden { .. }),
                    "{role:?} {target_node:?}"
                );
                // ADR-0191: nor the writer's end of one.
                let end = req(target_node, C::FlowCheckEnd(v1::FlowCheckEnd::default()));
                assert!(
                    matches!(route(&who(role), None, &end), Route::Forbidden { .. }),
                    "{role:?} {target_node:?}"
                );
            }
        }
    }

    /// ADR-0169 Amendment A (t-6269 schema step): a flow's give is the hub's own to fill, as a shared project's flow runner (S3d): a
    /// client's dispatch carrying one is refused whatever its role, the unscoped owner's included, and the same dispatch without one goes
    /// on as before.
    #[test]
    fn a_clients_flow_give_is_never_forwarded() {
        let dispatch = |give: bool| CommandRequest {
            target_node: "laptop".into(),
            command: Some(C::TaskDispatch(v1::TaskDispatch {
                project_id: "p".into(),
                task_id: "t-1".into(),
                agent_id: "agent-2".into(),
                flow_give: give.then(|| v1::FlowGive {
                    flow_sha256: vec![3; 32],
                    slot: "developer".into(),
                    team_version: 4,
                }),
                ..Default::default()
            })),
            ..Default::default()
        };
        for role in [Role::Owner, Role::Member, Role::Viewer] {
            assert!(
                matches!(
                    route(&who(role), None, &dispatch(true)),
                    Route::Forbidden { .. }
                ),
                "{role:?}"
            );
        }
        assert!(!matches!(
            route(&who(Role::Owner), None, &dispatch(false)),
            Route::Forbidden { .. }
        ));
    }

    /// t-3205 S11 (schema step): a leader's hand-on is the hub's own to fill (S11b): a client's dispatch carrying one is refused
    /// whatever its role, the unscoped owner's included, and the same dispatch without one goes on as before.
    #[test]
    fn a_clients_leader_transfer_is_never_forwarded() {
        let dispatch = |transfer: bool| CommandRequest {
            target_node: "laptop".into(),
            command: Some(C::TaskDispatch(v1::TaskDispatch {
                project_id: "p".into(),
                task_id: "t-1".into(),
                agent_id: "agent-2".into(),
                dispatch_ref: vec![7; 32],
                leader_transfer: transfer.then(|| {
                    Box::new(v1::TeamLeaderTransfer {
                        team_version: 7,
                        from_run_id: vec![1; 16],
                        grant: Some(v1::TeamGrant::default()),
                        task_id: "t-1".into(),
                        replace_claim_revision: 5,
                        transfer_id: vec![2; 16],
                    })
                }),
                ..Default::default()
            })),
            ..Default::default()
        };
        for role in [Role::Owner, Role::Member, Role::Viewer] {
            assert!(
                matches!(
                    route(&who(role), None, &dispatch(true)),
                    Route::Forbidden { .. }
                ),
                "{role:?}"
            );
        }
        assert!(!matches!(
            route(&who(Role::Owner), None, &dispatch(false)),
            Route::Forbidden { .. }
        ));
    }

    /// ADR-0156 slice 3 (t-3205 schema step, S6, S8b): a transfer and a node board's Take back are the unscoped owner's; the shared
    /// board's transfer is the hub's to answer (aimed at a machine, it is refused), and a node board's Take back goes on to that node
    /// ([`transfer_target`]); a Take back on the shared board goes on as before. A checkpoint probe is the hub's to send: no client's is
    /// forwarded.
    #[test]
    fn a_transfer_is_the_owners_and_the_shared_boards_is_the_hubs() {
        let shared_transfer = v1::TaskTransfer {
            project_id: "p".into(),
            task_id: "t-1".into(),
            ..Default::default()
        };
        let transfer = C::TaskTransfer(shared_transfer.clone());
        let aimed = CommandRequest {
            target_node: "laptop".into(),
            command: Some(transfer.clone()),
            ..Default::default()
        };
        assert_eq!(
            route(&who(Role::Owner), None, &aimed),
            Route::TargetNotAllowed
        );
        let probe = CommandRequest {
            command: Some(C::TaskCheckpointProbe(v1::TaskCheckpointProbe::default())),
            ..Default::default()
        };
        for role in [Role::Owner, Role::Member, Role::Viewer] {
            assert!(
                matches!(route(&who(role), None, &probe), Route::Forbidden { .. }),
                "{role:?}"
            );
        }
        let local_take_back = C::TaskTakeBack(v1::TaskTakeBack {
            project_id: "p".into(),
            task_id: "t-1".into(),
            claim_revision: 3,
            local_board_node_id: "laptop".into(),
        });
        for (command, owners) in [
            (transfer, Route::TaskTransfer(shared_transfer)),
            (local_take_back, Route::Forward),
        ] {
            let req = CommandRequest {
                command: Some(command),
                ..Default::default()
            };
            assert_eq!(route(&who(Role::Owner), None, &req), owners, "{req:?}");
            for role in [Role::Member, Role::Viewer] {
                assert!(
                    matches!(route(&who(role), None, &req), Route::Forbidden { .. }),
                    "{req:?}"
                );
            }
        }
        let shared = CommandRequest {
            command: Some(C::TaskTakeBack(v1::TaskTakeBack {
                project_id: "p".into(),
                task_id: "t-1".into(),
                claim_revision: 3,
                ..Default::default()
            })),
            ..Default::default()
        };
        assert!(matches!(
            route(&who(Role::Owner), None, &shared),
            Route::TaskTakeBack(_)
        ));
    }

    /// ADR-0156 slice 3 (t-3205 S5): the owner's transfer of a node board's card is forwarded to that node, only when it agreed on
    /// `task.transfer.v1`, names its own agent, and (when the hub knows the project's writers) writes that board.
    #[test]
    fn a_node_boards_transfer_goes_to_that_node_only() {
        let transfer = |board: &str, target_node: &str| CommandRequest {
            command: Some(C::TaskTransfer(v1::TaskTransfer {
                project_id: "p".into(),
                task_id: "t-1".into(),
                local_board_node_id: board.into(),
                target: Some(v1::TeamAgentIdentity {
                    node_id: target_node.into(),
                    agent_id: "agent-2".into(),
                    first_run_id: vec![1; 16],
                }),
                ..Default::default()
            })),
            ..Default::default()
        };
        assert_eq!(
            route(&who(Role::Owner), None, &transfer("laptop", "laptop")),
            Route::Forward
        );
        // Only the unscoped owner's: a member, a viewer and an owner scoped to some projects are refused before any node hears it.
        let scoped_owner = Access {
            projects: Some(["p".to_string()].into_iter().collect()),
            ..who(Role::Owner)
        };
        for who in [who(Role::Member), who(Role::Viewer), scoped_owner] {
            assert!(matches!(
                route(&who, None, &transfer("laptop", "laptop")),
                Route::Forbidden { .. }
            ));
        }
        let offers = |node: &str, c: &str| {
            node == "laptop" && c == agora_protocol::handshake::TASK_TRANSFER_V1
        };
        let code = |e: Option<Error>| e.map(|e| e.code);
        let mut ok = transfer("laptop", "laptop");
        assert_eq!(
            code(transfer_target(&mut ok, offers, |_| vec!["laptop".into()])),
            None
        );
        assert_eq!(ok.target_node, "laptop");
        for (mut req, writers) in [
            (transfer("laptop", "desk"), vec![]),
            (transfer("laptop", "laptop"), vec!["desk".to_string()]),
        ] {
            assert_eq!(
                code(transfer_target(&mut req, offers, |_| writers.clone())),
                Some(ErrorCode::ProtocolInvalidMessage)
            );
        }
        let mut named = transfer("laptop", "laptop");
        named.target_node = "desk".into();
        assert_eq!(
            code(transfer_target(&mut named, offers, |_| vec![])),
            Some(ErrorCode::ProtocolInvalidMessage)
        );
        let mut older = transfer("desk", "desk");
        assert_eq!(
            code(transfer_target(&mut older, offers, |_| vec![])),
            Some(ErrorCode::ProtocolCapabilityMissing)
        );
        // The shared board's transfer is not routed to a node.
        let mut shared = transfer("", "laptop");
        assert_eq!(code(transfer_target(&mut shared, offers, |_| vec![])), None);
        assert!(shared.target_node.is_empty());
    }

    /// ADR-0156 slice 3 (t-3205 S6): the owner's Take back of a node board's card is forwarded to that node, only when it agreed on
    /// `task.transfer.v1` and (when the hub knows the project's writers) writes that board. Nobody else's reaches a node.
    #[test]
    fn a_node_boards_take_back_goes_to_that_node_only() {
        let take_back = |board: &str| CommandRequest {
            command: Some(C::TaskTakeBack(v1::TaskTakeBack {
                project_id: "p".into(),
                task_id: "t-1".into(),
                claim_revision: 4,
                local_board_node_id: board.into(),
            })),
            ..Default::default()
        };
        assert_eq!(
            route(&who(Role::Owner), None, &take_back("laptop")),
            Route::Forward
        );
        let scoped_owner = Access {
            projects: Some(["p".to_string()].into_iter().collect()),
            ..who(Role::Owner)
        };
        for who in [who(Role::Member), who(Role::Viewer), scoped_owner] {
            assert!(matches!(
                route(&who, None, &take_back("laptop")),
                Route::Forbidden { .. }
            ));
        }
        let offers = |node: &str, c: &str| {
            node == "laptop" && c == agora_protocol::handshake::TASK_TRANSFER_V1
        };
        let code = |e: Option<Error>| e.map(|e| e.code);
        let mut ok = take_back("laptop");
        assert_eq!(
            code(transfer_target(&mut ok, offers, |_| vec!["laptop".into()])),
            None
        );
        assert_eq!(ok.target_node, "laptop");
        let mut not_a_writer = take_back("laptop");
        assert_eq!(
            code(transfer_target(&mut not_a_writer, offers, |_| vec![
                "desk".into()
            ])),
            Some(ErrorCode::ProtocolInvalidMessage)
        );
        let mut named = take_back("laptop");
        named.target_node = "desk".into();
        assert_eq!(
            code(transfer_target(&mut named, offers, |_| vec![])),
            Some(ErrorCode::ProtocolInvalidMessage)
        );
        // A node that did not agree (an older one would answer it as a command it does not know) hears nothing.
        let mut older = take_back("desk");
        assert_eq!(
            code(transfer_target(&mut older, offers, |_| vec![])),
            Some(ErrorCode::ProtocolCapabilityMissing)
        );
        // The shared board's Take back is the hub's own.
        let mut shared = take_back("");
        assert_eq!(code(transfer_target(&mut shared, offers, |_| vec![])), None);
        assert!(shared.target_node.is_empty());
        assert!(matches!(
            route(&who(Role::Owner), None, &shared),
            Route::TaskTakeBack(_)
        ));
    }

    #[test]
    fn board_edit_is_only_for_an_unscoped_owner_on_the_hub() {
        // ADR-0163: Reopen and a stage change take the same rights as every other board edit.
        let edits = [
            v1::board_edit::Edit::Archive(v1::BoardTaskArchive {
                task_id: "t-1".into(),
                archived: true,
            }),
            v1::board_edit::Edit::Reopen(v1::BoardTaskReopen {
                task_id: "t-1".into(),
                stage: v1::TaskStage::Todo as i32,
            }),
            v1::board_edit::Edit::Change(v1::BoardTaskChange {
                task_id: "t-1".into(),
                stage: Some(v1::TaskStage::Todo as i32),
                ..Default::default()
            }),
        ];
        for edit in edits {
            board_edit_rights(edit);
        }
    }

    fn board_edit_rights(edit: v1::board_edit::Edit) {
        let mut req = CommandRequest {
            command: Some(C::BoardEdit(v1::BoardEdit {
                project_id: "p".into(),
                edit: Some(edit),
            })),
            ..Default::default()
        };
        assert!(matches!(
            route(&who(Role::Owner), None, &req),
            Route::BoardEdit(_)
        ));
        // ADR-0163 (t-6186): naming a machine, it goes to that machine's own board.
        req.target_node = "machine".into();
        assert_eq!(route(&who(Role::Owner), None, &req), Route::Forward);
        let mut scoped = who(Role::Owner);
        scoped.projects = Some(["p".to_owned()].into_iter().collect());
        for target in ["", "machine"] {
            req.target_node = target.into();
            for access in [scoped.clone(), who(Role::Member), who(Role::Viewer)] {
                assert_eq!(
                    route(&access, None, &req),
                    Route::Forbidden {
                        action: "BoardEdit".into()
                    }
                );
            }
        }
    }

    /// ADR-0163 (t-6381, #1279): a `TaskRead` naming a machine goes to that machine's own board, for the unscoped owner and a reader whose
    /// grant holds the project on that machine; never for a grant on another machine, nor a person with no scope. [`local_read_target`]
    /// lets it on only to that board's writer offering `task.read.local.v1`; a read naming no machine is the hub's and left alone.
    #[test]
    fn a_task_read_naming_a_machine_goes_to_its_own_board_for_who_holds_the_project_there() {
        let read = |target: &str, project: &str| {
            req(
                target,
                C::TaskRead(v1::TaskRead {
                    project_id: project.into(),
                    task_id: "t-1".into(),
                }),
            )
        };
        assert_eq!(
            route(&who(Role::Owner), None, &read("n", "p")),
            Route::Forward
        );
        let view = crate::projection::View::default();
        let here = Scope::from_view(["n/p".to_owned()].into(), &view);
        let elsewhere = Scope::from_view(["m/p".to_owned()].into(), &view);
        for role in [Role::Member, Role::Viewer] {
            let access = Access {
                projects: Some(["n/p".to_owned()].into()),
                ..who(role)
            };
            assert_eq!(
                route(&access, Some(&here), &read("n", "p")),
                Route::Forward,
                "{role:?}"
            );
            for (scope, request) in [
                (Some(&elsewhere), read("n", "p")),
                (Some(&here), read("n", "q")),
                (Some(&here), read("m", "p")),
                (None, read("n", "p")),
            ] {
                assert!(
                    matches!(route(&access, scope, &request), Route::Forbidden { .. }),
                    "{role:?} {request:?}"
                );
            }
        }
        // The owner's Take back of a card there still names it in the command, never as the target.
        assert_eq!(
            route(
                &who(Role::Owner),
                None,
                &req("n", C::TaskTakeBack(v1::TaskTakeBack::default()))
            ),
            Route::TargetNotAllowed
        );

        let offers =
            |node: &str, c: &str| node == "n" && c == agora_protocol::handshake::TASK_READ_LOCAL_V1;
        let code = |e: Option<Error>| e.map(|e| (e.code, e.params.get("field").cloned()));
        let writers = |p: &str| {
            if p == "p" {
                vec!["n".to_owned(), "m".to_owned()]
            } else {
                vec![]
            }
        };
        assert_eq!(
            code(local_read_target(&read("n", "p"), offers, writers)),
            None
        );
        assert_eq!(
            code(local_read_target(&read("", "p"), offers, writers)),
            None
        );
        let not_a_writer = Some((
            ErrorCode::ProtocolInvalidMessage,
            Some(agora_protocol::ParamValue::Str("target_node".into())),
        ));
        assert_eq!(
            code(local_read_target(&read("n", "q"), offers, writers)),
            not_a_writer
        );
        assert_eq!(
            code(local_read_target(&read("x", "p"), offers, writers)),
            not_a_writer
        );
        assert_eq!(
            code(local_read_target(&read("m", "p"), offers, writers)),
            Some((ErrorCode::ProtocolCapabilityMissing, None))
        );
        assert_eq!(
            code(local_read_target(
                &req("n", C::BoardEdit(v1::BoardEdit::default())),
                offers,
                writers
            )),
            None
        );
    }

    #[test]
    fn owner_and_viewer_may_read_earlier_chat() {
        let read = req(
            "n1",
            C::ChatEarlierHistory(v1::ChatEarlierHistory {
                agent_id: "a1".into(),
                ..Default::default()
            }),
        );
        for role in [Role::Owner, Role::Viewer] {
            assert!(!matches!(
                route(&who(role), None, &read),
                Route::Forbidden { .. }
            ));
        }
    }

    #[test]
    fn a_job_tail_needs_an_owner_or_an_actual_project_scope() {
        let read = req(
            "n1",
            C::JobTailRead(v1::JobTailRead {
                node_id: "n1".into(),
                job_id: vec![1; 16],
            }),
        );
        for role in [Role::Member, Role::Viewer] {
            assert!(matches!(
                route(&who(role), None, &read),
                Route::Forbidden { .. }
            ));
        }
        assert!(matches!(
            route(&who(Role::Owner), None, &read),
            Route::Forward
        ));
    }

    /// ADR-0150: the last reply is what the agent's terminal already shows: a viewer may read it as the owner and a member may.
    #[test]
    fn every_role_may_ask_for_an_agents_last_reply() {
        let read = req(
            "n1",
            C::AgentLastReply(v1::AgentLastReply {
                agent_id: "a1".into(),
            }),
        );
        for role in [Role::Owner, Role::Member, Role::Viewer] {
            assert!(!matches!(
                route(&who(role), None, &read),
                Route::Forbidden { .. }
            ));
        }
    }

    #[test]
    fn only_the_owner_can_acknowledge_a_handoff_without_a_target() {
        let mut request = CommandRequest {
            command: Some(C::AcknowledgeTaskHandoff(v1::AcknowledgeTaskHandoff {
                delivery_id: "opaque".into(),
            })),
            ..Default::default()
        };
        for role in [Role::Viewer, Role::Member] {
            assert!(matches!(
                route(&who(role), None, &request),
                Route::Forbidden { .. }
            ));
        }
        assert!(matches!(
            route(&who(Role::Owner), None, &request),
            Route::AcknowledgeTaskHandoff { .. }
        ));
        request.target_node = "node".into();
        assert!(matches!(
            route(&who(Role::Owner), None, &request),
            Route::TargetNotAllowed
        ));
    }

    /// ADR-0122: shared items are the owner's: a member's or a viewer's publish, removal or listing is refused before anything is
    /// kept, a target machine is refused, and a client can never fetch an item as a node does.
    #[test]
    fn only_the_owner_publishes_removes_or_lists_shared_items_and_no_client_fetches_one() {
        let commands = [
            C::ShareItemPublish(v1::ShareItemPublish::default()),
            C::ShareItemRemove(v1::ShareItemRemove::default()),
            C::ShareItemList(v1::ShareItemList { with_content: true }),
        ];
        for c in commands {
            let mut request = CommandRequest {
                command: Some(c),
                ..Default::default()
            };
            for role in [Role::Viewer, Role::Member] {
                assert!(matches!(
                    route(&who(role), None, &request),
                    Route::Forbidden { .. }
                ));
            }
            assert!(matches!(
                route(&who(Role::Owner), None, &request),
                Route::ShareApply { .. } | Route::ShareList { with_content: true }
            ));
            request.target_node = "node".into();
            assert!(matches!(
                route(&who(Role::Owner), None, &request),
                Route::TargetNotAllowed
            ));
        }
        let get = CommandRequest {
            command: Some(C::ShareItemGet(v1::ShareItemGet::default())),
            ..Default::default()
        };
        assert!(matches!(
            route(&who(Role::Owner), None, &get),
            Route::Forbidden { .. }
        ));
    }

    /// ADR-0130 and ADR-0131: notice and pickup settings belong to the unscoped owner and name no node.
    #[test]
    fn notice_and_pickup_settings_are_the_owners_at_the_hub() {
        let command = |command| CommandRequest {
            command: Some(command),
            ..Default::default()
        };
        let all = [
            command(C::ProjectNoticesSettingsSet(
                v1::ProjectNoticesSettingsSet::default(),
            )),
            command(C::ProjectNoticesSettingsGet(
                v1::ProjectNoticesSettingsGet::default(),
            )),
            // ADR-0131: the pickup settings and marks are the same.
            command(C::TaskPickupSettingsSet(
                v1::TaskPickupSettingsSet::default(),
            )),
            command(C::TaskPickupSettingsGet(
                v1::TaskPickupSettingsGet::default(),
            )),
            command(C::TaskPickupEligibleSet(
                v1::TaskPickupEligibleSet::default(),
            )),
        ];
        let mut owner = who(Role::Owner);
        owner.projects = None;
        for c in &all {
            assert!(matches!(
                route(&owner, None, c),
                Route::ProjectNoticesSettingsSet(_)
                    | Route::ProjectNoticesSettingsGet(_)
                    | Route::TaskPickupSettingsSet(_)
                    | Route::TaskPickupSettingsGet(_)
                    | Route::TaskPickupEligibleSet(_)
            ));
            let mut aimed = c.clone();
            aimed.target_node = "n".into();
            assert!(matches!(
                route(&owner, None, &aimed),
                Route::TargetNotAllowed
            ));
            for role in [Role::Member, Role::Viewer] {
                let scoped = Access {
                    projects: Some(["n/p".to_string()].into()),
                    ..who(role)
                };
                assert!(matches!(route(&scoped, None, c), Route::Forbidden { .. }));
            }
        }
    }

    /// ADR-0125 Amendment C (t-6479): a shared board's Review on or off is the unscoped owner's, answered by the hub (never aimed at a
    /// machine); a scoped owner, a member and a viewer are refused.
    #[test]
    fn a_shared_boards_review_switch_is_the_unscoped_owners_at_the_hub() {
        let c = CommandRequest {
            command: Some(C::TaskReviewSet(v1::TaskReviewSet {
                project_id: "p".into(),
                enabled: true,
            })),
            ..Default::default()
        };
        let mut owner = who(Role::Owner);
        owner.projects = None;
        assert!(matches!(route(&owner, None, &c), Route::TaskReviewSet(_)));
        let mut aimed = c.clone();
        aimed.target_node = "n".into();
        assert!(matches!(
            route(&owner, None, &aimed),
            Route::TargetNotAllowed
        ));
        for role in [Role::Owner, Role::Member, Role::Viewer] {
            let scoped = Access {
                projects: Some(["n/p".to_string()].into()),
                ..who(role)
            };
            assert!(
                matches!(route(&scoped, None, &c), Route::Forbidden { .. }),
                "{role:?}"
            );
        }
        let mut member = who(Role::Member);
        member.projects = None;
        assert!(matches!(route(&member, None, &c), Route::Forbidden { .. }));
    }

    #[test]
    fn members_page_project_notices_only_under_their_current_grants() {
        let page = |project: &str| CommandRequest {
            command: Some(C::ProjectNoticesPage(v1::ProjectNoticesPage {
                project_id: project.into(),
                ..Default::default()
            })),
            ..Default::default()
        };
        let mut owner = who(Role::Owner);
        owner.projects = None;
        assert!(matches!(
            route(&owner, None, &page("p")),
            Route::ProjectNoticesPage(_)
        ));

        let grants = std::collections::BTreeSet::from(["n/p".to_string()]);
        let scope = Scope::from_view(grants.clone(), &crate::projection::View::default());
        let member = Access {
            projects: Some(grants),
            ..who(Role::Member)
        };
        assert!(matches!(
            route(&member, Some(&scope), &page("p")),
            Route::ProjectNoticesPage(_)
        ));
        assert!(matches!(
            route(&member, Some(&scope), &page("private")),
            Route::Forbidden { .. }
        ));
        let viewer = Access {
            role: Role::Viewer,
            ..member.clone()
        };
        assert!(matches!(
            route(&viewer, Some(&scope), &page("p")),
            Route::Forbidden { .. }
        ));
        assert!(matches!(
            route(&who(Role::Member), None, &page("p")),
            Route::Forbidden { .. }
        ));

        let mut target = page("p");
        target.target_node = "n".into();
        assert!(matches!(
            route(&member, Some(&scope), &target),
            Route::TargetNotAllowed
        ));
        let revoked = Access {
            projects: Some(Default::default()),
            ..member
        };
        let revoked_scope =
            Scope::from_view(Default::default(), &crate::projection::View::default());
        assert!(matches!(
            route(&revoked, Some(&revoked_scope), &page("p")),
            Route::Forbidden { .. }
        ));
    }

    /// t-606: a sign-in goes to a machine only from the owner, never from a member or viewer, whatever their scope says.
    #[test]
    fn signing_an_agent_in_is_the_owners_alone() {
        let request = CommandRequest {
            command: Some(C::AgentSignIn(v1::AgentSignIn::default())),
            target_node: "n".into(),
            ..Default::default()
        };
        let mut owner = who(Role::Owner);
        owner.projects = None;
        assert!(!matches!(
            route(&owner, None, &request),
            Route::Forbidden { .. }
        ));
        for role in [Role::Member, Role::Viewer] {
            for projects in [None, Some(["n/p".to_string()].into())] {
                let other = Access {
                    projects,
                    ..who(role)
                };
                assert!(
                    matches!(route(&other, None, &request), Route::Forbidden { .. }),
                    "{role:?}"
                );
            }
        }
    }

    /// ADR-0154: a kind's earlier conversations go to a machine only from the unscoped owner; never from a member or viewer, nor from
    /// an owner's device limited to projects, whatever their scope says.
    #[test]
    fn a_kinds_earlier_conversations_are_the_unscoped_owners_alone() {
        let request = CommandRequest {
            command: Some(C::AgentSessions(v1::AgentSessions {
                kind: "claude-code".into(),
                path: "/w".into(),
                ..Default::default()
            })),
            target_node: "n".into(),
            ..Default::default()
        };
        let mut owner = who(Role::Owner);
        owner.projects = None;
        assert_eq!(route(&owner, None, &request), Route::Forward);
        let scoped_owner = Access {
            projects: Some(["n/p".to_string()].into()),
            ..who(Role::Owner)
        };
        assert!(matches!(
            route(&scoped_owner, None, &request),
            Route::Forbidden { .. }
        ));
        for role in [Role::Member, Role::Viewer] {
            for projects in [None, Some(["n/p".to_string()].into())] {
                let other = Access {
                    projects,
                    ..who(role)
                };
                assert!(
                    matches!(route(&other, None, &request), Route::Forbidden { .. }),
                    "{role:?}"
                );
            }
        }
        // A start that picked one: the unscoped owner's alone; one that picked none is unchanged.
        let launch = |session: &str| CommandRequest {
            command: Some(C::AgentLaunch(v1::AgentLaunch {
                kind: "claude-code".into(),
                path: "/w".into(),
                resume_session_id: session.into(),
                ..Default::default()
            })),
            target_node: "n".into(),
            ..Default::default()
        };
        let picked = launch("0f3c2a9e-1b2d-4c5e-8f00-123456789abc");
        assert_eq!(route(&owner, None, &picked), Route::Forward);
        assert_eq!(route(&owner, None, &launch("")), Route::Forward);
        let member = Access {
            projects: None,
            ..who(Role::Member)
        };
        for access in [&scoped_owner, &member] {
            assert!(matches!(
                route(access, None, &picked),
                Route::Forbidden { .. }
            ));
        }
        assert_eq!(route(&member, None, &launch("")), Route::Forward);
    }

    #[test]
    fn local_review_commands_require_a_target_and_an_owner_for_deciding() {
        let mut owner = who(Role::Owner);
        owner.projects = None;
        for command in [
            C::LocalTaskReviewRead(v1::LocalTaskReviewRead::default()),
            C::LocalTaskReviewDecide(v1::LocalTaskReviewDecide::default()),
        ] {
            let request = CommandRequest {
                command: Some(command),
                target_node: "n".into(),
                ..Default::default()
            };
            assert_eq!(route(&owner, None, &request), Route::Forward);
            assert!(matches!(
                route(&who(Role::Member), None, &request),
                Route::Forbidden { .. }
            ));
            let mut missing = request;
            missing.target_node.clear();
            assert!(matches!(
                route(&owner, None, &missing),
                Route::TargetNotAllowed
            ));
        }
    }

    #[test]
    fn local_review_report_reads_follow_project_scope_on_the_writer() {
        let request = CommandRequest {
            command: Some(C::LocalTaskReviewRead(v1::LocalTaskReviewRead {
                project_id: "p".into(),
                task_id: "t-1".into(),
                report_revision: 1,
            })),
            target_node: "n".into(),
            ..Default::default()
        };
        let view = crate::projection::View::default();
        for role in [Role::Member, Role::Viewer] {
            let matching = Scope::from_view(["n/p".to_owned()].into(), &view);
            let other = Scope::from_view(["other/p".to_owned(), "n/q".to_owned()].into(), &view);
            assert_eq!(route(&who(role), Some(&matching), &request), Route::Forward);
            assert!(matches!(
                route(&who(role), Some(&other), &request),
                Route::Forbidden { .. }
            ));
        }
    }

    #[test]
    fn default_logins_are_only_forwarded_for_an_unscoped_owner() {
        let request = CommandRequest {
            command: Some(C::AgentDefaultLogin(v1::AgentDefaultLogin::default())),
            target_node: "n".into(),
            ..Default::default()
        };
        let mut owner = who(Role::Owner);
        owner.projects = None;
        assert_eq!(route(&owner, None, &request), Route::Forward);
        for role in [Role::Owner, Role::Member, Role::Viewer] {
            for projects in [None, Some(["n/p".to_string()].into())] {
                if role == Role::Owner && projects.is_none() {
                    continue;
                }
                let access = Access {
                    projects,
                    ..who(role)
                };
                assert!(matches!(
                    route(&access, None, &request),
                    Route::Forbidden { .. }
                ));
            }
        }
    }

    /// ADR-0142 item 9: the three install commands go to a machine only from the owner, never from a member or viewer, even one
    /// whose scope was not applied (the check is outright, not left to the scope's default).
    #[test]
    fn installing_an_agent_is_the_owners_alone() {
        for c in [
            C::AgentPackageList(v1::AgentPackageList::default()),
            C::AgentInstallPlan(v1::AgentInstallPlan::default()),
            C::AgentInstall(v1::AgentInstall::default()),
            // ADR-0166: so is an agent's own updater.
            C::AgentSelfUpdatePlan(v1::AgentSelfUpdatePlan::default()),
            C::AgentSelfUpdate(v1::AgentSelfUpdate::default()),
            C::AgentVersions(v1::AgentVersions {}),
            C::RemoteAccess(v1::RemoteAccess::default()),
            C::RemoteProxy(v1::RemoteProxy::default()),
            C::BroadcastPost(v1::BroadcastPost::default()),
            // ADR-0170: so is a machine's start grant.
            C::StartGrantSet(v1::StartGrantSet::default()),
            C::StartGrantEnd(v1::StartGrantEnd::default()),
            C::StartedAgentsStop(v1::StartedAgentsStop::default()),
            // ADR-0172 (t-6009): so is connecting a project to a machine's GitHub login.
            C::ProjectGithubConnectPlan(v1::ProjectGitHubConnectPlan::default()),
            C::ProjectGithubConnect(v1::ProjectGitHubConnect::default()),
            C::ProjectGithubDisconnect(v1::ProjectGitHubDisconnect::default()),
            // ADR-0019 Amendment A: so is updating a machine.
            C::NodeUpdate(v1::NodeUpdate::default()),
            // ADR-0019 Amendment D (t-6297): so is restarting it.
            C::NodeRestart(v1::NodeRestart::default()),
            // ADR-0196 (t-11156, the schema step): so are an agent's offered address and closing a browser in its tree, until the hub
            // step lets the person who started that agent take them too.
            C::OpenUrlTake(v1::OpenUrlTake::default()),
            C::BrowserClose(v1::BrowserClose::default()),
        ] {
            let request = CommandRequest {
                command: Some(c),
                target_node: "n".into(),
                ..Default::default()
            };
            let mut owner = who(Role::Owner);
            owner.projects = None;
            assert!(!matches!(
                route(&owner, None, &request),
                Route::Forbidden { .. }
            ));
            for role in [Role::Member, Role::Viewer] {
                for projects in [None, Some(["n/p".to_string()].into())] {
                    let other = Access {
                        projects,
                        ..who(role)
                    };
                    assert!(
                        matches!(route(&other, None, &request), Route::Forbidden { .. }),
                        "{role:?}"
                    );
                }
            }
        }
    }

    /// ADR-0192: the owner's message to every agent is never forwarded to a node: the unscoped owner's is the hub's to answer (t-10593),
    /// one naming a machine is not allowed, and an owner's device limited to projects, a member or a viewer is forbidden.
    #[test]
    fn a_message_to_every_agent_is_the_unscoped_owners_and_never_forwarded() {
        let ask = |node: &str| CommandRequest {
            command: Some(C::BroadcastPost(v1::BroadcastPost::default())),
            target_node: node.into(),
            ..Default::default()
        };
        let mut owner = who(Role::Owner);
        owner.projects = None;
        // t-10593: the hub answers it itself.
        assert_eq!(
            route(&owner, None, &ask("")),
            Route::BroadcastPost(v1::BroadcastPost::default())
        );
        assert_eq!(route(&owner, None, &ask("n")), Route::TargetNotAllowed);
        let limited = Access {
            projects: Some(["n/p".to_string()].into()),
            ..who(Role::Owner)
        };
        assert!(matches!(
            route(&limited, None, &ask("")),
            Route::Forbidden { .. }
        ));
        for role in [Role::Member, Role::Viewer] {
            assert!(matches!(
                route(&who(role), None, &ask("")),
                Route::Forbidden { .. }
            ));
        }
    }

    /// ADR-0019 Amendment D (t-6297): the unscoped owner's restart goes to the machine it names; an owner's device limited to projects
    /// is refused here (the node refuses its signature too).
    #[test]
    fn a_restart_goes_to_its_machine_from_the_unscoped_owner_only() {
        let request = CommandRequest {
            command: Some(C::NodeRestart(v1::NodeRestart::default())),
            target_node: "n".into(),
            ..Default::default()
        };
        let mut owner = who(Role::Owner);
        owner.projects = None;
        assert_eq!(route(&owner, None, &request), Route::Forward);
        let limited = Access {
            projects: Some(["n/p".to_string()].into()),
            ..who(Role::Owner)
        };
        assert!(matches!(
            route(&limited, None, &request),
            Route::Forbidden { .. }
        ));
    }

    /// ADR-0171 decision 5 (t-5890 step 3): a new folder, a clone and a clone's stop go from the unscoped owner, and from a member or an
    /// owner's device limited to projects through their scope (inside their projects' folders); never from a viewer, nor from a
    /// member whose scope was not applied.
    #[test]
    fn a_member_makes_folders_and_clones_through_their_scope_and_a_viewer_never() {
        let mut view = crate::projection::View::default();
        view.checkouts
            .insert("n/c1".into(), ("n".into(), "p".into(), "/srv/p".into()));
        let scope = Scope::from_view(["n/p".to_string()].into(), &view);
        for c in [
            C::FolderCreate(v1::FolderCreate {
                parent: "/srv/p".into(),
                name: "new".into(),
                authorization: None,
            }),
            C::RepoClone(v1::RepoClone {
                address: "owner/repo".into(),
                parent: "/srv/p".into(),
                ..Default::default()
            }),
            C::RepoCloneCancel(v1::RepoCloneCancel {
                clone_id: "cl-1-0".into(),
            }),
        ] {
            let request = CommandRequest {
                command: Some(c),
                target_node: "n".into(),
                ..Default::default()
            };
            let mut owner = who(Role::Owner);
            owner.projects = None;
            assert_eq!(route(&owner, None, &request), Route::Forward);
            for role in [Role::Owner, Role::Member] {
                let limited = Access {
                    projects: Some(["n/p".to_string()].into()),
                    ..who(role)
                };
                assert_eq!(
                    route(&limited, Some(&scope), &request),
                    Route::Forward,
                    "{role:?}"
                );
                assert!(
                    matches!(route(&limited, None, &request), Route::Forbidden { .. }),
                    "{role:?}"
                );
            }
            let viewer = Access {
                projects: Some(["n/p".to_string()].into()),
                ..who(Role::Viewer)
            };
            assert!(matches!(
                route(&viewer, Some(&scope), &request),
                Route::Forbidden { .. }
            ));
            assert!(matches!(
                route(&viewer, None, &request),
                Route::Forbidden { .. }
            ));
        }
    }

    #[test]
    fn review_commands_stay_at_the_hub_and_decisions_require_an_owner() {
        let command = |command| CommandRequest {
            command: Some(command),
            ..Default::default()
        };
        let read = command(C::TaskReviewRead(v1::TaskReviewRead::default()));
        let mut decide = command(C::TaskReviewDecide(v1::TaskReviewDecide::default()));
        let mut owner = who(Role::Owner);
        owner.projects = None;
        assert!(matches!(
            route(&owner, None, &read),
            Route::TaskReviewRead(_)
        ));
        assert!(matches!(
            route(&owner, None, &decide),
            Route::TaskReviewDecide(_)
        ));
        for role in [Role::Member, Role::Viewer] {
            let scoped = Access {
                projects: Some(["n/p".to_string()].into()),
                ..who(role)
            };
            assert!(matches!(
                route(&scoped, None, &read),
                Route::Forbidden { .. }
            ));
            assert!(matches!(
                route(&scoped, None, &decide),
                Route::Forbidden { .. }
            ));
        }
        decide.target_node = "node".into();
        assert_eq!(route(&owner, None, &decide), Route::TargetNotAllowed);
    }

    #[test]
    fn shared_board_reads_require_the_project_and_writes_keep_their_role_limits() {
        let project = "github.com/Team/Repo#root";
        let grant = "n/github.com/team/repo#root";
        let mut scope = Scope::from_view([grant.to_string()].into(), &Default::default());
        assert!(scope.admit(&v1::Event {
            producer_id: "n".into(),
            body: Some(v1::event::Body::AgentStarted(v1::AgentStarted {
                agent_id: "a".into(),
                node_id: "n".into(),
                project_id: project.into(),
                ..Default::default()
            })),
            ..Default::default()
        }));
        let other_scope = Scope::from_view(["n/other".into()].into(), &Default::default());
        for role in [Role::Member, Role::Viewer] {
            let access = Access {
                projects: Some([grant.to_string()].into()),
                ..who(role)
            };
            let dispatch = req(
                "n",
                C::TaskDispatch(v1::TaskDispatch {
                    project_id: project.into(),
                    agent_id: "a".into(),
                    task_id: "t-1".into(),
                    ..Default::default()
                }),
            );
            let routed = route(&access, Some(&scope), &dispatch);
            match role {
                Role::Member => assert_eq!(routed, Route::Forward),
                Role::Viewer => assert!(matches!(routed, Route::Forbidden { .. })),
                Role::Owner => unreachable!(),
            }
            let read = req(
                "",
                C::TaskRead(v1::TaskRead {
                    project_id: project.into(),
                    ..Default::default()
                }),
            );
            let mut report = req(
                "",
                C::TaskReviewRead(v1::TaskReviewRead {
                    project_id: project.into(),
                    ..Default::default()
                }),
            );
            assert!(matches!(
                route(&access, Some(&scope), &read),
                Route::TaskRead(_)
            ));
            assert!(matches!(
                route(&access, Some(&scope), &report),
                Route::TaskReviewRead(_)
            ));
            for command in [&read, &report] {
                for denied_scope in [None, Some(&other_scope)] {
                    assert!(matches!(
                        route(&access, denied_scope, command),
                        Route::Forbidden { .. }
                    ));
                }
            }
            report.target_node = "n".into();
            assert_eq!(
                route(&access, Some(&scope), &report),
                Route::TargetNotAllowed
            );
            for cmd in [
                C::TaskReviewDecide(v1::TaskReviewDecide::default()),
                C::BoardEdit(v1::BoardEdit::default()),
                C::TaskTakeBack(v1::TaskTakeBack::default()),
                C::TaskDispatch(v1::TaskDispatch {
                    replace_claim_revision: 1,
                    ..Default::default()
                }),
                C::TaskPickupSettingsGet(v1::TaskPickupSettingsGet::default()),
                C::TaskPickupSettingsSet(v1::TaskPickupSettingsSet::default()),
                C::TaskPickupEligibleSet(v1::TaskPickupEligibleSet::default()),
                C::ProjectNoticesSettingsGet(v1::ProjectNoticesSettingsGet::default()),
                C::ProjectNoticesSettingsSet(v1::ProjectNoticesSettingsSet::default()),
            ] {
                assert!(matches!(
                    route(&access, Some(&scope), &req("", cmd)),
                    Route::Forbidden { .. }
                ));
            }
        }
    }

    /// A person's writes past the limit are refused until the span has passed; only the first refusal of a span is worth a row; other
    /// people are counted apart.
    #[test]
    fn writes_are_limited_per_person_and_refusals_coalesce() {
        let rates = WriteRates::new(3, Duration::from_secs(60));
        let t0 = Instant::now();
        for _ in 0..3 {
            assert_eq!(rates.admit("eda", t0), Admit::Yes);
        }
        assert_eq!(rates.admit("eda", t0), Admit::First);
        assert_eq!(rates.admit("eda", t0), Admit::Again);
        assert_eq!(
            rates.admit("eda", t0 + Duration::from_secs(30)),
            Admit::Again
        );
        assert_eq!(rates.admit("bo", t0), Admit::Yes);
        let later = t0 + Duration::from_secs(61);
        assert_eq!(rates.admit("eda", later), Admit::Yes);
        assert_eq!(rates.max(), 3);
    }

    fn req(target: &str, command: C) -> CommandRequest {
        CommandRequest {
            request_id: "r".into(),
            idempotency_key: String::new(),
            target_node: target.into(),
            command: Some(command),
        }
    }

    fn stop() -> C {
        C::AgentStop(v1::AgentStop {
            agent_id: "a1".into(),
            stop_helpers: false,
        })
    }

    fn forget_node(refuse_return: bool) -> C {
        C::NodeForget(v1::NodeForget {
            node_id: "old".into(),
            refuse_return,
        })
    }

    #[test]
    fn the_owners_commands_are_forwarded_or_answered_by_the_hub() {
        let owner = who(Role::Owner);
        assert_eq!(route(&owner, None, &req("n1", stop())), Route::Forward);
        let usage = C::UsageReport(v1::UsageReport::default());
        assert_eq!(
            route(&owner, None, &req("", usage.clone())),
            Route::UsageReport
        );
        assert_eq!(
            route(&owner, None, &req("", forget_node(true))),
            Route::ForgetNode {
                node_id: "old".into(),
                refuse_return: true
            }
        );
        let forget_agent = C::AgentForget(v1::AgentForget {
            agent_id: "n1/a1".into(),
        });
        assert_eq!(
            route(&owner, None, &req("", forget_agent.clone())),
            Route::ForgetAgent {
                agent_id: "n1/a1".into(),
                node: "n1".into()
            }
        );
        // What the hub answers itself names no node.
        for c in [usage, forget_node(false), forget_agent] {
            assert_eq!(route(&owner, None, &req("n1", c)), Route::TargetNotAllowed);
        }
    }

    #[test]
    fn a_window_cannot_send_a_hub_handoff_delivery() {
        let delivery = C::DeliverTaskHandoff(v1::DeliverTaskHandoff::default());
        assert_eq!(
            route(&who(Role::Owner), None, &req("n1", delivery)),
            Route::Forbidden {
                action: "DeliverTaskHandoff".into()
            }
        );
    }

    #[test]
    fn a_viewer_only_reads_and_a_request_without_a_command_is_refused() {
        let viewer = who(Role::Viewer);
        assert_eq!(
            route(&viewer, None, &req("n1", stop())),
            Route::Forbidden {
                action: "AgentStop".into()
            }
        );
        let list = C::AgentList(v1::AgentList::default());
        assert_eq!(route(&viewer, None, &req("n1", list)), Route::Forward);
        // Forgetting a machine changes something: refused as any viewer command that does, before the owner check.
        assert_eq!(
            route(&viewer, None, &req("", forget_node(false))),
            Route::Forbidden {
                action: "NodeForget".into()
            }
        );
        let empty = CommandRequest {
            request_id: "r".into(),
            ..Default::default()
        };
        assert_eq!(
            route(&who(Role::Owner), None, &empty),
            Route::Forbidden {
                action: "None".into()
            }
        );
    }

    #[test]
    fn a_member_acts_only_in_their_projects_and_never_forgets_a_machine() {
        let member = Access {
            projects: Some(["n1/mine".to_string()].into()),
            ..who(Role::Member)
        };
        let scope = Scope::from_view(
            member.projects.clone().unwrap(),
            &crate::projection::View::default(),
        );
        // An agent the scope cannot place in a granted project is not theirs.
        assert_eq!(
            route(&member, Some(&scope), &req("n1", stop())),
            Route::Forbidden {
                action: "AgentStop".into()
            }
        );
        // A command about a whole machine is no project's: the scope refuses it first.
        assert_eq!(
            route(&member, Some(&scope), &req("", forget_node(false))),
            Route::Forbidden {
                action: "NodeForget".into()
            }
        );
        // Without a scope that refuses it first, a member's `node.forget` still stops at the owner check.
        assert_eq!(
            route(&member, None, &req("", forget_node(false))),
            Route::ForgetNodeForbidden {
                node_id: "old".into()
            }
        );
        // The target check comes before the owner check, as it did when this was inline: a member who also names a target is told
        // about the target, not about the owner rule (a reviewer found no test held this order).
        assert_eq!(
            route(&member, None, &req("n1", forget_node(false))),
            Route::TargetNotAllowed
        );
    }

    /// ADR-0157 Amendment B: forgetting a known folder is the hub's answer to the owner only. A member, scoped or not, and a viewer
    /// are refused; any sender that names a target is told about the target first.
    #[test]
    fn only_the_owner_forgets_a_known_folder_and_it_never_goes_to_a_node() {
        let forget = C::KnownFolderForget(v1::KnownFolderForget {
            node_id: "n1".into(),
            path: "/code/old".into(),
        });
        assert_eq!(
            route(&who(Role::Owner), None, &req("", forget.clone())),
            Route::ForgetKnownFolder {
                node_id: "n1".into(),
                path: "/code/old".into()
            }
        );
        let member = Access {
            projects: Some(["n1/mine".to_string()].into()),
            ..who(Role::Member)
        };
        let scope = Scope::from_view(
            member.projects.clone().unwrap(),
            &crate::projection::View::default(),
        );
        let refused = Route::Forbidden {
            action: "KnownFolderForget".into(),
        };
        assert_eq!(
            route(&member, Some(&scope), &req("", forget.clone())),
            refused
        );
        assert_eq!(route(&member, None, &req("", forget.clone())), refused);
        assert_eq!(
            route(&who(Role::Viewer), None, &req("", forget.clone())),
            refused
        );
        for access in [who(Role::Owner), member] {
            assert_eq!(
                route(&access, None, &req("n1", forget.clone())),
                Route::TargetNotAllowed
            );
        }
    }

    /// ADR-0113 decision 6: every signed-in person may read the theme catalog (whether it is on is the hub's answer, not a refusal), and
    /// the hub answers it itself: one that names a machine is refused, never forwarded.
    #[test]
    fn everyone_may_ask_the_hub_for_the_theme_catalog_and_it_never_goes_to_a_node() {
        let list = C::ThemeCatalogList(v1::ThemeCatalogList::default());
        let get = C::ThemeCatalogGet(v1::ThemeCatalogGet {
            id: "harbour".into(),
        });
        let member = Access {
            projects: Some(["n1/mine".to_string()].into()),
            ..who(Role::Member)
        };
        let scope = Scope::from_view(
            member.projects.clone().unwrap(),
            &crate::projection::View::default(),
        );
        let viewer = Access {
            projects: Some(["n1/mine".to_string()].into()),
            ..who(Role::Viewer)
        };
        for (person, scope) in [
            (who(Role::Owner), None),
            (member.clone(), Some(&scope)),
            (viewer, Some(&scope)),
            (who(Role::Viewer), None),
        ] {
            assert_eq!(
                route(&person, scope, &req("", list.clone())),
                Route::ThemeCatalogList
            );
            assert_eq!(
                route(&person, scope, &req("", get.clone())),
                Route::ThemeCatalogGet {
                    id: "harbour".into()
                }
            );
            for c in [list.clone(), get.clone()] {
                assert_eq!(
                    route(&person, scope, &req("n1", c)),
                    Route::TargetNotAllowed
                );
            }
        }
    }

    /// #1044: clients tell the hub's refusal for a person's role from a machine's refusal for a limited device by `action`: the hub names
    /// the refused command's schema name, a node names its own lowercase action (`directory`, `grant.create`, `approval.resolve`). The
    /// window and the terminal client word a start, a folder, a resume and an answer for the person when it is the schema name.
    #[test]
    fn a_refusal_for_a_persons_role_names_the_refused_command_by_its_schema_name() {
        let member = Access {
            projects: Some(["n1/mine".to_string()].into()),
            ..who(Role::Member)
        };
        let scope = Scope::from_view(
            member.projects.clone().unwrap(),
            &crate::projection::View::default(),
        );
        let commands = [
            ("AgentLaunch", C::AgentLaunch(v1::AgentLaunch::default())),
            ("AgentStart", C::AgentStart(v1::AgentStart::default())),
            ("AgentResume", C::AgentResume(v1::AgentResume::default())),
            (
                "DirectoryInspect",
                C::DirectoryInspect(v1::DirectoryInspect::default()),
            ),
            (
                "DirectoryList",
                C::DirectoryList(v1::DirectoryList::default()),
            ),
            (
                "ApprovalResolve",
                C::ApprovalResolve(v1::ApprovalResolve::default()),
            ),
        ];
        for (name, command) in commands {
            let refused = Route::Forbidden {
                action: name.into(),
            };
            assert_eq!(
                route(&who(Role::Viewer), None, &req("n1", command.clone())),
                refused
            );
            assert_eq!(route(&member, Some(&scope), &req("n1", command)), refused);
        }
        // What the window asks for its cost is the owner's only (it stops asking when the hub says the session is not the owner's).
        assert_eq!(
            route(
                &member,
                Some(&scope),
                &req("", C::UsageReport(v1::UsageReport::default()))
            ),
            Route::Forbidden {
                action: "UsageReport".into()
            }
        );
    }

    /// ADR-0049 Amendment A (#1049): a member chooses folders and starts agents inside a project granted on that machine; a viewer
    /// granted the same project stays read-only; a folder outside it is refused as #1044 words a role refusal (the schema name).
    #[test]
    fn a_member_works_in_folders_of_a_granted_project_and_a_viewer_with_the_same_grant_does_not() {
        let mut view = crate::projection::View::default();
        view.apply(&v1::Event {
            producer_id: "n1".into(),
            seq: 1,
            at_ms: 1,
            body: Some(v1::event::Body::CheckoutDiscovered(
                v1::CheckoutDiscovered {
                    checkout_id: "c1".into(),
                    node_id: "n1".into(),
                    project_id: "mine".into(),
                    path: "/srv/mine".into(),
                },
            )),
        });
        let granted = || Some(["n1/mine".to_string()].into());
        let member = Access {
            projects: granted(),
            ..who(Role::Member)
        };
        let viewer = Access {
            projects: granted(),
            ..who(Role::Viewer)
        };
        let scope = Scope::from_view(granted().unwrap_or_default(), &view);
        let commands = |path: &str| {
            [
                (
                    "DirectoryList",
                    C::DirectoryList(v1::DirectoryList {
                        path: path.into(),
                        authorization: None,
                    }),
                ),
                (
                    "DirectoryInspect",
                    C::DirectoryInspect(v1::DirectoryInspect {
                        path: path.into(),
                        ..Default::default()
                    }),
                ),
                (
                    "AgentLaunch",
                    C::AgentLaunch(v1::AgentLaunch {
                        path: path.into(),
                        project_id: "mine".into(),
                        kind: "shell".into(),
                        ..Default::default()
                    }),
                ),
            ]
        };
        for (name, command) in commands("/srv/mine/api") {
            assert_eq!(
                route(&member, Some(&scope), &req("n1", command.clone())),
                Route::Forward,
                "{name}"
            );
            assert_eq!(
                route(&viewer, Some(&scope), &req("n1", command)),
                Route::Forbidden {
                    action: name.into()
                }
            );
        }
        for path in ["/srv", "/srv/mine/../theirs", ""] {
            for (name, command) in commands(path) {
                assert_eq!(
                    route(&member, Some(&scope), &req("n1", command.clone())),
                    Route::Forbidden {
                        action: name.into()
                    },
                    "{path}"
                );
                assert_eq!(
                    route(&member, Some(&scope), &req("n2", command)),
                    Route::Forbidden {
                        action: name.into()
                    },
                    "{path} on another machine"
                );
            }
        }
        for (name, command) in commands("/srv/mine") {
            assert_eq!(
                route(&member, Some(&scope), &req("n2", command)),
                Route::Forbidden {
                    action: name.into()
                },
                "{name} on another machine"
            );
        }
    }

    /// ADR-0095: the hub writes who asked (a client's own `by_user` is replaced) and lets a person give 8 tasks a minute, no more,
    /// however many windows or connections they use.
    #[test]
    fn a_dispatch_names_the_person_and_a_window_may_give_eight_a_minute() {
        let dispatch = |by: &str| {
            req(
                "n1",
                C::TaskDispatch(v1::TaskDispatch {
                    leader_transfer: None,
                    flow_give: None,
                    leader_give: None,
                    replace_claim_revision: 0,
                    local_board_node_id: String::new(),
                    project_id: "p".into(),
                    task_id: "t".into(),
                    agent_id: "a".into(),
                    by_user: by.into(),
                    dispatch_ref: Vec::new(),
                }),
            )
        };
        let rate = DispatchRates::default();
        let t0 = Instant::now();
        let person = who(Role::Member);
        for i in 0..MAX_DISPATCHES {
            let mut r = dispatch("someone-else");
            prepare_dispatch(&person, &mut r, &rate, t0 + Duration::from_secs(i as u64)).unwrap();
            assert!(matches!(&r.command, Some(C::TaskDispatch(d)) if d.by_user == "u"));
        }
        let mut r = dispatch("");
        let e = prepare_dispatch(&person, &mut r, &rate, t0 + Duration::from_secs(30)).unwrap_err();
        assert_eq!(e.code, ErrorCode::TaskDispatchLimited);
        assert_eq!(
            e.params.get("limit"),
            Some(&agora_protocol::ParamValue::Int(8))
        );
        // Another person has a count of their own.
        let mut theirs = dispatch("");
        prepare_dispatch(
            &Access {
                user: "v".into(),
                ..who(Role::Member)
            },
            &mut theirs,
            &rate,
            t0 + Duration::from_secs(30),
        )
        .unwrap();
        // A refused one does not count, and the first falls out of the window after a minute.
        prepare_dispatch(&person, &mut r, &rate, t0 + DISPATCH_WINDOW).unwrap();
        // Other commands are not touched and not counted.
        let mut other = req("n1", stop());
        let before = other.clone();
        for _ in 0..20 {
            prepare_dispatch(&person, &mut other, &rate, t0).unwrap();
        }
        assert_eq!(other, before);
    }
}
