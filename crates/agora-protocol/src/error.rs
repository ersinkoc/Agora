//! Error model: stable codes with parameters, never human text (ADR-0007).
//!
//! The code list mirrors `docs/specs/error-codes.md`; a test keeps them in sync. Each code has a message in
//! both `locales/{en,tr}/errors.ftl` under the key `code.replace('.', "-")`.

use std::collections::BTreeMap;

/// A stable error code. Codes are never renamed or reused. A code from a newer peer is kept as `Unknown`.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum ErrorCode {
    AuthUnauthenticated,
    AuthForbidden,
    AuthDeviceRevoked,
    ProtocolUnsupportedGeneration,
    ProtocolCapabilityMissing,
    ProtocolInvalidMessage,
    ProtocolProducerMismatch,
    NodeOffline,
    NodeUnknown,
    NodeOnline,
    NodeTimeout,
    NodePolicyDenied,
    NodeResourceLimit,
    RemoteNotHubMachine,
    WorkspaceUnknown,
    ProjectNotFound,
    WorktreeDirty,
    WorktreeExists,
    WorktreeUnmerged,
    AgentNotFound,
    ChatHistoryUnavailable,
    ChatHistoryChanged,
    AgentKindUnknown,
    AgentInstallIndexInvalid,
    AgentInstallNotApproved,
    AgentInstallApprovalMismatch,
    AgentInstallDownloadFailed,
    AgentInstallChecksumMismatch,
    AgentInstallSignatureInvalid,
    AgentInstallNeedsAdmin,
    AgentInstallDiskFull,
    AgentInstallVerifyFailed,
    AgentInstallTimeout,
    AgentInstallUnsupportedPlatform,
    AgentInstallUnsupportedFormat,
    AgentInstallNotOffered,
    AgentInstallInProgress,
    AgentInstallRevoked,
    AgentInstallDowngrade,
    AgentUpdateNoUpdater,
    AgentUpdatePolicyOff,
    AgentUpdateNotApproved,
    AgentUpdateApprovalMismatch,
    AgentUpdateRunning,
    AgentUpdateInProgress,
    AgentUpdateFailed,
    AgentUpdateTimeout,
    AgentUpdateProbeFailed,
    AgentPublisherRevoked,
    AgentSandboxUnavailable,
    AgentNotAuthenticated,
    /// ADR-0134: the account the owner chose on the node for this kind cannot be used for this launch.
    AgentAccountUnavailable,
    /// ADR-0092 decision 4 (t-591): the agent answered its new session with ACP `auth_required`: nobody signed it in on this machine.
    AgentSignInRequired,
    AgentSignInNotPending,
    AgentSignInMethodUnknown,
    AgentSignInApprovalMismatch,
    AgentSignInBusy,
    /// F2460 (t-606 after T16): as `AgentSignInRequired`, but the agent runs confined where it cannot open a browser and offers no
    /// sign-in method that could run there, so nothing was kept for a sign-in from the window.
    AgentSignInConfined,
    /// ADR-0154: the earlier conversation a launch picked is not in the kind's list for that folder (and account) on the node now.
    AgentSessionNotFound,
    /// ADR-0154: the earlier conversation a launch picked is held by an agent of the node (running, interrupted or still running).
    AgentSessionInUse,
    AgentBlocked,
    AgentModeUnsupported,
    /// ADR-0059: a launch option the node's policy does not allow, or that cannot be used this way.
    AgentOptionForbidden,
    /// ADR-0059: a launch option id that is malformed (`[a-z0-9-]{1,32}`), unknown, repeated, or too many.
    AgentOptionInvalid,
    /// ADR-0059: an option that skips permissions was sent without the user's signed confirmation marker.
    AgentOptionUnconfirmed,
    /// ADR-0170: an agent's start that the machine's start grant for the project does not cover (`reason`: `who`, `kind`, `folder`,
    /// `ended`); never turned into a card.
    AgentStartNotGranted,
    /// ADR-0170 decision 4: the machine's policy (ADR-0059 `forbid` or `confined_only`) keeps a granted start from skipping permissions;
    /// the grant cannot widen it.
    AgentStartPolicy,
    /// ADR-0170 decision 5: a limit holds a granted start back (`limit`: `plan`, `plan_unknown`, `machine`, `project_hour`, `rate`;
    /// `retry_in_s`: whole seconds until it frees, or `unknown`).
    AgentStartQuota,
    /// ADR-0066: the start names a setting the kind's manifest does not declare.
    AgentSettingUnknown,
    /// ADR-0066: a setting's value is not one it takes (not listed, or not a plain value).
    AgentSettingInvalid,
    AgentRunning,
    AgentNotInterrupted,
    AgentSessionMissing,
    AgentFolderChanged,
    AgentParentNotRunning,
    /// ADR-0210: the agents of this machine or project are being paused: nothing new starts there.
    AgentPausing,
    /// ADR-0210: a pause that covers some of the same agents is open.
    AgentPauseOpen,
    /// ADR-0210: that pause is over, or its stop has begun.
    AgentPauseGone,
    /// t-14036: the receiver's inbox is full of unread messages; nothing was delivered.
    MeshInboxFull,
    /// The machine could not write the board to its disk; the change was not made.
    BoardNotSaved,
    AgentStillRunning,
    ApprovalExpired,
    ApprovalSignatureInvalid,
    ApprovalGrantRequired,
    /// ADR-0101: the node's `skip_permissions` policy refuses an "always" answer for this agent.
    ApprovalScopeForbidden,
    /// ADR-0101: the agent did not offer that answer (scope) for this request; nothing was sent.
    ApprovalScopeUnavailable,
    /// ADR-0101 (conversation notice): an always-only request under a policy that refuses "always" was answered denied at once.
    ApprovalAlwaysOnlyForbidden,
    /// ADR-0101 (Codex review): the agent's bridge predates strict answers and may remember a plain Allow; the policy refuses that.
    ApprovalAdapterOutdated,
    /// ADR-0028 Amendment A: the node requires a single decision to be signed over `agora-approval-v2` (its `domain`).
    ApprovalSignatureRequired,
    /// ADR-0150: the agent has no reply yet, or no session file the node can attribute to its run.
    AgentNoReply,
    /// ADR-0150: the agent's kind does not say how to read its replies (no `[reply]` in its manifest).
    AgentReplyUnsupported,
    /// ADR-0168: a terminal agent's conversation cannot be read from its session file (`reason`: `gone`, `unreadable` or `too_long`):
    /// the answer to `chat.history`, and the code of the notice its Chat view shows in place of the conversation.
    AgentTranscriptUnavailable,
    /// ADR-0061: devices and the trust machines give them.
    DeviceUnknown,
    DeviceKeyMismatch,
    DeviceUntrusted,
    DeviceSignatureInvalid,
    DeviceEndorsementExpired,
    DeviceNotInScope,
    DeviceRevoked,
    DeviceTrustFileUnreadable,
    LeaseHeld,
    BoardUnavailable,
    BoardFull,
    BoardSubtasksUnavailable,
    /// ADR-0112: the hub does not answer `fleet_status` for this hub (it has people besides the owner and the owner's switch is off).
    BoardNotAllowed,
    /// ADR-0039 Amendment E: `BoardRecover` for a board that reads, or a project with no saved board.
    BoardRecoverNotNeeded,
    /// ADR-0039 Amendment E: `BoardRecover` RESET named a SHA-256 that is not the kept record's.
    BoardRecoverMismatch,
    MeshRecipientUnknown,
    MeshRecipientRemote,
    MeshRateLimited,
    MeshBodyTooLarge,
    MeshBadArgument,
    MeshTooManyRefs,
    MeshTooManyAsks,
    MeshTimeout,
    MeshFolderNotAllowed,
    MeshRemoteHelpersOff,
    /// ADR-0122: a node will not give a shared item to its agents (`reason`).
    ShareRefused,
    /// ADR-0122: a shared MCP server needs a secret this node does not hold (`secret`).
    ShareSecretMissing,
    /// ADR-0122: no shared item by that name (or not that version).
    ShareUnknown,
    MeshHelperLimit,
    MeshStartDenied,
    MeshUnavailable,
    TaskNotFound,
    TaskNotOpen,
    TaskReviewStale,
    /// ADR-0125 Amendment C: a shared board's Review cannot be turned off while a task of it waits in Review.
    TaskReviewPending,
    /// ADR-0163 Amendment A: the task's state or the claim the person's move read changed before it went through.
    TaskFinishStale,
    /// ADR-0163 Amendment A: a parent with an unfinished subtask cannot be marked done.
    TaskFinishHasOpenSubtasks,
    /// ADR-0155 decision 5: the agent held the task this one reviews (claimed, was given or handed it).
    TaskReviewerIsAuthor,
    TaskSubtaskLimit,
    TaskBlocked,
    TaskNotOwner,
    /// ADR-0156 slice 3: the task has no checkpoint by its holder at the current claim revision.
    TaskCheckpointMissing,
    /// ADR-0156 slice 3: the target's checkout does not hold a commit or the branch the checkpoint names (`missing`).
    TaskCheckpointUnreachable,
    /// t-5325: the target's fetch of the checkpoint was refused because a lock file left on the node's private ref (`path`, on the
    /// target's machine) stayed taken; the person removes it.
    TaskCheckpointRefLocked,
    /// The target's node could not look in its checkout for the checkpoint: `reason` `timeout` (its Git ran out of time, the look's or
    /// the fetch's) or `failed` (Git failed), so nothing is known to be missing there.
    TaskCheckpointUnchecked,
    /// ADR-0156 slice 3: the holder still holds leases in the project (`paths`), so the task is not handed on.
    TaskLeasesHeld,
    /// ADR-0156 slice 3: this transfer id was used for another transfer.
    TaskTransferReused,
    /// ADR-0155: the project's board is being handed to the hub, so its team waits for the hub to write it.
    TeamJoining,
    /// ADR-0155 slice 2: the calling run is not the leader's bound run under a grant in force (never chosen, replaced, unbound, or the
    /// grant ended), or the grant does not carry this action.
    TeamNotLeader,
    /// ADR-0155 slice 2: the leader's grant passed its expiry.
    TeamGrantExpired,
    /// ADR-0155 slice 2: the machine that would act on a leader's give refused it (its policy, a skip-permissions agent, a grant it cannot
    /// check or one older than it knows); `reason` says which.
    TeamGrantRefused,
    LeaseNotFound,
    LeaseInvalidPath,
    FilesNotFound,
    FilesTooLarge,
    FilesOutsideRoot,
    FilesSecret,
    /// ADR-0171: a folder of that name is already there; it is never reused.
    FilesFolderExists,
    /// ADR-0171: not a name for one new folder (`reason`: `empty`, `too_long`, `separator`, `dot`, `refused`).
    FilesFolderName,
    /// ADR-0171: an address the node does not clone from (`reason`: `empty`, `scheme`, `option`, `userinfo`, `local`).
    GitCloneAddress,
    /// ADR-0171: the host refused the machine's own credentials, or it has none for it.
    GitCloneAuth,
    /// ADR-0171: git did not finish (`detail`: `exit`, `timeout`, `cancelled`, `start`).
    GitCloneFailed,
    /// ADR-0171: the target folder is not new or empty (`reason`: `not_empty`, `not_folder`).
    GitCloneTarget,
    /// ADR-0172: the project's GitHub binding on that machine reads through its `gh` login and never writes.
    GithubBindingReadOnly,
    /// ADR-0172: no `gh` program was found on the machine's PATH when the node started.
    GithubGhMissing,
    /// ADR-0172: `gh` gave no token for github.com (logged out, or it refused).
    GithubGhLoggedOut,
    /// ADR-0172: the project folder's `origin` is not a github.com repository (`reason`: `none`, no `origin`; `host`, another host,
    /// named in `host`).
    GithubRemoteNotGithub,
    /// ADR-0172: the folder's `origin` names another repository than the signed connect (`repository`: the folder's).
    GithubRepositoryMismatch,
    AdapterSignatureInvalid,
    AdapterCrashed,
    AdapterAgentExited,
    AdapterAgentRefused,
    AdapterOptionRefused,
    /// ADR-0101 (conversation notice): the agent asked without offering a way to allow it, so it was refused.
    AdapterPermissionUnanswerable,
    /// ADR-0110: an adapter did not answer a call made for a client (a prompt, an approval answer) within the node's wait.
    AdapterNoAnswer,
    PairClosed,
    PairLimit,
    PairExpired,
    PairMismatch,
    PairDenied,
    PairUnknown,
    PairState,
    PairInsecureTransport,
    PairNameUnverified,
    PairNamesMissing,
    PairDiscoveryUnconfirmed,
    PairCaMismatch,
    PreviewPortRefused,
    PreviewLimit,
    PreviewExpired,
    PreviewUnknown,
    PreviewUnavailable,
    AgentOptionUnknown,
    AgentQueueFull,
    AgentRunChanged,
    AgentPromptUnsupported,
    AgentInputConflict,
    AgentInputUnknown,
    AgentApprovalNeeded,
    EnrollRenewRefused,
    TaskDispatchLimited,
    /// RM-19 (#903): the kind's program could not be started because this machine cannot find it (not in the node's `PATH`, not
    /// installed by `agora agent install`, or a path that does not exist).
    AgentProgramMissing,
    /// ADR-0113 decision 6: the hub's owner has not turned the community theme catalog on (`agora hub themes on`).
    ThemeCatalogOff,
    /// ADR-0113 decision 6: the community theme catalog has no theme with this id.
    ThemeNotFound,
    /// ADR-0114: no plugin with that id is installed on the hub (at the version or package asked for).
    PluginNotFound,
    /// ADR-0120: the hub's owner has not turned the community plugin catalog on (`agora hub plugins on`).
    PluginCatalogOff,
    /// ADR-0113 decision 6 (step 4): a person's settings value is larger than the hub keeps (262144 bytes).
    SettingsTooLarge,
    /// ADR-0113 decision 6 (step 4): a settings write was based on an older version than the hub's; read again, merge and write again.
    SettingsStale,
    /// ADR-0113 step 4 and ADR-0114: this person made more writes of this kind (their settings value, their plugin grants) than the hub
    /// takes in a minute (`limit`); nothing changed.
    RateLimited,
    /// ADR-0131: automatic pickup does not apply to this caller now (`reason`: who said it and why).
    TaskPickupOff,
    /// ADR-0131: an older request sequence than the one the hub committed for the run (`committed_seq`); nothing was tried.
    TaskPickupStale,
    /// ADR-0118: a terminal agent's own state report was not taken (`reason`: `token`, `stale`, `state`, `rate`, `session`, `disabled`,
    /// `not_terminal`). Said on the agent's own socket only.
    AgentReportRefused,
    /// ADR-0200 layer 1: a terminal agent's permission prompt was not taken to the window (`reason`: `process`, `token`, `disabled`,
    /// `not_terminal`, `binding`, `tool`, `input`, `rate`, `session`); the tool's own dialog decides. Said on the agent's own socket
    /// only.
    AgentAskRefused,
    /// ADR-0200 layer 1: the answer came after the agent's permission prompt was answered at its terminal or ended (`approval_id`);
    /// nothing was sent and nothing was spent.
    ApprovalAnsweredElsewhere,
    UpdateNeedsApproval,
    UpdateNotNewer,
    UpdateSignature,
    UpdateManifest,
    UpdateBusy,
    UpdateTooLarge,
    UpdateSupervisorTooOld,
    UpdateHolderIncompatible,
    UpdateFailedBefore,
    UpdateNotAvailable,
    UpdateChannel,
    /// ADR-0019 Amendment C, C1 (t-5509): the hub's last check of the release host failed (`status`: `unreachable`, `http`,
    /// `signature`, `manifest`); nothing changed, and what the hub kept and knew stays.
    UpdateFeedUnreachable,
    /// ADR-0019 Amendment C, C3: the hub does not restart, since the program on disk is not a kept, verified release newer than the hub
    /// (`version`: the hub's own).
    UpdateHubNotNewer,
    /// ADR-0019 Amendment C, C3: the new hub (`version`) was not up within 60 s, so `agora supervise hub` put the previous program back.
    UpdateHubPutBack,
    /// ADR-0019 Amendment D (t-6172): a restart asked within 2 minutes of the node's (or the hub's) own start; `retry_after_s` says when
    /// one would be taken.
    NodeRestartTooSoon,
    /// ADR-0169 (t-6001): no flow is enabled for the project, or the one named is not the one in force.
    FlowNotEnabled,
    /// ADR-0169 decision 7: the flow's budget is spent and it is paused (`limit`: `tasks`, `steps`, `checks`, `time`).
    FlowBudgetSpent,
    /// ADR-0169 decision 6: this machine's policy does not take part (`policy`: `off`, `give`).
    FlowPolicyOff,
    /// ADR-0169 decision 4: the node does not run the check (`reason`: `signature`, `expired`, `step`, `checkout`, `busy`).
    FlowCheckRefused,
    /// ADR-0169 decision 4: the check ran past its time limit and was ended (`limit_s`).
    FlowCheckTimeout,
    /// ADR-0197: the agent already has the most jobs waiting on its machine (`limit`, 4).
    JobLimit,
    /// ADR-0197: no such job on this machine, or it already ended (the caller named it).
    JobUnknown,
    /// ADR-0197: the job is another agent's (the caller named it); only its own agent or the owner ends it.
    JobNotYours,
    /// ADR-0197: the job cannot run here as asked (`reason`: the agent's confinement cannot be enforced for it, its folder is outside the
    /// agent's checkout, or its arguments are refused).
    JobRefused,
    /// ADR-0199: the image is over the bound (`limit`, in MiB: 8), or the agent already holds as much as it may (`limit`, in MiB: 32).
    AttachTooLarge,
    /// ADR-0199: the message names more images than it may carry (`limit`, 6).
    AttachTooMany,
    /// ADR-0199: the bytes are not a PNG, JPEG, GIF or WebP image.
    AttachTypeUnsupported,
    /// ADR-0199: an image id a prompt names, for which the node holds no finished upload (never uploaded, ended by an error, or gone).
    AttachUnknown,
    /// ADR-0169 decision 5: the flow or team version the request names is not the one in force.
    FlowStaleVersion,
    /// ADR-0169 Amendment D (t-11088): a new flow's `take` step (`step`) could take the cards of a flow in force (`flow`, its name).
    FlowOverlap,
    /// ADR-0169 Amendment D (t-11088): the project already keeps the most flows in force (`limit`, 8); stop one or replace one.
    FlowTooMany,
    /// ADR-0169 (t-15684): Review stays on while the flow named asks for it.
    FlowNeedsReview,
    // ADR-0086 step 2 (M3.9): a hub record that is malformed, not signed by one of the owner's devices this machine trusts now, not newer
    // than the one kept, a second record of the same (epoch, serial), of another installation; and a hub behind a newer epoch.
    HubRecordInvalid,
    HubRecordUntrusted,
    HubRecordStale,
    HubRecordConflict,
    HubRecordOtherGroup,
    HubSuperseded,
    // ADR-0086 step 3 (M3.9): `agora hub takeover` refused before any change: the export has no record to follow, this machine's
    // terminal key is not one of the owner's devices, its own machine joined another installation, or a hub already serves here.
    HubTakeoverNoRecord,
    HubTakeoverNotOwner,
    HubTakeoverOtherGroup,
    HubTakeoverServing,
    // ADR-0086 Amendment B (t-947): a standby grant that is malformed, not signed by one of the owner's own devices (not revoked), not the
    // next serial for its machine, for a machine this hub has not enrolled (or has revoked), or of another installation.
    HubStandbyInvalid,
    HubStandbyUntrusted,
    HubStandbyStale,
    HubStandbyUnknownMachine,
    HubStandbyOtherGroup,
    HubStandbyNotAllowed,
    HubStandbySchema,
    HubStandbyBehind,
    /// ADR-0086 Amendment E: the hub's record turns automatic takeover on and the hub has not heard from a majority of its machines
    /// within 60 s, so it serves no window or machine until the majority is back. It never refuses a listed member's replication.
    HubLeaseLapsed,
    /// t-6238 (the event resend audit's S5): the hub holds another event at the node's number `seq`, so it cannot store the one the node
    /// sent and a resend will not change that. Sent to the node in `EventRefused` right before the hub ends the link.
    HubEventDivergent,
    // ADR-0158: a connection on an agent's mesh socket from a process that is not the agent's own process or below it.
    MeshOutsideAgent,
    /// t-4575 (Linux): a confined start with namespaces of its own failed while the node's own program file was replaced since it
    /// started (an update under the running node), which the AppArmor profile that gives the namespaces may no longer cover. Restarting
    /// the node is the way out.
    AgentNodeRestartNeeded,
    /// ADR-0202 decision 1: the machine's agent keeper has not answered for more than 10 s, so no agent there is started or stopped for
    /// now; the agents go on. `since` is `short`, or `long` after two minutes.
    AgentKeeperLate,
    /// ADR-0196 (B): an agent's open (`agora open-url`) or the person's take of its offer (`OpenUrlTake`) was refused; `reason` says why.
    OpenUrlRefused,
    /// ADR-0196 (D2): the browser a `BrowserClose` names has ended, is not the process it was said to be, or is no longer in that agent's tree.
    BrowserGone,
    Internal,
    /// A code this build does not know (sent by a newer peer).
    Unknown(String),
}

