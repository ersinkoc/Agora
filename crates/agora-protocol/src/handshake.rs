//! Handshake and capability negotiation (docs/specs/protocol.md section 1). Pure functions over the
//! generated messages; no I/O.

use crate::error::{Error, ErrorCode};
use crate::v1::{Hello, Resume, ResumeOk, Welcome};

/// ADR-0141: a project-scoped GitHub refresh on the hub/node link.
pub const GITHUB_TRACKING_V1: &str = "github.tracking.v1";
pub const GITHUB_ACTION_PREPARE_V1: &str = "github.action-prepare.v1";
pub const GITHUB_ACTIONS_V1: &str = "github.actions.v1";
/// ADR-0146: a prepared comment or review carries the receipt marker of its action id (`GitHubPreparedAction.receipt_suffix`), which
/// the hub accepts as the only difference from the saved draft. Each side sends or accepts it only when both agreed.
pub const GITHUB_ACTION_RECEIPTS_V1: &str = "github.action-receipts.v1";

/// The node can answer a signed default subscription login query (ADR-0149).
pub const DEFAULT_LOGIN_V1: &str = "agent.default_login.v1";

/// ADR-0150: the node answers `AgentLastReply` (a terminal agent's last reply from its session file).
pub const LAST_REPLY_V1: &str = "agent.last_reply.v1";
/// ADR-0168: `chat.subscribe` and `chat.history` serve a terminal agent's conversation, read from its own session file, for a kind
/// whose `AgentKind.transcript` is true (a node without it answers a terminal agent's chat with an empty ring).
pub const CHAT_TRANSCRIPT_V1: &str = "chat.transcript.v1";
/// ADR-0153: reviewed Preview feedback bound to its destination run, with an explicit receipt lookup.
pub const BOUND_PREVIEW_FEEDBACK_V1: &str = "agent.prompt.bound.v1";
/// ADR-0086 Amendment B (t-947): the hub takes owner-signed standby grants (`StandbyGrantDraft`, `StandbyGrantSet`). Hub only.
pub const HUB_STANDBY_V1: &str = "hub.standby.v1";
/// ADR-0086 step 4 (t-947): the hub serves a standby's replication connection (`ROLE_STANDBY`, `replica.proto`). Hub only.
pub const HUB_REPLICA_V1: &str = "hub.replica.v1";
/// ADR-0086 Amendment D (t-2320): on a replication connection, the hub checks the copy's `ReplicaHello.last_event_hash` and sends its
/// head in `ReplicaEvents.head_pos`; the standby records that its run's head came on the stream. Offered by a standby and agreed by the
/// hub; only when both did. Named in the schema step; neither side offers it until the build steps.
pub const HUB_REPLICA_HEAD_V1: &str = "hub.replica.head.v1";
/// ADR-0086 Amendment E (t-3558): automatic takeover. A standby states it in its replication `Hello` when its machine answers votes
/// (`AGORA-VOTE1`) and watches its hub; the hub states it when it keeps the lease and takes a record with a takeover part, and takes a
/// part only listing machines whose standby stated it. Named in S3; the standby states it from S5, the hub from S4.
pub const HUB_AUTO_TAKEOVER_V1: &str = "hub.auto_takeover.v1";

/// ADR-0039 Amendment E: the hub answers `BoardRecover` (EXPORT, RESET, STATUS) for the owner of the whole hub; offered to that owner's
/// windows only, which show no recovery buttons without it. Hub only.
pub const BOARD_RECOVER_V1: &str = "board.recover.v1";

/// ADR-0039 Amendment F (t-6750): a member, a viewer or a scoped owner may ask `BoardRecover` STATUS for a project their grant covers and
/// is answered `board.unavailable` (the board is refused) or `board.recover_not_needed`, never its size or hash; offered to every
/// window, which then shows the notice (no buttons) for a refused board. Hub only.
pub const BOARD_RECOVER_NOTICE_V1: &str = "board.recover.notice.v1";

/// ADR-0109: durable cross-node task handoff delivery on the hub/node link.
pub const TASK_HANDOFF_V1: &str = "mesh.task_handoff.v1";

/// ADR-0112: the hub answers `BoardCall{tool: "fleet_status"}` (every machine and running agent of the hub, for agents).
pub const FLEET_STATUS_V1: &str = "mesh.fleet_status.v1";
/// ADR-0126: the link carries subtask creation on Review-enabled shared boards.
pub const BOARD_LOCAL_REVIEW_V1: &str = "board.local_review.v1";
/// ADR-0125 Amendment A: a durable node-local Review board promotion.
pub const BOARD_JOIN_V2: &str = "board.join.v2";
/// ADR-0125 Amendment D: a node repeats an ordinary board join after a lost answer.
pub const BOARD_JOIN_REPEAT_V1: &str = "board.join.repeat.v1";
/// ADR-0148: shared board edits in windows and agent give-backs over the node link.
pub const BOARD_EDIT_V1: &str = "board.edit.v1";
/// ADR-0148: task detail/history and guarded shared dispatch reassignment.
pub const BOARD_HISTORY_V1: &str = "board.history.v1";
/// ADR-0163: the hub keeps `TaskFields.stage` (To do), sends `TaskFields.waits` (Blocked) and answers `BoardTaskReopen`; a window offers
/// To do and Reopen only when its hub sent it. Offered to windows only.
pub const BOARD_STAGE_V1: &str = "board.stage.v1";
/// ADR-0163 (t-6381, #1279): a node answers `TaskRead` for a card on its own board (detail and dependencies from that board, its claim
/// revision the card's `assignment_revision`). The hub forwards a `TaskRead` that names a node (`target_node`) only to one that offers
/// it and writes that project's board, for the unscoped owner or a window whose grant holds the project there. Offered by a node that
/// writes a board of its own, and published to windows, which open such a card's details only then.
pub const TASK_READ_LOCAL_V1: &str = "task.read.local.v1";
/// ADR-0163 Amendment A (t-5961): the hub answers the owner's `BoardTaskFinish` (Mark done, Send to review); a window offers the two
/// moves only when its hub sent it. Offered to windows only.
pub const BOARD_FINISH_V1: &str = "board.finish.v1";

/// ADR-0163 Amendment B: this node takes a finish on its own board only signed by the person's device
/// (`BoardTaskFinish.authorization`, `board_finish::signed_message`), and refuses an unsigned one. Offered on a node's link beside
/// `board.finish.v1`; the hub forwards a finish to such a node only with the window's signature, and an unsigned one only to a node that
/// offers `board.finish.v1` alone. Not published to windows.
pub const BOARD_FINISH_SIGNED_V1: &str = "board.finish.signed.v1";

