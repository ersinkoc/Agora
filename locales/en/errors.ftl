# Error messages. Key = error code with dots replaced by dashes (docs/specs/error-codes.md).
# Every code must have a message here; a test enforces it.

auth-unauthenticated = You are not signed in. Sign in and try again.
auth-forbidden = You are not allowed to do this ({ $action }). The owner of this Agora can review your access.
auth-device_revoked = This device ({ $device_id }) has been removed and can no longer connect. Use another signed-in device to review your devices.
protocol-unsupported_generation = This version is not compatible: offered { $offered }, supported { $supported }. Update Agora on both machines, then try again.
protocol-capability_missing = The other side does not support { $capability }. Update Agora on both machines, then try again.
protocol-invalid_message =
    { $field ->
        [resume_identity] This machine could not read .agent-project.json. Check the file and try resuming again.
       *[other] The request was not valid (field: { $field }).
    }
protocol-producer_mismatch = Machine { $node_id } sent events recorded under another name ({ $producer_id }). Your Agora rejected them.
node-offline = Machine { $node_id } is not connected. Check that it is on, connected to the network and running Agora, then try again.
node-unknown = Your Agora does not know the machine { $node_id }.
node-timeout = Machine { $node_id } did not answer in time. Check the connection and whether the action finished before trying again.
node-policy_denied = { $rule ->
        [registry_signed_start] { $kind } downloads its program when it starts, so only a start signed on one of your trusted devices can start it (the window's Start or a folder start in the terminal client).
        [registry_off] This machine's policy switches the agents from the public agent list off (`agents.registry` is `off`), so { $kind } is not started.
        [registry_denied] This machine's policy switches { $kind } off (`agents.registry.deny`).
        [policy_unreadable] This machine's policy file cannot be read, so { $kind } was not started: a line in it may confine it. agora doctor names the file.
        [folder_create_off] This machine's policy does not allow making a new folder from the window (`files.folder_create` is `off`).
        [git_clone_off] This machine's policy does not allow cloning a repository from the window (`git.clone` is `off`).
        [release_check_off] Your Agora's hub-policy.toml turns the release check off (`hub.releases.check` is not `on`), so it downloads no release. `agora hub releases add VERSION` keeps one by hand.
        [worktrees_not_owned] The folder this machine keeps agents' workspaces in belongs to another user, so no workspace was made there.
        [gh_read_off] This machine's policy does not let a project read GitHub with its own gh login (`github.gh_read` is `off`).
       *[other] Machine { $node_id } does not allow this (rule: { $rule }).
    }
node-resource_limit =
    { $resource ->
        [disk] This machine's disk is full. Free some space on it, then try again.
        [free_disk_gb] This machine has less than { $limit } GB of free disk space, the least it keeps. Free some space on it, then try again.
        [windows_path] Windows could not start the agent. The project path is { $length } characters long. This Windows operation needs fewer than { $limit }. Move the project to a shorter path and try again.
        [open_files] This machine's local service cannot open more files (its limit is { $limit }), so it could not do this. Stop an agent you do not need, then try again.
        [terminals] This machine has no terminal left for an agent: all its programs together reached the system's limit. Close terminal windows or stop agents you do not need, then try again.
        [paused_agents] This machine keeps at most { $limit } paused agents, and these would be more. Pause one project at a time, or resume or remove agents that are paused already, then try again.
        [pauses] This machine keeps at most { $limit } pauses at a time. Resume the agents of one of them, then try again.
        [processes] This machine is short of memory or cannot start more programs, so it could not run Git. Try again in a moment.
       *[other] Machine limit reached for { $resource } (limit: { $limit }).
    }
remote-not_hub_machine = Access from outside can only be changed on the machine that runs your Agora, not on { $node_id }.
workspace-unknown = This machine did not make { $path } for an agent, so it cleans nothing there.
project-not_found = Project { $project_id } was not found.
worktree-dirty = The workspace at { $path } has changes that are not committed, hides changes from Git or contains submodules. Save the work you want to keep, in its submodules too, before you remove it.
worktree-exists = Branch { $branch } already exists. Choose another branch name for the new workspace.
worktree-unmerged = Branch { $branch } has work that is not saved anywhere else. Keep the workspace until you have saved the work elsewhere.
agent-not_found = Agent { $agent_id } was not found.
agent-kind_unknown = Agent type { $kind } is not available. On that machine run `agora agent kinds` to see the choices or `agora doctor` to check why a description was skipped.
agent-install-index_invalid = This machine's list of agents to install cannot be read or is not signed by a key it trusts, so { $name } was not installed ({ $detail }).
agent-install-not_approved = Installing { $name } was not approved by a trusted device, so nothing was installed ({ $detail }). Review the installation on a trusted device.
agent-install-approval_mismatch = What installing { $name } would do changed after you approved it. Look at it again and approve the new plan ({ $detail }).
agent-install-download_failed = { $name } could not be downloaded ({ $detail }). Check the connection and try again.
agent-install-checksum_mismatch = The download of { $name } is not the file the list names, so it was not installed ({ $detail }). Wait for a verified download from the publisher.
agent-install-signature_invalid = The publisher's signature of { $name } could not be verified ({ $detail }), so nothing was installed. Check the publisher's key and the verification tool on this machine before you try again.
agent-install-needs_admin = Installing { $name } here needs an administrator ({ $detail }).
agent-install-disk_full = There is not enough free disk space to install { $name } ({ $detail }). Free up space and try again.
agent-install-verify_failed = { $name } was downloaded but did not start as expected, so the version in use stays ({ $detail }).
agent-install-timeout = Installing { $name } took too long and was stopped ({ $detail }). Check the installed version before trying again.
agent-install-unsupported_platform = { $name } has no download for this machine's system ({ $detail }). Check the publisher’s supported systems and installation options.
agent-install-unsupported_format = The download of { $name } is in a format this machine cannot unpack ({ $detail }). Check the publisher’s supported systems and installation options.
agent-install-not_offered = { $name } is not on this machine's list of agents to install ({ $detail }).
agent-install-in_progress = { $name } is already being installed on this machine ({ $detail }).
agent-install-revoked = This version of { $name } was withdrawn by its publisher, so it was not installed ({ $detail }). Choose a newer available version.
agent-install-downgrade = Going back to this version of { $name } is not allowed here ({ $detail }). Choose a newer available version.
agent-update-no_updater = { $kind } has no updater Agora can run on this machine. Check the publisher’s update instructions.
agent-update-policy_off = This machine's settings do not allow updating { $kind } from the window.
agent-update-not_approved = The OK to update { $kind } is not valid ({ $detail }). Review the current update on a trusted device.
agent-update-approval_mismatch = The update of { $kind } changed since you approved it, so nothing ran ({ $detail }). Review the current update on a trusted device.
agent-update-running = { $kind } is running ({ $agents }), so the update did not start. Wait until those agents finish.
agent-update-in_progress = Another install or update is running on this machine; try { $kind } again when it ends.
agent-update-failed = Updating { $kind } failed (exit code { $exit_code }). Check the installed version before trying again.
agent-update-timeout = Updating { $kind } took too long and was stopped. Check the installed version before trying again.
agent-update-probe_failed = The updater of { $kind } finished, but Agora could not read which version is installed now ({ $detail }). Check that it starts.
agent-publisher_revoked = The adapter for { $kind } comes from { $publisher }, which the list of adapters no longer trusts. Remove it or install it from another publisher.
agent-sandbox_unavailable = This machine is set to confine agents ({ $level }), but { $kind } cannot be confined here, so it was not started.{ $reason ->
        [broad_write_grant] {" "}A folder it would use lets every user write to it.{ $where ->
            [folder] {" "}It is the folder it works in.
            [inside] {" "}It is { $path }, inside the folder it works in.
            [elsewhere] {" "}It is a folder it is given besides the one it works in (for example its account, or a folder this machine's rules add).
           *[other] {""}
        }
        [control_token_reachable] {" "}A folder it would be given contains the key this machine's Agora uses to tell you apart from agents, so it could act as you. Keep this machine's Agora folder outside the folders agents may use; agora doctor names it.
        [label_failed] {" "}A folder it would use cannot be marked for confined agents: you may not change its label there (a data drive's default permissions, as on D:, leave that out).{ $where ->
            [folder] {" "}It is the folder it works in.
            [inside] {" "}It is { $path }, inside the folder it works in.
            [elsewhere] {" "}It is a folder it is given besides the one it works in (for example its account, or a folder this machine's rules add).
           *[other] {""}
        } Run `agora doctor` in that folder to check. If needed, run `agora confinement prepare-folder` followed by the folder’s full path.
        [protected_path_unresolved] {" "}This machine's own Agora folder cannot be found, so it could not be kept closed to the agent.
        [protected_path_reachable] {" "}A folder it would be given contains or leads to this machine's own Agora files (its data or agent types), and this system cannot keep them closed inside a folder the agent may use. Move them out of it (not under /tmp, /var or /opt); agora doctor names it when a setting is the cause. If it names nothing, a folder the agent is given was a link to them when it started: check that link and remove it.
        [secrets_reachable] {" "}A folder it would be given contains the secrets this machine stores. Remove that folder from this machine's rules for agents.
        [writable_is_link] {" "}A file or folder it may use is reached through a link in a place it may write, so it could have made that link itself. Check that link: if you did not make it, remove it. Agora does not follow such links, also ones you made yourself (a dotfiles link).
        [writable_has_links] {" "}A file it may write also has another name in a different place (a hard link), so writing it would change that place too. Remove that link (or replace it with a copy) and start it again. Links inside node_modules, target and .git are not checked.
        [worktree_not_folder] {" "}Its folder is no longer a plain folder (something, such as a link, was put in its place).
        [window_station_refused] {" "}This machine's desktop session could not be opened to it, which its programs need to start.
        [program_folder_overlap] {" "}A folder it would write lies in a program folder that is kept open to every confined agent, or holds one, or the list of those folders cannot be read. Run `agora confinement forget-programs` to close them (if it says the list cannot be read, remove the file it names), then start it again.
       *[other] {""}
    }
agent-not_authenticated = { $kind } is not signed in on machine { $node_id }.
agent-sign_in_required = This agent needs signing in on this machine before it can start ({ $methods }). { $how ->
        [terminal] Run { $command } in a terminal on this machine to sign it in, then start it again.
       *[other] Sign in with the agent's own login on this machine, as its documentation says, then start it again.
    }
agent-sign_in_confined = This agent needs signing in on this machine before it can start ({ $methods }). It signs in through a browser, which it cannot open on this machine while it is confined to its folder. Sign it in with the agent's own login in a terminal on this machine, as its documentation says, then start it again.
agent-session_not_found = That earlier conversation of { $kind } could not be opened here. Nothing was started. It goes on only in the folder and with the account it was held in, not in a separate workspace.
agent-session_in_use = An agent on this machine ({ $agent_id }) already has that conversation. Nothing was started; go to that agent instead.
agent-sign_in-not_pending = Nothing waits to be signed in as { $agent_id } on this machine any more: start the agent again.
agent-sign_in-method_unknown = Agent { $agent_id } offers no sign-in method { $method_id }. Choose one of the methods shown for the agent.
agent-sign_in-approval_mismatch = Sign-in method { $method_id } for { $agent_id } is not the one this machine offered, so nothing was run. Choose it again.
agent-sign_in-busy = A sign-in for { $agent_id } is already running on this machine.
agent-account_unavailable = { $kind } was not started with the account chosen for it on this machine{ $reason ->
        [no_isolation] : this kind cannot keep an account's settings apart, so accounts cannot be chosen for it.
        [missing] : that account is not on this machine, or its folder is gone. Choose another account or return to the default with `agora node account use KIND default`.
        [confined] : agents are confined here, and this machine cannot give a confined agent that account's folder yet (a run still uses it at its old place, or the system or this machine’s setup does not allow it).
        [confinement] : a confined agent used that account before, so an agent confined less strictly may not use it until the owner checks the account folder and explicitly trusts it with `agora node account trust ID`.
        [unreadable] : the list of accounts on this machine cannot be read.
        [invalid] : that is not an account of this machine.
        [removed] : the account this agent was started with has been removed from this machine, so it was not resumed under another one. Start it again and choose its account.
       *[other] .
    } Nothing else was used instead.
agent-blocked = { $reason ->
        [not_ready] Agent { $agent_id } is still starting or cannot accept input right now. Your message was not sent. Try again in a moment.
        [typed] We could not confirm whether your message reached agent { $agent_id }. Check the input box and recent messages in the agent’s terminal before sending it again.
        [first_run] Agent { $agent_id } waits for you on its first-run screen, so the message was not sent. Answer that screen in the agent's terminal, then send it again.
        [update] Agent { $agent_id } waits for you on its update screen, so the message was not sent. Choose there whether to update, then send it again.
        [box_not_empty] Agent { $agent_id }'s input box already holds text, so the message was not sent. Finish or clear what is there in the agent's terminal, then send it again.
       *[other] Agent { $agent_id } is waiting for input, so the message was not sent.
    }
agent-mode_unsupported = { $kind } does not support { $mode } mode.
agent-option_forbidden = { $kind } was not started with option { $option }: { $policy ->
        [confined_only] this machine lets an agent act without asking only while it is confined to its folder, and it would not be confined here.
        [signature] starting it that way needs your device's signature on the start.
       *[other] this machine does not let agents act without asking.
    }
agent-option_invalid = { $kind } was not started: the launch option "{ $option }" is not one it offers (or there are too many). Check the available options and remove any extras.
agent-setting_unknown = { $kind } was not started: it has no setting "{ $setting }" on this machine.
agent-setting_invalid = { $kind } was not started: the value chosen for "{ $setting }" is not one it takes.
agent-option_unconfirmed = Option { $option } of { $kind } lets the agent act without asking, and this request did not carry your confirmation for that. Start without this option to keep being asked.
agent-start_not_granted = Nothing was started: this machine's permission for agents to start agents does not cover it{ $reason ->
        [who] {" "}(this agent is not one it lets start agents).
        [kind] {" "}(that kind of agent is not in it).
        [folder] {" "}(that folder is not in it).
        [option] {" "}(it does not let agents start agents that act without asking).
       *[ended] {" "}(it has ended).
    }
agent-start_policy = Nothing was started: this machine is set to { $policy } for agents that act without asking, and a start by an agent cannot change that. Choose an agent that asks before acting.
agent-start_quota = Nothing was started yet: { $limit ->
        [plan] that kind's plan has reached the share of use that the permission allows for the current plan period.
        [plan_unknown] how much of that kind's plan is left has not been known for 10 minutes.
        [machine] this machine already runs as many agents as the permission allows.
        [project_hour] agents already started as many agents for this project in the last hour as the permission allows.
       *[rate] this agent started an agent less than 10 seconds ago.
    }{ $retry_in_s ->
        [unknown] {""}
       *[other] {" "}It frees in { $retry_in_s } s.
    }
agent-running = { $agent_id } is still running. Stop it first.
node-online = { $node_id } is connected. Only a machine that is offline can be forgotten.
agent-not_interrupted = { $agent_id } was not stopped or interrupted, or it is no longer offered to restart. Check the agent list before starting a new one.
agent-session_missing = { $agent_id } cannot continue its own session. Start it again instead.
agent-folder_changed = The folder for { $agent_id } is gone or belongs to another project. Check the folder before starting again ({ $path }).
agent-still_running = { $reason ->
        [renamed] { $agent_id } is still running from before Agora restarted on its machine, as process { $pid }, under another program name than Agora wrote down. Agora does not end it for that reason. End process { $pid } on that machine yourself, then resume the agent.
       *[other] { $agent_id } is still running from before Agora restarted on its machine. Stop it first, then resume it.
    }
agent-parent_not_running = { $agent_id } was started by { $parent_agent_id }. Resume that agent first.
agent-pausing = The agents here are being paused, so nothing new starts now. Until they begin to stop you can cancel the pause. After that, wait until it is done, then resume them.
agent-pause_open = These agents are being paused already.
agent-pause_gone = This pause is over or its agents are already being stopped.
approval-expired = Request { $approval_id } has expired. If you still need the action, request it again.
approval-signature_invalid = Could not verify the answer (request: { $approval_id }).
approval-grant_required = This machine needs your permission first: { $command }.
approval-scope_forbidden = This machine does not let agents act without asking, so only this one request can be allowed.
approval-scope_unavailable = The agent does not offer that answer for this request. Nothing was sent; answer it again.
approval-always_only_forbidden = The agent asked for “{ $action }” and offered only an answer it would remember. This machine allows single answers only, so it was refused.
approval-adapter_outdated = This agent was started by an older Agora, which could make it remember a single Allow. This machine allows single answers only: start the agent again, then answer.
approval-signature_required = This machine requires the signature to cover the action and the details you were shown, and this device signed the older way. Update this app or the terminal client, then answer again ({ $domain }).
agent-no_reply = { $agent_id } has no reply to copy yet, or this machine cannot find its conversation. Check the conversation on the agent’s screen.
agent-reply_unsupported = This machine cannot read the replies of { $kind } agents, so it cannot copy one. Check the conversation on the agent’s screen.
agent-transcript_unavailable = { $reason ->
    [gone] This agent's conversation file is gone, so its chat cannot be shown from here on. The terminal still shows everything.
    [too_long] A line in this agent's conversation file is too long to read, so its chat stops here. The terminal still shows everything.
    [link] This agent's conversation file is a link, or is not in its tool's own folder, so its chat is not shown. The terminal still shows everything.
   *[other] This machine cannot read this agent's conversation file, so its chat cannot be shown. The terminal still shows everything.
}
device-unknown = Your Agora has no device of yours named { $device_id }. Check the device list in Settings.
device-key_mismatch = The device { $device_id } is known with another key. Compare the device fingerprint in Settings with the one on the machine.
device-untrusted = The device { $device_id } is not trusted on the machine { $node_id }. Compare the device fingerprint in Settings with the one on the machine.
device-signature_invalid = The signature for the device { $device_id } does not verify. Compare the device fingerprint in Settings with the one on the machine.
device-endorsement_expired = Permission to trust device { $device_id } has expired or lasts too long.
device-not_in_scope = Permission to trust device { $device_id } does not cover machine { $node_id }.
device-revoked = The device { $device_id } was removed after it was approved.
device-trust_file_unreadable = The machine { $node_id } cannot read its { $file } file. Until it is fixed, that machine refuses what your devices sign there and cannot approve or remove a device, so a device you removed may still be trusted there. On that machine, fix or remove the damaged line in the file (keep the others), or restore the file from a backup. Do not delete the whole file: its other lines decide which devices that machine trusts or keeps out.
lease-held = { $path } overlaps a path that { $holder_agent_id } has locked until { $expires_at }, or longer if it is still working. Ask that agent to release it, then check again before editing.
board-unavailable = The board of { $project_id } cannot be used right now. Try again in a moment. If it stays that way, check the connection and run agora doctor on the machine that keeps the board.
board-not_saved = The board for { $project_id } could not be saved on this machine, so nothing was changed. Check its free disk space.
board-full = { $limit ->
        [shared_active] The board for { $project_id } holds { $count } of the { $max } cards it can hold, and too few are finished to archive. Finish or archive some first.
        [shared_archive] The archive of the board for { $project_id } holds { $count } of { $max } cards that other cards still refer to, so nothing can be archived. Remove those links first.
        [legacy_join] The board for { $project_id } has { $count } cards, counting those older machines are still handing over; the most it takes is { $max }. Update those machines to the current version, or finish some cards.
        [store_cards] This machine's own boards hold { $count } of the { $max } cards it can keep. Finish some cards on its boards to make room.
        [store_bytes] This machine's own boards use { $count } of the { $max } bytes they can keep. Shorten or finish large cards on its boards.
        [team_storage] This machine cannot keep another team or flow for { $project_id }: its store is full.
        [id] The board for { $project_id } has no card number left to give.
       *[other] The board for { $project_id } is full.
    }
board-not_allowed = This Agora is shared with other people, so agents can see only some machines and agents. The owner can change this setting.
board-recover_not_needed = The board for { $project_id } can be read, so there is nothing to recover.
board-recover_mismatch = The saved copy of the board for { $project_id } is not the one you downloaded. Nothing was changed. Download it again first.
mesh-recipient_unknown = No agent or channel named { $to }.
mesh-recipient_remote = { $to } is not an agent on this machine; questions reach only agents here. To reach another machine, send a message.
mesh-rate_limited = Too many requests. Wait a moment, then try again.
mesh-body_too_large = The message is too large (limit: { $limit }). Send a reference instead.
mesh-bad_argument = The argument { $name } is missing or has the wrong type.
mesh-too_many_refs = Too many references (limit: { $limit }).
mesh-too_many_asks = Too many questions are waiting for answers (limit: { $limit }). Wait for a question to close.
mesh-remote_helpers_off = Starting agents on other machines is turned off. The owner of your Agora can turn it on.
share-refused = This machine does not give that shared item to its agents ({ $reason }).
share-secret_missing = This machine does not hold the secret { $secret } that the shared MCP server needs.
share-unknown = Your Agora has no shared item named { $name }. Check the name in the list of shared items.
mesh-timeout = No answer arrived in time. Check for a later reply before asking again.
mesh-folder_not_allowed = A helper can only work in the asking agent's own folder: { $folder } is outside it.
mesh-helper_limit = The agent cannot start another helper now (limit: { $limit }). { $rule ->
        [depth] A helper cannot start helpers of its own.
        [pending] Another start is still waiting for your answer.
        [prompt] Its first prompt is too long.
       *[other] It already runs as many helpers as allowed.
    }
mesh-unavailable = The agents' connection to each other is not available for this right now. Try again in a moment. If it stays that way, check the machine's connection and run agora doctor there.
mesh-inbox_full = The inbox of { $to } is full of unread messages. Nothing was sent. Try again after that agent has read some.
mesh-start_denied = The start was refused ({ $approval_id }).
task-not_found = Task { $task_id } was not found.
task-not_open = This cannot be done with task { $task_id } now. Refresh the board and check its status.
board-subtasks_unavailable = Subtasks are unavailable on the board for { $project_id }. Create a separate task instead.
task-subtask_limit = The subtask limit is { $limit }. Create a separate task instead.
task-review_stale = This review of task { $task_id } has changed. Open the current report and try again.
task-review_pending = Task { $task_id } is still waiting in Review. Accept or return the tasks waiting there before you turn Review off.
task-finish_stale = Task { $task_id } changed while you moved it. Look at it again and try again.
task-finish_has_open_subtasks = Task { $task_id } has subtasks that are not done. Finish or archive them first.
task-reviewer_is_author = That agent worked on task { $reviews }, so it cannot review it. Give task { $task_id } to another agent.
task-blocked = Task { $task_id } waits for { $depends_on }.
task-not_owner = The agent does not hold task { $task_id } now. Check on the board who does.
task-checkpoint_missing = Task { $task_id } has no checkpoint from the agent working on it, so it was not handed on. Ask the agent to save a checkpoint first.
task-checkpoint_ref_locked = Task { $task_id } was not handed on: a Git lock on the other machine, { $path }, kept it from fetching the work. Wait until Git has finished there, then try again. Remove the lock file only if you are sure that no Git is using it.
task-checkpoint_unchecked = { $reason ->
    [timeout] Task { $task_id } was not handed on: the other machine could not check its copy of the project in time. Nothing was changed. Try again.
   *[other] Task { $task_id } was not handed on: the other machine could not check its copy of the project. Nothing was changed. Try again.
}
task-checkpoint_unreachable = Task { $task_id } was not handed on: the other agent's copy of the project does not have { $missing } yet. Wait for the other copy to catch up and try again.
task-leases_held = Task { $task_id } was not handed on. The agent working on it still has files locked ({ $paths }). Wait for the agent to release them.
task-transfer_reused = Task { $task_id } was not handed on: that request was already used for a different hand-on. Check the current owner before starting a new handoff.
team-joining = The team of { $project_id } is moving to the shared board. Try again in a moment.
team-not_leader = Only the leader of { $project_id }, with the owner's permission, can do this.
team-grant_expired = The leader's permission in { $project_id } has expired. The owner can renew it.
team-grant_refused = { $reason ->
    [policy] This machine does not take tasks given by the leader of { $project_id }.
    [skip_permissions] The leader of { $project_id } cannot give tasks to an agent that acts without asking.
    [version] The leader's permission in { $project_id } is older than what this machine knows, so it was not used.
   *[other] This machine could not check the leader's permission in { $project_id }, so it was not used.
}
lease-not_found = File lock { $lease_id } was not found. Check which files are still locked.
lease-invalid_path = { $path } cannot be locked.
files-not_found = { $path } was not found.
files-too_large = { $path } is too large (limit: { $limit }).
files-outside_root = { $path } is outside the project folder.
files-secret = { $path } is a secret file and is not shown.
files-folder_exists = There is already something called { $path }, so no new folder was made. Choose a different name.
files-folder_name = { $reason ->
    [empty] Give the new folder a name.
    [too_long] { $name } is too long for a folder name.
    [separator] A folder name cannot contain / or \.
    [dot] { $name } cannot be used as a folder name.
   *[other] This machine does not allow { $name } as a folder name.
}
git-clone_address = { $reason ->
    [empty] Enter the address of the repository.
    [option] A repository address cannot start with -.
    [userinfo] Remove the user name and password from the address. The machine signs in to the host with its own credentials.
   *[other] Use an https:// or ssh:// address, git@host:owner/repo, or owner/repo for GitHub.
}
git-clone_auth = This machine could not sign in to { $host }. Sign this machine in to { $host }, then clone again.
git-clone_failed = { $detail ->
    [timeout] The clone took longer than 30 minutes and was stopped.
    [cancelled] The clone was cancelled.
    [start] git could not be started on this machine.
    [interrupted] The clone was cut off when Agora stopped on this machine. Nothing was put in the folder; clone again.
    [place] The clone finished, but it could not be put into its folder, so nothing was left there. Check the folder, then clone again.
   *[other] The clone failed (exit code { $exit_code }).
}
git-clone_target = { $reason ->
    [not_folder] { $path } is a file, so nothing was cloned there.
   *[other] { $path } is not empty, so nothing was cloned there.
}
github-binding_read_only = This project reads GitHub through a machine's own GitHub login, which only reads. Connect a GitHub App to act on GitHub.
github-gh_missing = The GitHub CLI (gh) was not found on this machine. Install it, run gh auth login, then try again.
github-gh_logged_out = The GitHub CLI on this machine is not logged in to github.com. Run gh auth login there, then try again.
github-remote_not_github = { $reason ->
    [none] The project's folder on this machine has no origin remote, so there is no GitHub repository to read.
   *[other] The project's folder on this machine points at { $host }, not GitHub.
}
github-repository_mismatch = The project's folder on this machine points at { $repository }, not the repository you chose. Nothing was connected. Check the repository selected for this folder.
adapter-signature_invalid = Package { $package } could not be verified.
adapter-crashed = { $kind } stopped unexpectedly (exit code { $exit_code }).
adapter-agent_exited = { $stage ->
        [turn] The agent exited while it worked (exit code { $exit_code }). Start it again. Its last output: { $stderr_tail }
       *[other] The agent exited before it was ready (step { $stage }, exit code { $exit_code }). Start it again. Its last output: { $stderr_tail }
    }
adapter-agent_refused = The agent refused to start (step { $stage }).
adapter-option_refused = The agent did not switch to { $id }. Check the choices the agent offers now.
adapter-permission_unanswerable = The agent asked for “{ $action }” without offering a way to allow it, so it was refused. Ask the agent for another way to complete the task.
adapter-no_answer = { $call ->
        [approval] { $kind } did not take your answer within { $waited_ms } ms. The request is still open: wait a moment and answer again.
        [session] { $kind } did not say within { $waited_ms } ms whether it asks before it acts, and this machine allows only agents that ask, so nothing was sent to it.
       *[prompt] { $kind } did not confirm your request within { $waited_ms } ms. Wait a moment, and send it again only if nothing happens.
    }
pair-closed = This Agora is not open for new machines right now. On the machine that runs it, run `agora pair open`, then try again.
pair-limit = Too many pairing attempts. Try again in { $seconds } seconds.
pair-expired = The pairing took too long and was cancelled. Start a new pairing request.
pair-mismatch = The pairing did not check out and was cancelled.
pair-denied = The owner denied the request.
pair-unknown = This pairing does not exist or has ended. Start a new pairing request.
pair-state = The pairing was cancelled because it was not at that step ({ $state }). Start a new pairing request.
pair-insecure_transport = Signing in this way needs a secure connection (HTTPS) to your Agora.
pair-name_unverified = The address { $name } could not be verified. Nothing was saved.
pair-names_missing = The certificate for your Agora could not be checked against the addresses a new machine will use ({ $reason }: { $names }). Pairing stayed closed. For a service started with `agora hub run`, add `--name ADDRESS` for each of those addresses at the next start. For a normal setup, check the network address set with `agora --listen ADDRESS:PORT`.
pair-discovery_unconfirmed = Confirm a discovered Agora at a terminal before joining. Nothing was saved. Run `agora join` in a terminal, or give the address: `agora join 192.168.1.20:7443`.
pair-ca_mismatch = The certificate authority did not match the fingerprint you confirmed, so this machine did not join. Stop and compare the address and fingerprint with those on the machine running your Agora.
preview-port_refused = Port { $port } cannot be previewed ({ $reason }). Only a program on this machine's own address, on a port that is not Agora's own, of 1024 or above unless the machine's owner allows it, and not one the owner denies, can be shown.
preview-limit = This machine already has the most previews it allows ({ $limit }). Close one first.
preview-expired = The preview { $forward_id } has ended. Open it again to keep going.
preview-unknown = There is no preview { $forward_id } on this machine. If the server is still running, open a new preview for its port.
preview-unavailable = Previews need their own address on your Agora. They are unavailable in this setup ({ $reason }). Ask the owner to check the preview address and ports.
open_url-refused = { $reason ->
        [address] That address cannot be offered: only http and https addresses with no user name or password, at most 2 KiB long, can be opened.
        [rate] This agent asked to open 3 addresses in the last minute. Wait a minute and try again.
        [token] This open did not come with the agent run's own token, so it was not offered.
        [process] This open did not come from the agent or a program it started, so it was not offered.
        [disabled] This machine opens links itself, so the address was not offered in the window.
        [expired] That address is no longer offered: an agent's offer ends after 10 minutes. Ask the agent to open it again.
       *[other] The address was not offered.
    }
browser-gone = That browser has already closed. Open a new browser session.
agent-option_unknown = The agent has no setting { $id } with that value. Check the choices the agent offers now.
agent-queue_full = The queue for this agent or its machine is full (the limit is { $limit }). Wait a moment, then try again.
agent-run_changed = The agent’s run changed. Choose the destination again.
agent-prompt_unsupported = This agent cannot receive reviewed Preview feedback. Choose another agent that accepts feedback.
agent-input_conflict = That feedback ID already belongs to a different submission. Check the conversation before sending again.
agent-input_unknown = No receipt confirms the outcome of that feedback. Check the conversation before sending again.
agent-approval_needed = This choice lets the agent act without asking. It needs your OK first ({ $approval_id }). Nothing has changed yet.
enroll-renew_refused = This machine could not renew its certificate ({ $reason }). It keeps the current one. If it is revoked or expires, join your Agora again.
task-dispatch_limited = You tried to give { $limit } tasks to agents in the last minute. Wait a moment, then try again.
agent-program_missing = { $kind } did not start: this machine cannot find { $program } in its PATH. Install it there, or start Agora on that machine from a terminal where { $program } runs.
agent-node_restart_needed = { $kind } did not start: Agora on this machine was updated while it was running, so its confined agents cannot get their namespaces. Restart Agora (agora down, then agora, or its login service), then start the agent again.
agent-keeper_late = { $since ->
    [long] This was not done: for more than two minutes this machine has not been able to start or stop agents. Its agents go on. If it stays that way, run agora down --agents there: that ends all its agents. Then run agora.
   *[other] This was not done: this machine is slow just now and cannot start or stop agents. Its agents go on. Try again in a moment.
  }
theme-catalog_off = The community theme catalog is off in your Agora. Its owner can turn it on with agora hub themes on.
theme-not_found = The theme catalog has no theme { $id }. It may have been removed at the last update. Choose a theme from the current list.
plugin-not_found = Your Agora reports that plugin { $plugin_id } is not installed in this version.
plugin-catalog_off = The community plugin catalog is off in your Agora. Its owner can turn it on with agora hub plugins on.
settings-too_large = These settings are too large to keep in your Agora (at most { $max } bytes). Keep less in them, then try again.
rate-limited = Too many requests (the limit is { $limit }). Wait a little, then try again.
settings-stale = These settings were changed somewhere else in the meantime (version { $version }). Check the latest ones before you try again.
task-pickup_off = Automatic pickup does not apply to this agent now ({ $reason }). Nothing was claimed.
task-pickup_stale = This request is older than the last one saved for this agent (number { $committed_seq }). Nothing was tried.
agent-report_refused = The agent's own state report was not taken ({ $reason }). Its state is read from its screen as before.
agent-ask_refused = { $reason ->
        [host_unconfirmed] The agent did not confirm your answer. Check in its terminal what came of it before you answer again.
        [host] The agent refused your answer. Check the request in its terminal.
       *[other] The agent's question was not brought to this window ({ $reason }). Answer it in the agent's terminal.
    }
approval-answered_elsewhere = Request { $approval_id } can no longer be answered here. Check the agent’s terminal for the outcome.
update-needs_approval = This machine was not updated: nobody approved it with a trusted device, and its own settings do not update it by themselves.
update-not_newer = This machine runs { $current } already, so { $version } is not newer and was not installed.
update-signature = This update was not installed: a signature did not check out ({ $what }). Wait for a verified release before trying again.
update-manifest = This update was not installed: the signed release list does not match it ({ $field }). Wait for a verified release before trying again.
update-busy = An update of this machine is already running.
update-too_large = This update was not installed: the program is larger than an update may be.
update-supervisor_too_old = This machine cannot restart into a new program yet. Restart its Agora service once by hand, then update it.
update-holder_incompatible = This update was not installed: it could not take over the agents that keep running on this machine.
update-failed_before = Version { $version } failed on this machine before and was put back, so it is not installed again. Check which newer releases are available.
update-not_available = Your Agora does not have version { $version }. Check which newer releases are available.
update-channel = This update is not from the { $channel } channel this machine follows. Choose a release from that channel.
update-feed_unreachable = Your Agora could not check for a new release { $status ->
        [signature] (the release list's signature did not check out).
        [manifest] (the release list could not be read).
        [http] (the release site answered with an error).
       *[unreachable] (the release site could not be reached).
    }
update-hub_not_newer = Your Agora was not restarted: it runs { $version }, and the program on its machine is not a newer release it keeps.
update-hub_put_back = Your Agora { $version } did not start in time, so the previous version was put back.
node-restart_too_soon = This was not restarted: it started less than 2 minutes ago. Try again in { $retry_after_s } seconds.
flow-not_enabled = { $reason ->
        [giving] A flow is assigning this card. Stop the flow for this task first.
       *[other] No flow is turned on for this project.
    }
flow-budget_spent = The flow is paused: { $limit ->
        [tasks] it has taken as many tasks as it may.
        [steps] a task has gone through as many steps as it may.
        [checks] the project has run as many checks this hour as it may.
       *[time] its time is up.
    } Turn it on again to go on.
flow-policy_off = { $policy ->
        [give] This machine lets a flow give work to its agents, but does not run a flow's checks.
        [skip_permissions] The flow cannot give work to an agent that acts without asking.
       *[off] This machine does not take part in flows.
    } Choose an agent and a machine that accept this step.
flow-check_refused = This machine did not run the flow's check{ $reason ->
        [signature] : the flow's signature could not be checked against your trusted devices.
        [expired] : the flow has ended.
        [step] : the flow has no such check.
        [checkout] : the agent does not work in the task's folder.
        [busy] : a check of this agent is already running.
       *[other] .
    }
flow-check_timeout = The flow's check ran longer than { $limit_s } seconds and was stopped. Review the check’s output before running it again.
job-limit = { $limit } jobs are already waiting for this agent or on this machine, and no more can. Wait until one starts or leaves the queue.
job-unknown = This job cannot be reached from here: it has ended, there is none with this ID, or it belongs to another agent. Check the list of jobs.
job-not_yours = This job belongs to another agent.
job-refused = { $reason ->
        [agent_restart_needed] This machine did not keep how this agent was started, so it cannot run jobs for it. Restart the agent, then submit the job again.
       *[other] This job cannot run here as asked ({ $reason }).
    }
attach-too_large = This image is too large: the most is { $limit } MB for one image, or for all the images an agent holds. Try fewer or smaller images.
attach-too_many = { $limit ->
        [16] This agent has { $limit } image uploads in progress. Wait for one to finish and try again.
        [64] This agent already has { $limit } images. Start another agent to send more.
       *[other] A message can carry at most { $limit } images.
    }
attach-type_unsupported = Only PNG, JPEG, GIF and WebP images can be attached.
attach-unknown = An image of this message was not received whole or is no longer kept. Attach it again.
flow-stale_version = The flow has changed since this was sent. Look at it again.
flow-overlap = This flow could take the same tasks as { $flow }, which already runs (step: { $step }). Give the two flows different labels.
flow-too_many = This project already runs { $limit } flows. Stop one, or replace one with this flow.
flow-needs_review = The flow { $flow } asks for a review (step { $step }). Stop it, or set it up without that step, before you turn Review off.
hub-record_invalid = The saved address for your Agora has an invalid field ({ $field }). Nothing was changed.
hub-record_untrusted = The saved address for your Agora lacks a signature from an owner's device this machine trusts ({ $device_id }). Nothing was changed.
hub-record_stale = This machine has a newer saved address for your Agora (the offered epoch is { $epoch }, record { $serial }). Nothing was changed.
hub-record_conflict = Two saved addresses for your Agora claim epoch { $epoch }, record { $serial }. This machine keeps the one it has until the owner publishes a newer one.
hub-record_other_group = The saved address belongs to a different Agora. Nothing was changed.
hub-superseded = This machine already follows a newer address for your Agora (epoch { $epoch }). The previous machine refused this connection.
hub-takeover_no_record = The export has no saved address for your Agora. To take over, sign in as the owner on the current machine and confirm its address first. Nothing was changed.
hub-takeover_not_owner = This terminal ({ $device_id }) cannot sign the takeover. Use a terminal listed as the owner’s in the export. If only local trust is missing, the owner can verify the key and use `agora node trust DEVICE_ID PUBLIC_KEY_HEX` on this machine. Nothing changed.
hub-takeover_other_group = This machine joined another Agora than the one in that export. Nothing was changed.
hub-takeover_serving = Your Agora already runs from this data folder. Nothing was changed.
hub-standby_invalid = That permission to take over is not well formed ({ $field }). Nothing was changed.
hub-standby_untrusted = That permission to take over is not signed by one of the owner's own devices that is still trusted ({ $device_id }). Nothing was changed.
hub-standby_stale = That permission to take over is out of date: another one was given or taken back since (the next is number { $serial }). Prepare it again.
hub-standby_unknown_machine = Machine { $node_id } is not a machine of this Agora (or it was removed), so it cannot be allowed to take over.
hub-standby_other_group = That permission to take over is for another Agora. Nothing was changed.
hub-standby_not_allowed = Machine { $node_id } is not allowed to keep a copy of this Agora (the owner has not let it take over, or took that back), so the copy stopped.
hub-standby_schema = This machine's copy of Agora is in another format ({ $standby_version }) than the Agora it copies ({ $hub_version }). Update Agora on this machine so the copy can keep up.
hub-standby_behind = The copy on this machine is { $behind_s } seconds behind, more than the { $max_s } seconds allowed, so it did not take over. Nothing was changed.
hub-lease_lapsed = Your Agora cannot reach most of its machines, so it is paused to make sure only one machine serves it. It serves again as soon as most of them are back. Your agents keep running.
hub-event_divergent = Your Agora could not keep an update from this machine (number { $seq }): it already holds a different one with that number. Sending it again would not help, so this machine waits before it connects again.
mesh-outside_agent = Only the agent itself, or a program it started, can use its connection to Agora. This program was started some other way, so it was not let in. Run the command in the agent’s own terminal.
internal = Something went wrong. Reference: { $incident_id }. Include this reference when reporting the problem.

chat-history_unavailable = The earlier saved conversation is unavailable.
chat-history_changed = The earlier saved conversation changed. Open it again.