impl ErrorCode {
    /// Every known code, in specification order.
    pub const ALL: &[ErrorCode] = &[
        ErrorCode::AuthUnauthenticated,
        ErrorCode::AuthForbidden,
        ErrorCode::AuthDeviceRevoked,
        ErrorCode::ProtocolUnsupportedGeneration,
        ErrorCode::ProtocolCapabilityMissing,
        ErrorCode::ProtocolInvalidMessage,
        ErrorCode::ProtocolProducerMismatch,
        ErrorCode::NodeOffline,
        ErrorCode::NodeUnknown,
        ErrorCode::NodeOnline,
        ErrorCode::NodeTimeout,
        ErrorCode::NodePolicyDenied,
        ErrorCode::NodeResourceLimit,
        ErrorCode::RemoteNotHubMachine,
        ErrorCode::WorkspaceUnknown,
        ErrorCode::ProjectNotFound,
        ErrorCode::WorktreeDirty,
        ErrorCode::WorktreeExists,
        ErrorCode::WorktreeUnmerged,
        ErrorCode::AgentNotFound,
        ErrorCode::ChatHistoryUnavailable,
        ErrorCode::ChatHistoryChanged,
        ErrorCode::AgentKindUnknown,
        ErrorCode::AgentInstallIndexInvalid,
        ErrorCode::AgentInstallNotApproved,
        ErrorCode::AgentInstallApprovalMismatch,
        ErrorCode::AgentInstallDownloadFailed,
        ErrorCode::AgentInstallChecksumMismatch,
        ErrorCode::AgentInstallSignatureInvalid,
        ErrorCode::AgentInstallNeedsAdmin,
        ErrorCode::AgentInstallDiskFull,
        ErrorCode::AgentInstallVerifyFailed,
        ErrorCode::AgentInstallTimeout,
        ErrorCode::AgentInstallUnsupportedPlatform,
        ErrorCode::AgentInstallUnsupportedFormat,
        ErrorCode::AgentInstallNotOffered,
        ErrorCode::AgentInstallInProgress,
        ErrorCode::AgentInstallRevoked,
        ErrorCode::AgentInstallDowngrade,
        ErrorCode::AgentUpdateNoUpdater,
        ErrorCode::AgentUpdatePolicyOff,
        ErrorCode::AgentUpdateNotApproved,
        ErrorCode::AgentUpdateApprovalMismatch,
        ErrorCode::AgentUpdateRunning,
        ErrorCode::AgentUpdateInProgress,
        ErrorCode::AgentUpdateFailed,
        ErrorCode::AgentUpdateTimeout,
        ErrorCode::AgentUpdateProbeFailed,
        ErrorCode::AgentPublisherRevoked,
        ErrorCode::AgentSandboxUnavailable,
        ErrorCode::AgentNotAuthenticated,
        ErrorCode::AgentAccountUnavailable,
        ErrorCode::AgentSignInRequired,
        ErrorCode::AgentSignInNotPending,
        ErrorCode::AgentSignInMethodUnknown,
        ErrorCode::AgentSignInApprovalMismatch,
        ErrorCode::AgentSignInBusy,
        ErrorCode::AgentSignInConfined,
        ErrorCode::AgentSessionNotFound,
        ErrorCode::AgentSessionInUse,
        ErrorCode::AgentBlocked,
        ErrorCode::AgentModeUnsupported,
        ErrorCode::AgentOptionForbidden,
        ErrorCode::AgentOptionInvalid,
        ErrorCode::AgentOptionUnconfirmed,
        ErrorCode::AgentStartNotGranted,
        ErrorCode::AgentStartPolicy,
        ErrorCode::AgentStartQuota,
        ErrorCode::AgentSettingUnknown,
        ErrorCode::AgentSettingInvalid,
        ErrorCode::AgentRunning,
        ErrorCode::AgentNotInterrupted,
        ErrorCode::AgentSessionMissing,
        ErrorCode::AgentFolderChanged,
        ErrorCode::AgentParentNotRunning,
        ErrorCode::AgentPausing,
        ErrorCode::AgentPauseOpen,
        ErrorCode::AgentPauseGone,
        ErrorCode::AgentStillRunning,
        ErrorCode::ApprovalExpired,
        ErrorCode::ApprovalSignatureInvalid,
        ErrorCode::ApprovalGrantRequired,
        ErrorCode::ApprovalScopeForbidden,
        ErrorCode::ApprovalScopeUnavailable,
        ErrorCode::ApprovalAlwaysOnlyForbidden,
        ErrorCode::ApprovalAdapterOutdated,
        ErrorCode::ApprovalSignatureRequired,
        ErrorCode::AgentNoReply,
        ErrorCode::AgentReplyUnsupported,
        ErrorCode::AgentTranscriptUnavailable,
        ErrorCode::DeviceUnknown,
        ErrorCode::DeviceKeyMismatch,
        ErrorCode::DeviceUntrusted,
        ErrorCode::DeviceSignatureInvalid,
        ErrorCode::DeviceEndorsementExpired,
        ErrorCode::DeviceNotInScope,
        ErrorCode::DeviceRevoked,
        ErrorCode::DeviceTrustFileUnreadable,
        ErrorCode::LeaseHeld,
        ErrorCode::BoardUnavailable,
        ErrorCode::BoardFull,
        ErrorCode::BoardNotSaved,
        ErrorCode::BoardSubtasksUnavailable,
        ErrorCode::BoardNotAllowed,
        ErrorCode::BoardRecoverNotNeeded,
        ErrorCode::BoardRecoverMismatch,
        ErrorCode::MeshRecipientUnknown,
        ErrorCode::MeshRecipientRemote,
        ErrorCode::MeshRateLimited,
        ErrorCode::MeshBodyTooLarge,
        ErrorCode::MeshBadArgument,
        ErrorCode::MeshTooManyRefs,
        ErrorCode::MeshTooManyAsks,
        ErrorCode::MeshTimeout,
        ErrorCode::MeshFolderNotAllowed,
        ErrorCode::MeshRemoteHelpersOff,
        ErrorCode::ShareRefused,
        ErrorCode::ShareSecretMissing,
        ErrorCode::ShareUnknown,
        ErrorCode::MeshHelperLimit,
        ErrorCode::MeshStartDenied,
        ErrorCode::MeshUnavailable,
        ErrorCode::MeshInboxFull,
        ErrorCode::TaskNotFound,
        ErrorCode::TaskNotOpen,
        ErrorCode::TaskReviewStale,
        ErrorCode::TaskReviewPending,
        ErrorCode::TaskFinishStale,
        ErrorCode::TaskFinishHasOpenSubtasks,
        ErrorCode::TaskReviewerIsAuthor,
        ErrorCode::TaskSubtaskLimit,
        ErrorCode::TaskBlocked,
        ErrorCode::TaskNotOwner,
        ErrorCode::TaskCheckpointMissing,
        ErrorCode::TaskCheckpointUnreachable,
        ErrorCode::TaskCheckpointRefLocked,
        ErrorCode::TaskCheckpointUnchecked,
        ErrorCode::TaskLeasesHeld,
        ErrorCode::TaskTransferReused,
        ErrorCode::TeamJoining,
        ErrorCode::TeamNotLeader,
        ErrorCode::TeamGrantExpired,
        ErrorCode::TeamGrantRefused,
        ErrorCode::LeaseNotFound,
        ErrorCode::LeaseInvalidPath,
        ErrorCode::FilesNotFound,
        ErrorCode::FilesTooLarge,
        ErrorCode::FilesOutsideRoot,
        ErrorCode::FilesSecret,
        ErrorCode::FilesFolderExists,
        ErrorCode::FilesFolderName,
        ErrorCode::GitCloneAddress,
        ErrorCode::GitCloneAuth,
        ErrorCode::GitCloneFailed,
        ErrorCode::GitCloneTarget,
        ErrorCode::GithubBindingReadOnly,
        ErrorCode::GithubGhMissing,
        ErrorCode::GithubGhLoggedOut,
        ErrorCode::GithubRemoteNotGithub,
        ErrorCode::GithubRepositoryMismatch,
        ErrorCode::AdapterSignatureInvalid,
        ErrorCode::AdapterCrashed,
        ErrorCode::AdapterAgentExited,
        ErrorCode::AdapterAgentRefused,
        ErrorCode::AdapterOptionRefused,
        ErrorCode::AdapterPermissionUnanswerable,
        ErrorCode::AdapterNoAnswer,
        ErrorCode::PairClosed,
        ErrorCode::PairLimit,
        ErrorCode::PairExpired,
        ErrorCode::PairMismatch,
        ErrorCode::PairDenied,
        ErrorCode::PairUnknown,
        ErrorCode::PairState,
        ErrorCode::PairInsecureTransport,
        ErrorCode::PairNameUnverified,
        ErrorCode::PairNamesMissing,
        ErrorCode::PairDiscoveryUnconfirmed,
        ErrorCode::PairCaMismatch,
        ErrorCode::PreviewPortRefused,
        ErrorCode::PreviewLimit,
        ErrorCode::PreviewExpired,
        ErrorCode::PreviewUnknown,
        ErrorCode::PreviewUnavailable,
        ErrorCode::AgentOptionUnknown,
        ErrorCode::AgentQueueFull,
        ErrorCode::AgentRunChanged,
        ErrorCode::AgentPromptUnsupported,
        ErrorCode::AgentInputConflict,
        ErrorCode::AgentInputUnknown,
        ErrorCode::AgentApprovalNeeded,
        ErrorCode::EnrollRenewRefused,
        ErrorCode::TaskDispatchLimited,
        ErrorCode::AgentProgramMissing,
        ErrorCode::ThemeCatalogOff,
        ErrorCode::ThemeNotFound,
        ErrorCode::PluginNotFound,
        ErrorCode::PluginCatalogOff,
        ErrorCode::SettingsTooLarge,
        ErrorCode::SettingsStale,
        ErrorCode::RateLimited,
        ErrorCode::TaskPickupOff,
        ErrorCode::TaskPickupStale,
        ErrorCode::AgentReportRefused,
        ErrorCode::AgentAskRefused,
        ErrorCode::ApprovalAnsweredElsewhere,
        ErrorCode::UpdateNeedsApproval,
        ErrorCode::UpdateNotNewer,
        ErrorCode::UpdateSignature,
        ErrorCode::UpdateManifest,
        ErrorCode::UpdateBusy,
        ErrorCode::UpdateTooLarge,
        ErrorCode::UpdateSupervisorTooOld,
        ErrorCode::UpdateHolderIncompatible,
        ErrorCode::UpdateFailedBefore,
        ErrorCode::UpdateNotAvailable,
        ErrorCode::UpdateChannel,
        ErrorCode::UpdateFeedUnreachable,
        ErrorCode::UpdateHubNotNewer,
        ErrorCode::UpdateHubPutBack,
        ErrorCode::NodeRestartTooSoon,
        ErrorCode::FlowNotEnabled,
        ErrorCode::FlowBudgetSpent,
        ErrorCode::FlowPolicyOff,
        ErrorCode::FlowCheckRefused,
        ErrorCode::FlowCheckTimeout,
        ErrorCode::JobLimit,
        ErrorCode::JobUnknown,
        ErrorCode::JobNotYours,
        ErrorCode::JobRefused,
        ErrorCode::AttachTooLarge,
        ErrorCode::AttachTooMany,
        ErrorCode::AttachTypeUnsupported,
        ErrorCode::AttachUnknown,
        ErrorCode::FlowStaleVersion,
        ErrorCode::FlowOverlap,
        ErrorCode::FlowTooMany,
        ErrorCode::FlowNeedsReview,
        ErrorCode::HubRecordInvalid,
        ErrorCode::HubRecordUntrusted,
        ErrorCode::HubRecordStale,
        ErrorCode::HubRecordConflict,
        ErrorCode::HubRecordOtherGroup,
        ErrorCode::HubSuperseded,
        ErrorCode::HubTakeoverNoRecord,
        ErrorCode::HubTakeoverNotOwner,
        ErrorCode::HubTakeoverOtherGroup,
        ErrorCode::HubTakeoverServing,
        ErrorCode::HubStandbyInvalid,
        ErrorCode::HubStandbyUntrusted,
        ErrorCode::HubStandbyStale,
        ErrorCode::HubStandbyUnknownMachine,
        ErrorCode::HubStandbyOtherGroup,
        ErrorCode::HubStandbyNotAllowed,
        ErrorCode::HubStandbySchema,
        ErrorCode::HubStandbyBehind,
        ErrorCode::HubLeaseLapsed,
        ErrorCode::HubEventDivergent,
        ErrorCode::MeshOutsideAgent,
        ErrorCode::AgentNodeRestartNeeded,
        ErrorCode::AgentKeeperLate,
        ErrorCode::OpenUrlRefused,
        ErrorCode::BrowserGone,
        ErrorCode::Internal,
    ];