/// ADR-0142 Amendment C: named for decision 4's window word and kept reserved and unused: a window sends no Hello capabilities, so
/// what it says (that it shows an `archive-tree` plan's files before it is signed) is carried by each list and plan request it sends
/// (`AgentPackageList.tree`, `AgentInstallPlan.tree`), and the node gates on those fields alone (without them it lists a tree entry as
/// not offered here and refuses its plan, detail `window`).
pub const AGENT_INSTALL_TREE_V1: &str = "agent.install.tree.v1";

/// ADR-0125 Amendment C (t-6479): the hub answers the unscoped owner's `TaskReviewSet` (a shared board's Review on or off); a window
/// offers the switch only when its hub sent it. Offered to windows only.
pub const TASK_REVIEW_SET_V1: &str = "task.review.set.v1";
/// ADR-0155: advertised once the project team writer is available.
pub const TEAM_V1: &str = "team.v1";
/// ADR-0185. Owner-managed project specialist catalogue.
pub const TEAM_SPECIALISTS_V1: &str = "team.specialists.v1";
pub const BOARD_SUBTASKS_V1: &str = "board.subtasks.v1";
pub const BOARD_TASK_ANCHORS_V1: &str = "board.task_anchors.v1";
/// ADR-0131: the link carries `BoardCall { tool: "task_take_next" }` (an idle agent's automatic pickup) with the node's run id and
/// request sequence. Named in the schema step; no node or hub offers it until the build steps.
pub const BOARD_TAKE_NEXT_V1: &str = "board.take_next.v1";
/// ADR-0130 Amendment C (t-6547): the link carries `BoardCall { tool: "project_notices" }`, an agent's read of its own project's
/// channel notices, stamped with the calling run. Offered by a node with a mesh whose messages may cross nodes, agreed by a hub that
/// answers it; on any other link the node answers the tool `protocol.capability_missing` and sends nothing.
pub const BOARD_PROJECT_NOTICES_V1: &str = "board.project_notices.v1";
/// ADR-0130 Amendment B: the node carries the hub's `TaskDispatch.dispatch_ref` into the claim it makes (`BoardCall.dispatch_ref`), so the
/// hub can tell the person who gave the task when it is accepted. Named in the schema step; offered by nobody until the build steps.
pub const TASK_DISPATCH_REF_V1: &str = "task.dispatch_ref.v1";
/// ADR-0095 Amendment A: a `TaskDispatch` may name the node that writes a node-local Review board (`local_board_node_id`), and that
/// node gives the task only from its own writable local board of the project. The window and terminal client offer Give on a local
/// card only when the hub and that writer both offered it. Named in the schema step; offered by nobody until the build steps (t-2315).
pub const TASK_DISPATCH_LOCAL_WRITER_V1: &str = "task.dispatch.local_writer.v1";
/// ADR-0128: a node can durably deliver notices to a verified parent run's inbox.
pub const TASK_ACCEPTANCE_NOTICE_V1: &str = "board.task_acceptance_notice.v1";
/// ADR-0119: a helper started on another machine (`HelperStart`, `HelperStartResult`, `HelperFollow`, `HelperRelease`). Named in the
/// schema step; no node or hub offers it until build steps 2 to 4.
pub const MESH_SPAWN_REMOTE: &str = "mesh.spawn.remote";
/// ADR-0147 Amendment A: the node sends `AgentUnreadChanged` (an agent's unread Team chat count) only on a link that negotiated this;
/// the hub keeps it in `AgentSnapshot.unread_messages` and `unread_since_ms`.
pub const MESH_UNREAD_V1: &str = "mesh.unread.v1";
/// ADR-0147 Amendment B (t-3966): the node sends `AgentUnreadChanged.keys` (an opaque key per newest unread item, at most 64) only on a
/// link that negotiated this; the hub keeps them in `AgentSnapshot.unread_keys`. A channel post's copies carry one `MeshPost.post_id`.
/// Named in the schema step; offered by nobody until the hub and node steps.
pub const MESH_UNREAD_KEYS_V1: &str = "mesh.unread_keys.v1";
/// ADR-0180. Bounded wake reasons on unread counts.
pub const MESH_UNREAD_WAKE_V1: &str = "mesh.unread_wake.v1";
/// ADR-0190 Amendment B (t-11064): the node sends `AgentUnreadChanged.wake_outcome` (the bound host's acknowledgement outcome,
/// words only) only on a link that negotiated this together with `mesh.unread.v1`; the hub keeps the last in
/// `AgentSnapshot.unread_wake_outcome`. Named in the schema step; offered by nobody until the node and hub steps.
pub const MESH_UNREAD_WAKE_OUTCOME_V1: &str = "mesh.unread_wake_outcome.v1";
/// ADR-0175 decision 6 (t-6332): the node sends `AgentReachChanged` (how mail reaches an agent, in words) only on a link that negotiated
/// this; the hub keeps the last in `AgentSnapshot.mesh_reach` and `mesh_reach_reason`. Named in the schema step; offered by nobody until
/// the node and hub steps.
pub const MESH_REACH_V1: &str = "mesh.reach.v1";
/// ADR-0176: a board's writer sends `FlowUseChanged` (how much of its budget a flow in force has used) only on a link that negotiated
/// this; the hub keeps the latest in `FlowInForce.use`. Named in the schema step; offered by nobody until the hub and node steps.
pub const FLOW_USE_V1: &str = "flow.use.v1";
/// ADR-0175 decision 6 (t-6332): a node sends and takes `MeshPost.node_notice` (its notice about its own agent to a sender on another
/// machine), and the hub carries it only between two nodes that agreed on this. Named in the schema step; offered by nobody until the
/// node and hub steps.
pub const MESH_NOTICE_V1: &str = "mesh.notice.v1";
/// ADR-0190 Amendment B (t-11064): a node's `delivery_outcome` notice about its host-mode agent to a sender on another machine
/// travels as `MeshPost.node_notice` word `outcome` and is relayed only between two nodes that agreed on this. Named in the schema
/// step; offered by nobody until the node and hub steps.
pub const MESH_WAKE_NOTICE_V1: &str = "mesh.wake_notice.v1";
/// ADR-0161: the node sends `AgentActivity` frames (an agent's one-line activity, kind `AGENT_ACTIVITY` on the events stream, memory
/// only) only on a link that negotiated this; the hub keeps the last line in `AgentSnapshot.activity` and lists it to windows.
pub const AGENT_ACTIVITY_V1: &str = "agent.activity.v1";
/// t-3741: a person's Team chat message. The hub hands a `MeshPost` with `from_person` only to a node whose link negotiated this, and
/// lists it in its `Welcome` to windows, which show the Team chat composer only then (`TeamChatPost`, `PersonMessagePosted`).
pub const TEAM_CHAT_POST_V1: &str = "team_chat.post.v1";
/// ADR-0192 (t-10592): the owner's message to every agent (`BroadcastPost`, `BroadcastPosted`, `Event.broadcast_posted`) and its
/// copies to a node marked `MeshPost.broadcast`. Named in the schema step; offered by nobody until the hub and node steps.
pub const MESH_BROADCAST_V1: &str = "mesh.broadcast.v1";
/// The hub supports the encrypted clipboard for signed-in devices (ADR-0164).
pub const CLIPBOARD_V1: &str = "clipboard.v1";
/// ADR-0164 Amendment B (t-10571): the hub takes one clipboard item off every device (`ClipboardCommand.remove`). A window without it
/// hides an item in that window only.
pub const CLIPBOARD_REMOVE_V1: &str = "clipboard.remove.v1";
/// ADR-0166 (t-5518): a node runs an agent kind's own updater (`AgentSelfUpdatePlan`, `AgentSelfUpdate`, `AgentSelfUpdateFinished`,
/// the memory-only `AgentSelfUpdateOutput` frames, kind `AGENT_SELF_UPDATE_OUTPUT`). Named in the schema step; offered by nobody until
/// the node and hub steps.
pub const AGENT_SELF_UPDATE_V1: &str = "agent.self_update.v1";
/// ADR-0181: the node answers the owner's installed version and update evidence query.
pub const AGENT_VERSIONS_V1: &str = "agent.versions.v1";
/// ADR-0067 Amendment A3 (t-6760): the node on the hub's own machine turns Tailscale access on or off for a signed `RemoteAccess`.
/// Named in the schema step; offered by nobody until the node step, and then only while its policy `remote.from_window` is on. Not in the
/// hub's published list (that list is full): the hub reads it from its own machine's link, never a window.
pub const REMOTE_ACCESS_V1: &str = "remote.access.v1";
/// ADR-0170 (t-5861): a node keeps start grants and starts agents an agent asks for under them with no card (`StartGrantSet`,
/// `StartGrantEnd`, `StartedAgentsStop`, `GrantListResult.start_grants`, `AgentStarted.start_grant_id`). Named in the schema step; offered
/// by nobody until the node and hub steps.
pub const AGENT_START_GRANT_V1: &str = "agent.start_grant.v1";
/// ADR-0171 (t-5890): a node makes one folder from the Start an agent dialog (`FolderCreate`). Named in the schema step; offered by
/// nobody until the node and hub steps, and then only while the node's policy `files.folder_create` is on.
pub const FILES_FOLDER_CREATE_V1: &str = "files.folder_create.v1";
/// ADR-0171 (t-5890): a node clones a repository with its own git (`RepoClone`, `RepoCloneCancel`, `RepoCloneFinished`, the memory-only
/// `RepoCloneProgress` frames, kind `REPO_CLONE_PROGRESS`). Named in the schema step; offered by nobody until the node and hub steps,
/// and then only while the node's policy `git.clone` is on.
pub const GIT_CLONE_V1: &str = "git.clone.v1";
/// ADR-0172 (t-6009): a node reads a project's GitHub through the machine's own `gh` login and connects one from the window
/// (`ProjectGitHubConnectPlan`, `ProjectGitHubConnect`, `ProjectGitHubDisconnect`, `ProjectGitHubResult.read_only`). Named in the schema
/// step; offered by nobody until the node step, and then only while the node's policy `github.gh_read` is not `off`.
pub const GITHUB_GH_READ_V1: &str = "github.gh_read.v1";
/// ADR-0173 (t-5974): a node records `WorkspaceHeldChanged` for its shared folders, and the hub keeps it and tells the project's leader.
/// Named in the schema step; offered by nobody until the node step (a node offers it under its policy `workspace.held_notice`), and
/// agreed by the hub from its step.
pub const WORKSPACE_HELD_NOTICE_V1: &str = "workspace.held_notice.v1";
/// ADR-0041 Amendment C: the node sends `NodeTyping` (how it gates typing into its terminals) only on a link that negotiated this; the
/// hub keeps the newest in `NodeSnapshot.typing`, the reason for the owner's full window only.
pub const NODE_TYPING_V1: &str = "node.typing.v1";
/// ADR-0122: shared skills and MCP servers (`ShareItemPublish`, `ShareItemList`, `ShareItemRemove`, `ShareItemGet`). Named in the
/// schema step; no node or hub offers it until the build steps.
pub const SHARE_ITEMS: &str = "share.items";
/// ADR-0122 Amendment B decision 7: an agent's started-with list (`AgentStarted.shared_items`, `AgentSnapshot.shared_items`) also names
/// the items in its scope that it was not given, each with `SharedItemRef.not_given_code`; a node sends those only on a link that
/// negotiated this, since an older hub or window would show them as given. Named in the schema step (t-2316); offered by nobody until
/// the build step.
pub const SHARE_ITEMS_NOT_GIVEN: &str = "share.items.not_given";
/// ADR-0069 Amendment B (t-2572): `AgentKind.found_outside` is filled: for a kind whose program is not on the node's PATH, the first
/// folder of the node's fixed list that holds it, home-relative. The hub passes it to every role unchanged (it is always one of the
/// fixed strings); an older peer ignores the field.
pub const KINDS_FOUND_OUTSIDE: &str = "kinds.found_outside";
/// t-6238 (the event resend audit's S5): the node reads `EventRefused` (events stream kind 17): before ending the link over an event it
/// cannot store, the hub tells such a node why, and the node shows it and holds off. Named in the schema step; offered by nobody until
/// the node step.
pub const EVENTS_REFUSED_V1: &str = "events.refused.v1";
/// ADR-0019 Amendment A (t-601): the hub keeps releases its owner added (`agora hub releases`) and answers `ReleaseList` (the owner's
/// window: every channel; a node: its own).
pub const HUB_RELEASES_V1: &str = "hub.releases.v1";
/// ADR-0019 Amendment A (t-601): the node applies updates from the hub (`NodeUpdate`), under a supervisor that restarts into one and
/// puts the previous program back. Offered by the node only then; the hub routes a window's `NodeUpdate` only to a node that offers it.
pub const NODE_UPDATE_V1: &str = "node.update.v1";
/// ADR-0019 Amendment C, C1 and C2 (t-5509): the hub checks the release host itself and tells its owner's window of newer releases
/// (`ReleaseListResult.available`); `ReleaseKeep` downloads and keeps one. Named in the schema step; offered by nobody until C1.
pub const HUB_RELEASES_CHECK_V1: &str = "hub.releases.check.v1";
/// ADR-0019 Amendment C, C3 (t-5509): the hub restarts into its machine's updated program on its owner's word (`HubRestart`), under a
/// `supervise hub` that puts the previous program back. Named in the schema step; offered by nobody until C3.
pub const HUB_RESTART_V1: &str = "hub.restart.v1";
/// ADR-0019 Amendment D (t-6172): the node restarts in place without an update on its owner's signed decision (`NodeRestart`), under a
/// supervisor that restarts it and its policy `node.restart`. Named in the schema step; offered by nobody until the node step.
pub const NODE_RESTART_V1: &str = "node.restart.v1";
/// ADR-0160 Amendment A decision 7 (t-6584 step 8): this node keeps its confined agents through a restart or an update, its holder
/// starting them with the node's own confining step. Offered only while the running node's `sandbox.hold` is on, it runs on Linux
/// (not macOS until its real-run proof), and it has a live holder session of link version 7; the hub publishes it, and the window's
/// restart and update dialogs then count such a machine's confined agents as kept.
pub const NODE_HOLDER_CONFINED_V1: &str = "node.holder.confined.v1";
/// ADR-0160 Amendment B (t-10836): this node keeps its confined **terminal** agents through a restart or an update, and not its confined
/// adapters, which is macOS. Never offered together with [`NODE_HOLDER_CONFINED_V1`]. Offered only while the node's `sandbox.hold` is on,
/// it has a live keeper session of link version 7 or later, and that session has kept a confined terminal agent (a `StartConfined` it
/// answered, or a take-up whose check passed); the hub publishes it, and the window's dialogs then count such a machine's confined
/// terminal agents as kept and its confined adapters as stopping.
pub const NODE_HOLDER_CONFINED_TERMINALS_V1: &str = "node.holder.confined_terminals.v1";
/// t-15499: agents on this machine run in a holder an earlier version started, which speaks an older holder link than the node. Offered
/// only while such a holder keeps an agent; the hub publishes it, and the window says what it means. It allows nothing.
pub const NODE_KEEPER_OLDER_V1: &str = "node.keeper.older.v1";
/// ADR-0019 Amendment D (t-6172): the hub restarts into the program it runs on its owner's word (`HubRestartPlain`), under
/// `agora supervise hub`. Named in the schema step; offered by nobody until the hub step.
pub const HUB_RESTART_PLAIN_V1: &str = "hub.restart.plain.v1";
/// ADR-0073 Amendment A (t-6196): the owner gives a machine a display name (`NodeRename`, `NodeRenamed`,
/// `NodeSnapshot.display_name`). Named in the schema step; offered by nobody until the hub step.
pub const NODE_RENAME_V1: &str = "node.rename.v1";
/// ADR-0169 (t-6001): the board's writer (the hub for a shared project, a node's broker for its own) runs flows: it takes `FlowEnable`
/// and `FlowStop` and states `FlowChanged`. A node offers it while its mesh writes teams (t-6003 S3b-3c); the hub agrees on it and
/// forwards the owner's commands for that node's board, and offers none of its own until its runner (S3d).
pub const FLOW_V1: &str = "flow.v1";
/// ADR-0185: signed flow enables with exact specialist revisions and runs.
pub const FLOW_SPECIALISTS_V1: &str = "flow.specialists.v1";
/// ADR-0169 decision 6: the node lets an enabled flow's gives reach its agents (its policy `flow = give` or `give_and_check`), offered
/// as that policy says when it dials (t-6003 S3b-3c).
pub const FLOW_GIVE_V1: &str = "flow.give.v1";
/// ADR-0169 decision 4: the node runs an enabled flow's checks (`FlowCheckRun`, its policy `flow = give_and_check`), offered as that
/// policy says when it dials (t-6003 S3b-3c).
pub const FLOW_CHECK_V1: &str = "flow.check.v1";
/// ADR-0169 Amendment A (t-6269): the node takes part in a shared project's flow, which the hub runs: it keeps the owner's flow
/// statement the hub relays (`FlowEnable` and `FlowStop` for a shared project, vouched by its own trusted devices, never below the team
/// version it keeps), checks a flow's give (`TaskDispatch.flow_give`) against it and its policy `flow`, and runs a shared project's
/// `FlowCheckRun` only for the holder it recorded from the flow's give it delivered. Offered while that policy is `give` or
/// `give_and_check`; the hub relays a shared project's flow, gives and checks only to a node that agreed on it, so a node of an older
/// release (whose `flow.give.v1` would read an unknown `flow_give` as a plain dispatch) never gets one. Named in the schema step;
/// offered by neither side until the build steps.
pub const FLOW_SHARED_V1: &str = "flow.shared.v1";
/// ADR-0191 (t-11005): the node ends a check it runs for the writer when the writer sends `FlowCheckEnd` (the run paused, was stopped
/// or replaced, or the check was counted lost). The hub sends it only to a node that agreed on it; to any other a check runs to its end
/// and its answer is dropped. A node with a mesh offers it while its policy is `give_and_check` (the node step); the hub agrees on it from
/// its hub step.
pub const FLOW_CHECK_END_V1: &str = "flow.check_end.v1";
/// ADR-0169 Amendment B (t-6526): a node tells the hub that its flow took a `message` step to the person on its own board
/// (`Event.flow_person_message`), and the hub writes that person's notice from the statement in force (`FlowPersonNotice`). Both sides
/// offer it; a node sends the event only to a hub that agreed. Named in the schema step; offered by neither side until the build steps.
pub const FLOW_PERSON_MESSAGE_V1: &str = "flow.person_message.v1";
/// ADR-0169 Amendment D (t-11088): a board's writer (the hub, a node's broker) keeps up to 8 flows in force per project, reads an enable
/// signed under `agora-flow-enable-v2` (added beside, or replacing one flow by its hash) and refuses a flow whose `take` steps overlap
/// another's (`flow.overlap`); a node keeps the set and checks a give or a check against it. A window signs v2 only for a writer that
/// agreed on it, and offers "add beside" only where every machine with the project's agents agreed too. Named in the schema step;
/// offered by neither side until the build steps.
pub const FLOW_MANY_V1: &str = "flow.many.v1";