    pub fn as_str(&self) -> &str {
        match self {
            ErrorCode::AuthUnauthenticated => "auth.unauthenticated",
            ErrorCode::AuthForbidden => "auth.forbidden",
            ErrorCode::AuthDeviceRevoked => "auth.device_revoked",
            ErrorCode::ProtocolUnsupportedGeneration => "protocol.unsupported_generation",
            ErrorCode::ProtocolCapabilityMissing => "protocol.capability_missing",
            ErrorCode::ProtocolInvalidMessage => "protocol.invalid_message",
            ErrorCode::ProtocolProducerMismatch => "protocol.producer_mismatch",
            ErrorCode::NodeOffline => "node.offline",
            ErrorCode::NodeUnknown => "node.unknown",
            ErrorCode::NodeTimeout => "node.timeout",
            ErrorCode::NodePolicyDenied => "node.policy_denied",
            ErrorCode::NodeResourceLimit => "node.resource_limit",
            ErrorCode::RemoteNotHubMachine => "remote.not_hub_machine",
            ErrorCode::WorkspaceUnknown => "workspace.unknown",
            ErrorCode::ProjectNotFound => "project.not_found",
            ErrorCode::WorktreeDirty => "worktree.dirty",
            ErrorCode::WorktreeExists => "worktree.exists",
            ErrorCode::WorktreeUnmerged => "worktree.unmerged",
            ErrorCode::AgentNotFound => "agent.not_found",
            ErrorCode::ChatHistoryUnavailable => "chat.history_unavailable",
            ErrorCode::ChatHistoryChanged => "chat.history_changed",
            ErrorCode::AgentKindUnknown => "agent.kind_unknown",
            ErrorCode::AgentInstallIndexInvalid => "agent.install.index_invalid",
            ErrorCode::AgentInstallNotApproved => "agent.install.not_approved",
            ErrorCode::AgentInstallApprovalMismatch => "agent.install.approval_mismatch",
            ErrorCode::AgentInstallDownloadFailed => "agent.install.download_failed",
            ErrorCode::AgentInstallChecksumMismatch => "agent.install.checksum_mismatch",
            ErrorCode::AgentInstallSignatureInvalid => "agent.install.signature_invalid",
            ErrorCode::AgentInstallNeedsAdmin => "agent.install.needs_admin",
            ErrorCode::AgentInstallDiskFull => "agent.install.disk_full",
            ErrorCode::AgentInstallVerifyFailed => "agent.install.verify_failed",
            ErrorCode::AgentInstallTimeout => "agent.install.timeout",
            ErrorCode::AgentInstallUnsupportedPlatform => "agent.install.unsupported_platform",
            ErrorCode::AgentInstallUnsupportedFormat => "agent.install.unsupported_format",
            ErrorCode::AgentInstallNotOffered => "agent.install.not_offered",
            ErrorCode::AgentInstallInProgress => "agent.install.in_progress",
            ErrorCode::AgentInstallRevoked => "agent.install.revoked",
            ErrorCode::AgentInstallDowngrade => "agent.install.downgrade",
            ErrorCode::AgentUpdateNoUpdater => "agent.update.no_updater",
            ErrorCode::AgentUpdatePolicyOff => "agent.update.policy_off",
            ErrorCode::AgentUpdateNotApproved => "agent.update.not_approved",
            ErrorCode::AgentUpdateApprovalMismatch => "agent.update.approval_mismatch",
            ErrorCode::AgentUpdateRunning => "agent.update.running",
            ErrorCode::AgentUpdateInProgress => "agent.update.in_progress",
            ErrorCode::AgentUpdateFailed => "agent.update.failed",
            ErrorCode::AgentUpdateTimeout => "agent.update.timeout",
            ErrorCode::AgentUpdateProbeFailed => "agent.update.probe_failed",
            ErrorCode::AgentPublisherRevoked => "agent.publisher_revoked",
            ErrorCode::AgentSandboxUnavailable => "agent.sandbox_unavailable",
            ErrorCode::AgentAccountUnavailable => "agent.account_unavailable",
            ErrorCode::AgentSignInRequired => "agent.sign_in_required",
            ErrorCode::AgentSignInNotPending => "agent.sign_in.not_pending",
            ErrorCode::AgentSignInMethodUnknown => "agent.sign_in.method_unknown",
            ErrorCode::AgentSignInApprovalMismatch => "agent.sign_in.approval_mismatch",
            ErrorCode::AgentSignInBusy => "agent.sign_in.busy",
            ErrorCode::AgentSignInConfined => "agent.sign_in_confined",
            ErrorCode::AgentSessionNotFound => "agent.session_not_found",
            ErrorCode::AgentSessionInUse => "agent.session_in_use",
            ErrorCode::AgentNotAuthenticated => "agent.not_authenticated",
            ErrorCode::AgentBlocked => "agent.blocked",
            ErrorCode::AgentModeUnsupported => "agent.mode_unsupported",
            ErrorCode::AgentOptionForbidden => "agent.option_forbidden",
            ErrorCode::AgentOptionInvalid => "agent.option_invalid",
            ErrorCode::AgentOptionUnconfirmed => "agent.option_unconfirmed",
            ErrorCode::AgentStartNotGranted => "agent.start_not_granted",
            ErrorCode::AgentStartPolicy => "agent.start_policy",
            ErrorCode::AgentStartQuota => "agent.start_quota",
            ErrorCode::AgentSettingUnknown => "agent.setting_unknown",
            ErrorCode::AgentSettingInvalid => "agent.setting_invalid",
            ErrorCode::AgentRunning => "agent.running",
            ErrorCode::NodeOnline => "node.online",
            ErrorCode::AgentNotInterrupted => "agent.not_interrupted",
            ErrorCode::AgentSessionMissing => "agent.session_missing",
            ErrorCode::AgentFolderChanged => "agent.folder_changed",
            ErrorCode::AgentParentNotRunning => "agent.parent_not_running",
            ErrorCode::AgentPausing => "agent.pausing",
            ErrorCode::AgentPauseOpen => "agent.pause_open",
            ErrorCode::AgentPauseGone => "agent.pause_gone",
            ErrorCode::MeshInboxFull => "mesh.inbox_full",
            ErrorCode::BoardNotSaved => "board.not_saved",
            ErrorCode::AgentStillRunning => "agent.still_running",
            ErrorCode::ApprovalExpired => "approval.expired",
            ErrorCode::ApprovalSignatureInvalid => "approval.signature_invalid",
            ErrorCode::ApprovalGrantRequired => "approval.grant_required",
            ErrorCode::ApprovalScopeForbidden => "approval.scope_forbidden",
            ErrorCode::ApprovalScopeUnavailable => "approval.scope_unavailable",
            ErrorCode::ApprovalAlwaysOnlyForbidden => "approval.always_only_forbidden",
            ErrorCode::ApprovalAdapterOutdated => "approval.adapter_outdated",
            ErrorCode::ApprovalSignatureRequired => "approval.signature_required",
            ErrorCode::AgentNoReply => "agent.no_reply",
            ErrorCode::AgentReplyUnsupported => "agent.reply_unsupported",
            ErrorCode::AgentTranscriptUnavailable => "agent.transcript_unavailable",
            ErrorCode::DeviceUnknown => "device.unknown",
            ErrorCode::DeviceKeyMismatch => "device.key_mismatch",
            ErrorCode::DeviceUntrusted => "device.untrusted",
            ErrorCode::DeviceSignatureInvalid => "device.signature_invalid",
            ErrorCode::DeviceEndorsementExpired => "device.endorsement_expired",
            ErrorCode::DeviceNotInScope => "device.not_in_scope",
            ErrorCode::DeviceRevoked => "device.revoked",
            ErrorCode::DeviceTrustFileUnreadable => "device.trust_file_unreadable",
            ErrorCode::LeaseHeld => "lease.held",
            ErrorCode::BoardUnavailable => "board.unavailable",
            ErrorCode::BoardFull => "board.full",
            ErrorCode::BoardNotAllowed => "board.not_allowed",
            ErrorCode::BoardRecoverNotNeeded => "board.recover_not_needed",
            ErrorCode::BoardRecoverMismatch => "board.recover_mismatch",
            ErrorCode::MeshRecipientUnknown => "mesh.recipient_unknown",
            ErrorCode::MeshRecipientRemote => "mesh.recipient_remote",
            ErrorCode::MeshRateLimited => "mesh.rate_limited",
            ErrorCode::MeshBodyTooLarge => "mesh.body_too_large",
            ErrorCode::MeshBadArgument => "mesh.bad_argument",
            ErrorCode::MeshTooManyRefs => "mesh.too_many_refs",
            ErrorCode::MeshTooManyAsks => "mesh.too_many_asks",
            ErrorCode::MeshTimeout => "mesh.timeout",
            ErrorCode::MeshFolderNotAllowed => "mesh.folder_not_allowed",
            ErrorCode::MeshRemoteHelpersOff => "mesh.remote_helpers_off",
            ErrorCode::ShareRefused => "share.refused",
            ErrorCode::ShareSecretMissing => "share.secret_missing",
            ErrorCode::ShareUnknown => "share.unknown",
            ErrorCode::MeshHelperLimit => "mesh.helper_limit",
            ErrorCode::MeshStartDenied => "mesh.start_denied",
            ErrorCode::MeshUnavailable => "mesh.unavailable",
            ErrorCode::TaskNotFound => "task.not_found",
            ErrorCode::TaskNotOpen => "task.not_open",
            ErrorCode::TaskReviewStale => "task.review_stale",
            ErrorCode::TaskReviewPending => "task.review_pending",
            ErrorCode::TaskFinishStale => "task.finish_stale",
            ErrorCode::TaskFinishHasOpenSubtasks => "task.finish_has_open_subtasks",
            ErrorCode::TaskReviewerIsAuthor => "task.reviewer_is_author",
            ErrorCode::TaskSubtaskLimit => "task.subtask_limit",
            ErrorCode::BoardSubtasksUnavailable => "board.subtasks_unavailable",
            ErrorCode::TaskBlocked => "task.blocked",
            ErrorCode::TaskNotOwner => "task.not_owner",
            ErrorCode::TaskCheckpointMissing => "task.checkpoint_missing",
            ErrorCode::TaskCheckpointUnreachable => "task.checkpoint_unreachable",
            ErrorCode::TaskCheckpointRefLocked => "task.checkpoint_ref_locked",
            ErrorCode::TaskCheckpointUnchecked => "task.checkpoint_unchecked",
            ErrorCode::TaskLeasesHeld => "task.leases_held",
            ErrorCode::TaskTransferReused => "task.transfer_reused",
            ErrorCode::TeamJoining => "team.joining",
            ErrorCode::TeamNotLeader => "team.not_leader",
            ErrorCode::TeamGrantExpired => "team.grant_expired",
            ErrorCode::TeamGrantRefused => "team.grant_refused",
            ErrorCode::LeaseNotFound => "lease.not_found",
            ErrorCode::LeaseInvalidPath => "lease.invalid_path",
            ErrorCode::FilesNotFound => "files.not_found",
            ErrorCode::FilesTooLarge => "files.too_large",
            ErrorCode::FilesOutsideRoot => "files.outside_root",
            ErrorCode::FilesSecret => "files.secret",
            ErrorCode::FilesFolderExists => "files.folder_exists",
            ErrorCode::FilesFolderName => "files.folder_name",
            ErrorCode::GitCloneAddress => "git.clone_address",
            ErrorCode::GitCloneAuth => "git.clone_auth",
            ErrorCode::GitCloneFailed => "git.clone_failed",
            ErrorCode::GitCloneTarget => "git.clone_target",
            ErrorCode::GithubBindingReadOnly => "github.binding_read_only",
            ErrorCode::GithubGhMissing => "github.gh_missing",
            ErrorCode::GithubGhLoggedOut => "github.gh_logged_out",
            ErrorCode::GithubRemoteNotGithub => "github.remote_not_github",
            ErrorCode::GithubRepositoryMismatch => "github.repository_mismatch",
            ErrorCode::AdapterSignatureInvalid => "adapter.signature_invalid",
            ErrorCode::AdapterCrashed => "adapter.crashed",
            ErrorCode::AdapterAgentExited => "adapter.agent_exited",
            ErrorCode::AdapterAgentRefused => "adapter.agent_refused",
            ErrorCode::AdapterOptionRefused => "adapter.option_refused",
            ErrorCode::AdapterPermissionUnanswerable => "adapter.permission_unanswerable",
            ErrorCode::AdapterNoAnswer => "adapter.no_answer",
            ErrorCode::PairClosed => "pair.closed",
            ErrorCode::PairLimit => "pair.limit",
            ErrorCode::PairExpired => "pair.expired",
            ErrorCode::PairMismatch => "pair.mismatch",
            ErrorCode::PairDenied => "pair.denied",
            ErrorCode::PairUnknown => "pair.unknown",
            ErrorCode::PairState => "pair.state",
            ErrorCode::PairInsecureTransport => "pair.insecure_transport",
            ErrorCode::PairNameUnverified => "pair.name_unverified",
            ErrorCode::PairNamesMissing => "pair.names_missing",
            ErrorCode::PairDiscoveryUnconfirmed => "pair.discovery_unconfirmed",
            ErrorCode::PairCaMismatch => "pair.ca_mismatch",
            ErrorCode::PreviewPortRefused => "preview.port_refused",
            ErrorCode::PreviewLimit => "preview.limit",
            ErrorCode::PreviewExpired => "preview.expired",
            ErrorCode::PreviewUnknown => "preview.unknown",
            ErrorCode::PreviewUnavailable => "preview.unavailable",
            ErrorCode::AgentOptionUnknown => "agent.option_unknown",
            ErrorCode::AgentQueueFull => "agent.queue_full",
            ErrorCode::AgentRunChanged => "agent.run_changed",
            ErrorCode::AgentPromptUnsupported => "agent.prompt_unsupported",
            ErrorCode::AgentInputConflict => "agent.input_conflict",
            ErrorCode::AgentInputUnknown => "agent.input_unknown",
            ErrorCode::AgentApprovalNeeded => "agent.approval_needed",
            ErrorCode::EnrollRenewRefused => "enroll.renew_refused",
            ErrorCode::TaskDispatchLimited => "task.dispatch_limited",
            ErrorCode::AgentProgramMissing => "agent.program_missing",
            ErrorCode::ThemeCatalogOff => "theme.catalog_off",
            ErrorCode::ThemeNotFound => "theme.not_found",
            ErrorCode::PluginNotFound => "plugin.not_found",
            ErrorCode::PluginCatalogOff => "plugin.catalog_off",
            ErrorCode::SettingsTooLarge => "settings.too_large",
            ErrorCode::SettingsStale => "settings.stale",
            ErrorCode::RateLimited => "rate.limited",
            ErrorCode::TaskPickupOff => "task.pickup_off",
            ErrorCode::TaskPickupStale => "task.pickup_stale",
            ErrorCode::AgentReportRefused => "agent.report_refused",
            ErrorCode::AgentAskRefused => "agent.ask_refused",
            ErrorCode::ApprovalAnsweredElsewhere => "approval.answered_elsewhere",
            ErrorCode::UpdateNeedsApproval => "update.needs_approval",
            ErrorCode::UpdateNotNewer => "update.not_newer",
            ErrorCode::UpdateSignature => "update.signature",
            ErrorCode::UpdateManifest => "update.manifest",
            ErrorCode::UpdateBusy => "update.busy",
            ErrorCode::UpdateTooLarge => "update.too_large",
            ErrorCode::UpdateSupervisorTooOld => "update.supervisor_too_old",
            ErrorCode::UpdateHolderIncompatible => "update.holder_incompatible",
            ErrorCode::UpdateFailedBefore => "update.failed_before",
            ErrorCode::UpdateNotAvailable => "update.not_available",
            ErrorCode::UpdateChannel => "update.channel",
            ErrorCode::UpdateFeedUnreachable => "update.feed_unreachable",
            ErrorCode::UpdateHubNotNewer => "update.hub_not_newer",
            ErrorCode::UpdateHubPutBack => "update.hub_put_back",
            ErrorCode::NodeRestartTooSoon => "node.restart_too_soon",
            ErrorCode::FlowNotEnabled => "flow.not_enabled",
            ErrorCode::FlowBudgetSpent => "flow.budget_spent",
            ErrorCode::FlowPolicyOff => "flow.policy_off",
            ErrorCode::FlowCheckRefused => "flow.check_refused",
            ErrorCode::FlowCheckTimeout => "flow.check_timeout",
            ErrorCode::JobLimit => "job.limit",
            ErrorCode::JobUnknown => "job.unknown",
            ErrorCode::JobNotYours => "job.not_yours",
            ErrorCode::JobRefused => "job.refused",
            ErrorCode::AttachTooLarge => "attach.too_large",
            ErrorCode::AttachTooMany => "attach.too_many",
            ErrorCode::AttachTypeUnsupported => "attach.type_unsupported",
            ErrorCode::AttachUnknown => "attach.unknown",
            ErrorCode::FlowStaleVersion => "flow.stale_version",
            ErrorCode::FlowOverlap => "flow.overlap",
            ErrorCode::FlowTooMany => "flow.too_many",
            ErrorCode::FlowNeedsReview => "flow.needs_review",
            ErrorCode::HubRecordInvalid => "hub.record_invalid",
            ErrorCode::HubRecordUntrusted => "hub.record_untrusted",
            ErrorCode::HubRecordStale => "hub.record_stale",
            ErrorCode::HubRecordConflict => "hub.record_conflict",
            ErrorCode::HubRecordOtherGroup => "hub.record_other_group",
            ErrorCode::HubSuperseded => "hub.superseded",
            ErrorCode::HubTakeoverNoRecord => "hub.takeover_no_record",
            ErrorCode::HubTakeoverNotOwner => "hub.takeover_not_owner",
            ErrorCode::HubTakeoverOtherGroup => "hub.takeover_other_group",
            ErrorCode::HubTakeoverServing => "hub.takeover_serving",
            ErrorCode::HubStandbyInvalid => "hub.standby_invalid",
            ErrorCode::HubStandbyUntrusted => "hub.standby_untrusted",
            ErrorCode::HubStandbyStale => "hub.standby_stale",
            ErrorCode::HubStandbyUnknownMachine => "hub.standby_unknown_machine",
            ErrorCode::HubStandbyOtherGroup => "hub.standby_other_group",
            ErrorCode::HubStandbyNotAllowed => "hub.standby_not_allowed",
            ErrorCode::HubStandbySchema => "hub.standby_schema",
            ErrorCode::HubStandbyBehind => "hub.standby_behind",
            ErrorCode::HubLeaseLapsed => "hub.lease_lapsed",
            ErrorCode::HubEventDivergent => "hub.event_divergent",
            ErrorCode::MeshOutsideAgent => "mesh.outside_agent",
            ErrorCode::AgentNodeRestartNeeded => "agent.node_restart_needed",
            ErrorCode::AgentKeeperLate => "agent.keeper_late",
            ErrorCode::OpenUrlRefused => "open_url.refused",
            ErrorCode::BrowserGone => "browser.gone",
            ErrorCode::Internal => "internal",
            ErrorCode::Unknown(s) => s,
        }
    }