/// ADR-0089 decision 5: read the saved earlier structured session.
pub const CHAT_EARLIER_HISTORY_V1: &str = "chat.history.earlier.v1";

/// ADR-0156 slice 1 (t-2154): the hub takes owner-signed quota groups for a machine (`QuotaGroupSet`, `QuotaGroupClear`) and a project's
/// quota settings (`ProjectQuotaSettingsSet`, `ProjectQuotaSettingsGet`). Named in the schema step; no hub offers it until the build steps.
pub const QUOTA_SHARE_V1: &str = "quota.share.v1";
/// ADR-0156 slice 1 (t-2154): the node applies owner-signed quota groups and sends `QuotaRouteObserved`. A node offers it only while its
/// own `quota.share_to_projects` is on. Named in the schema step; no node offers it until the build steps.
pub const QUOTA_ROUTES_V1: &str = "usage.quota_routes.v1";
/// ADR-0156 slice 2 (t-2155): the hub answers what one project may see of its plan limits (`ProjectQuotaViewGet`), where one task could go
/// (`TaskRouteAdviceGet`) and the owner's group words (`QuotaGroupsGet`), and the `BoardCall` tools `quota_status` and
/// `task_route_advice`; a node that offers it lists those tools and takes the hub's `quota_changed` notice. Named in the schema step; no
/// side offers it until the build steps.
pub const QUOTA_VIEW_V1: &str = "usage.quota_view.v1";

/// ADR-0155 slice 2 (t-2128): the node takes the owner's signed grant to a project's leader (`TeamGrantSet`) and the leader's gives under
/// it (`task_give`). Named in the schema step; no side offers it until the build steps.
pub const TEAM_LEADER_GIVE_V1: &str = "team.leader_give.v1";

/// ADR-0100 Amendment A (t-4606): a terminal stream takes `TerminalRepaint` (frame kind [`crate::frame::kinds::TERMINAL_REPAINT`]) from
/// the client, and the node answers with a screen queued behind what the stream holds. A node offers it on its hub link, the hub to a
/// window, and publishes it in `NodeSnapshot.capabilities` (t-4606 steps 2 and 3).
pub const TERMINAL_REPAINT_V1: &str = "terminal.repaint.v1";

/// ADR-0156 slice 3 (t-3205): a task handed on at its holder's checkpoint (`TaskTransfer`, `TaskCheckpointProbe`, a node board's
/// `TaskTakeBack`). Offered by the hub and by a node that writes a board of its own: built so far, the owner's transfer (S5) and
/// Take back (S6) on a node's own board. A node of 0.3.57 offers it and still refuses a Take back.
pub const TASK_TRANSFER_V1: &str = "task.transfer.v1";

/// ADR-0156 slice 3 (t-3205 S8b): the hub hands on a shared-board task for its unscoped owner (`TaskTransfer` with no
/// `local_board_node_id`: the hub's probe, transfer reference and replacing dispatch). Offered by the hub to the unscoped owner's
/// windows only; a window offers the shared board's hand-on only where it is listed. `task.transfer.v1` cannot tell: a hub agrees on
/// it from S5, when only a node's own board took a transfer. Hub only.
pub const TASK_TRANSFER_SHARED_V1: &str = "task.transfer.shared.v1";