    /// Parse a wire code; unrecognised codes become `Unknown`.
    pub fn parse(code: &str) -> ErrorCode {
        Self::ALL
            .iter()
            .find(|c| c.as_str() == code)
            .cloned()
            .unwrap_or_else(|| ErrorCode::Unknown(code.to_string()))
    }

    /// Parameter names a client may use when rendering the message.
    pub fn params(&self) -> &'static [&'static str] {
        match self {
            ErrorCode::AuthUnauthenticated => &[],
            ErrorCode::AuthForbidden => &["action"],
            ErrorCode::AuthDeviceRevoked => &["device_id"],
            ErrorCode::ProtocolUnsupportedGeneration => &["offered", "supported"],
            ErrorCode::ProtocolCapabilityMissing => &["capability"],
            ErrorCode::ProtocolInvalidMessage => &["field"],
            ErrorCode::ProtocolProducerMismatch => &["node_id", "producer_id"],
            ErrorCode::NodeOffline => &["node_id"],
            ErrorCode::NodeUnknown => &["node_id"],
            ErrorCode::NodeTimeout => &["node_id"],
            ErrorCode::NodePolicyDenied => &["node_id", "rule"],
            ErrorCode::NodeResourceLimit => &["resource", "limit"],
            ErrorCode::RemoteNotHubMachine => &["node_id"],
            ErrorCode::WorkspaceUnknown => &["path"],
            ErrorCode::ProjectNotFound => &["project_id"],
            ErrorCode::WorktreeDirty => &["path"],
            ErrorCode::WorktreeExists => &["branch"],
            ErrorCode::WorktreeUnmerged => &["branch"],
            ErrorCode::AgentNotFound => &["agent_id"],
            ErrorCode::ChatHistoryUnavailable | ErrorCode::ChatHistoryChanged => &[],
            ErrorCode::AgentKindUnknown => &["kind"],
            ErrorCode::AgentInstallIndexInvalid => &["name", "detail"],
            ErrorCode::AgentInstallNotApproved => &["name", "detail"],
            ErrorCode::AgentInstallApprovalMismatch => &["name", "detail"],
            ErrorCode::AgentInstallDownloadFailed => &["name", "detail"],
            ErrorCode::AgentInstallChecksumMismatch => &["name", "detail"],
            ErrorCode::AgentInstallSignatureInvalid => &["name", "detail"],
            ErrorCode::AgentInstallNeedsAdmin => &["name", "detail"],
            ErrorCode::AgentInstallDiskFull => &["name", "detail"],
            ErrorCode::AgentInstallVerifyFailed => &["name", "detail"],
            ErrorCode::AgentInstallTimeout => &["name", "detail"],
            ErrorCode::AgentInstallUnsupportedPlatform => &["name", "detail"],
            ErrorCode::AgentInstallUnsupportedFormat => &["name", "detail"],
            ErrorCode::AgentInstallNotOffered => &["name", "detail"],
            ErrorCode::AgentInstallInProgress => &["name", "detail"],
            ErrorCode::AgentInstallRevoked => &["name", "detail"],
            ErrorCode::AgentInstallDowngrade => &["name", "detail"],
            ErrorCode::AgentUpdateNoUpdater => &["kind"],
            ErrorCode::AgentUpdatePolicyOff => &["kind"],
            ErrorCode::AgentUpdateNotApproved => &["kind", "detail"],
            ErrorCode::AgentUpdateApprovalMismatch => &["kind", "detail"],
            ErrorCode::AgentUpdateRunning => &["kind", "agents"],
            ErrorCode::AgentUpdateInProgress => &["kind"],
            ErrorCode::AgentUpdateFailed => &["kind", "exit_code"],
            ErrorCode::AgentUpdateTimeout => &["kind"],
            ErrorCode::AgentUpdateProbeFailed => &["kind", "detail"],
            ErrorCode::AgentPublisherRevoked => &["kind", "publisher"],
            ErrorCode::AgentSandboxUnavailable => &["kind", "level", "reason"],
            ErrorCode::AgentNotAuthenticated => &["kind", "node_id"],
            ErrorCode::AgentAccountUnavailable => &["kind", "reason"],
            ErrorCode::AgentSignInRequired => &["methods", "how", "command"],
            // F2460: no `how` or `command`: none of its methods can run there, so there is no command to show.
            ErrorCode::AgentSignInConfined => &["methods"],
            ErrorCode::AgentSessionNotFound => &["kind"],
            ErrorCode::AgentSessionInUse => &["agent_id"],
            ErrorCode::AgentSignInNotPending | ErrorCode::AgentSignInBusy => &["agent_id"],
            ErrorCode::AgentSignInMethodUnknown | ErrorCode::AgentSignInApprovalMismatch => {
                &["agent_id", "method_id"]
            }
            ErrorCode::AgentBlocked => &["agent_id"],
            ErrorCode::AgentModeUnsupported => &["kind", "mode"],
            ErrorCode::AgentOptionForbidden => &["kind", "option", "policy"],
            ErrorCode::AgentOptionInvalid => &["kind", "option"],
            ErrorCode::AgentOptionUnconfirmed => &["kind", "option"],
            ErrorCode::AgentStartNotGranted => &["reason"],
            ErrorCode::AgentStartPolicy => &["policy"],
            ErrorCode::AgentStartQuota => &["limit", "retry_in_s"],
            ErrorCode::AgentSettingUnknown => &["kind", "setting"],
            ErrorCode::AgentSettingInvalid => &["kind", "setting"],
            ErrorCode::AgentRunning => &["agent_id"],
            ErrorCode::NodeOnline => &["node_id"],
            ErrorCode::AgentNotInterrupted => &["agent_id"],
            ErrorCode::AgentSessionMissing => &["agent_id"],
            ErrorCode::AgentFolderChanged => &["agent_id", "path"],
            ErrorCode::AgentParentNotRunning => &["agent_id", "parent_agent_id"],
            ErrorCode::AgentPausing => &[],
            ErrorCode::AgentPauseOpen => &[],
            ErrorCode::AgentPauseGone => &[],
            ErrorCode::MeshInboxFull => &["to"],
            ErrorCode::BoardNotSaved => &["project_id"],
            ErrorCode::AgentStillRunning => &["agent_id"],
            ErrorCode::ApprovalExpired => &["approval_id"],
            ErrorCode::ApprovalSignatureInvalid => &["approval_id"],
            ErrorCode::ApprovalGrantRequired => &["command"],
            ErrorCode::ApprovalScopeForbidden => &[],
            ErrorCode::ApprovalScopeUnavailable => &[],
            ErrorCode::ApprovalAlwaysOnlyForbidden => &["action"],
            ErrorCode::ApprovalAdapterOutdated => &[],
            ErrorCode::ApprovalSignatureRequired => &["domain"],
            ErrorCode::AgentNoReply => &["agent_id"],
            ErrorCode::AgentReplyUnsupported => &["kind"],
            ErrorCode::AgentTranscriptUnavailable => &["reason"],
            ErrorCode::DeviceUnknown => &["device_id"],
            ErrorCode::DeviceKeyMismatch => &["device_id"],
            ErrorCode::DeviceUntrusted => &["device_id", "node_id"],
            ErrorCode::DeviceSignatureInvalid => &["device_id"],
            ErrorCode::DeviceEndorsementExpired => &["device_id"],
            ErrorCode::DeviceNotInScope => &["device_id", "node_id"],
            ErrorCode::DeviceRevoked => &["device_id"],
            ErrorCode::DeviceTrustFileUnreadable => &["node_id", "file"],
            ErrorCode::LeaseHeld => &["path", "holder_agent_id", "expires_at"],
            // ADR-0177 (c): which limit (`limit`, one of [`board_limit`]), and where known how many (`count`) of how many at most (`max`).
            ErrorCode::BoardFull => &["project_id", "limit", "count", "max"],
            ErrorCode::BoardUnavailable
            | ErrorCode::BoardSubtasksUnavailable
            | ErrorCode::BoardRecoverNotNeeded
            | ErrorCode::BoardRecoverMismatch => &["project_id"],
            ErrorCode::BoardNotAllowed => &[],
            ErrorCode::MeshRecipientUnknown => &["to"],
            ErrorCode::MeshRecipientRemote => &["to"],
            ErrorCode::MeshRateLimited => &[],
            ErrorCode::MeshBodyTooLarge => &["limit"],
            ErrorCode::MeshBadArgument => &["name"],
            ErrorCode::MeshTooManyRefs => &["limit"],
            ErrorCode::MeshTooManyAsks => &["limit"],
            ErrorCode::MeshTimeout => &[],
            ErrorCode::MeshFolderNotAllowed => &["folder"],
            ErrorCode::MeshRemoteHelpersOff => &[],
            ErrorCode::ShareRefused => &["reason"],
            ErrorCode::ShareSecretMissing => &["secret"],
            ErrorCode::ShareUnknown => &["name"],
            ErrorCode::MeshHelperLimit => &["rule", "limit"],
            ErrorCode::MeshStartDenied => &["approval_id"],
            ErrorCode::MeshUnavailable => &[],
            ErrorCode::TaskNotFound => &["task_id"],
            ErrorCode::TaskNotOpen
            | ErrorCode::TaskReviewStale
            | ErrorCode::TaskReviewPending
            | ErrorCode::TaskFinishStale
            | ErrorCode::TaskFinishHasOpenSubtasks => &["task_id"],
            ErrorCode::TaskReviewerIsAuthor => &["task_id", "reviews"],
            ErrorCode::TaskSubtaskLimit => &["limit"],
            ErrorCode::TaskBlocked => &["task_id", "depends_on"],
            ErrorCode::TaskNotOwner => &["task_id"],
            ErrorCode::TaskCheckpointMissing | ErrorCode::TaskTransferReused => &["task_id"],
            ErrorCode::TaskCheckpointUnreachable => &["task_id", "missing"],
            ErrorCode::TaskCheckpointRefLocked => &["task_id", "path"],
            ErrorCode::TaskCheckpointUnchecked => &["task_id", "reason"],
            ErrorCode::TaskLeasesHeld => &["task_id", "paths"],
            ErrorCode::TeamJoining => &["project_id"],
            ErrorCode::TeamNotLeader | ErrorCode::TeamGrantExpired => &["project_id"],
            ErrorCode::TeamGrantRefused => &["project_id", "reason"],
            ErrorCode::LeaseNotFound => &["lease_id"],
            ErrorCode::LeaseInvalidPath => &["path"],
            ErrorCode::FilesNotFound => &["path"],
            ErrorCode::FilesTooLarge => &["path", "limit"],
            ErrorCode::FilesOutsideRoot => &["path"],
            ErrorCode::FilesSecret => &["path"],
            ErrorCode::FilesFolderExists => &["path"],
            ErrorCode::FilesFolderName => &["name", "reason"],
            ErrorCode::GitCloneAddress => &["reason"],
            ErrorCode::GitCloneAuth => &["host"],
            ErrorCode::GitCloneFailed => &["exit_code", "detail"],
            ErrorCode::GitCloneTarget => &["path", "reason"],
            ErrorCode::GithubBindingReadOnly => &[],
            ErrorCode::GithubGhMissing => &[],
            ErrorCode::GithubGhLoggedOut => &[],
            ErrorCode::GithubRemoteNotGithub => &["reason", "host"],
            ErrorCode::GithubRepositoryMismatch => &["repository"],
            ErrorCode::AdapterSignatureInvalid => &["package"],
            ErrorCode::AdapterCrashed => &["kind", "exit_code"],
            ErrorCode::AdapterAgentExited => &["stage", "exit_code", "stderr_tail"],
            ErrorCode::AdapterAgentRefused => &["stage"],
            ErrorCode::AdapterOptionRefused => &["id"],
            ErrorCode::AdapterPermissionUnanswerable => &["action"],
            ErrorCode::AdapterNoAnswer => &["kind", "call", "waited_ms"],
            ErrorCode::PairClosed => &[],
            ErrorCode::PairLimit => &["seconds"],
            ErrorCode::PairExpired => &[],
            ErrorCode::PairMismatch => &[],
            ErrorCode::PairDenied => &[],
            ErrorCode::PairUnknown => &[],
            ErrorCode::PairState => &["state"],
            ErrorCode::PairInsecureTransport => &[],
            ErrorCode::PairNameUnverified => &["name"],
            ErrorCode::PairNamesMissing => &["reason", "names"],
            ErrorCode::PairDiscoveryUnconfirmed => &[],
            ErrorCode::PairCaMismatch => &[],
            ErrorCode::PreviewPortRefused => &["port", "reason"],
            ErrorCode::PreviewLimit => &["limit"],
            ErrorCode::PreviewExpired => &["forward_id"],
            ErrorCode::PreviewUnknown => &["forward_id"],
            ErrorCode::PreviewUnavailable => &["reason"],
            ErrorCode::AgentOptionUnknown => &["id"],
            ErrorCode::AgentQueueFull => &["limit"],
            ErrorCode::AgentRunChanged => &[],
            ErrorCode::AgentPromptUnsupported => &[],
            ErrorCode::AgentInputConflict => &[],
            ErrorCode::AgentInputUnknown => &[],
            ErrorCode::AgentApprovalNeeded => &["approval_id"],
            ErrorCode::EnrollRenewRefused => &["reason"],
            ErrorCode::TaskDispatchLimited => &["limit"],
            ErrorCode::AgentProgramMissing => &["kind", "program"],
            ErrorCode::ThemeCatalogOff => &[],
            ErrorCode::ThemeNotFound => &["id"],
            ErrorCode::PluginNotFound => &["plugin_id"],
            ErrorCode::PluginCatalogOff => &[],
            ErrorCode::SettingsTooLarge => &["max"],
            ErrorCode::SettingsStale => &["version"],
            ErrorCode::RateLimited => &["limit"],
            ErrorCode::TaskPickupOff => &["reason"],
            ErrorCode::TaskPickupStale => &["committed_seq"],
            ErrorCode::AgentReportRefused => &["reason"],
            ErrorCode::AgentAskRefused => &["reason"],
            ErrorCode::ApprovalAnsweredElsewhere => &["approval_id"],
            // ADR-0019 Amendment A (t-601).
            ErrorCode::UpdateNeedsApproval => &[],
            ErrorCode::UpdateNotNewer => &["version", "current"],
            ErrorCode::UpdateSignature => &["what"],
            ErrorCode::UpdateManifest => &["field"],
            ErrorCode::UpdateBusy => &[],
            ErrorCode::UpdateTooLarge => &[],
            ErrorCode::UpdateSupervisorTooOld => &[],
            ErrorCode::UpdateHolderIncompatible => &[],
            ErrorCode::UpdateFailedBefore => &["version"],
            ErrorCode::UpdateNotAvailable => &["version"],
            ErrorCode::UpdateChannel => &["channel"],
            ErrorCode::UpdateFeedUnreachable => &["status"],
            ErrorCode::UpdateHubNotNewer => &["version"],
            ErrorCode::UpdateHubPutBack => &["version"],
            ErrorCode::NodeRestartTooSoon => &["retry_after_s"],
            // ADR-0169 (t-6001).
            ErrorCode::FlowNotEnabled => &[],
            ErrorCode::FlowBudgetSpent => &["limit"],
            ErrorCode::FlowPolicyOff => &["policy"],
            ErrorCode::FlowCheckRefused => &["reason"],
            ErrorCode::FlowCheckTimeout => &["limit_s"],
            ErrorCode::JobLimit => &["limit"],
            ErrorCode::JobUnknown => &[],
            ErrorCode::JobNotYours => &[],
            ErrorCode::JobRefused => &["reason"],
            ErrorCode::AttachTooLarge => &["limit"],
            ErrorCode::AttachTooMany => &["limit"],
            ErrorCode::AttachTypeUnsupported => &[],
            ErrorCode::AttachUnknown => &[],
            ErrorCode::FlowStaleVersion => &[],
            ErrorCode::FlowOverlap => &["flow", "step"],
            ErrorCode::FlowTooMany => &["limit"],
            ErrorCode::FlowNeedsReview => &["flow", "step"],
            // ADR-0086 step 2 (M3.9).
            ErrorCode::HubRecordInvalid => &["field"],
            ErrorCode::HubRecordUntrusted => &["device_id"],
            ErrorCode::HubRecordStale => &["epoch", "serial"],
            ErrorCode::HubRecordConflict => &["epoch", "serial"],
            ErrorCode::HubRecordOtherGroup => &[],
            ErrorCode::HubSuperseded => &["epoch"],
            // ADR-0086 step 3 (M3.9).
            ErrorCode::HubTakeoverNoRecord => &[],
            ErrorCode::HubTakeoverNotOwner => &["device_id"],
            ErrorCode::HubTakeoverOtherGroup => &[],
            ErrorCode::HubTakeoverServing => &[],
            // ADR-0086 Amendment B (t-947).
            ErrorCode::HubStandbyInvalid => &["field"],
            ErrorCode::HubStandbyUntrusted => &["device_id"],
            ErrorCode::HubStandbyStale => &["serial"],
            ErrorCode::HubStandbyUnknownMachine => &["node_id"],
            ErrorCode::HubStandbyOtherGroup => &[],
            ErrorCode::HubStandbyNotAllowed => &["node_id"],
            ErrorCode::HubStandbySchema => &["hub_version", "standby_version"],
            ErrorCode::HubStandbyBehind => &["behind_s", "max_s"],
            // ADR-0086 Amendment E.
            ErrorCode::HubLeaseLapsed => &[],
            // t-6238.
            ErrorCode::HubEventDivergent => &["seq"],
            ErrorCode::MeshOutsideAgent => &[],
            ErrorCode::AgentNodeRestartNeeded => &["kind"],
            ErrorCode::AgentKeeperLate => &["since"],
            ErrorCode::OpenUrlRefused => &["reason"],
            ErrorCode::BrowserGone => &[],
            ErrorCode::Internal => &["incident_id"],
            ErrorCode::Unknown(_) => &[],
        }
    }

    /// Fluent message id in `locales/<lang>/errors.ftl`.
    pub fn fluent_key(&self) -> String {
        self.as_str().replace('.', "-")
    }
}

/// A parameter value: flat strings and numbers only.
#[derive(Debug, Clone, PartialEq)]
pub enum ParamValue {
    Str(String),
    Int(i64),
}

impl From<&str> for ParamValue {
    fn from(v: &str) -> Self {
        ParamValue::Str(v.to_string())
    }
}

impl From<i64> for ParamValue {
    fn from(v: i64) -> Self {
        ParamValue::Int(v)
    }
}

/// An error as carried on the wire: `{ code, params }`.
#[derive(Debug, Clone, PartialEq)]
pub struct Error {
    pub code: ErrorCode,
    pub params: BTreeMap<String, ParamValue>,
}

impl Error {
    pub fn new(code: ErrorCode) -> Self {
        Self {
            code,
            params: BTreeMap::new(),
        }
    }

    pub fn with(mut self, name: &str, value: impl Into<ParamValue>) -> Self {
        self.params.insert(name.to_string(), value.into());
        self
    }

    /// ADR-0177 (c): `board.full` with the limit that was hit (`limit`: one of [`board_limit`]), how many there were (`count`) and the
    /// most there may be (`max`), so a window or an agent says which limit and what makes room.
    pub fn board_full(project: &str, limit: &str, count: usize, max: usize) -> Self {
        Self::board_full_cause(project, limit)
            .with("count", i64::try_from(count).unwrap_or(i64::MAX))
            .with("max", i64::try_from(max).unwrap_or(i64::MAX))
    }