/// ADR-0156 slice 3 (t-3205 S7b, the lead's call): the board's writer acts on a leader's grant holding `move_on_quota` (the leader's
/// `task_transfer`). A node offers it while its mesh writes teams on its own boards, beside `team.leader_give.v1`; the window offers
/// `move_on_quota` in the leader's permission only where the writer offers both. `task.transfer.v1` cannot tell: a node of 0.3.57
/// offers it without the leader's transfer. The hub's board offers it once the hub keeps grants (S11).
pub const TEAM_MOVE_ON_QUOTA_V1: &str = "team.move_on_quota.v1";

/// ADR-0156 slice 3 (t-3205 S8): the hub's board takes the holder's `task_checkpoint` on a shared project (a `BoardCall` stamped with
/// the calling run, kept as `TaskCheckpointChanged`). Offered by the hub; a node lists the tool on a shared project only where the hub
/// agreed on it. `task.transfer.v1` cannot tell: a hub agrees on it from S5, when only a node's own board took checkpoints.
pub const TASK_CHECKPOINT_SHARED_V1: &str = "task.checkpoint.shared.v1";

/// ADR-0156 slice 3 (t-3205 S8b step 2e, the lead's call): an agent of this node can be the target of the hub's hand-on of a
/// shared-board task: the node answers `TaskCheckpointProbe` and claims under the hub's transfer reference, writing the checkpoint into
/// the prompt. Offered by a node while its mesh reaches the hub, whatever boards it writes; the hub hands on only to a machine that
/// agreed on it, and publishes it so a window offers only such targets. `task.transfer.v1` cannot tell: a node offers it only while it
/// writes a board of its own, and a node of 0.3.57 offers it without answering the probe.
pub const TASK_TRANSFER_TARGET_V1: &str = "task.transfer.target.v1";

/// ADR-0155 slice 2 (t-2128 S8, the lead's call): an agent of this node can be given a task by a leader of a shared project: the node
/// checks the hub's `TaskDispatch.leader_give` itself (the grant it kept from the hub's statement, the owner's signature, the stamped
/// run, its expiry, its policy `team.leader_give`) and never carries one out as a person's dispatch. Offered by a node while its mesh
/// writes teams. The hub agrees on it once it takes the leader's `task_give` on a shared board (t-2128 S7c) and gives a leader's task
/// only to a machine that agreed on it; a node lists `task_give` on a shared project only where the hub agreed on it. `team.leader_give.v1`
/// cannot tell: a node of 0.3.57 offers it and reads no `leader_give`, and a hub agrees on it without carrying gives.
pub const TEAM_LEADER_GIVE_TARGET_V1: &str = "team.leader_give.target.v1";

/// ADR-0156 slice 3 (t-3205 S11, the accepted supplement): an agent of this node can be the target of a leader's hand-on of a
/// shared-board task: the node checks `TeamLeaderTransfer` itself in the hub's probe and dispatch (the grant it kept, the owner's
/// signature, `move_on_quota`, the stamped run, its expiry, its own policy `team.leader_give`, checked again at each). A node offers it
/// while its mesh writes teams and that policy is not `off`; the hub sends a leader's probe and dispatch only to a machine that agreed
/// on it. Not published to windows. `task.transfer.target.v1` and `team.leader_give.target.v1` cannot tell: a node of 0.3.58 offers
/// both and reads no `leader_transfer`, so it would take the hand-on as the owner's.
pub const TEAM_MOVE_ON_QUOTA_TARGET_V1: &str = "team.move_on_quota.target.v1";

/// ADR-0175 decision 5 (t-6332): this node keeps the hub's statement of a shared project's team (`CommandRequest.team_statement`, kept
/// in `hub-teams.json` with the versions it saw), so a machine that writes no team knows the project's leader as every other one does.
/// Offered by every node with a mesh, team writer or not; the hub states a shared team to a machine of the project that agreed on it or
/// on `team.leader_give.v1`. Not `team.leader_give.v1` itself: the hub also reads that word as "this machine writes teams" when it picks
/// a writer and routes gives, which a machine that only keeps statements must not be taken for. Not published to windows.
pub const TEAM_STATEMENT_V1: &str = "team.statement.v1";

/// ADR-0195: this board's keeper counts a dependency whose report waits in Review as met for starting a task (claim, Give,
/// `task_take_next`, a transfer) and never for finishing it (Accept and Mark done are refused as `task.blocked` until each dependency is
/// done), and sends `TaskFields.waits_on_review`. A window shows "Waits for review of t-N" and disables such a card's Accept only when
/// the board's keeper said it: the hub in its `Welcome`, a machine that writes a board of its own on its link (published to windows).
pub const BOARD_REVIEW_DEPS_V1: &str = "board.review_deps.v1";

/// ADR-0196 (t-11156): this node offers the addresses its agents' programs ask to open (`Event.open_url_offered`) and answers
/// `OpenUrlTake` with the full address; it sets `BROWSER` and the opener shims on its agents' `PATH` while its `links.open_in` sends
/// opens to the window. The hub sends `OpenUrlTake` only to a node that agreed. Named in the schema step; offered by neither side until
/// the node and hub steps.
pub const OPEN_URL_V1: &str = "open_url.v1";

/// ADR-0196 D2 (t-11156): this node reports a browser in an agent's process tree (`Event.browser_seen`, `Event.browser_gone`) and ends
/// one on `BrowserClose`. The hub sends `BrowserClose` only to a node that agreed. Named in the schema step; offered by neither side
/// until the D2 build step.
pub const BROWSER_SEEN_V1: &str = "browser.seen.v1";

/// ADR-0088 Amendment B (t-11655): this node withdraws a suggestion it made (`Event.preview_suggestion_gone`) when the port stopped
/// listening. A window removes the card only for a machine that says it; one that does not keeps the card until its agent ends or the
/// person dismisses it. Named in the schema step; offered by the node and agreed by the hub since their steps.
pub const PREVIEW_SUGGEST_GONE_V1: &str = "preview.suggest_gone.v1";

/// ADR-0197: this node measures each of its running agents (`AgentResources` events, `AgentSnapshot.resources`). A window shows an agent's
/// CPU, memory and processes only from a node that offers it. Offered by the node; published to windows.
pub const AGENT_RESOURCES_V1: &str = "agent.resources.v1";

/// ADR-0197: this node runs agents' heavy jobs through its queue (the mesh tools `job_submit`, `job_status`, `job_wait`, `job_cancel`),
/// sends `JobChanged`, and takes `JobCancel` and `JobTailRead`. The hub routes those two only to a node that offers it. Offered by the
/// node; published to windows.
pub const JOB_V1: &str = "job.v1";

/// ADR-0199: this node takes images for its agents (`AgentAttach` in chunks, `AgentPrompt.attachment_ids`) and keeps them in a folder of its
/// own. A window offers to paste, drop or pick an image only for an agent on a node that offers it. Offered by the node; published to windows.
pub const AGENT_ATTACH_V1: &str = "agent.attach.v1";

/// ADR-0199 Amendment B: this node takes an `AgentPrompt` with images and no text (`attachment_ids` set, `text` empty), and its person's
/// chat entry for it has empty `text` and its `attachments`. A window lets Send go with images and no words only for an agent on a node
/// that offers it and `agent.attach.v1`; the hub routes such a prompt only to a node that offers both. Offered by the node (with
/// `agent.attach.v1`); published to windows.
pub const CHAT_IMAGES_ONLY_V1: &str = "chat.images_only.v1";

/// ADR-0210: this node pauses its agents before a restart (`AgentsPausePreview`, `AgentsPause`, `AgentsPauseChange`, `AgentsResume`), sends
/// `AgentsPauseChanged` and says `AgentExited.paused`. The hub routes those commands only to a node that offers it, and keeps a paused
/// agent's tasks and leases. Offered by the node; published to windows.
pub const AGENTS_PAUSE_V1: &str = "agents.pause.v1";
// The schema step of 2026-12-25 names the seven below; offered by nobody until each one's own build step.
/// t-14604: the node says in `AgentUnreadChanged.box` why it cannot write "messages wait" to an idle agent (text in its box, a terminal too
/// narrow); the hub keeps it in `AgentSnapshot.unread_box`. With `mesh.unread.v1`.
pub const MESH_UNREAD_BOX_V1: &str = "mesh.unread_box.v1";
/// ADR-0190 Amendment E: the node says in `AgentUnreadChanged.wake_turn` that a turn began after the latest wake; the hub keeps it in
/// `AgentSnapshot.unread_wake_turn`. With `mesh.unread.v1`.
pub const MESH_WAKE_TURN_V1: &str = "mesh.wake_turn.v1";
/// t-12005: the node sends `JobResources`, what a running job uses.
pub const JOB_RESOURCES_V1: &str = "job.resources.v1";
/// t-13685: a standby machine's node sends `StandbyReadyChanged`, whether it could take the hub over.
pub const HUB_STANDBY_READY_V1: &str = "hub.standby_ready.v1";
/// t-11594: the hub keeps the browsers it was told of (`AgentSnapshot.browsers`), so a node need not say each again every few minutes.
/// Offered by the hub.
pub const BROWSER_SEEN_KEPT_V1: &str = "browser.seen.kept.v1";
/// ADR-0067 Amendment B: the node on the hub's own machine turns the public name of a proxy on or off for a signed `RemoteProxy`. As
/// `remote.access.v1` it is not in the hub's published list.
pub const REMOTE_PROXY_V1: &str = "remote.proxy.v1";
/// t-3558: the hub tells a standby the other machines of the group (`ReplicaMembers`), on a replication connection only.
pub const HUB_REPLICA_MEMBERS_V1: &str = "hub.replica.members.v1";
// The schema step of 2026-12-29 names the four below; offered by nobody until each one's own build step.
/// ADR-0125 Amendment E: the board's writer takes `TaskReviewDecide.return_note` (the hub) or `LocalTaskReviewDecide.return_note` (a node with
/// a board of its own, signed under `agora-local-task-review-v2`) and gives the words to the next agent.
pub const BOARD_REVIEW_NOTE_V1: &str = "board.review_note.v1";
/// ADR-0199 Amendment C: the node answers `AgentImageRead` and may name an agent's own pictures in `ChatEntry.attachments`.
pub const CHAT_IMAGE_READ_V1: &str = "chat.image_read.v1";
/// ADR-0169 Amendment H: the node reads `FlowStop.task_id` of a shared project as that one card's Stop. The hub relays it to no other node.
pub const FLOW_STOP_TASK_V1: &str = "flow.stop_task.v1";
/// ADR-0169 Amendment I: the hub reads `DISPATCH_FAILURE_REASON_NOT_DELIVERED`. Offered by the hub.
pub const TASK_NOT_DELIVERED_V1: &str = "task.not_delivered.v1";