    /// `board.full` with its cause only, for a limit that has no count (an id that cannot be allocated, a store that is out of space).
    pub fn board_full_cause(project: &str, limit: &str) -> Self {
        Self::new(ErrorCode::BoardFull)
            .with("project_id", project)
            .with("limit", limit)
    }
}

/// ADR-0177 (c): the values of `board.full`'s `limit` parameter. An older sender names no limit, and a client says the general sentence.
pub mod board_limit {
    /// A shared board's 1,000 active cards (finished cards that are not archived count; a new card archives them first).
    pub const SHARED_ACTIVE: &str = "shared_active";
    /// A shared board's archive is full of cards that other cards still name.
    pub const SHARED_ARCHIVE: &str = "shared_archive";
    /// Cards waiting to join a shared board from older machines would pass the join ceiling.
    pub const LEGACY_JOIN: &str = "legacy_join";
    /// A machine's own boards hold the most cards their store keeps.
    pub const STORE_CARDS: &str = "store_cards";
    /// A machine's own boards use the most bytes their store keeps.
    pub const STORE_BYTES: &str = "store_bytes";
    /// A machine's store of teams or flows has no room for another project's.
    pub const TEAM_STORAGE: &str = "team_storage";
    /// The board has no card number left to hand out.
    pub const ID: &str = "id";
}