/// Every capability named by a constant above, so a check can tell when one is added (`the_hub_agrees_on_every_named_capability` in
/// the hub's command; `every_named_capability_is_listed` here).
pub const NAMED: &[&str] = &[
    GITHUB_TRACKING_V1,
    GITHUB_ACTION_PREPARE_V1,
    GITHUB_ACTIONS_V1,
    GITHUB_ACTION_RECEIPTS_V1,
    DEFAULT_LOGIN_V1,
    LAST_REPLY_V1,
    CHAT_TRANSCRIPT_V1,
    BOUND_PREVIEW_FEEDBACK_V1,
    HUB_STANDBY_V1,
    HUB_REPLICA_V1,
    HUB_REPLICA_HEAD_V1,
    HUB_AUTO_TAKEOVER_V1,
    BOARD_RECOVER_V1,
    BOARD_RECOVER_NOTICE_V1,
    TASK_HANDOFF_V1,
    FLEET_STATUS_V1,
    BOARD_SUBTASKS_V1,
    BOARD_LOCAL_REVIEW_V1,
    BOARD_JOIN_V2,
    BOARD_JOIN_REPEAT_V1,
    BOARD_EDIT_V1,
    BOARD_HISTORY_V1,
    BOARD_STAGE_V1,
    TASK_READ_LOCAL_V1,
    BOARD_FINISH_V1,
    BOARD_FINISH_SIGNED_V1,
    TASK_REVIEW_SET_V1,
    AGENT_INSTALL_TREE_V1,
    BOARD_TASK_ANCHORS_V1,
    BOARD_TAKE_NEXT_V1,
    BOARD_PROJECT_NOTICES_V1,
    TASK_DISPATCH_REF_V1,
    TASK_DISPATCH_LOCAL_WRITER_V1,
    TASK_ACCEPTANCE_NOTICE_V1,
    MESH_SPAWN_REMOTE,
    MESH_UNREAD_V1,
    MESH_UNREAD_KEYS_V1,
    MESH_UNREAD_WAKE_V1,
    MESH_UNREAD_WAKE_OUTCOME_V1,
    MESH_REACH_V1,
    FLOW_USE_V1,
    MESH_NOTICE_V1,
    MESH_WAKE_NOTICE_V1,
    AGENT_ACTIVITY_V1,
    TEAM_CHAT_POST_V1,
    MESH_BROADCAST_V1,
    CLIPBOARD_V1,
    CLIPBOARD_REMOVE_V1,
    AGENT_SELF_UPDATE_V1,
    AGENT_VERSIONS_V1,
    REMOTE_ACCESS_V1,
    AGENT_START_GRANT_V1,
    FILES_FOLDER_CREATE_V1,
    GIT_CLONE_V1,
    GITHUB_GH_READ_V1,
    WORKSPACE_HELD_NOTICE_V1,
    NODE_TYPING_V1,
    SHARE_ITEMS,
    SHARE_ITEMS_NOT_GIVEN,
    KINDS_FOUND_OUTSIDE,
    EVENTS_REFUSED_V1,
    HUB_RELEASES_V1,
    NODE_UPDATE_V1,
    HUB_RELEASES_CHECK_V1,
    HUB_RESTART_V1,
    NODE_RESTART_V1,
    NODE_HOLDER_CONFINED_V1,
    NODE_HOLDER_CONFINED_TERMINALS_V1,
    NODE_KEEPER_OLDER_V1,
    HUB_RESTART_PLAIN_V1,
    NODE_RENAME_V1,
    FLOW_V1,
    FLOW_SPECIALISTS_V1,
    FLOW_GIVE_V1,
    FLOW_CHECK_V1,
    FLOW_SHARED_V1,
    FLOW_CHECK_END_V1,
    FLOW_PERSON_MESSAGE_V1,
    FLOW_MANY_V1,
    CHAT_EARLIER_HISTORY_V1,
    TEAM_V1,
    TEAM_SPECIALISTS_V1,
    QUOTA_SHARE_V1,
    QUOTA_ROUTES_V1,
    QUOTA_VIEW_V1,
    TEAM_LEADER_GIVE_V1,
    TERMINAL_REPAINT_V1,
    TASK_TRANSFER_V1,
    TEAM_MOVE_ON_QUOTA_V1,
    TASK_CHECKPOINT_SHARED_V1,
    TASK_TRANSFER_SHARED_V1,
    TASK_TRANSFER_TARGET_V1,
    TEAM_LEADER_GIVE_TARGET_V1,
    TEAM_MOVE_ON_QUOTA_TARGET_V1,
    TEAM_STATEMENT_V1,
    BOARD_REVIEW_DEPS_V1,
    OPEN_URL_V1,
    BROWSER_SEEN_V1,
    PREVIEW_SUGGEST_GONE_V1,
    AGENT_RESOURCES_V1,
    JOB_V1,
    AGENT_ATTACH_V1,
    CHAT_IMAGES_ONLY_V1,
    AGENTS_PAUSE_V1,
    MESH_UNREAD_BOX_V1,
    MESH_WAKE_TURN_V1,
    JOB_RESOURCES_V1,
    HUB_STANDBY_READY_V1,
    BROWSER_SEEN_KEPT_V1,
    REMOTE_PROXY_V1,
    HUB_REPLICA_MEMBERS_V1,
    BOARD_REVIEW_NOTE_V1,
    CHAT_IMAGE_READ_V1,
    FLOW_STOP_TASK_V1,
    TASK_NOT_DELIVERED_V1,
];

/// What one side supports.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Support {
    /// Generations this build speaks. A hub supports the current and the previous one (ADR-0019).
    pub generations: Vec<u32>,
    pub capabilities: Vec<String>,
    /// Capabilities without which this side refuses to continue.
    pub required: Vec<String>,
}

fn join(list: &[u32]) -> String {
    list.iter()
        .map(u32::to_string)
        .collect::<Vec<_>>()
        .join(",")
}

/// Pick the highest common generation and intersect capabilities. Unknown capabilities are ignored.
/// `peer_id` and `now_ms` are supplied by the caller so this stays deterministic.
pub fn negotiate(
    hello: &Hello,
    ours: &Support,
    peer_id: &str,
    now_ms: u64,
) -> Result<Welcome, Error> {
    let chosen = hello
        .protocol_generations
        .iter()
        .filter(|g| ours.generations.contains(g))
        .max()
        .copied()
        .ok_or_else(|| {
            Error::new(ErrorCode::ProtocolUnsupportedGeneration)
                .with("offered", join(&hello.protocol_generations).as_str())
                .with("supported", join(&ours.generations).as_str())
        })?;
    let mut caps: Vec<String> = ours
        .capabilities
        .iter()
        .filter(|c| hello.capabilities.contains(c))
        .cloned()
        .collect();
    caps.sort();
    caps.dedup();
    if let Some(missing) = ours.required.iter().find(|r| !caps.contains(r)) {
        return Err(
            Error::new(ErrorCode::ProtocolCapabilityMissing).with("capability", missing.as_str())
        );
    }
    Ok(Welcome {
        chosen_generation: chosen,
        capabilities: caps,
        peer_id: peer_id.to_string(),
        server_time_ms: now_ms,
        // ADR-0106: a hub fills it in for a client connection, from the person's access; a node's stays unspecified.
        person_role: crate::v1::PersonRole::Unspecified as i32,
        // ADR-0086 step 2: a hub fills it in from the record in force; a node's stays 0.
        hub_epoch: 0,
        // ADR-0106 Amendment A: a hub fills it in for a client connection, from the person's access; a node's stays empty.
        person_id: String::new(),
    })
}