impl Error {
    /// The wire form of this error.
    pub fn to_info(&self) -> crate::v1::ErrorInfo {
        use crate::v1::param_value::Value;
        crate::v1::ErrorInfo {
            code: self.code.as_str().to_string(),
            params: self
                .params
                .iter()
                .map(|(k, v)| {
                    let value = match v {
                        ParamValue::Str(s) => Value::Str(s.clone()),
                        ParamValue::Int(i) => Value::Int(*i),
                    };
                    (k.clone(), crate::v1::ParamValue { value: Some(value) })
                })
                .collect(),
        }
    }
}

impl std::fmt::Display for Error {
    /// Debug-oriented only (logs); user-facing text comes from Fluent.
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}", self.code.as_str())
    }
}

impl std::error::Error for Error {}

#[cfg(test)]
mod tests {
    use super::*;

    const SPEC: &str = include_str!("../../../docs/specs/error-codes.md");
    const CATALOGS: [(&str, &str); 2] = [
        ("en", include_str!("../../../locales/en/errors.ftl")),
        ("tr", include_str!("../../../locales/tr/errors.ftl")),
    ];

    /// The whole message of `key`: its first line and the indented lines that continue it (a Fluent select spans several, and may
    /// start on the line below the key).
    fn message(catalog: &str, key: &str) -> Option<String> {
        let mut lines = catalog.lines();
        let first = lines.find_map(|l| l.strip_prefix(&format!("{key} =")))?;
        let mut msg = first.to_string();
        for l in lines.take_while(|l| l.starts_with(' ')) {
            msg.push('\n');
            msg.push_str(l);
        }
        Some(msg)
    }