/// Answer to a `Resume`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ResumeAnswer {
    /// Replay events starting at `from_seq`.
    Replay(ResumeOk),
    /// Nothing usable to replay from; the peer must take a fresh snapshot.
    SnapshotRequired,
}

/// Decide resume vs snapshot. `oldest_retained` is the lowest sequence number still stored and `next_seq`
/// the number the next new event will get. A peer that has acked `n` needs `n + 1` onward.
pub fn resume(request: &Resume, oldest_retained: u64, next_seq: u64) -> ResumeAnswer {
    let Some(from) = (match request.last_acked_seq {
        Some(n) => n.checked_add(1),
        None => return ResumeAnswer::SnapshotRequired,
    }) else {
        return ResumeAnswer::SnapshotRequired;
    };
    if from > next_seq || from < oldest_retained {
        // Peer is ahead of us (we lost state) or behind what we kept: replay would be wrong or incomplete.
        return ResumeAnswer::SnapshotRequired;
    }
    ResumeAnswer::Replay(ResumeOk { from_seq: from })
}

#[cfg(test)]
mod tests {
    #[test]
    fn every_named_capability_is_listed() {
        let source = include_str!("handshake.rs");
        let declared = source
            .lines()
            .filter(|l| l.starts_with("pub const ") && l.contains(": &str = "))
            .count();
        assert_eq!(
            declared,
            super::NAMED.len(),
            "a capability constant is missing from NAMED"
        );
    }

    use super::*;
    use crate::v1::Role;

    fn hello(gens: &[u32], caps: &[&str]) -> Hello {
        Hello {
            role: Role::Client as i32,
            protocol_generations: gens.to_vec(),
            capabilities: caps.iter().map(|s| s.to_string()).collect(),
            build: "test".into(),
            locale: None,
            known_hub_epoch: 0,
            hub_record: None,
        }
    }

    fn ours(gens: &[u32], caps: &[&str], required: &[&str]) -> Support {
        Support {
            generations: gens.to_vec(),
            capabilities: caps.iter().map(|s| s.to_string()).collect(),
            required: required.iter().map(|s| s.to_string()).collect(),
        }
    }

    #[test]
    fn picks_highest_common_generation() {
        let w = negotiate(&hello(&[1, 2, 3], &[]), &ours(&[1, 2], &[], &[]), "p", 5);
        assert_eq!(
            w.map(|w| (w.chosen_generation, w.peer_id, w.server_time_ms)),
            Ok((2, "p".into(), 5))
        );
    }

    #[test]
    fn no_common_generation_reports_both_lists() {
        let e = negotiate(&hello(&[3, 4], &[]), &ours(&[1, 2], &[], &[]), "p", 0).err();
        let e = e.map(|e| (e.code.clone(), e.params));
        assert_eq!(
            e.as_ref().map(|e| &e.0),
            Some(&ErrorCode::ProtocolUnsupportedGeneration)
        );
        let params = e.map(|e| e.1).unwrap_or_default();
        assert_eq!(params.get("offered"), Some(&"3,4".into()));
        assert_eq!(params.get("supported"), Some(&"1,2".into()));
    }

    #[test]
    fn capabilities_are_intersected_and_unknown_ones_ignored() {
        let w = negotiate(
            &hello(&[1], &["terminal.raw", "from.the.future", "mesh"]),
            &ours(&[1], &["mesh", "terminal.raw", "terminal.cells"], &[]),
            "p",
            0,
        );
        assert_eq!(
            w.map(|w| w.capabilities),
            Ok(vec!["mesh".to_string(), "terminal.raw".to_string()])
        );
    }

    #[test]
    fn common_capabilities_are_sorted_unique_and_satisfy_all_requirements() {
        let peer = hello(&[1], &["mesh", "acp", "mesh"]);
        let support = ours(&[1], &["mesh", "mesh", "acp"], &["mesh", "acp"]);
        assert_eq!(
            negotiate(&peer, &support, "p", 0).map(|w| w.capabilities),
            Ok(vec!["acp".to_owned(), "mesh".to_owned()])
        );
        let partial = hello(&[1], &["mesh"]);
        assert_eq!(
            negotiate(&partial, &support, "p", 0).err(),
            Some(Error::new(ErrorCode::ProtocolCapabilityMissing).with("capability", "acp"))
        );
    }

    #[test]
    fn missing_required_capability_is_an_error() {
        let e = negotiate(
            &hello(&[1], &["mesh"]),
            &ours(&[1], &["mesh", "acp"], &["acp"]),
            "p",
            0,
        );
        assert_eq!(
            e.err()
                .map(|e| (e.code, e.params.get("capability").cloned())),
            Some((ErrorCode::ProtocolCapabilityMissing, Some("acp".into())))
        );
    }

    #[test]
    fn resume_replays_when_the_peer_is_within_retained_history() {
        let r = |n| resume(&Resume { last_acked_seq: n }, 10, 20);
        assert_eq!(r(Some(14)), ResumeAnswer::Replay(ResumeOk { from_seq: 15 }));
        assert_eq!(r(Some(9)), ResumeAnswer::Replay(ResumeOk { from_seq: 10 })); // exactly the oldest retained
        assert_eq!(r(Some(19)), ResumeAnswer::Replay(ResumeOk { from_seq: 20 }));
        // nothing missed
    }

    #[test]
    fn resume_needs_a_snapshot_when_history_is_missing_or_inconsistent() {
        let r = |n| resume(&Resume { last_acked_seq: n }, 10, 20);
        assert_eq!(r(None), ResumeAnswer::SnapshotRequired);
        assert_eq!(r(Some(3)), ResumeAnswer::SnapshotRequired); // older than retained
        assert_eq!(r(Some(25)), ResumeAnswer::SnapshotRequired); // ahead of us
        assert_eq!(r(Some(u64::MAX)), ResumeAnswer::SnapshotRequired);
        assert_eq!(
            resume(
                &Resume {
                    last_acked_seq: Some(u64::MAX)
                },
                0,
                u64::MAX
            ),
            ResumeAnswer::SnapshotRequired
        );
    }

    #[test]
    fn messages_round_trip_on_the_wire() {
        use prost::Message;
        let h = Hello {
            locale: Some("tr".into()),
            ..hello(&[1], &["mesh"])
        };
        assert_eq!(Hello::decode(h.encode_to_vec().as_slice()), Ok(h));
        // proto3 optional: absent and present-but-zero are different
        let a = Resume {
            last_acked_seq: None,
        }
        .encode_to_vec();
        let b = Resume {
            last_acked_seq: Some(0),
        }
        .encode_to_vec();
        assert_ne!(a, b);
    }
}