    #[test]
    fn code_list_matches_the_spec_table() {
        let spec: Vec<String> = SPEC
            .lines()
            .filter_map(|l| l.strip_prefix("| `"))
            .filter_map(|l| l.split('`').next())
            .map(str::to_string)
            .collect();
        let ours: Vec<String> = ErrorCode::ALL
            .iter()
            .map(|c| c.as_str().to_string())
            .collect();
        assert_eq!(ours, spec);
    }

    #[test]
    fn every_code_has_a_message_using_its_params_in_each_language() {
        for (lang, catalog) in CATALOGS {
            for code in ErrorCode::ALL {
                let key = code.fluent_key();
                let msg = message(catalog, &key)
                    .unwrap_or_else(|| panic!("{lang}: missing Fluent key {key}"));
                assert!(!msg.trim().is_empty(), "{lang}: empty message for {key}");
                for p in code.params() {
                    let variable = format!("${p}");
                    assert!(
                        msg.split(
                            |c: char| !c.is_ascii_alphanumeric() && !matches!(c, '$' | '_' | '-')
                        )
                        .any(|token| token == variable),
                        "{lang}: {key} does not use ${p}"
                    );
                }
            }
        }
    }

    #[test]
    fn errors_ftl_has_no_key_without_a_code() {
        let known: Vec<String> = ErrorCode::ALL.iter().map(ErrorCode::fluent_key).collect();
        for (lang, catalog) in CATALOGS {
            for line in catalog
                .lines()
                .filter(|l| !l.starts_with('#') && l.contains(" = "))
            {
                let id = line.split(" = ").next().unwrap_or("");
                assert!(
                    known.iter().any(|k| k == id),
                    "{lang}: key without a code: {id}"
                );
            }
        }
    }

    #[test]
    fn parse_round_trips_and_keeps_unknown_codes() {
        for c in ErrorCode::ALL {
            assert_eq!(&ErrorCode::parse(c.as_str()), c);
        }
        assert_eq!(
            ErrorCode::parse("future.thing"),
            ErrorCode::Unknown("future.thing".into())
        );
        assert_eq!(ErrorCode::parse("future.thing").as_str(), "future.thing");
    }

    #[test]
    fn builds_with_params() {
        let e = Error::new(ErrorCode::NodeOffline).with("node_id", "n1");
        assert_eq!(e.params.get("node_id"), Some(&ParamValue::Str("n1".into())));
        assert_eq!(
            ErrorCode::LeaseHeld.params(),
            &["path", "holder_agent_id", "expires_at"]
        );
    }
}
