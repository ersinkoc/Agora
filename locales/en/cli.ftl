# Command-line output. Machine-readable data (ids, states, paths) is printed as-is; only sentences live here.

cli-usage =
    Usage:
      agora [--ui tui|web|desktop|none [--save]] [--resume ask|auto [--save]] [--listen ADDR]
      agora web
      agora desktop
      agora status [--data DIR]
      agora down [--agents]
      agora service install|remove|status
      agora confinement enable-namespaces [PROGRAM] | disable-namespaces | prepare-folder PATH [--undo] | forget-programs [--data DIR]
      agora wing run [--socket PATH] [--manifests DIR] [--project PATH]... [--data DIR] [--worktrees DIR] [--resume auto] [--max-agents N]
      agora wing trust-alternates PATH [--untrust] [--data DIR] [--socket PATH]
      agora agent start KIND [--cwd PATH] [--worktree] [--project NAME] [--name NAME] [--setting ID=VALUE]... [--option ID]... [--prompt TEXT] [--accept-project-id-change] [--socket PATH]
      agora project init [--cwd PATH] [--socket PATH]
      agora agent stop AGENT_ID [--socket PATH]
      agora agent prompt AGENT_ID TEXT... [--wait [--timeout SECS]] [--force] [--socket PATH]
      agora agent wait AGENT_ID [--until working|blocked|idle|done|exited[,...]] [--timeout SECS] [--socket PATH]
      agora events [--agent AGENT_ID] [--json] [--socket PATH]
      agora agent pause --all|--project ID|--cancel PAUSE_ID [--minutes N] [--after-restart go-on|wait] [--yes] [--socket PATH]
      agora agent resume AGENT_ID [--again] [--socket PATH]
      agora agent resume --paused [--socket PATH]
      agora agent list [--socket PATH] [--data DIR]
      agora agent standby AGENT_ID on|off | show [--data DIR]
      agora agent kinds [--socket PATH]
      agora agent explain KIND --file SCREEN [--size COLSxROWS] [--manifests DIR] [--data DIR]
      agora open-url ADDRESS
      agora terminal attach AGENT_ID [--socket PATH]
      agora wing stdio [--socket PATH]
      agora mesh stdio --socket PATH
      agora hub run [--listen ADDR] [--hub-dir DIR] [--name HOST]... [--web DIR] [--metrics] [--preview-ports FIRST-LAST]
      agora hub code [--hub-dir DIR]
      agora hub fingerprint [--hub-dir DIR]
      agora hub ca [path] [--hub-dir DIR]
      agora hub token list | rotate [--hub-dir DIR]
      agora hub user add NAME [--role owner|member|viewer] | list | role ID ROLE | remove ID | login ID [--hub-dir DIR]
      agora hub user projects | grant|revoke ID MACHINE/PROJECT | grant|revoke ID MACHINE FOLDER [--hub-dir DIR]
      agora hub broadcast [--project ID]… [--machine ID]… [--kind KIND]… [--wake] [--keep 1h] [--hub-dir DIR] [TEXT]
      agora hub fleet on|off|status [--hub-dir DIR]
      agora hub remote-helpers on|off|status [--hub-dir DIR]
      agora hub task-review enable PROJECT_ID [--hub-dir DIR]
      agora hub task-review notify-parent PROJECT_ID [--hub-dir DIR]
      agora hub plugin add FILE|list|remove ID [--hub-dir DIR]
      agora hub audit export [--since MS] [--who ID] [--hub-dir DIR]
      agora hub audit verify [SEQ:HEX] [--allow-unlinked] [--hub-dir DIR]
      agora hub standby allow|withdraw MACHINE | list [--hub-dir DIR] | run | enable | disable [--delete-copy [--yes]]
      agora hub metrics-token create NAME [--expires DAYS] | list | revoke NAME [--hub-dir DIR]
      agora hub ssh install NAME [--yes] [--unsigned] [--release-url URL] [--hub-dir DIR]
      agora hub login [--hub-dir DIR]
      agora password set|clear|status [--hub-dir DIR]
      agora remote tailscale [--serve] [--port N] | status | off [--hub-dir DIR]
      agora remote proxy --trust-header NAME --host NAME... [--proxy-addr IP]... [--hub-dir DIR]
      agora hub notify [--ntfy URL | --webhook URL | --test] [--hub-dir DIR]
      agora hub prices update [--url URL] | set MODEL INPUT OUTPUT [CACHE_READ [CACHE_WRITE]] | unset MODEL [--hub-dir DIR]
      agora hub prices auto on [--url URL] | auto off | show [--hub-dir DIR]
      agora hub themes on|off|status | update [--url URL] [--hub-dir DIR]
      agora hub plugins on|off|status | update [--url URL] | key set FILE | install ID [--yes] | upgrade ID [--yes] [--hub-dir DIR]
      agora hub ssh [add NAME DESTINATION [--port N]] [--hub-dir DIR]
      agora hub backup [FILE] [--keep N] [--hub-dir DIR]
      agora hub restore FILE [--hub-dir DIR]
      agora hub export FILE [--hub-dir DIR]
      agora hub record [--takeover-off | --takeover MACHINE[,…] [--voter MACHINE[,…]] --days N [--yes]] [--hub-dir DIR]
      agora hub takeover --from FILE [--listen ADDR] [--name N]... [--replace] [--yes --old-hub NAME] [--hub-dir DIR]
      agora hub takeover --from-standby [--listen ADDR] [--name N]... [--yes --old-hub NAME [--max-behind-positions N] [--accept-unknown-lag]] [--hub-dir DIR]
      agora wing follow FILE [--yes --fingerprint FP] [--data DIR]
      agora hub import FILE [--replace] [--hub-dir DIR]
      agora hub machines [forget NAME | forget --old] [--refuse-return] [--yes] [--hub-dir DIR]
      agora hub machines rename ID "Name" [--hub-dir DIR]   (an empty name shows the host name again)
      agora hub folders [--machine ID] | forget --machine ID PATH [--yes] [--hub-dir DIR]
      agora hub devices [forget DEVICE_ID] [--hub-dir DIR]
      agora hub releases add VERSION [--channel stable|preview] [--release-url URL] [--release-key FILE] | list | remove VERSION [--hub-dir DIR]
      agora pair open [--minutes N] | close | status [--hub-dir DIR]
      agora team show PROJECT_ID [--json] | lead PROJECT_ID MACHINE/AGENT_ID | role PROJECT_ID MACHINE/AGENT_ID ROLE | unbind PROJECT_ID MACHINE/AGENT_ID [--hub-dir DIR]
      agora team grant PROJECT_ID [--hours N] [--actions ACTION,...] [--include-skip-permissions] | grant PROJECT_ID end [--hub-dir DIR]   (Defaults to create,give. You can also choose take_back_stale and move_on_quota. With move_on_quota the leader can hand a task to another project agent at a checkpoint when a plan runs out.)
      agora team reset-kept PROJECT_ID [--data DIR]
      agora quota project PROJECT_ID [--share on|off [--route ROUTE]... [--no-routes]] | group set MACHINE KIND GROUP [--account ID] | group clear MACHINE KIND [--account ID] [--hub-dir DIR]
      agora quota show [--project PROJECT_ID] [--hub-dir DIR]
      agora task advice TASK_ID --project PROJECT_ID [--board MACHINE] [--kind KIND] [--role ROLE] [--hub-dir DIR]
      agora task checkpoint TASK_ID --project PROJECT_ID [--board MACHINE] [--hub-dir DIR]
      agora task transfer TASK_ID --project PROJECT_ID --to MACHINE/AGENT_ID [--board MACHINE] [--id HEX --claim N] [--hub-dir DIR]
      agora task take-back TASK_ID --project PROJECT_ID [--board MACHINE] [--claim N] [--hub-dir DIR]
      agora join [ADDRESS] [--id NAME] [--yes --fingerprint FP]... [--include-others] [--replace] [--data DIR]
      agora wing enroll --hub URL --ca FILE|- --code CODE|- --id NAME [--yes --fingerprint FP]... [--include-others] [--replace]
      agora panel
      agora wing trust DEVICE_ID PUBLIC_KEY_HEX [--data DIR]
      agora wing trust --from-hub [--yes --fingerprint FP]... [--include-others] [--replace] [--data DIR]
      agora wing untrust DEVICE_ID [--data DIR]
      agora wing typing ask | free | status [--data DIR]
      agora wing message-tools ask | allow | status [--data DIR]
      agora wing flow status | off | give | give_and_check [--data DIR]
      agora wing secret set NAME | list | remove NAME [--data DIR]
      agora wing reset-buffer [--data DIR]
      agora wing account add KIND LABEL | list | use KIND ID|default | status ID | login ID | trust ID | remove ID [--data DIR] [--manifests DIR]
      agora history purge [--data DIR]
      agora workspaces [--data DIR] [--worktrees DIR] [--socket PATH]
      agora workspaces clean [--older-than 7d] [--dry-run] [--data DIR] [--worktrees DIR] [--socket PATH]
      agora tui [--hub HOST:PORT --ca FILE --code CODE] [--hub-dir DIR]
      agora update [--check] [--version X] [--release-url URL] [--release-key FILE] [--unsigned]
      agora adapter install NAME [--registry URL] [--root-key FILE] [--yes] [--manifests DIR] | update [NAME] [--manifests DIR] | list | remove NAME [--manifests DIR]
      agora agent install NAME --list FILE [--root-key HEX|FILE] [--go-back]
      agora agent source add FILE
      agora wing github forget ACTION [--data DIR] | connect [--project NAME|PATH] | disconnect [--project NAME|PATH] | post-commit [--data DIR]
      `agora node …` is the earlier name of `agora wing …`; both always work.
      agora plugin new ID [FOLDER] | check FOLDER|FILE | pack FOLDER [--out FILE] [--write-hashes] [--watch]
      agora doctor [--data DIR] [--manifests DIR] [--socket PATH] [--hub-dir DIR] [--release-url URL]
      agora manifests older [--json] [--manifests DIR] | set-aside KIND [--manifests DIR]
      agora manual [TOPIC] [--json]
cli-node-listening = The local service is running. Control socket: { $socket }
cli-node-link-custom-data = The local service reads the connection settings for your Agora from { $dir }.
cli-node-events-set-aside = Events recorded before this machine was linked as { $node_id } (under { $old_id }) were set aside and will not be sent to your Agora: { $path }
cli-node-project-missing = The project folder { $path } is not a git checkout with a commit, or git did not answer for it, so the local service runs without it and no agent starts there. Put the folder back (or make its first commit), or stop naming it as a project: `node_projects` in this machine's machine.toml, or `--project`. `agora doctor` says the same.
cli-agent-started = Started agent { $agent_id } in { $worktree }
cli-agent-stopped = Stopped agent { $agent_id }
cli-pause-covers = { $count ->
    [one] 1 agent will be paused:
   *[other] { $count } agents will be paused:
}
cli-pause-row = { $agent_id }: goes on with its conversation later
cli-pause-row-again = { $agent_id }: has no conversation to continue, so it can only be started again
cli-pause-row-terminal = { $agent_id }: a plain terminal, which closes and does not come back
cli-pause-row-jobs = { $agent_id }: { $count ->
    [one] 1 background job ends and is not started again
   *[other] { $count } background jobs end and are not started again
}
cli-pause-row-prompts = { $agent_id }: { $count ->
    [one] 1 prompt waits in its queue
   *[other] { $count } prompts wait in its queue
}
cli-pause-row-helpers = { $agent_id }: its helpers on other machines go on: { $helpers }
cli-pause-no-start = Agora may not start by itself on this machine after a restart. Start it with "agora", then run "agora agent resume --paused".
cli-pause-none = No agent runs here, so there is nothing to pause.
cli-pause-none-project = No agent runs here in project { $project }. "agora agent list" shows the agents of this machine.
cli-pause-go-on-refused = The agents cannot go on by themselves after a restart of this machine, so nothing was paused. Use --after-restart wait.
cli-pause-ask = Pause them? [y/N]
cli-pause-not-started = Nothing was paused.
cli-pause-needs-yes = Nothing was paused: there is no terminal to ask in. Add --yes to pause without the question.
cli-pause-message = This machine will be restarted. Save your work, write down where you stand, and start nothing new.
cli-pause-off-message = The pause was cancelled. This machine is not restarted now, so go on with your work.
cli-pause-started = { $minutes ->
    [one] The agents were told and have 1 minute to finish.
   *[other] The agents were told and have { $minutes } minutes to finish.
} Ctrl+C ends only this display. To cancel the pause: agora agent pause --cancel { $pause_id }
cli-pause-wrapping-up = { $agent_id }: wrapping up
cli-pause-ready = { $agent_id }: ready
cli-pause-needs-you = { $agent_id }: needs you; answer its question
cli-pause-paused = { $agent_id }: paused
cli-pause-not-stopped = { $agent_id }: not paused. Check the agent and its helpers with agora agent list before restarting.
cli-pause-resumed = { $agent_id }: runs again
cli-pause-late = The time is over and not every agent is ready.
cli-pause-late-ask = w = wait 5 more minutes, s = stop them anyway, c = cancel:
cli-pause-late-elsewhere = There is no terminal to ask in. The pause waits for an answer and is cancelled after an hour. To cancel it now: agora agent pause --cancel { $pause_id }
cli-pause-restart-now = You can restart this machine now.
cli-pause-project-paused = The project’s agents are paused. To request resumption of all paused agents on this machine, including other projects, run agora agent resume --paused.
cli-pause-some-run = Not every agent is paused. Look at "agora agent list" before you restart this machine.
cli-pause-cancelled = The pause was cancelled. No agent was stopped.
cli-pause-unanswered = Nobody answered, so the pause was cancelled. No agent was stopped.
cli-pause-bad-minutes = `--minutes` must be a whole number from 1 to { $max }.
cli-pause-bad-after-restart = `--after-restart` must be `go-on` or `wait`.
cli-pause-coming-back = { $count ->
    [one] Resume requested for 1 paused agent. Check agora agent list to see if it restarted.
   *[other] Resume requested for { $count } paused agents. Check agora agent list to see which restarted.
}
cli-agent-standby-usage = Usage: agora agent standby AGENT_ID on|off [--data DIR], or agora agent standby show [--data DIR]
cli-agent-standby-on = { $agent_id } is in standby for messages from other agents until it stops ("agora agent standby { $agent_id } off" ends it).
cli-agent-standby-off = Standby is off for { $agent_id }. Messages won’t start a turn until you turn standby back on or the agent starts a new run.
cli-agent-standby-refused-policy = { $agent_id } was not put in standby: this machine's policy turns standby off (mesh.standby).
cli-agent-standby-refused-not_running = { $agent_id } is not running on this machine.
cli-agent-standby-refused-unsupported = { $agent_id } runs in a terminal Agora cannot type its note into, so Agora cannot start a turn for it. It stays reachable while it waits for messages itself.
cli-agent-standby-refused-stale = The request for { $agent_id } was older than the agent's current run, so it was not used. Run the command again.
cli-agent-standby-refused-unreadable = The request for { $agent_id } could not be read. Run the command again.
cli-agent-standby-no-answer = No confirmation for { $agent_id } within 5 seconds. Check agora status and agora agent standby show before trying again.
cli-agent-standby-unwritable = The request could not be written in { $dir }.
cli-agent-standby-none = No agent is in standby.
cli-agent-standby-reach-waiting = { $agent_id }: waiting for messages from other agents now.
cli-agent-standby-reach-wake = { $agent_id }: in standby. A direct message may start a turn.
cli-agent-standby-reach-unread = { $agent_id }: neither waiting nor in standby; messages sent to it wait until it reads them.
cli-agent-prompted = Sent the prompt to agent { $agent_id }
cli-agent-prompt-waiting = Agent { $agent_id } is still starting; its first prompt is sent once it is ready (at most 2 minutes).
cli-agent-prompt-not-sent = Agent { $agent_id } started, but delivery of its first prompt is unconfirmed. Check the input box and recent messages. Only if the prompt is missing and the box empty, run agora agent prompt { $agent_id } TEXT.
cli-agent-prompt-blocked-hint = Answer the agent first, or add --force to type the text into it anyway.
cli-agent-wait-bad-state = --until takes states separated by commas: working, blocked, idle, done, exited.
cli-agent-wait-blocked = Agent { $agent_id } needs you: it is waiting for an answer.
cli-agent-wait-exited = Agent { $agent_id } is no longer running (last state: { $state }).
cli-agent-wait-timeout = Stopped waiting for agent { $agent_id } after { $seconds } s; it is { $state }.
cli-event-present = { $agent_id } ({ $kind }): { $state }
cli-event-added = { $agent_id } ({ $kind }) appeared: { $state }
cli-event-state = { $agent_id }: { $previous } → { $state }
cli-event-exited = { $agent_id } stopped (last state: { $state })
cli-event-running = { $agent_id } is running again: { $state }
cli-event-restarted = { $agent_id } was restarted ({ $restarts } so far)
cli-event-interrupted = { $agent_id } was interrupted (last state: { $state })
cli-event-removed = { $agent_id } is no longer listed
cli-agent-resumed = Resumed agent { $agent_id } in { $worktree }
cli-agent-started-again = Started agent { $agent_id } again in { $worktree } (a new conversation)
cli-agent-restart-confines-more = { $agent } runs as it was started ({ $now }); this machine now confines it more ({ $next }). Start it again to apply that.
cli-agent-confinement-unknown = { $agent } was started before this machine recorded how it was confined; a new start would confine it at { $next }.
doctor-agent-list-aside = An earlier list of agents could not be read. Its copy is at { $detail }. The local service stopped agents it could not match to the list. You cannot resume those agents here. Move the copy somewhere safe to clear this notice.
cli-agent-list-empty = No agents on this machine.
cli-agent-kinds-empty = No agent descriptions on this machine.
cli-terminal-detached = Detached from { $agent_id }.
cli-attach-needs-terminal = Attaching needs an interactive terminal.
cli-node-not-running = No local service is listening at { $socket }. Start it with "agora".
cli-node-starting = The local service has not answered yet. Waiting a few seconds…
cli-node-not-answering = The local service is running, but it does not answer at { $socket }. It may be just starting or stopping; try again in a moment. If this stays, run "agora doctor" to see why. Do not start a second one.
cli-node-closed = The local service closed the connection before it answered, so it is not known whether it did this. It may be stopping, or it may have too many files open. Look again in a moment; if this stays, run "agora doctor".
cli-node-refused = The local service at { $socket } refused this process. The local service accepts only its own user, and never a confined agent; run the command as the user who started the local service.
cli-node-shutdown-hold = Saving the agents' state before the shutdown
cli-node-needs-token = The local service asks for its control token, which only the user who started the local service can read, and this process could not present one. A confined agent cannot use the local service’s control socket.
cli-unknown-project = No project named { $project } is registered on this machine.
cli-ambiguous-project = More than one project is registered; choose one with --project.
cli-plugin-usage = Usage: agora plugin new ID [FOLDER] | check FOLDER|FILE | pack FOLDER [--out FILE] [--write-hashes] [--watch]
cli-plugin-new-done = Made the plugin { $id } in { $folder }. Open a terminal in that folder. Run `agora plugin pack . --out ../{ $id }.json --write-hashes --watch` to write the package one folder up. Press Ctrl+C to stop watching. In the window open Plugins, Load from a file…, and choose { $id }.json. See README.md in the plugin folder.
cli-plugin-new-bad-id = "{ $id }" cannot be a plugin's id: use lower-case letters, digits and "-" (at most 40, not starting with "-").
cli-plugin-new-exists = { $folder } already exists, so nothing was written. Choose another folder.
cli-plugin-write-failed = Could not write { $path } ({ $reason }). Check that the parent folder exists and you can write there. If the file is read-only, choose a new output file.
cli-write-denied = You do not have permission to write to { $path }. Choose a folder you can write to.
cli-plugin-ok = { $path } passes the window's checks: { $name } { $version } ({ $id }), { $panels ->
    [one] one panel
   *[other] { $panels } panels
    }, asks to see: { $capabilities }.
cli-plugin-sees-nothing = nothing
cli-plugin-refused = { $path } would be refused ({ $code }): { $reason }
cli-plugin-error-too-large = it is larger than 2 MiB, the most a plugin can be.
cli-plugin-error-format = it is not a plugin package.
cli-plugin-error-newer-format = the package was made for a newer version of Agora.
cli-plugin-error-too-many = it holds more files than a plugin may have (64 besides the manifest).
cli-plugin-error-path = a file's name has a folder, a path or a leading dot in it ({ $detail }).
cli-plugin-error-link = the package holds a link or something else that is not a file's bytes ({ $detail }).
cli-plugin-error-type = a file is of a kind a plugin cannot use ({ $detail }); scripts, stylesheets, images, fonts, JSON and text only.
cli-plugin-error-manifest = the manifest (agora-plugin.json) is missing or wrong at "{ $detail }".
cli-plugin-error-capability = the manifest asks for a capability the window does not know ({ $detail }).
cli-plugin-error-unlisted = a file is not listed in the manifest ({ $detail }).
cli-plugin-error-missing = a file the manifest lists is not there ({ $detail }).
cli-plugin-error-hash = a file is not the one the manifest lists ({ $detail }); pack with --write-hashes to write its hash.
cli-plugin-error-newer = the plugin needs Agora { $detail } or newer, and this is { $version }.
cli-plugin-error-not-a-file = the folder holds something that is not a plain file ({ $detail }): plugin folders are flat, and links are not followed.
cli-plugin-error-unreadable = it could not be read ({ $detail }).
cli-plugin-watch-needs-out = --watch needs --out FILE.
cli-plugin-out-inside = The package would be written into { $folder } itself ({ $out }); write it beside the folder.
cli-plugin-hashes-written = Wrote the files' hashes into { $folder }/agora-plugin.json.
cli-plugin-packed = Packed { $folder } into { $out } ({ $bytes } bytes).
cli-plugin-watching = Packing { $folder } again on every change. Ctrl+C stops.
cli-usage-node-earlier = `agora node …` is the earlier name of `agora wing …`; both always work.
cli-usage-all = All commands: agora --help
cli-unknown-command = Unknown command “{ $word }”.
cli-did-you-mean = Did you mean `agora { $name }`?
cli-bad-arguments = The arguments were not understood.
cli-timeout-seconds = Give `--timeout` a whole number of seconds, for example `--timeout 120`.
cli-prompt-timeout-needs-wait = To set a timeout, wait for the reply with `--wait --timeout 120` (120 seconds). Otherwise omit `--timeout`.
cli-older-than-age = Give `--older-than` an age in days, hours or minutes, for example `--older-than 7d`, `12h` or `30m`.
cli-mcp-launch-refused = The shared MCP server { $item } was not started: { $reason }.
cli-mcp-launch-spent = This agent's launch of the shared MCP server { $item } is no longer known to this machine (the agent's run ended, or the machine restarted since). Restart the agent to start it again.
# `agora manual` (G10): how to drive and customize Agora, written for coding agents. The topics themselves are in docs/manual/
# (English; see crates/agora/src/manualcmd.rs for why they are not here).
cli-manual-heading = The manual has these topics. "agora manual TOPIC" prints one; "agora manual --json" lists them as JSON.
cli-manual-unknown = The manual has no topic named "{ $topic }". Its topics: { $topics }.
cli-manual-topic-scripting = Start, prompt, wait for and stop agents from a shell; exit codes and events.
cli-manual-topic-commands = Every command, what it does, and whether it changes your running Agora.
cli-manual-topic-themes = Write a theme file for the web window and the terminal client.
cli-manual-topic-layouts = Write a layout file: splits, tab groups and panes.
cli-manual-topic-keys = Write a keybindings file for the web window and the terminal client.
cli-manual-topic-plugins = Write a plugin: a sandboxed panel for the web window.
cli-manual-topic-mesh = How agents use the collaboration tools to coordinate, create tasks, and give them back.
cli-manual-topic-board = Use the task board, give a task to an agent, and review its work.
cli-manual-topic-files = Where each file lives in the Agora folder, and how it is read.
cli-manual-topic-github = Connect a repository and follow its pull requests and issues.
cli-manual-topic-team = Give a project's agents roles (leader, developer, reviewer ...) from the machine running your Agora.
# ADR-0155 slice 1 (t-2158): `agora team` on the hub's machine.
cli-team-no-hub = No Agora service is running from { $dir }. `agora team` reads and changes the team your Agora keeps, so run it on the machine running your Agora.
cli-team-hub-unreachable = Your Agora did not answer ({ $reason }). Nothing was changed.
cli-team-not-supported = This Agora does not keep project teams yet. Nothing was changed.
cli-team-empty = Nobody in this project has a role yet. Choose a leader with `agora team lead PROJECT_ID MACHINE/AGENT_ID`.
cli-team-bad-role = There is no role called { $role }. Roles: leader, developer, reviewer, communications, board_keeper, none.
cli-team-not-eligible = { $agent } cannot take this change in { $project }: your Agora knows no agent by that name whose first run it can check, or it has no role to unbind. Nothing was changed.
cli-team-lead-done = { $agent } leads { $project } now (team version { $version }).
cli-team-role-done = { $agent } is { $role } in { $project } now (team version { $version }).
cli-team-role-cleared = { $agent } has no role in { $project } now (team version { $version }).
cli-team-unbind-done = { $agent } keeps its role in { $project } with no running agent behind it (team version { $version }).
cli-team-refused-changed = Someone changed the team of { $project } first. Read it again with `agora team show { $project }`, then choose again. Nothing was changed.
cli-team-refused-run = The run of { $agent } changed meanwhile, or another role already has it. Read the team again with `agora team show { $project }`, then choose again. Nothing was changed.
cli-team-refused-agent = Agora cannot prove which agent { $agent } is, or it does not work in { $project }. Nothing was changed.
cli-team-refused-unchanged = That would change nothing: the team of { $project } already is so.
cli-team-refused-moving = The board of { $project } is moving to be shared. Try again in a moment. Nothing was changed.
cli-team-refused-project = That machine does not keep the team of { $project } now, or its board has moved to be shared. Read it again with `agora team show { $project }`, then choose again. Nothing was changed.
cli-error = Error { $code }: { $message }
cli-agent-list-hint = Run `agora agent list` to see the agent IDs.
cli-launch-setting-hint = Check the settings for this agent kind. Use each `--setting ID=VALUE` only once and remove any settings it does not support.
cli-project-cwd-hint = Check the project name or use `--cwd PATH` instead of `--project`.
cli-cwd-unavailable = Cannot use “{ $path }” as the working folder. Give `--cwd` an existing folder you can access on this machine.
cli-invalid-directory-identity_changed = This folder's project identity changed since an agent last started here. Add --accept-project-id-change to start one anyway.
cli-invalid-directory-now-checkout = This folder is a Git checkout now. When an agent last started here, Agora saw a plain folder. Add --accept-project-id-change to start one as part of the Git project.
cli-worktree-git-missing = Git is missing or could not run on this machine. Run `agora doctor` on that machine for installation instructions and check with `git --version`.
cli-worktree-no-checkout = No usable Git checkout was found here. Choose a repository you own. For a new project, run `git init` and make a first commit.
cli-worktree-no-commit = This Git repository has no commit yet. Review your staged files and run `git commit`.

doctor-status-ok = ok
doctor-status-warn = note
doctor-status-fail = PROBLEM
doctor-line = [{ $status }] { $text }
doctor-version = Agora { $detail }
doctor-pty = Terminals are supported on this system.
doctor-pty-unsupported = Terminals are not supported on { $detail } yet.
doctor-local-sockets = Local control sockets are supported.
doctor-local-sockets-unsupported = Local control sockets are not supported on { $detail }; the CLI cannot reach a local service here.
doctor-sandbox = Agents can be confined to their workspace on this machine (this machine’s policy: { $detail }).
doctor-sandbox-line = This machine’s policy raises the confinement of some agents: { $detail }.
doctor-sandbox-unsupported = Agents cannot be confined on this machine (this machine’s policy: { $detail }). Anything but "off" means agents will not start here.
doctor-offline-full = Agents confined with no network reach no other machine here: only this machine (localhost) and the unix sockets they were given.
doctor-offline-tcp = Agents confined with no network can make no TCP connection here, to this machine (localhost) included, so a local model must be reached through a unix socket. They can make no other network socket either (UDP, ping, raw), so their own DNS queries are refused, and a 32-bit program cannot run. What stays open: unix sockets, so a local name service (systemd-resolved, avahi), a docker socket or an SSH agent they find can still reach the network; and a TCP socket that listens without choosing a port gets one that others can connect to.
doctor-offline-unsupported = Agents confined with no network cannot start on this machine ({ $detail }): it cannot keep them off the network. On Linux this needs kernel 6.7 or newer (Landlock network rules), seccomp filters and an x86_64 or aarch64 processor.
doctor-git = Git is available ({ $detail }).
doctor-git-missing = Git is missing or could not run. Install Git with your system’s package manager and check with `git --version`. Agora needs Git to give each agent its own workspace.
doctor-git-missing-windows = Git is missing or could not run. Install Git for Windows if needed. Open a new terminal and run `git --version`. Agora needs Git to give each agent its own workspace.
doctor-git-missing-macos = Git is missing or could not run. Run `xcode-select --install` to install it, then check with `git --version`. Agora needs Git to give each agent its own workspace.
doctor-login-start = Agora starts by itself when you log in on this machine.
doctor-login-start-none = No login service of Agora's own is set up on this machine (`agora service install` sets one up).
doctor-login-start-program = The login service "{ $detail }" starts another program than this one: { $program }.
doctor-login-start-partly = Agora's own login services on this machine are not complete: one is missing, is turned off, or starts another Agora folder. `agora service status` says which.
doctor-desktop-app = The Agora app is installed ({ $detail }); `agora desktop` opens it.
doctor-desktop-app-none = The Agora app is not installed; `agora web` opens Agora in the browser. The app's installers are at { $detail }.
doctor-desktop-app-missing = This machine opens the Agora app (ui = "desktop"), but it is not installed, so the browser opens instead. Get it from { $detail }.
doctor-github-key-readable = The file mode for the GitHub App key at { $detail } grants read access to its group or other users. Restrict its mode to 0600.
doctor-github-gh-read-off = Reading a project’s GitHub with this machine’s own gh login is off (github.gh_read = off in the policy file).
doctor-github-gh-binding = Project { $detail } reads GitHub repository { $repository_id } with this machine’s gh login, read only.
doctor-github-gh-binding-off = Project { $detail } is connected to GitHub repository { $repository_id } through gh, but the policy file turns that off (github.gh_read = off), so it is not read.
doctor-github-gh-binding-no-gh = Project { $detail } is connected to GitHub repository { $repository_id } through gh, but no gh was found on the local service’s PATH when it started. Install the GitHub CLI and restart the local service.
doctor-git-identity-missing = Agents here have no git identity, so they cannot commit. Set "user.name" and "user.email" with "git config --global".
doctor-control-token-reachable = Agents here could read the local service’s control token ({ $detail }), because the local service’s folder lies inside a folder agents may read or write (a local service folder under /tmp). Agents will not start. Move the local service’s folder (--data) outside the folders in the policy.
doctor-protected-path-reachable = Agents here could read the local service's own files ({ $detail }), because they lie inside a folder agents may read or write (under /tmp, /var, /opt, /etc or /run, or a folder in the policy), and this system cannot keep them closed there. Agents will not start. Move the local service’s data folder (--data) or its agent types folder (--manifests) outside those folders, for example under your home folder.
doctor-sockets-profile = The sandbox profile on this machine refuses unix sockets agents were not given (the ssh-agent, the session bus, docker, tmux). A macOS developer measured this on a real Mac on 2026-11-17: the agent's own socket works, another socket is refused, and the name resolver works. Other system sockets (DNS in every tool, git over https, cargo, npm, Claude Code, Codex) have not been measured with real agents yet, so one that needs a socket the list does not name may fail; add it with `sandbox.sockets`.
doctor-sockets-kernel = Agents confined on this machine reach only the unix sockets they were given (their own, those in their workspace and what `sandbox.sockets` lists) and those they make themselves: the kernel refuses the rest, such as an ssh-agent, the session bus, docker and tmux. If a service listed in `sandbox.sockets` restarts, a running agent loses its socket until the agent is started again.
doctor-sockets-token = Agents confined on this machine reach only the pipes and unix sockets they were given (their own, and sockets in their workspace or in what `sandbox.sockets` lists): the confinement's restricted token refuses the rest, such as your own named pipes, Docker's pipe and an ssh-agent. Measured on a Windows machine on 2026-12-01. Not restricted: a pipe or socket another program opened to every user of this machine, and TCP to this machine (localhost).
doctor-confined-powershell = A confined agent on this machine cannot start Windows PowerShell 5.1: it reads your user registry (HKCU), which a confined agent is not given. A confined Shell runs { $detail } instead. Measured on a Windows machine on 2026-12-03; PowerShell 7 (pwsh) is not measured.
doctor-confined-folder-unlabelable = A confined agent cannot start in { $detail }: you may not change its label there (a data drive's default permissions, as on D:, leave that out), and Agora never gives itself that right. Run `agora confinement prepare-folder "{ $detail }"` once: it cuts the folder's permissions to you, SYSTEM and Administrators, and `--undo` puts them back.
doctor-confined-shared-shm = Confined agents on this machine share /dev/shm (POSIX shared memory), which Chromium and Python's multiprocessing need: one confined agent can read or replace another's shared-memory objects there. Run agents that must not see each other as different users.
doctor-private-temp-missing = Confined agents on this machine have no temporary folder of their own. The one Agora uses ({ $detail }) cannot hold it, because it leads into /tmp, which each of them may use, or its path cannot be followed, and the system named no other. One confined agent may read or change another's temporary files. Start Agora with TMPDIR set to the full path of a folder outside /tmp that only you can open.
doctor-confined-namespaces = Each confined agent gets a /dev/shm of its own here, and a terminal space of its own when it may make terminals.
doctor-confined-held = Confined agents start through this machine's agent keeper here, so they keep running when the local service restarts or updates. This is the default; the line sandbox.hold = off in this machine's policy turns it off.
doctor-confined-not-held = Confined agents start in the local service here and end when it restarts or updates, because this machine's policy turns their keeping off (its sandbox.hold line). To keep them running, remove that line, then restart the local service.
doctor-confined-held-old-keeper = The agent keeper running now (process { $pid }) uses link version { $detail }, too old to start confined agents: until it is replaced, they start in the local service and end when it restarts or updates. When you can stop its agents, run "agora down --agents", then "agora".
doctor-confined-held-no-step-keeper = The agent keeper running now (process { $pid }) is from before confined agents could start in it: it answers every confined start with "not here", so they start in the local service and end when it restarts or updates. When you can stop its agents, run "agora down --agents", then "agora".
doctor-hook-grant-kept = { $reason ->
    [holder-running] A confined agent's hooks file is open to it ({ $detail }) while process { $pid } runs; the local service takes it back when that run ends.
    [awaiting-sweep] A confined agent's hooks file is still open to it ({ $detail }), but the process that ran it ({ $pid }) has ended. The local service takes it back when it next starts.
    [objects-changed] A confined agent's hooks file grant ({ $detail }) is kept as it was: its run has ended, but the file or its folder has been replaced since, so the local service changes nothing there. No new start uses it.
    [version-1] A confined agent's hooks file grant ({ $detail }) from an earlier version of the local service is kept as it was: that version did not record which process held the run, so the local service cannot prove the run is over and changes nothing. No new start uses it.
   *[other] The record of a confined agent's hooks file grant ({ $detail }) cannot be read, so the local service changes nothing for it. No new start uses it.
}
doctor-program-read-kept = Every confined agent on this machine may read { $detail }: a program's folder its confined agents run from, kept open so that a confined start does not go through every file in it each time. `agora confinement forget-programs` closes it again.
doctor-program-read-kept-incomplete = Opening { $detail } to confined agents was started and not finished, so some of it may be open and some not. The next confined start that runs this program finishes it; `agora confinement forget-programs` closes it again.
doctor-program-reads-unreadable = The list of program folders kept open to confined agents ({ $detail }) cannot be read, so they are opened again for each start.
# K19: Linux without logind: no shutdown notice reaches the node.
doctor-shutdown-notice-missing = This machine does not tell the local service when it shuts down or restarts (no logind on the system bus, as in a container or a system without systemd): the local service saves its state only when it is told to stop, so what it was writing at that moment can be cut short.
doctor-disk-low = The disk that holds { $detail } has only { $free } GB free ({ $percent }% of it). A local service cannot start on a full disk, and one that runs loses what it cannot save. Free some space on that disk.
doctor-disk-full = The disk that holds { $detail } is full: Agora cannot save anything there. Free some space on that disk. Agents that are running go on.
doctor-temp-low = The folder for temporary files, { $detail }, has only { $free } MB free. Agents and the programs they run put files there and can fail without room. Make some room there; much of what is in it may belong to other programs.
doctor-open-files-low = { $detail ->
        [hub] The program of your Agora
        [keeper] The agent keeper
       *[other] The local service
    } has { $open } files open of the { $limit } it may have. Each agent takes about ten; past the limit no new agent starts and connections fail. Stop agents you do not need, or raise the machine's hard limit on open files.
doctor-open-files-full = { $detail ->
        [hub] The program of your Agora
        [keeper] The agent keeper
       *[other] The local service
    } can open almost no more files ({ $open } of { $limit }): new agents do not start and connections fail. Agents that are running go on. Stop agents you do not need, or raise the machine's hard limit on open files.
doctor-confined-namespaces-off = Confined agents get no namespaces of their own here ({ $detail ->
    [userns_restricted] Ubuntu lets a program have user namespaces only under an AppArmor profile that allows them; `sudo agora confinement enable-namespaces` writes one for Agora
    [userns_disabled] unprivileged user namespaces are switched off: kernel.unprivileged_userns_clone = 0
    [max_user_namespaces] the system's limit on user namespaces is 0 or reached
    [mount_refused] the system refused a mount inside one
   *[other] this system does not allow them
}), so they start as before, sharing /dev/shm.
doctor-confined-namespaces-profile-writable = The AppArmor profile that gives confined agents namespaces of their own names { $detail }, which others than root can now write: whoever can write it can put any program there and get user namespaces. Run `sudo agora confinement disable-namespaces`, then enable it again for a root-owned copy.
doctor-confined-namespaces-profile-moved = The AppArmor profile that gives confined agents namespaces of their own names { $detail }, but this program is { $program } (an update moved it): run `sudo agora confinement enable-namespaces` again, then restart the local service.
doctor-confined-namespaces-node-replaced = The local service (process { $detail }) still runs the program an update replaced since it started, which the AppArmor profile that gives confined agents namespaces of their own may no longer cover: its confined agents may fail to start. Restart the local service (agora down, then agora; or restart its login service).
doctor-sockets-pipes-ignored = This machine’s policy lists named pipes in `sandbox.sockets` that no confinement can grant (it would change another program's own permissions): { $detail }. Confined agents still cannot reach them.
doctor-sockets-abstract = Agora does not restrict unix sockets that are files on this machine: an agent can still reach an ssh-agent, a session bus, docker or tmux socket (only abstract sockets are closed). The environment scrub is the only other layer, and an agent that looks for the socket can find it. So confinement here guards against mistakes, not against a program that wants out: it can ask a service that runs as you, such as systemd or docker, to start something outside.
doctor-sockets-none = This machine ({ $detail }) cannot restrict unix sockets: the environment scrub is the only layer, and an agent that looks for an ssh-agent, session bus, docker or tmux socket can find it. So confinement here guards against mistakes, not against a program that wants out: it can ask a service that runs as you to start something outside.
doctor-env-scrubbed = Agents do not inherit these variables from the local service: { $detail }. Name one in "sandbox.pass_env" in this machine’s policy to let it through.
doctor-env-passed = This machine’s policy passes these variables on to agents: { $detail }. Each can hand an agent the user's keys or sessions.
doctor-data-dir = The data folder is writable: { $detail }
doctor-data-dir-unwritable = The data folder cannot be written: { $detail }
doctor-node = A local service is running at { $detail }.
doctor-standby-revoked = Your Agora says this machine was removed from it, and this machine still keeps a standby copy in { $detail }. It is kept on purpose (an Agora cannot make it delete it); remove the folder by hand if it should go.
doctor-standby-schema = Your Agora does not serve this machine's standby copy: its Agora writes another format. Update Agora on this machine.
doctor-standby-copy-broken = The standby copy in { $detail } cannot be read or written. Check the folder and the free space.
doctor-node-not-answering = The local service is running, but it does not answer at { $detail }. It may have too many files open: close windows and connections you do not need, then look again. If this stays, restart it with "agora down", then "agora"; `agora status` shows how many agents keep running through that. Do not start a second one.
doctor-node-not-running = No local service is running at { $detail }. Start it with "agora".
doctor-manifests = { $detail ->
        [one] 1 agent description loaded.
       *[other] { $detail } agent descriptions loaded.
    }
doctor-agent-installed = { $detail } ({ $from ->
        [built-in] built in
        [registry] from the public agent list, untested
        [update] built in, with updated screen rules
       *[folder] from the manifests folder
    }): `{ $program }` is found{ $by ->
        [agora] , installed by Agora (version { $version })
        [you] , installed by you
       *[other] {""}
    }.
doctor-agent-missing = { $detail } ({ $from ->
        [built-in] built in
        [registry] from the public agent list, untested
        [update] built in, with updated screen rules
       *[folder] from the manifests folder
    }): this machine cannot find `{ $program }` in its PATH. Install it there, or start the local service from a terminal where `{ $program }` runs.
doctor-agent-outside-path = { $detail } ({ $from ->
        [built-in] built in
        [registry] from the public agent list, untested
        [update] built in, with updated screen rules
       *[folder] from the manifests folder
    }): `{ $program }` is in `{ $folder }`, outside Agora's PATH. { $os ->
        [windows] Sign out of Windows and sign back in, or restart Agora from a terminal where `{ $program }` runs.
       *[other] Restart Agora from a terminal where `{ $program }` runs (`agora down`, then `agora`). If Agora starts when you log in, run `agora service install` there first.
    }
doctor-agent-install-dir-refused = { $detail }: its install folder { $dir } is not searched: it is, holds or leads into { $why ->
    [node] Agora's own folders
   *[secret] a folder of secrets
    }.
doctor-policy-path-dropped = This machine’s policy line "{ $detail }" names a path the local service cannot use (relative, "..", or "~" without a home folder); agents start without it. Write a full path or one starting with "~/".
doctor-policy-path-missing = This machine’s policy line "{ $detail }" names a path that does not exist yet; agents start without it until it does.
doctor-policy-write-terminals = This machine’s policy line "{ $detail }" lets confined agents open terminals, and so reopens every terminal of the user to every confined agent on this machine: an agent can read what you type in another terminal (another agent's, or your own shell) and write into it. Keep it only if an agent must make terminals of its own (tmux, script, expect).
doctor-policy-restart = The local service reads most of its policy file { $detail } when it starts. Some settings (such as signed_commands and flow) are followed while it runs; to be sure that every change applies, restart the local service (agora down, then agora; or restart its login service). Trusting or removing a device needs no restart.
doctor-policy-changed = The policy file { $detail } changed after the local service started. Some settings (such as signed_commands and flow) are followed while it runs; to be sure that every change applies, restart the local service (agora down, then agora; or restart its login service).
doctor-signed-commands = Commands sent to this machine through your Agora need a signature from one of your trusted devices: { $detail }.
doctor-signed-commands-team = Some devices are limited to certain projects, so every command sent through your Agora that changes something needs a signature from a trusted device: { $detail }.
doctor-signed-commands-none = Commands sent to this machine through your Agora (stop an agent, type into its terminal, write a file) run without a signature from your device, so whoever controls your Agora could send them. Starting an agent in a folder from the window is always signed. To require a signature, add this line to { $detail }: signed_commands = agent.start, agent.stop, agent.prompt, task.dispatch, terminal.input, files.write
doctor-signed-commands-unparseable = A signed_commands line in { $detail } cannot be read (it has no "=", or what follows is not command names separated by commas), so this machine asks for a grant for every command routed through your Agora that changes something (start or stop an agent, type into its terminal, write a file). Write it as "signed_commands =" followed by the commands to sign, separated by commas, or remove it.
doctor-signed-commands-misspelled = The policy key "{ $detail }" looks like a misspelled signed_commands: this machine does not understand it, so it makes no command need a signature. Write the key exactly as signed_commands, then "=" and the commands to sign, separated by commas.
doctor-typing-asks = Typing into this machine's terminal agents through your Agora asks each time for a grant from a trusted device ("agora wing typing free" turns that off).
doctor-typing-team-asks = Typing into this machine's terminal agents through your Agora asks each time, and stays so while a device here is limited to some projects.
doctor-typing-never-asks = Typing into this machine's terminal agents through your Agora never asks, so whoever controls your Agora can type into them, give any agent here a task and send any agent here a message. To ask again: agora wing typing ask
doctor-signed-detail = This machine requires a one-time answer’s signature to cover the action and details you saw (approvals.signed_detail = required). If they differ from the agent’s request, the machine rejects the answer.
doctor-signed-detail-optional = This machine also accepts older signatures that do not cover the action or details shown to you. With those signatures, the machine cannot check that you saw the same request. Once your windows and terminal clients are updated, add the line "approvals.signed_detail = required" to { $detail } and restart the local service.
doctor-devices = { $detail ->
    [one] One device is trusted on this machine
   *[other] { $detail } devices are trusted on this machine
}; { $unlimited } of them may act in every project.
doctor-devices-none = No device is trusted on this machine yet, so it accepts no signed request: requests for your OK and starts from the window are refused here. Trust your browser or terminal with "agora wing trust --from-hub".
doctor-hub-record-trust-file = This machine refused your Agora’s record because it cannot read its { $detail } file, so it cannot tell whether the device that signed it was removed. Until the file is fixed, if your Agora moves to another machine, this one will not follow. In this machine’s data folder, fix or remove the damaged line in that file (keep the others) or restore it from a backup; do not delete the whole file, since a device you removed could be trusted again.
doctor-hub-record-untrusted = This machine refused your Agora’s record: device { $detail } signed it, and this machine does not trust that device as one of your own. So if your Agora moves to another machine, this one will not follow. Run "agora wing trust --from-hub" here, compare the fingerprint it shows with "This device" in that browser, and answer y.
doctor-skip-permissions = { $detail ->
    [allow] Agents may be started in a mode that skips their permission questions, after your confirmation and signature (policy: skip_permissions = allow).
    [confined_only] Agents may skip their permission questions only while they are confined (policy: skip_permissions = confined_only).
   *[other] No agent may be started in a mode that skips its permission questions (policy: skip_permissions = forbid).
}
doctor-mesh-tell-idle = { $detail ->
    [on] Helper agents (started by another agent) and agents working on a task given to them get a reminder of waiting messages between turns, after their first turn. Other agents you started never do (policy: mesh.tell_idle; "mesh.tell_idle = false" turns it off).
    [off] Agents see waiting messages when they read their inbox; the window shows each agent's unread count. This is the default ("mesh.tell_idle = true" reminds helper agents and agents working on a given task).
   *[other] Only helper agents, and agents working on a given task, of these kinds get a reminder of waiting messages, after their first turn: { $detail } (policy: mesh.tell_idle).
}
doctor-notice-left-in-box = An older Agora typed a notice of waiting messages into the input box of these agents and never sent it: { $detail }. Agora does not send it for you, and no new notice reaches such an agent until its box is empty: press Enter in its terminal, or clear the box.
doctor-notice-box-occupied = A recent wake-up notice was skipped for { $detail } because their input boxes already held text. Check each agent’s terminal.
doctor-notice-box-narrow = A recent wake-up notice was skipped for { $detail } because their terminals are too narrow for it. Make each one at least 40 columns wide.
doctor-mesh-standby = These agents are in standby for messages from other agents until they stop: { $detail } ("agora agent standby AGENT_ID off" ends it).
doctor-mesh-standby-none = No agent is in standby. "agora agent standby AGENT_ID on" keeps a running agent reachable for messages from other agents until it stops (policy: mesh.standby).
doctor-mesh-standby-off = Standby for messages from other agents is turned off on this machine (policy: mesh.standby = off).
doctor-mesh-wake-terminal-leader = A direct message from the project leader may wake an idle terminal agent after a quiet period, even before its first turn (policy: mesh.wake_terminal = leader). Host-mode agents get a notification instead of typed text. "agora agent standby AGENT_ID off" leaves one agent out.
doctor-mesh-wake-terminal-any = After the first turn, a direct message from any agent may wake an idle terminal agent after a quiet period. Only the project leader can wake it before that turn (policy: mesh.wake_terminal = any). Host-mode agents get a notification instead of typed text. "agora agent standby AGENT_ID off" leaves one agent out.
doctor-mesh-wake-terminal-off = Agora does not type into agents in a terminal on this machine for messages sent to them, unless you put one in standby (policy: mesh.wake_terminal = off).
doctor-mesh-wake-numbers = For messages from other agents, Agora wakes one agent on this machine at most { $wakes } times an hour, and types into a terminal only once no one has typed there for { $seconds } seconds. A number above 20 counts only while the agent's plan has room (policy: mesh.wakes_per_hour, mesh.wake_quiet).
doctor-mesh-wake-number-ignored = Could not use the line "{ $detail }". Check the wake settings shown by agora doctor. mesh.wake_quiet takes 30s to 1h (such as 90s or 5m), mesh.wakes_per_hour takes 1 to 60.
doctor-mesh-peer-mail-on = For agents with in-turn message hooks, notices can also count direct messages from other agents during a turn (mesh.peer_mail = on). This setting does not itself start or extend a turn.
doctor-mesh-peer-mail-off = For agents with in-turn message hooks outside standby, other agents’ direct messages do not count toward the leader’s notices (mesh.peer_mail = off). They remain in the inbox.
doctor-message-tools-allowed = Claude Code agents on this machine read and send messages between your agents without asking, from their next start on (policy: mesh.unasked_tools = messages). To be asked again: `agora wing message-tools ask`.
doctor-message-tools-ask = Claude Code agents on this machine ask before they read or send messages between your agents (policy: mesh.unasked_tools = off).
doctor-mesh-stand = These agents are waiting at the end of their turn for a message from another agent, for up to 30 minutes: { $detail }. A message wakes them; a line you send them ends the wait.
doctor-mesh-standby-budget = These agents were woken for messages from other agents as often as this machine allows in an hour ({ $limit } times; above 20 only while their plan has room), so Agora starts no more turns for them until the hour is over: { $detail }. Two agents answering each other can do this; their messages stay waiting.
doctor-mesh-host-unreached = These agents run in host mode, and the last notice of their waiting messages did not reach them in the last hour (their program did not take it or did not answer): { $detail }. An agent is named until it takes a later notice, even if it read its messages by itself meanwhile. Their messages stay waiting and their senders are told; nothing is typed into them instead. Restarting the agent starts its host again.
doctor-mesh-host-restarted-keeper = Agora cannot wake these agents for messages, because they were running when it last restarted on this machine: { $detail }. They keep working, and read their messages when they look. Starting one again helps only until Agora's next restart here: this machine's agent keeper is too old to keep them reachable. The line about the agent keeper says how to replace it.
doctor-mesh-host-restarted = These agents were started before Agora last restarted on this machine, and Agora cannot wake them for messages until they are started again: { $detail }. They keep working, and read their messages when they look. Start each one again when it is idle; its conversation can be resumed.
doctor-mesh-wake-resume-leader = When its project's leader sends a message to an agent on this machine whose session ended by itself (within 7 days), Agora brings it back in the same folder to read it (policy: mesh.wake_resume = leader). An agent you stopped, closed yourself (exit, /exit or Ctrl-D) or forgot, and a plain shell, is never brought back. "agora agent standby AGENT_ID off" leaves one agent out.
doctor-mesh-wake-resume-any = When any agent sends a message to an agent on this machine whose session ended by itself (within 7 days), Agora brings it back in the same folder to read it (policy: mesh.wake_resume = any). An agent you stopped, closed yourself (exit, /exit or Ctrl-D) or forgot, and a plain shell, is never brought back. "agora agent standby AGENT_ID off" leaves one agent out.
doctor-mesh-wake-resume-off = Agora does not bring back agents whose session ended for messages sent to them; their senders are refused (policy: mesh.wake_resume = off).
doctor-mesh-resume-last = The last agent brought back for its messages: { $detail }, { $minutes ->
    [one] 1 minute ago
   *[other] { $minutes } minutes ago
}.
doctor-mesh-resume-held = Agora did not bring these agents back for their messages this hour because a limit holds (at most 3 per agent and 10 per machine an hour, or their plan is nearly used up): { $detail }. Their senders were told.
doctor-policy-problems = { $detail ->
    [one] One line
   *[other] { $detail } lines
} of this machine’s policy file could not be understood (line number and setting: { $lines }); until they are fixed, no agent may skip its permission questions.
doctor-hub-policy-problems = { $detail ->
    [one] One line
   *[other] { $detail } lines
} of hub-policy.toml in your Agora’s folder could not be understood, so it does not check for new releases until they are fixed (hub.releases.check = on | off, hub.releases.fetch = manual | auto).
doctor-policy-unreadable = This machine’s policy file { $detail } exists but cannot be read, so no agent starts on this machine: a line in it may confine them. Let the user Agora runs as read it (or remove it to use the defaults), then restart the local service (agora down, then agora; or restart its login service).
doctor-github-config-unreadable = The GitHub connections file { $detail } is there but cannot be read, so none of its connections works. Make it a regular file that the user Agora runs as can read.
doctor-github-config-invalid = The GitHub connections file { $detail } has a mistake in it, so none of its connections works. Correct it, or move it away and connect again.
doctor-folder-open = The data folder { $detail } is not closed to other users of this machine. Agora closes it the next time the local service starts.
doctor-ledger-unreadable = The record of this machine’s agents, { $detail }, is damaged. At its next start the local service puts it aside under a name with "unreadable" in it and goes on from its second copy, or starts a new record if there is none.
doctor-link-ca-invalid = The kept certificate of your Agora, { $detail }, is damaged, so this machine cannot connect to it. Connect this machine again with agora join.
doctor-show-secret = The file browser and the review screen show secret files (.env files, private keys, ...) in full to everyone who may look at a project (policy: files.show_secret = true).
doctor-store-alias = `{ $program }` on your PATH is the Microsoft Store app ({ $detail }). Windows runs it outside the agent's terminal, so ending the terminal may leave it and the programs it starts running. PowerShell installed from its MSI package is an ordinary program and stays inside.
doctor-hub-event-refused = Your Agora could not keep update { $detail } from this machine: it already holds a different one with that number, so it ended the connection. This machine keeps its agents running and its updates waiting, and tries again later, waiting longer each time up to an hour. Restarting the local service tries again at once. If it keeps happening, stop the local service ("agora down"), run "agora wing reset-buffer" and start it again ("agora"): the updates waiting here are set aside and kept, and this machine tells your Agora what it runs now. Report it as a bug with this number too.
doctor-hub-record-unreadable = This machine cannot read the file that says which Agora it follows: { $detail } ({ $reason }). It does not connect until it can; its agents keep running. Make the file readable for your user.
doctor-hub-record-not-set-aside = This machine belongs to another Agora now, but its earlier activity record in { $detail } could not be set aside ({ $reason }). It does not connect until it can, so the new Agora never gets that record; its agents keep running. Check that the disk has room and that the folder is writable for your user.
cli-reset-buffer-node-running = The local service is running and uses its update buffer. Stop it first ("agora down"), run this again, then start it ("agora").
cli-reset-buffer-not-refused = Nothing to reset: your Agora has not refused an update from this machine (agora doctor would say so). The update buffer is left as it is.
cli-reset-buffer-failed = The update buffer in { $dir } could not be set aside. Check that the data folder is yours and can be written.
cli-reset-buffer-done = The update buffer your Agora refused (at update { $seq }) is set aside, kept for a support look at { $path }; Agora never deletes it. Start the local service ("agora"): this machine starts a new buffer and tells your Agora what it runs now. The updates that were waiting are not sent.
cli-open-url-usage = Give one address: agora open-url ADDRESS
cli-open-url-no-agent = This program could not send its link to the window. If the agent shows the link, open it in the agent’s pane.
cli-open-url-unreachable = Could not confirm whether the address was offered. Check the window before trying again.
doctor-event-buffer-set-aside = An update buffer set aside with "agora wing reset-buffer" is kept at { $detail } for a support look. Agora never deletes it; remove it by hand when it is no longer needed.
doctor-hub-record-kept-aside = What this machine kept about an Agora it has left is at { $detail }. Agora no longer reads or deletes it; remove it by hand when you no longer need it.
doctor-activity-kept-aside = The activity record from before this machine joined another Agora is kept at { $detail } ({ $size } MB). Agora never sends or deletes it; remove it by hand when you no longer need it.
doctor-agent-broken = { $detail } ({ $from ->
        [built-in] built in
        [registry] from the public agent list, untested
        [update] built in, with updated screen rules
       *[folder] from the manifests folder
    }): `{ $program }` is there but this account may not run it. Make the file executable, or reinstall it.
doctor-agent-unsafe = { $detail }: `{ $program }` was installed by Agora, but its folder or file is not safe (another user could change it), so it is not used: using the one on your PATH, if there is one. Reinstall it with `agora agent install`, or make the install folders yours alone.
doctor-registry-kinds = { $detail ->
        [one] 1 agent
       *[other] { $detail } agents
    } of the public agent list are known here, untested in Agora; { $ready } of them can start on this machine, { $fetched } of those by downloading the agent at the first start. Settings → Agents in the window lists them all.
doctor-runner-folders-left = { $detail ->
        [one] 1 folder
       *[other] { $detail } folders
    } that agents from the public agent list started in could not be removed in full (deeper or larger than the local service removes, or with names it does not use); they stay in the data folder's `runner` folder, named `….left`, and can be deleted by hand.
doctor-board-rows-aside = { $detail ->
        [one] 1 card
       *[other] { $detail } cards
    } on this machine's board could not be read and { $detail ->
        [one] was
       *[other] were
    } set aside in { $path }; the rest of the board runs. The local service keeps that file and never deletes it: look at what it holds, then delete it by hand.
doctor-board-rows-aside-unreadable = The cards this machine's board set aside, in { $detail }, cannot be read. The local service keeps the file and never deletes it; until it can be read again, a card the board cannot read keeps the board from opening: its tasks are refused, and its store is kept as it is.
doctor-accounts-left = The folder { $detail } looks like an agent account's, but no account on this machine uses it. It may still hold a sign-in. The local service does not delete it, or could not: look at what it holds, then delete it by hand.
doctor-board-team-aside = On this machine's board, { $member } in the team of { $detail } has no role now: this version cannot read its `{ $field }`. The rest of the board runs. The board as it was is kept in { $path }. Give { $member } a role in the window, then delete { $list } to end this message.
doctor-board-team-part-aside = On this machine's board, part of the team of { $detail } was set aside: this version cannot read its `{ $field }`. The rest of the board runs. The board as it was is kept in { $path }. Set that part again in the window if you need it, then delete { $list } to end this message.
doctor-board-team-aside-unreadable = The list of team parts this machine's board set aside, { $detail }, cannot be read. The local service keeps the file; until it can be read again, another team part the board cannot read keeps the board from opening.
doctor-board-project-former-id = This machine's board keeps project { $detail } under that name, because it also holds the same project under its current name, { $now } (its repository moved, or its name differs only in letter case). Nothing was merged or removed: the cards under the old name stay as they were and the rest of the board runs.
doctor-board-rows-aside-near-full = The file of cards this machine's board set aside, { $path }, is { $detail }% full. Once it is full, a card the board cannot read keeps the board from opening (its tasks are refused, and its store is kept as it is) until you clear the file: look at what it holds, then delete it by hand.
doctor-kept-tasks-corrupt = The board's damaged file was set aside at { $detail }. Its cards were not loaded; inspect this copy before removing it.
doctor-kept-tasks-unreadable = The board's card file cannot be read at { $detail }. Check the file and its permissions before restarting the local service.
doctor-kept-tasks-age = The board's last saved copy is { $detail } seconds old. An older release that does not read it can leave it behind during a rollback.
doctor-kept-tasks-write-failed = The board could not save its latest changes to { $detail }. Its last good copy remains; check free space and permissions, then restart the local service if needed.
doctor-kept-tasks-overflow = Project { $detail } has { $count } unfinished cards. Its move to a shared board waits until you finish or archive enough cards to leave at most 500.
doctor-kept-tasks-marked = Project { $detail } has { $count } cards marked for handover. The local service will repeat them to Agora when it supports repeat joins until 30 days after its last answer.
doctor-kept-tasks-old-hub = Project { $detail } has { $count } cards set aside after one handover answer to an older Agora. They will not be sent to that Agora again; inspect the shared board before clearing the file.
doctor-registry-off = Agents from the public agent list are switched off on this machine (policy line `agents.registry = off`): it neither offers nor starts them. Your own agent descriptions are not affected.
doctor-registry-denied = { $detail ->
        [one] 1 agent from the public agent list is
       *[other] { $detail } agents from the public agent list are
    } switched off on this machine by the policy line `agents.registry.deny`.
doctor-manifest-older = The manifests folder holds an older description of { $detail } (version { $from }; this program has { $shipped } built in) and it replaces the built-in one, so agents of this kind may not resume after a restart. If you did not change it on purpose, run `agora manifests set-aside { $detail }`: it renames { $file } and the built-in one is used.
doctor-manifest-passed-over = The manifests folder holds { $file }, an unchanged copy of an older built-in description of { $detail }; the newer built-in one is used. The file is left where it is.
doctor-holder-refused = This machine's agent keeper (process { $pid }) uses link version { $version }, which this Agora no longer accepts, so Agora does not use it. It and { $detail ->
    [one] the 1 agent it keeps
   *[other] the { $detail } agents it keeps
} go on running, but Agora no longer sees them. { $beside ->
    [yes] Agents you start from now on get a new keeper. Run "agora down --agents" when you can stop every agent on this machine, then "agora", to end the ones Agora cannot see.
   *[no] Until it ends, new agents run without a keeper (a restart of the local service resumes them rather than keeping them). Run "agora down --agents" when you can stop them, then "agora".
}
doctor-holder-no-tokens = { $beside ->
    [yes] An agent keeper that runs here (process { $pid }) is older than this Agora: it uses link version { $detail }. Its agents keep running, but those that run through a restart of Agora here no longer report their own state afterwards, and WrongStack agents cannot be woken for messages. You need not do anything: agents you start from now on get a new keeper, and this one ends by itself with its last agent. To move one agent over, start it again when it is idle.
   *[no] This machine's agent keeper (process { $pid }) is older than this Agora: it uses link version { $detail }. Its agents keep running, but those that run through a restart of Agora here no longer report their own state afterwards, and WrongStack agents cannot be woken for messages. This also holds for agents you start now. To replace the keeper, run "agora down --agents", then "agora". This ends every agent on this machine, so do it when you can stop them.
}
doctor-holder-link-legacy = The agent keeper (process { $pid }) is older than this Agora: it uses link version { $detail }. Its agents keep running. { $beside ->
    [yes] Agents you start from now on get a new keeper, and this one ends by itself with its last agent. To move one agent over, start it again when it is idle.
   *[no] To give them a current keeper, run "agora down --agents" when you can stop them, then "agora".
}
doctor-agent-list = The signed list of agents to install that came with Agora is good for { $detail ->
    [one] 1 more day
   *[other] { $detail } more days
}.
doctor-agent-list-expiring = The signed list of agents to install that came with Agora runs out in { $detail ->
    [one] 1 day
   *[other] { $detail } days
}. Update Agora (`agora update`) to get a newer list; after it runs out, `agora agent install` offers nothing from it.
doctor-agent-list-expired = The signed list of agents to install that came with Agora has run out, so `agora agent install` offers nothing from it. Update Agora (`agora update`) to get a newer list.
doctor-agent-list-refused = The signed list of agents to install that came with Agora cannot be used ({ $detail }), so `agora agent install` offers nothing from it. If you changed `release-key` in Agora's folder, put it back; otherwise update Agora (`agora update`) to get a new list.
doctor-agent-list-record = The signed list of agents to install that came with Agora is not used ({ $detail }): the record of the newest such list this machine accepted, { $path }, is ahead of it or cannot be read. If you did not expect this, find out what changed that file first. To start again, remove { $path } and run `agora update`: the list it then takes is accepted as the first one.
doctor-rules-list = The signed update of how Agora reads agents' screens is in use and good for { $detail ->
    [one] 1 more day
   *[other] { $detail } more days
}.
doctor-rules-list-none = Updates of how Agora reads agents' screens are on (`manifests.updates = on`), but none is kept yet, so the built-in rules are used.
doctor-rules-list-expired = The signed update of how Agora reads agents' screens has run out, so the built-in rules are used. Update Agora (`agora update`) to get a newer one.
doctor-rules-list-refused = The signed update of how Agora reads agents' screens cannot be used ({ $detail }), so the built-in rules are used. If you changed `release-key` in Agora's folder, put it back; otherwise update Agora (`agora update`) to get a new one.
doctor-rules-list-record = The signed update of how Agora reads agents' screens is not used ({ $detail }): the record of the newest one this machine accepted, { $path }, is ahead of it or cannot be read. If you did not expect this, find out what changed that file first. To start again, remove { $path } and run `agora update`.
doctor-rules-list-entry = The signed update of how Agora reads agents' screens has rules for { $detail } that this program cannot use ({ $code }), so { $detail } keeps its built-in rules.
doctor-manifest-invalid = The agent description { $detail } could not be read.
doctor-node-project-missing = This machine’s project folder { $detail } is not a git checkout with a commit, or git does not answer for it, so the local service runs without it and no agent starts there. Put the folder back (or make its first commit), or remove it from `node_projects` in this machine's machine.toml.
doctor-worktrees-open = { $os ->
        [macos] Other people may be able to open { $detail }, where agents keep copies of your projects. Agora restricts the standard permissions the next time it starts an agent there. If this warning remains, check the owner and access list with `ls -lde` on the folder. Use `chmod -N` only if you intend to remove the entire access list.
        [windows] Other people who sign in to this computer can open { $detail }, where agents keep their copies of your projects. Agora closes it the next time it starts an agent there. If this note stays, the folder belongs to another account: take it over in its Properties, on the Security tab, or start Agora with another folder for them (see `agora wing run --help`).
       *[other] Other people who sign in to this computer can open { $detail }, where agents keep their copies of your projects. Agora closes it the next time it starts an agent there. If this note stays, the folder belongs to another account: make it yours with `chmod 700` (and `chown` if needed), or start Agora with another folder for them (see `agora wing run --help`).
    }
doctor-worktrees-unchecked = Agora could not read who may open { $detail }, the folder where agents keep their copies of your projects, so it cannot tell whether other people who sign in to this computer can open it. Check the folder's permissions yourself.
doctor-manifest-parse = The agent description { $detail } is not used: it is not valid TOML, or a field in it has the wrong name or type.
doctor-manifest-field = The agent description { $detail } is not used: its field { $field } is not valid.
doctor-manifest-engine = The agent description { $detail } needs a newer Agora (engine { $required }; this one has engine { $supported }). Update Agora, or use a description made for this version.
doctor-cert-node = This machine's connection certificate is valid for { $detail ->
    [one] one more day
   *[other] { $detail } more days
}. It renews automatically when a third of its life is left and this machine is connected to your Agora.
doctor-cert-node-soon = This machine's connection certificate ends in { $detail ->
    [one] one day
   *[other] { $detail } days
}. It normally renews when this machine connects to an up-to-date Agora. Check that your Agora is running and reachable. If the certificate expires, run "agora hub code" on the machine running your Agora, then run "agora wing enroll" here with the new code.
doctor-cert-node-expired = This machine's connection certificate has ended, so it cannot connect to your Agora ({ $file }). Join it again: on the machine running your Agora, run "agora hub code", then here run "agora wing enroll" with the new code.
doctor-cert-node-unusable = This machine's connection certificate cannot be read as a certificate ({ $file }). Check that the file is whole and readable by this user; if it is damaged, join this machine again: on the machine running your Agora, run "agora hub code", then here run "agora wing enroll" with the new code.
doctor-cert-renew-join-again = Your Agora would not renew this machine's connection certificate ({ $detail }), so when it ends this machine cannot connect. Join this machine again with the owner's confirmation: on the machine running your Agora, run "agora hub code" (or pair it), then here run "agora wing enroll" with the new code. Its agents and its waiting events are not touched. { $asked ->
    [yes] your Agora was last asked on { $when }; it is asked again about once a day, so if your Agora was at fault (restored from a backup, a wrong clock) this clears by itself.
   *[no] It is asked again about once a day, so if your Agora was at fault (restored from a backup, a wrong clock) this clears by itself.
}
doctor-cert-renew-superseded = This machine's connection certificate is no longer the newest one your Agora issued for it: another holder of this machine's certificate may exist. Ask the owner to check your Agora’s audit view for this machine; if you do not know why, remove this machine on your Agora ("agora hub machines") and join it again. Until then it keeps working with this certificate until it ends. { $asked ->
    [yes] your Agora was last asked on { $when }; it is asked again about once a day.
   *[no] It is asked again about once a day.
}
doctor-cert-renew-rejected = Your Agora answered this machine's certificate renewal with a certificate that did not check out ({ $detail }), so it was not used and the certificate in use is unchanged. It is asked again after an hour, and after five such answers in a row with a new request. If this repeats, make sure this machine reaches your Agora it enrolled with.
doctor-cert-renew-clock = Your Agora’s new certificate for this machine starts more than a day after this machine's clock, or has already ended by it, so it is not used yet. This machine's clock may be wrong: set it right (or turn on automatic time). The request is kept and asked again every hour, and the certificate is taken as soon as the clock is right; the certificate in use is unchanged.
doctor-cert-renew-hub-old = Your Agora this machine is connected to is older than certificate renewal, so this machine's certificate cannot renew itself yet. Update your Agora (it is asked again about once an hour); until then, join this machine again before its certificate ends.
doctor-cert-renew-pending = A new certificate for this machine is being fetched; your Agora has not answered yet. This machine keeps working with the certificate it has, and asks again by itself.
doctor-cert-hub = The certificate for your Agora is valid for { $detail ->
    [one] one more day
   *[other] { $detail } more days
}. Your Agora replaces it automatically when 30 days are left, without a restart.
doctor-cert-hub-soon = The certificate for your Agora ends in { $detail ->
    [one] one day
   *[other] { $detail } days
}. Your Agora checks daily and normally replaces the certificate with fewer than 30 days left. If this persists, restart your Agora ("agora hub run", or restart its service). Once the certificate expires, new connections are refused.
doctor-cert-hub-expired = The certificate for your Agora has ended ({ $file }): new connections to it are refused. Restart your Agora ("agora hub run", or restart its service) to get a new one.
doctor-cert-hub-unusable = The certificate for your Agora cannot be read as a certificate ({ $file }). Check that the file is whole and readable by the user your Agora runs as; restarting your Agora ("agora hub run", or restart its service) writes a new one.
doctor-summary-ok = Everything Agora needs is in place.
doctor-summary-problems = Something Agora needs is missing. Fix the items marked PROBLEM.

cli-hub-listening = Your Agora is running on { $addr }. Its data folder: { $dir }
cli-hub-names = The certificate for your Agora names: { $names }.
cli-hub-names-unlisted = This computer would not list its network addresses, so the certificate for your Agora does not name them yet. `agora pair open` says what to do if that is still so.
cli-hub-notify = Notifications go to { $count } target(s) from { $file }.
cli-hub-notify-skipped = { $count } line(s) of { $file } were not understood and are ignored. Each line is `ntfy URL` or `webhook URL`.
cli-hub-token-listed = The token for scripts is in { $file }, written { $made }. Scripts read it from that file; this command does not show its value.
cli-hub-token-rotated = A new token for scripts is in { $file }. Windows and scripts that used the old one are disconnected within a minute. Scripts read the new one from that file.
    Previously paired machines keep their certificates, and device endorsements remain valid.
    List known machines with "agora hub machines". To remove an offline machine and revoke its certificates, run "agora hub machines forget NAME --refuse-return".
    From a trusted browser, remove an endorsed browser under Settings → Your other devices.
cli-hub-web = Web app: https://{ $addr }/ . Sign in with the code { $code } (valid for 10 minutes; `agora hub login` makes another). The certificate for your Agora is signed by its own CA, so the browser warns: accept it for this address after checking `agora hub fingerprint`, but do not add that CA to the device's trusted certificates (it would vouch for every site). `agora remote tailscale --serve` gives a certificate browsers trust.
cli-hub-login = Sign-in code for the web app: { $code } (valid for 10 minutes). Open your Agora’s address in a browser and enter it.
cli-password-prompt = New screen password (not shown as you type):
cli-password-repeat = Type it again:
cli-password-needs-terminal = Setting the screen password needs an interactive terminal: it is never read from a pipe or a file.
cli-password-too-short = That is too short: use at least { $min } characters.
cli-password-too-long = That is too long.
cli-password-mismatch = The two did not match; nothing was changed.
cli-password-set = Screen password set. A sign-in from another machine now needs it; this machine's own browser is never asked. { $count ->
    [one] 1 open session was signed out.
   *[other] { $count } open sessions were signed out.
  }
cli-password-cleared = Screen password removed. A sign-in code alone is enough again. { $count ->
    [one] 1 open session was signed out.
   *[other] { $count } open sessions were signed out.
  }
cli-password-on = A screen password is set: sign-ins from other machines need it.
cli-password-off = No screen password is set: a sign-in code alone is enough.
cli-trusted = Device { $id } can now answer requests for your OK on this machine.
cli-trust-failed = Could not trust that device: { $reason }
cli-trust-file-unreadable = Nothing was changed: { $file } in this machine's data folder cannot be read whole. Fix or delete the bad lines in it (keep the others: they stop an old endorsement coming back) or restore the file from a backup, then run this again.
cli-untrust-bad-id = A device id may contain only letters, digits, '.', '_' and '-'.
cli-trust-not-data-folder = { $dir } is not an Agora data folder for this machine: it holds one, { $meant }. Give that folder to --data, or leave --data out.
cli-trust-unknown-data-folder = { $dir } is not an Agora data folder for this machine: it is a file, or a folder that holds other things and none of a local service's files. Give the local service’s data folder to --data, or leave --data out.
cli-trust-missing-data-folder = { $dir } does not exist, so nothing was written. Check the spelling. To prepare an Agora data folder for this machine before the local service first runs, make the folder first (it may be empty) and run this again, or leave --data out.
cli-trust-revocation-overridden = Device { $id } was revoked by { $revoker }. It stays trusted here even when that revocation is sent again.
cli-devices-offer = Your Agora lists { $count ->
        [one] a device
       *[other] { $count } devices
    } this machine does not trust yet. Compare each fingerprint with the one the window shows in Settings > Devices and trust:
cli-devices-endorsed = { $count ->
        [one] A device is
       *[other] { $count } devices are
    } trusted on this machine for now, because another of your devices approved { $count ->
        [one] it
       *[other] them
    }. A yes trusts { $count ->
        [one] it
       *[other] them
    } here with no end:
cli-devices-endorsed-until =     trusted here until { $until }
cli-devices-line =   { $name } ({ $id }) · registered { $when }
cli-devices-line-user =   { $name } ({ $id }) · of { $user } · registered { $when }
cli-devices-fingerprint =     fingerprint { $fingerprint }
cli-devices-replaces =     This machine already trusts { $id } with another key: trusting this one replaces it (only with --replace).
cli-devices-mark-owner =   Already trusted here. A yes marks it as one of your own devices, so it can confirm your Agora's address for this machine.
cli-devices-unproven = Your Agora lists { $id } without its own signature (proof that its key is held); it is not offered.
cli-devices-others = Devices of other people on this Agora ({ $count }), trusted only with --include-others and their fingerprints:
cli-devices-others-need-flag = Nothing was trusted: these devices are not your Agora owner's. To trust one, pass --yes --include-others --fingerprint FP.
cli-devices-replace-refused = Not trusted: { $id } is already trusted here with another key. Pass --replace to replace it.
cli-devices-question = Trust these devices on this machine? [y/N]
cli-devices-yes = y, yes
cli-devices-trusted = Trusted { $name } ({ $id }, { $fingerprint }) on this machine.
cli-devices-none = No device is registered on your Agora yet. Sign in from the window, then run "agora wing trust --from-hub" here.
cli-devices-none-new = Every device registered on your Agora is already trusted on this machine.
cli-devices-declined = Nothing was trusted.
cli-devices-not-asked = Nothing was trusted: this is not an interactive terminal. Run "agora wing trust --from-hub" on this machine, or pass --yes with --fingerprint for each device.
cli-devices-ready-command = After comparing the fingerprints above with the ones each device shows, trust them with:
  { $command }
cli-devices-unmatched = No device your Agora lists has the fingerprint { $fingerprint }; it was not trusted.
cli-devices-not-enrolled = This machine is not enrolled with an Agora. Run "agora wing enroll" first.
cli-node-in-use = Another local service already runs on the data folder { $dir } (or on its control socket). Nothing was read or changed. { $here ->
    [yes] Stop it with `agora down`, or use another data folder.
   *[no] Stop that local service first, or use another data folder.
}
cli-link-busy = The link folder { $dir } is held by another Agora command that has not finished in time (stopped, or not answering). Nothing was read from it. End that command, then try again.
cli-link-unreadable = The link folder { $dir } could not be read ({ $reason }). Nothing was read from it.
cli-storage-full = The folder { $dir } cannot take new data: its disk has no space left. Free some space on that disk, then start again. Agents that are running go on.
cli-storage-read-only = The folder { $dir } cannot be written: it is on a read-only disk. Use a folder on a disk that can be written to, or make that disk writable, then start again.
cli-storage-denied = Your user may not write in the folder { $dir }. Give your user write access to it, or use another folder, then start again.
cli-local-link-address-unsaved = Your Agora is listening. The address for this machine's connection could not be saved ({ $reason }).
cli-devices-failed = Could not get the devices from your Agora ({ $reason }).
cli-untrusted = Device { $id } is no longer trusted on this machine.
cli-untrust-unknown = Device { $id } was not trusted on this machine. It stays refused if your Agora carries an earlier confirmation of it.
cli-typing-asks = Typing into this machine's terminal agents through your Agora asks each time: it needs a grant from one of your trusted devices.
cli-typing-never-asks = Typing into this machine's terminal agents through your Agora never asks: whoever controls your Agora can type into them, give any agent here a task and send any agent here a message. To ask again, run "agora wing typing ask" on this machine.
cli-typing-team-asks = Typing into this machine's terminal agents through your Agora asks each time, and stays so: a device here is limited to some projects, and typing that nobody signed names no device to hold to them.
cli-typing-applies = The local service applies this within a few seconds, with no restart.
cli-typing-team-refused = Typing stays asking on this machine: a device here is limited to some projects, and typing that nobody signed names no device to hold to them.
cli-typing-covered = The signed_commands line in { $file } has { $pattern }, which covers typing and other commands, so typing cannot be turned off alone. Replace { $pattern } in that line with the commands you want signed, then run this again.
cli-typing-unreadable = The policy file { $file } cannot be read, so it was left as it is. While it cannot be read, the local service asks for a grant for every command that changes something.
cli-typing-unread-line = Typing into this machine's terminal agents through your Agora asks each time, as does everything else that changes something: a signed_commands line in the policy file cannot be read (it has no "=", or what follows is not command names separated by commas). Fix that line to choose again.
cli-typing-unread-refused = Typing cannot be turned off alone: a signed_commands line in { $file } cannot be read (it has no "=", or what follows is not command names separated by commas), so the local service asks for a grant for everything that changes something. Fix or remove that line, then run this again.
cli-typing-not-own = The policy file { $file } is a link, has a second name or belongs to another user, so it was left as it is. Run this as the user the local service runs as, with the policy file a plain file of that user's.
cli-typing-failed = The policy file { $file } could not be written: { $reason }
cli-message-tools-ask = Claude Code agents on this machine ask before they read or send messages between your agents.
cli-message-tools-allowed = Claude Code agents on this machine read and send messages between your agents without asking.
cli-message-tools-risk = Claude Code agents on this machine will read and send messages between your agents without asking you, and without Claude Code's own check. If a text misleads an agent, it can write to your other agents, also on other machines. Starting an agent still asks, and so does everything else that needs your permission.
cli-message-tools-confirm = Let them? [y/N]
cli-message-tools-unchanged = Nothing was changed: they go on asking.
cli-message-tools-from-agent = An agent cannot choose this for you. Run it yourself, in a terminal of your own on this machine.
cli-message-tools-no-terminal = This needs your own yes in a terminal, so nothing was changed. Run it in a terminal on this machine.
cli-message-tools-no-file = It has no effect now: agents here report no state of their own (policy: agents.self_report = off), so they get no settings file that could hold it.
cli-message-tools-running = { $count ->
    [one] One Claude Code agent runs here now. It keeps what it was started with until its next start.
   *[other] { $count } Claude Code agents run here now. They keep what they were started with until their next start.
}
cli-hub-device-forgotten = Device { $id } is no longer listed. Machines keep refusing it.
cli-hub-device-not-forgotten = Device { $id } is not a removed device on this Agora; only removed devices can be forgotten.
# ADR-0086 Amendment C: after `agora hub user add|role|remove|grant|revoke` and `agora hub devices forget`, the running hub carries the
# change to a standby and waits at most 2 seconds. The change is saved in every case.
cli-standby-flush-replicated = The standby copy already holds this change.
cli-standby-flush-no-standby = No standby copy is connected to your Agora, so nothing had to wait.
cli-standby-flush-not-replicated = The change is saved, but no standby copy confirmed it within 2 seconds; it reaches the standby with your Agora’s next update (within a few seconds).
cli-standby-flush-no-hub = Your Agora is not running here; the standby copy gets this change once your Agora runs again.
cli-standby-flush-no-credentials = The change is saved, but your Agora could not be asked to pass it to the standby copy: the Agora data folder holds no token or certificate to sign in with.
cli-standby-flush-not-this-hub = The change is saved, but what answers at your Agora’s address is not this Agora (its certificate does not match this Agora data folder), so it was not asked to pass the change to the standby copy.
cli-standby-flush-token-refused = The change is saved, but the running Agora service refused this Agora data folder's token, so it was not asked to pass the change to the standby copy.
cli-standby-flush-older-hub = The change is saved. The running Agora service is older and cannot wait for the standby copy; the standby gets the change with your Agora’s next update. Update your Agora to wait.
cli-standby-flush-failed = The change is saved, but your Agora could not pass it to the standby copy at once ({ $reason }); the standby gets it with your Agora’s next update.
cli-hub-devices-none = No device is registered yet. A browser or the terminal client registers itself when it signs in.
cli-hub-device-line = { $name } · { $fingerprint } · { $id } · { $user } · registered { $created } · last used { $used }{ $state }
cli-device-state-revoked = {" "}· removed
cli-device-state-waiting = {" "}· waiting for confirmation
cli-hub-backup = Backup written to { $path }.
cli-hub-backup-inside = It is in your Agora's own folder: if you lose that folder, you lose the backup too. Copy it somewhere else.
cli-hub-backup-keys = Keep { $cert } and { $key } with it, where only you can read them. ca.key is as secret as a password. Without both files, every machine has to join again after a restore.
cli-hub-restore-needs-ca = { $dir } has no complete certificate authority pair (ca.pem and ca.key). If you kept both original files, put them in this folder and run `agora hub restore FILE --hub-dir DIR` again (DIR is this folder). Without them, run `agora hub import FILE --hub-dir FRESH_DIR` into a fresh data folder and join your machines again, or take over from a standby copy. Nothing changed.
cli-hub-restore-other-ca = Warning: The last address record in this backup names a different certificate authority. If the backup comes from another Agora, its machines may need to join again. If you moved this Agora with `agora hub import`, the record may simply be old.
cli-hub-restored = Database restored from the backup into { $path }.
cli-hub-restored-until = The last thing recorded in this backup is from { $when }.
cli-hub-restored-file = Nothing is recorded in this backup; the file itself is from { $when }.
cli-hub-restored-lost = Tasks that were made, taken or reported after the backup are gone, and your machines cannot bring them back. A machine that joined after it has to join again.
cli-hub-restored-numbers = New tasks jump ahead in number, so that they do not take the numbers of lost ones.
cli-hub-exported = Export written to { $path }. It holds this Agora's history, its people's sign-ins and the screen password (as hashes), and no key: keep it like a backup, readable by you only. `agora hub import` takes it on the new machine.
cli-hub-export-exists = { $path } already exists; an export never writes over a file. Give another name.
cli-hub-imported = Imported into { $path }. When your machines reconnect, they send what they kept: their agents, terminals and history. Shared tasks that were made, taken or reported after this file was written do not come back.
cli-hub-import-no-setup = There is no machine.toml on this computer yet. `agora` leaves this database for you to start by hand and skips setup.
cli-hub-import-other-dir = `agora` is not set up to start your Agora from this folder.
cli-hub-import-manual = To try it on this computer only, run `agora hub run --listen 127.0.0.1:7443 --hub-dir { $dir }`. To let other machines connect, use an address and port they can reach. Keep that terminal open. In a second terminal check `agora hub machines --hub-dir { $dir }`.
cli-hub-import-configured = Run `agora` to start your Agora from this folder, then check `agora status`.
frontdoor-hub-answered = Your Agora answered but did not show this machine online. Check the connection with `agora status`.
frontdoor-check-import-link = If you imported a database on a new computer, the local service may still have its old link. Only follow these steps to pair that new computer again. If the service is connected or your Agora refused it, leave the link alone.
frontdoor-import-pair = 1. Run `agora pair open --hub-dir { $dir }`.
frontdoor-import-join = 2. In a second terminal on this computer run `agora join { $address } --id NEW-NAME --replace` with an unused ID. Approve only if the numbers match.
frontdoor-import-restart = 3. Run `agora down`, then `agora`. Check `agora status`.
cli-hub-import-kept = The database that was there is kept next to it as { $name }.
cli-hub-import-ca-kept = This folder's certificate authority (ca.pem and ca.key) is kept as it is. If it is the previous machine's, every machine keeps connecting; machines enrolled under another one join again with `agora join`.
cli-hub-import-ca-none = This folder has no certificate authority yet: your Agora makes a new one when it first starts, and then every machine joins again with `agora join`. To keep them connected, put the previous machine's ca.pem and ca.key in this folder before starting it, carried by hand (see your Agora guide), never through your Agora and never in the export.
cli-hub-import-has-state = { $path } already holds an Agora's data. Import into a new machine folder, or pass --replace to move the current database aside (it is kept, dated).
cli-hub-import-running = An Agora is running from this folder (it answers at { $addr }). Stop it first (`agora down`, or stop `agora hub run`), then try again.
cli-hub-import-too-large = { $path } is larger than an import takes ({ $max } GiB); nothing was changed.
cli-hub-import-invalid = { $path } is not an Agora database, or it is damaged; nothing was changed.
cli-hub-import-newer = { $path } comes from a newer Agora (its database version { $version } is newer than this program knows). Update this machine's Agora first; nothing was changed.
cli-everyone-body = Give the message as one argument or pipe it in. Use 1 to 4096 bytes of UTF-8 text without NUL.
cli-everyone-unavailable = Only the owner can message everyone. Check that your Agora supports this command.
cli-everyone-unconfirmed = Delivery is unconfirmed. Check Team chat before sending again.
cli-everyone-rate = You can message everyone once a minute and { $limit } times an hour. Try again later.
cli-everyone-rate-seconds = You can message everyone once a minute and { $limit } times an hour. Try again in { $seconds ->
    [one] one second
   *[other] { $seconds } seconds
    }.
cli-everyone-rate-minutes = You can message everyone once a minute and { $limit } times an hour. Try again in { $minutes ->
    [one] one minute
   *[other] { $minutes } minutes
    }.
cli-everyone-queue-full = { $limit } messages are already waiting for offline machines. Try again when one is delivered or its time runs out.
cli-everyone-counts = Sent to { $agents ->
    [one] one agent
   *[other] { $agents } agents
    }. Waiting for { $machines ->
    [one] one machine
   *[other] { $machines } machines
    } to reconnect.
cli-hub-failed = The command failed: { $reason }
cli-hub-db-in-use = { $path } is open in another program, so it cannot be replaced. Close that program and try again. Nothing was changed.
cli-hub-audit-unsaved = The change was made, but its activity log entry could not be saved. Write it down if you need it: Agora will not add it later.
# ADR-0086 Amendment B: `agora hub audit verify`, the audit hash chain.
cli-audit-chain-whole = The audit chain is whole: { $links } links, the last one { $head }. Keep that line somewhere else: a later check with it says whether anything before it was written again.
cli-audit-chain-empty = The audit trail has no rows yet, so its chain is empty.
cli-audit-chain-late = { $count } rows were adopted into the chain late, as rows an older Agora wrote during an update: { $ids }. If no older Agora ran on this Agora then, look at those rows: one could be forged.
cli-audit-chain-unlinked = { $count } rows at the end have no link: { $ids }. An older Agora writes such rows during an update (your Agora links them when it next starts); otherwise they were put in after the fact.
cli-audit-chain-settled-unlinked = { $count } rows had their outcome set without a link: { $ids }. An older Agora does that during an update (your Agora links them when it next starts); otherwise the outcome was changed after the fact.
cli-audit-chain-holds = The chain still holds { $head }.
cli-audit-chain-not-held = The chain does not hold { $head }: everything up to that link was written again, or it is from another Agora service's chain.
cli-audit-chain-none = This Agora's database has no audit chain yet: it is older than this Agora. Your Agora makes the chain when it next starts.
cli-audit-chain-head-invalid = Give the link as SEQ:HEX, exactly as `agora hub audit verify` printed it.
cli-audit-chain-break-order = The audit chain is broken at link { $seq }: a link is missing or repeated there.
cli-audit-chain-break-hash = The audit chain is broken at link { $seq } (audit row { $row }): that link, its row or a link before it was changed.
cli-audit-chain-break-missing = The audit chain is broken at link { $seq }: audit row { $row }, which it names, is gone.
cli-audit-chain-break-sequence = The audit chain is broken at link { $seq } (audit row { $row }): the link is out of order or links its row a second time.
cli-audit-chain-break-changed = Audit row { $row } was changed after it was linked.
cli-audit-chain-break-unlinked = Audit row { $row } has no link: it was put in after the fact, or its link was removed.
cli-audit-chain-unlinked-fails = The check fails while such rows are there. During an update with an older Agora, run it with --allow-unlinked.
cli-audit-chain-io = Your Agora’s database could not be read (it is missing, locked or damaged), so nothing was checked.
cli-audit-chain-break-table = The audit chain was removed from this Agora's database: its schema has the chain, but the table is gone.
cli-audit-chain-break-trail = The audit trail was removed or changed in this Agora's database: its schema has the chain, but the trail's table is gone or its columns are not your Agora’s.
cli-audit-chain-break-malformed = The audit chain is broken at link { $seq }: the link cannot be read (a value of the wrong kind).
# ADR-0086 Amendment B (t-947): `agora hub standby`, the owner's permission for a machine to keep a standby copy of the hub.
cli-standby-no-hub = No running Agora service here to ask (no token or CA in { $dir }). Run this on the machine running your Agora.
cli-standby-no-key = This machine has no terminal key (tui-device.p8). Sign in once with `agora tui` from this machine as the owner, then try again.
cli-standby-allowed = { $machine } may now keep a standby copy of your Agora (permission number { $serial }).
cli-standby-withdrawn = { $machine } may no longer keep a standby copy (permission number { $serial }); it deletes its copy.
cli-standby-none = No machine has been allowed to keep a standby copy.
cli-standby-line-allowed = { $machine }: allowed (number { $serial }, signed by { $device })
cli-standby-line-ended = { $machine }: allowed, but no longer in force (number { $serial }, signed by { $device }, a device or machine since removed). Allow it again.
cli-standby-line-withdrawn = { $machine }: withdrawn (number { $serial }, by { $device })
# ADR-0086 step 4 (t-947): `agora hub standby run`, this machine keeping its standby copy.
cli-standby-run-start = Keeping a standby copy of your Agora in { $dir }. It follows the same address as this machine and listens for no connections.
cli-standby-run-failed = The standby copy cannot be kept: { $reason }
cli-standby-run-diverged = The standby copy did not take what your Agora sent ({ $reason }, { $count } in a row); asking again. After three in a row the copy is set aside and made again.
cli-standby-run-withdrawn = The owner withdrew this machine's permission to keep a standby copy (signed by { $device }). The copy was deleted.
cli-standby-run-revoked = Your Agora says this machine was removed from it. The standby copy was kept, not deleted: remove the standby folder by hand if it should go.
cli-standby-run-refused = Your Agora does not serve this machine's standby copy now ({ $code }). The copy is kept; asking again in 10 minutes.
cli-standby-run-refused-no-copy = Your Agora does not serve this machine as a standby now ({ $code }); this machine holds no standby copy. Asking again in 10 minutes.
cli-standby-enable-folder = The folder { $dir } is in use or unavailable. Leave it intact and check the folder before enabling the standby. A machine that runs your Agora itself cannot keep a standby copy.
cli-standby-enable-hub-here = This machine runs your Agora itself, so it cannot keep a standby copy of it. Enable the standby on another machine that joined this Agora.
cli-standby-enable-not-joined = This machine has not joined an Agora yet (`agora join`), so there is no Agora service to keep a copy of.
cli-standby-enabled = This machine now keeps a standby copy of your Agora, in { $dir }, started with Agora. The owner allows it on the machine running your Agora with `agora hub standby allow`.
cli-standby-disabled = This machine no longer keeps a standby copy.
cli-standby-copy-kept = Its last copy is kept in { $dir }. Delete it with `agora hub standby disable --delete-copy`, or remove the folder by hand.
cli-standby-delete-needs-yes = Deleting the copy needs a yes: run it in a terminal, or add --yes.
cli-standby-delete-ask = Delete the standby copy in { $dir }? It cannot be brought back. [y/N]
cli-standby-copy-deleted = The standby copy in { $dir } was deleted.
cli-standby-disable-incomplete = The standby copy could not be stopped or its login service removed, so nothing else was changed: it stays listed and its copy stays. See the lines above, then try again.
cli-hub-not-here = This machine does not run your Agora (there is no { $dir }), so there is nothing to show here. Run this command on the machine running your Agora, or open the window.
cli-hub-fingerprint = Your Agora CA fingerprint (SHA-256): { $fingerprint }
cli-hub-ca-path = The certificate of your Agora's CA is in { $path }. Copy it to the computer that runs the desktop app, or print it with `agora hub ca`.
cli-hub-ca-missing = There is no certificate at { $path }. Run this on the machine running your Agora, or start it once so it makes one.
cli-hub-ca-not-a-file = { $path } is not a plain file, so it was not read.
cli-hub-ca-too-big = { $path } is too large to be a certificate, so it was not read.
cli-hub-ca-not-a-certificate = { $path } does not hold exactly one certificate, so it was not printed.
# ADR-0086 step 2: `agora hub record`, the hub record in force on this hub.
cli-hub-record = Saved address for your Agora: epoch { $epoch }, record { $serial }, confirmed by the owner’s device { $device }.
cli-hub-record-name =   name: { $name }
cli-hub-record-address =   address: { $address }
cli-hub-record-fingerprint =   CA fingerprint (SHA-256): { $fingerprint }
cli-hub-record-takeover = Automatic takeover: on until { $until } ({ $machines } machines with this one; { $majority } make a majority).
cli-hub-record-takeover-member =   { $position }. { $machine }: { $role ->
    [candidate] may take over
   *[voter] only votes
    }
cli-hub-record-takeover-off = Automatic takeover: off ({ $reason ->
    [ended] the owner's permission ended { $until }
   *[unconfirmed] its list is not confirmed by one of the owner's devices that is still allowed
    }).
# ADR-0086 Amendment E (t-3558 S4b): `agora hub record --takeover-off` on the hub's own machine.
cli-hub-record-takeover-off-none = Automatic takeover is already off in your Agora's record: there is nothing to turn off.
cli-hub-record-takeover-off-not-owner = This machine's terminal key is not one of the owner's devices on this Agora, so it cannot sign the record. Sign in as the owner with `agora tui` on this machine first, or turn automatic takeover off in the owner's window.
cli-hub-record-takeover-off-written = Wrote record { $serial } without automatic takeover to { $path }. Waiting for your Agora to take it…
cli-hub-record-takeover-off-taken = Your Agora took record { $serial }: automatic takeover is off. If it was paused, it serves windows and machines again within a few seconds.
cli-hub-record-takeover-off-refused = Your Agora refused record { $serial }: { $reason }
cli-hub-record-takeover-off-no-answer = Your Agora did not answer within { $seconds } s. If it is not running, it takes the request when it starts; `agora status` says if it was refused.
# ADR-0086 Amendment E (t-6136): `agora hub record --takeover …` on the hub's own machine.
cli-hub-record-takeover-usage = Name at least one machine that may take over and how many days the permission lasts (1 to { $days }): agora hub record --takeover MACHINE[,MACHINE…] [--voter MACHINE[,…]] --days N [--yes]
cli-hub-record-takeover-not-owner = This machine's terminal key is not one of the owner's devices on this Agora, so it cannot sign the record. Sign in as the owner with `agora tui` on this machine first, or set automatic takeover in the owner's window.
cli-hub-record-takeover-no-hub-machine = Your Agora did not say which machine it runs on, so the list cannot name it. Nothing was signed.
cli-hub-record-takeover-unknown = No machine of this Agora is called "{ $machine }". Nothing was signed.
cli-hub-record-takeover-ambiguous = More than one machine is called "{ $machine }": { $matches }. Name it by its id instead. Nothing was signed.
cli-hub-record-takeover-twice = Machine { $machine } is named twice. Nothing was signed.
cli-hub-record-takeover-hub-machine = Machine { $machine } is the one your Agora runs on, so it cannot be on the list. Nothing was signed.
cli-hub-record-takeover-count = The list needs at least 2 machines besides this one, and at most { $most }. Nothing was signed.
cli-hub-record-takeover-plan = This signs record { $serial } of your Agora (epoch { $epoch }), with automatic takeover:
cli-hub-record-takeover-ask = Sign it with this machine's terminal key? [y/N]
cli-hub-record-takeover-cancelled = Nothing was signed.
cli-hub-record-takeover-no-terminal = There is no terminal to confirm in. Run it again with --yes to sign without asking. Nothing was signed.
cli-hub-record-takeover-set = Your Agora took record { $serial }: automatic takeover is on until { $until }.
cli-hub-record-takeover-refused = Your Agora refused the record: { $reason ->
    [standby] a listed machine's standby copy has not said it takes part since your Agora started. Wait until it has connected again.
    [windows] a Windows machine may only vote until Windows builds are signed. List it with --voter.
    [members] a listed machine has no permission to take over. Give it with `agora hub standby allow`.
    [hub] it names another machine as the one your Agora runs on.
    [end] the end is not ahead or is more than 90 days ahead.
   *[changed] its record changed meanwhile. Run the command again.
    } Nothing was changed.
cli-hub-offer-reason-file = the file was a link, or another user could write it.
cli-hub-offer-reason-part = it changes more than turning automatic takeover off, or automatic takeover was already off.
cli-hub-offer-reason-signer = it is not signed by one of the owner's devices on this Agora.
cli-hub-offer-reason-stale = a newer record came first. Run the command again.
cli-hub-offer-reason-other = { $code } { $field }.
cli-hub-record-none = No saved address yet. The owner's window asks to confirm one when it is open; until then machines find this Agora only at the address they joined.
cli-hub-record-newer-claim = Machine { $node } reports a newer address for your Agora (epoch { $epoch }). Check that machine before acting.
cli-hub-record-stepped-down = This machine stopped running your Agora after it received the owner’s record for "{ $name }" (epoch { $epoch }). The previous state is kept in { $path }.
# ADR-0086 step 3: `agora node follow FILE`, a machine follows the hub a takeover made.
cli-follow-not-a-record = { $path } is not the saved address file written by "agora hub takeover". Nothing was changed.
cli-follow-not-joined = This machine has not joined an Agora, so it has no address to update. Nothing was changed.
cli-follow-already = This machine already follows that record (epoch { $epoch }). Nothing was changed.
cli-follow-offer = Use the address for "{ $name }" (epoch { $epoch }) in place of "{ $old }":
cli-follow-address =   address: { $address }
cli-follow-fingerprint =   certificate fingerprint (SHA-256): { $fingerprint }
    Compare it with what "agora hub fingerprint" prints on the new machine.
cli-follow-question = Are they the same, and do you want this machine to follow it? [y/N]
cli-follow-declined = Nothing was changed.
cli-follow-not-asked = Nothing was changed: this is not an interactive terminal. After comparing the fingerprint above with the new machine's, run: { $command }
cli-follow-unmatched = The fingerprint { $fingerprint } is not this record's. Nothing was changed.
cli-follow-failed = The record could not be kept here. Nothing was followed; try again.
cli-follow-busy = This machine is saving its Agora's address right now. Nothing was changed; try again.
cli-follow-done = This machine now follows "{ $name }" (epoch { $epoch }). A running local service connects to it on its next try; "agora status" says when it has.
cli-takeover-offer = Run your Agora on this machine in place of "{ $old }" (epoch { $epoch }). The export contains changes through { $when }.
cli-takeover-keyless = Machine { $name } joined before its key was recorded: it will need to join again.
cli-takeover-question = To confirm, type the previous machine’s name ({ $old }):
cli-takeover-not-asked = Nothing was changed: this is not an interactive terminal. Run it at a terminal, or with --yes --old-hub NAME after checking what it shows.
cli-takeover-old-hub-mismatch = The export is from "{ $old }". You entered "{ $given }". Nothing was changed.
cli-takeover-no-address = An Agora listening on { $listen } names no address another machine can dial. Give --listen with this machine's address (for example 0.0.0.0:7443). Nothing was changed.
cli-takeover-done = Your Agora is ready to start here. { $startup }
    In another terminal here, run "agora hub fingerprint" with the same --hub-dir if you used one. Run "agora node follow FILE" here too and on machines that cannot find your Agora. Confirm only if the fingerprints match. For FILE use the signed record (epoch { $epoch }) at { $file }
cli-takeover-start-configured = Run "agora" to start it on { $listen }.
cli-takeover-start-here = Run "agora hub run --listen { $listen }". Keep this terminal open. Run the same command again after a restart.
cli-takeover-start-folder = Run "agora hub run --listen { $listen } --hub-dir DIR". Keep this terminal open. Run the same command again after a restart. For DIR use the folder { $dir }
cli-takeover-keep-plan = This machine ({ $machine }) runs now: { $runs }. Once it has taken over, you are asked whether it runs your Agora from now on: from the folder { $dir }, on { $listen }.
cli-takeover-keep-none = nothing yet
cli-takeover-keep-at-login = { $runs } (starts when you log in)
cli-takeover-keep-names = It would also answer to: { $names }
cli-takeover-keep-other-hub = This machine is set up to run another Agora, from the folder { $folder }. That stays as it is, so you start the one taken over yourself.
cli-takeover-keep-other-service = On this machine another Agora starts when you log in, from the folder { $folder }. That stays as it is, so you start the one taken over yourself.
cli-takeover-keep-foreign-service = On this machine something Agora did not set up starts under the same name when you log in ({ $path }). That stays as it is, so you start the Agora taken over yourself.
cli-takeover-keep-unreadable = This machine's settings cannot be read, so they stay as they are and you start the Agora taken over yourself.
cli-takeover-keep-question = Should this machine run your Agora from now on? [y/N]
cli-takeover-kept = This machine runs your Agora now (epoch { $epoch }), on { $listen }. After a restart, "agora" starts it again.
    On machines that cannot find it, run "agora node follow FILE" and confirm only if the fingerprints match ("agora hub fingerprint" here shows it). For FILE use the signed record at { $file }
cli-takeover-keep-not-saved = This machine's settings could not be saved, so it will not start your Agora by itself.
cli-takeover-keep-not-started = Your Agora did not start on this machine. Its settings are saved: "agora" tries again.
cli-takeover-keep-not-followed = This machine does not follow the new address yet. Run "agora node follow FILE". For FILE use { $file }
cli-takeover-keep-by-hand = The takeover itself is done (epoch { $epoch }) and is not repeated. To run your Agora in this terminal: { $command }
cli-takeover-retire-offer = Your Agora moved to "{ $name }", and this machine follows it. The one in { $dir } serves nothing any more, but still starts here.
cli-takeover-retire-question = Stop starting it on this machine? Its data stays. [y/N]
cli-takeover-retired = It does not start here any more. Its data stays in { $dir }, and this machine goes on as one of your machines.
cli-takeover-retire-failed = It could not be stopped here completely, so it stays in this machine's settings. "agora" asks again.
cli-takeover-stepped-down-runs = It handed over to "{ $name }" and serves nothing. To take it back to this folder, stop it with "agora down", then run this again with --replace: its data is kept beside, dated.
cli-takeover-auto-record = This machine holds the record of epoch { $epoch }. Automatic takeover will now try to start your Agora and follow the signed record in { $file }
cli-takeover-offer-standby = Take over from { $old } as epoch { $epoch }, from this machine's standby copy (position { $pos } committed).
cli-takeover-standby-behind = At its last contact with your Agora the copy lacked at least { $positions } positions behind your Agora it knows, which is from { $seconds } s ago; what your Agora stored after that is not known.
cli-takeover-standby-behind-unknown = How far behind the copy was at its last contact is not known: the standby was not running all along since then, or it never heard the latest position in your Agora.
cli-takeover-standby-behind-known = At its last contact with your Agora the copy lacked { $positions } positions behind your Agora, which came with its last data { $seconds } s ago.
cli-takeover-standby-heard = Your Agora was last heard { $seconds } s ago; writes after that are not in this copy.
cli-takeover-standby-done = The last standby copy is kept in { $dir }.
cli-takeover-standby-revoked = Your Agora said this machine was removed, so its standby copy is not taken over. Nothing was changed.
cli-takeover-standby-no-copy = This machine has no standby copy to take over from (in { $dir }). Nothing was changed.
cli-takeover-standby-diverged = This machine's standby copy did not take what your Agora sent last, so it is not taken over. Nothing was changed.
cli-takeover-standby-broken = This machine's standby copy could not be read or written, so it is not taken over. Nothing was changed.
cli-takeover-standby-schema = This machine's standby copy is in another format than this Agora writes. Update Agora here first. Nothing was changed.
cli-takeover-standby-other-group = This machine's standby copy is of another Agora than the one this machine joined. Nothing was changed.
cli-takeover-standby-newer = A newer address for your Agora is already saved here. Follow that address with `agora wing follow`. Nothing was changed.
cli-takeover-export-newer = This machine already follows a newer Agora, on "{ $name }" (epoch { $kept }). This export is older (epoch { $epoch }). Use an export of the newer one. If it is lost for good, run this in a terminal, where you can confirm it. Nothing was changed.
cli-takeover-export-newer-warn = Careful: this machine already follows a newer Agora, on "{ $name }" (epoch { $kept }). This export is older (epoch { $epoch }). Use an export of the newer one if it still exists. If you go on, this machine will not follow the new Agora until you export it and take over from that export a second time.
cli-takeover-auto-refused = The automatic take-over did not start ({ $reason }). Nothing was changed, and this machine goes on keeping its standby copy.
cli-takeover-auto-after-failed = This machine took over your Agora, but some steps after it did not work ({ $steps }). Start it here with `agora`, and follow its new address with `agora wing follow`.
cli-takeover-unlogged = This entry of the takeover could not be saved in the activity log: { $entry }. Write it down if you need it: Agora will not add it later.
cli-takeover-busy = This machine is saving its Agora's address right now, so the takeover stopped. Nothing was lost; the copied data is kept. Run the same command again with --replace.
cli-takeover-copy-left = Only the copied data stays, in { $dir }. To take over into this folder later, add --replace to the command.
cli-takeover-standby-still-running = The standby copy could not be stopped, so it was not taken over. Nothing was changed.
cli-takeover-standby-lag-unproven = How far behind the standby copy is cannot be proven: the latest position in your Agora it knows is from { $seconds } s ago, and it lacked at least { $positions } positions of it. Without a person it is taken over only with --accept-unknown-lag (--max-behind-positions only refuses a copy known to lack more); or run it in a terminal. Nothing was changed.
cli-takeover-standby-lag-unknown = How far behind the standby copy was is not known (the standby was not running all along since its last contact with your Agora), so it is not taken over without a person: run it in a terminal. Nothing was changed.
cli-takeover-old-hub-answers = The previous machine still answers at its address, so it is not taken over without a person. Check that it is really lost, then run it in a terminal. Nothing was changed.
cli-takeover-old-hub-answers-warn = Careful: the previous machine still answers at its address. Take over only if it is really lost; machines that follow the new machine make it step down.
cli-takeover-old-hub-unknown = Whether the previous machine still answers could not be told (its address did not resolve in time), so it is not taken over without a person. Nothing was changed.
cli-takeover-old-hub-unknown-warn = Careful: whether the previous machine still answers could not be told (its address did not resolve in time). Take over only if it is really lost.
cli-takeover-standby-unsure = This machine's standby copy last said "{ $state }", which does not show that it holds your Agora’s state, so it is not taken over. Nothing was changed.
cli-takeover-standby-record-unreadable = The local service keeps a saved address that cannot be read ({ $path }), so whether someone has taken over already cannot be told. Nothing was changed.
cli-takeover-standby-positions = At its last contact with your Agora the copy lacked at least { $positions } positions, more than the { $allowed } allowed (--max-behind-positions), so it is not taken over without a person. Nothing was changed.
cli-takeover-standby-positions-known = At its last contact with your Agora the copy lacked { $positions } positions, more than the { $allowed } allowed (--max-behind-positions), so it is not taken over without a person. Nothing was changed.
cli-takeover-missing-database = The folder { $dir } has a takeover record but its database is missing or empty. Leave it intact. Check whether a replacement is already running. If the takeover did not finish, retry with --hub-dir DIR and a fresh folder.
cli-takeover-scratch = This folder may hold private keys and a signed address from an unfinished takeover: { $dir }. Never start it or share its files. Delete it only if you know the attempt has stopped and the folder belongs to it.
cli-takeover-standby-hub-dir-used = The Agora data folder { $dir } is in use. Leave it intact. Repeat the takeover with --hub-dir DIR, choosing a new, empty folder for DIR. Keep using --hub-dir DIR with that same folder for every later agora hub command on this machine. Nothing was changed.
cli-takeover-standby-role-left = Your replacement is ready, but the standby may still start at login. Exit code 1 means setup is incomplete. Do not repeat the takeover. Run `agora hub standby disable` here before restarting, then use the startup command above.
cli-hub-user-added = Added { $id } as { $role }. Their sign-in code: { $code } (valid for 10 minutes). Have them open your Agora’s address and enter it; `agora hub user login { $id }` makes another.
cli-hub-user-none = No team members yet. Add one with `agora hub user add NAME --role member`.
cli-hub-fleet-solo = Agents see every machine and agent of this Agora: nobody but you uses it. Once you add people, they see them only if you run `agora hub fleet on`.
cli-hub-fleet-solo-on = Agents see every machine and agent of this Agora: nobody but you uses it. The switch is on, so once you add people their agents will see everything too, also in projects they have no access to. `agora hub fleet off` turns it off.
cli-hub-fleet-user-warning = `agora hub fleet` is on for this Agora, so this person's agents see every machine and agent, also in projects they have no access to. `agora hub fleet off` turns it off.
cli-hub-fleet-on = Agents see every machine and agent of this Agora, also in projects their person has no access to. `agora hub fleet off` turns it off.
cli-hub-fleet-off = Agents see only the machines and agents of their own projects, because other people use this Agora. `agora hub fleet on` lets them see every machine and agent.
cli-hub-remote-helpers-solo = Agents may ask other machines of this Agora to start helpers: nobody but you uses it. Each start still needs your signed confirmation on the machine it starts on, or a standing grant you gave there.
cli-hub-remote-helpers-on = Agents may ask other machines of this Agora to start helpers, also when other people use it. Each start still needs a signed confirmation on the machine it starts on. `agora hub remote-helpers off` turns it off.
cli-hub-remote-helpers-off = Agents cannot ask other machines to start helpers, because other people use this Agora. `agora hub remote-helpers on` allows it.
cli-hub-releases-added = Your Agora keeps release { $version } ({ $channel }), { $count } program(s), checked against its signed list. Its machines can update to it.
cli-hub-releases-kept-already = Your Agora keeps release { $version } already.
cli-hub-releases-none = This Agora keeps no release.
cli-hub-releases-line = { $version }  { $channel }
cli-hub-releases-removed = Your Agora no longer keeps release { $version }.
cli-hub-releases-unknown = This Agora keeps no release { $version }.
cli-hub-releases-failed = The release could not be added: { $reason }
cli-hub-releases-refused = The release was not kept: it did not check out ({ $reason }). Nothing was kept.
cli-hub-plugin-added = Installed { $name } { $version } ({ $id }) for this Agora. It asks to see: { $capabilities }. Each person chooses in the window whether to show it and what it may see.
cli-hub-plugin-replaced = Installed { $name } { $version } ({ $id }) for this Agora, in place of { $old }. It asks to see: { $capabilities }. Anyone who allowed the old version is asked again in the window if this one asks to see more.
cli-hub-plugin-line = { $id } { $version }  { $name }  asks to see: { $capabilities }  (installed { $installed })
cli-hub-plugin-none = No plugins are installed on this Agora. `agora hub plugin add FILE` installs one.
cli-hub-plugin-removed = Removed { $id } from this Agora, with what each person allowed it. Windows leave it out the next time they load.
cli-hub-plugin-unknown = No plugin { $id } is installed on this Agora. `agora hub plugin list` shows them.
cli-hub-plugin-full = This Agora keeps at most { $limit } plugins. Remove one first (`agora hub plugin remove ID`).
cli-hub-plugin-unreadable = Could not read { $file }. This command takes one package file; `agora plugin pack FOLDER` makes one from a folder.
cli-hub-plugin-error-too-large = This file is larger than 2 MB, the most a plugin can be. Nothing was installed.
cli-hub-plugin-error-format = This file is not a plugin package. Nothing was installed.
cli-hub-plugin-error-newer-format = This plugin package was made for a newer version. Nothing was installed.
cli-hub-plugin-error-too-many = This package holds more files than a plugin may have. Nothing was installed.
cli-hub-plugin-error-path = This package names a file with a folder or path in it ({ $detail }). Nothing was installed.
cli-hub-plugin-error-link = This package holds a link or something else that is not a file ({ $detail }). Nothing was installed.
cli-hub-plugin-error-type = This package holds a kind of file a plugin cannot use ({ $detail }). Nothing was installed.
cli-hub-plugin-error-manifest = The package's description (agora-plugin.json) is missing or wrong at "{ $detail }". Nothing was installed.
cli-hub-plugin-error-capability = This plugin asks to see something Agora does not know ({ $detail }). Nothing was installed.
cli-hub-plugin-error-unlisted = This package holds a file its description does not list ({ $detail }). Nothing was installed.
cli-hub-plugin-error-missing = A file the package's description lists is missing ({ $detail }). Nothing was installed.
cli-hub-plugin-error-hash = A file in this package is not the one its description lists ({ $detail }). Nothing was installed.
cli-hub-plugin-error-newer = This plugin needs Agora { $detail } or newer. Nothing was installed.
cli-hub-user-line = { $id }  { $name }  { $role }
cli-hub-user-unknown = There is no team member called { $id }.
cli-hub-user-project =   works in { $project }
cli-hub-user-project-path =   works in { $project } ({ $path })
cli-hub-user-projects-none = No machine has reported a project to this Agora yet.
cli-hub-user-projects-line = { $name }    { $path }
cli-hub-user-projects-line-host = { $name }    { $path }    (machine { $host })
cli-hub-user-unknown-machine = No machine called { $machine } has reported to this Agora. `agora hub user projects` lists the projects you can give access to.
cli-hub-user-unknown-project = Your Agora has no project called { $project } on { $machine }. `agora hub user projects` lists the projects you can give access to.
cli-hub-user-ambiguous-project = More than one project fits { $project }. Choose one by its machine and folder, for example `agora hub user grant { $id } { $machine } { $path }`:
cli-hub-user-not-granted = { $id } has no access to { $project }.
cli-hub-code = Enrollment code: { $code } (valid for 10 minutes). On the other machine run: agora node enroll --hub wss://HOST:PORT --ca { $ca } --code { $code } --id NAME
cli-enrolled = This machine is enrolled as { $id }. Start it with "agora wing run"; it will connect to your Agora by itself. Saved in { $dir }.
cli-enrolled-restart = This machine is enrolled as { $id }. Saved in { $dir }. To use its new connection, run `agora down`, then `agora` on this machine.
cli-record-stays = This Agora sees what happens from now on. The earlier activity record stays on this machine: { $path }
cli-enroll-not-saved = The Agora accepted this machine, but the result could not be saved here: { $reason }. The code is used up. Put that right, then ask for a new code.
cli-enroll-refused = Your Agora refused to enroll this machine ({ $code }). The code may be wrong, expired or already used.
cli-enroll-ca-wrong = The certificate file does not belong to the Agora at { $address }: it is damaged, or it is another file. On the machine your Agora runs on, `agora hub ca path` names the right one: copy it here and enroll again. Nothing was saved.
cli-enroll-unreachable = Could not reach your Agora at { $address } ({ $reason }). Is it running, and is the address right? Nothing was saved.
cli-enroll-kept-off = Could not reach your Agora at { $address }: macOS answered "{ $reason }". If your Agora is running, this Mac has not let `agora` reach the local network: allow `agora` in System Settings > Privacy & Security > Local Network, then run the command again. Nothing was saved.
cli-enroll-answer-invalid = Your Agora answered with a certificate this machine cannot use ({ $what }), so nothing was kept. Check that the CA file is your Agora’s own (`agora hub fingerprint` on your Agora) and that this machine's clock is right, then enroll again.
cli-hub-notify-added = Added to { $file }. Restart your Agora to use it.
cli-hub-notify-none = No notification targets yet. Add one with --ntfy URL or --webhook URL ({ $file }).
cli-hub-notify-bad-url = That is not an http:// or https:// address.
cli-hub-notify-sent = Sent a test message to { $target }.
cli-hub-notify-refused = { $target } answered with status { $status }.
cli-hub-notify-unreachable = Could not reach { $target }: { $reason }
cli-hub-prices-updated = Price table updated: { $count } models.
cli-hub-prices-failed = Could not update the price table: { $reason }
cli-hub-prices-skipped = { $count } entries of prices.json were not understood and are ignored. Each needs input and output prices (USD per million tokens).
cli-hub-prices-auto-running = Your Agora fetches the price table from { $url } by itself, about once a day ("agora hub prices auto off" stops it).
cli-hub-prices-bad-url = That is not an http:// or https:// address.
cli-hub-prices-status = The price catalog's server answered with status { $status }, so nothing was changed. A redirect is not followed: give its final address with --url.
cli-hub-prices-not-catalog = The answer is not a price catalog (or is too large), so nothing was changed.
cli-hub-prices-shrunk = The catalog has prices for only { $count } models, fewer than half of the table in use ({ $floor } is the least kept), so it was not used.
cli-hub-prices-store-failed = Could not write to your Agora’s folder: { $reason }
cli-hub-prices-set = Your Agora now prices { $model } at your price. A running Agora service uses it within a few seconds.
cli-hub-prices-unset = Your price for { $model } is removed; the catalog's price applies again. A running Agora service uses it within a few seconds.
cli-hub-prices-no-override = There is no price of yours for { $model }.
cli-hub-prices-bad-model = A model name must be 1 to 128 characters without spaces, for example anthropic/claude-sonnet-4-5.
cli-hub-prices-bad-price = A price is in US dollars per million tokens, a number from 0 to 1000000.
cli-hub-prices-too-many = Your price list already has { $count } models, the most it can hold. Remove one with "agora hub prices unset MODEL".
cli-hub-prices-overrides-unreadable = { $file } is not a list of prices this command can change, so it was left as it is. Fix or remove it, then try again.
cli-hub-prices-auto-on = Your Agora will fetch the price table from { $url } by itself, about once a day, starting within a few minutes if its table is older than a day. A running Agora service starts within a few seconds.
cli-hub-prices-auto-off = Your Agora no longer fetches the price table by itself. "agora hub prices update" still does it once when you ask.
cli-hub-prices-show-bundled = Prices: the table that came with this version ({ $count } models).
cli-hub-prices-show-refreshed = Prices: the table fetched at { $at } ({ $count } models).
cli-hub-prices-show-auto-off = Fetching by itself: off ("agora hub prices auto on" turns it on).
cli-hub-prices-show-auto-on = Fetching by itself: on, from { $url }, about once a day.
cli-hub-prices-show-last-ok = Last fetch: { $at }, done.
cli-hub-prices-show-last-failed = Last fetch: { $at }, failed ({ $code }); it is tried again later.
cli-hub-prices-show-no-overrides = Your prices: none.
cli-hub-prices-show-override = Your price for { $model }: input { $input }, output { $output }, cache read { $cache_read }, cache write { $cache_write } (USD per million tokens).
cli-hub-prices-show-override-bad = Your price for { $model } is not understood and is ignored (it needs input and output).
cli-hub-themes-on = The theme catalog is on: everyone signed in to this Agora can browse and install its themes in the theme editor. `agora hub themes off` hides it again.
cli-hub-themes-off = The theme catalog is off: windows show no catalog. `agora hub themes on` lets everyone signed in to this Agora browse and install its themes.
cli-hub-themes-never-updated = Nothing fetched yet. `agora hub themes update --url URL` fetches the catalog's index (the project's catalog repository does not exist yet, so give its address).
cli-hub-themes-updated-at = { $count } themes, fetched { $when } from { $url }.
cli-hub-themes-no-url = No catalog address yet. Give the address of the catalog's index.json with `--url` (the project's catalog repository does not exist yet); later updates use it again.
cli-hub-themes-updated = Theme catalog updated: { $kept } themes kept, { $refused } refused.
cli-hub-themes-still-off = The catalog is off, so windows do not show it yet. `agora hub themes on` turns it on.
cli-hub-themes-refused = Refused { $id }: { $reason }
cli-hub-themes-problem = {"  "}{ $text }
cli-hub-themes-failed = Could not update the theme catalog: { $reason } Nothing was changed.
cli-hub-themes-theme-unreachable = the file of { $id } could not be fetched: { $reason }
cli-hub-themes-index-address = the address is not https:// (plain http:// is allowed only to this machine).
cli-hub-themes-index-fetch = it could not be reached.
cli-hub-themes-index-timeout = it took too long to answer.
cli-hub-themes-index-status = it answered with status { $status } (a redirect is not followed: give the final address).
cli-hub-themes-index-too-large = it is larger than { $max } KiB.
cli-hub-themes-index-json = it is not JSON.
cli-hub-themes-index-format = it is not a theme catalog index (it needs "agora-theme-catalog": 1 and a "themes" list).
cli-hub-themes-index-newer = it is in a newer format than this version of Agora reads. Update Agora.
cli-hub-themes-index-unknown-field = it has a field this version does not know: { $field }.
cli-hub-themes-index-too-many = it lists more than { $max } themes.
cli-hub-themes-refused-entry = its entry in the index has no valid { $field }.
cli-hub-themes-refused-unknown-field = its entry in the index has a field this version does not know: { $field }.
cli-hub-themes-refused-duplicate = another theme in the index has the same id.
cli-hub-themes-refused-status = its file answered with status { $status } (a redirect is not followed).
cli-hub-themes-refused-too-large = its file is larger than { $max } KiB.
cli-hub-themes-refused-total = the catalog's themes together would be larger than { $max } KiB.
cli-hub-themes-refused-hash = its file does not have the SHA-256 the index gives.
cli-hub-themes-refused-not-text = its file is not UTF-8 text.
cli-hub-themes-refused-theme = it is not a theme Agora can use:
cli-hub-plugins-on = The plugin catalog is on: windows list its plugins as available, and you can install them on this machine with `agora hub plugins install ID`. `agora hub plugins off` hides it again.
cli-hub-plugins-off = The plugin catalog is off: windows show no catalog and nothing is installed from it. `agora hub plugins on` turns it on.
cli-hub-plugins-key-is = Catalog key: { $fingerprint }. Every index is checked against it before anything in it is used.
cli-hub-plugins-no-key = No catalog key is set, so the catalog cannot be used. Set the key the catalog publishes with `agora hub plugins key set FILE` (its .pub file; compare the fingerprint with the one the project publishes).
cli-hub-plugins-key-set = Catalog key set: { $fingerprint }. Compare it with the fingerprint the project publishes. If it replaced another key, the catalog fetched under the old one is forgotten: run `agora hub plugins update` again.
cli-hub-plugins-key-private = This is a private key. Give the public key (the .pub file); nothing was kept.
cli-hub-plugins-key-invalid = This is not one ssh-ed25519 public key (an `ssh-ed25519 AAAA…` line, or an allowed-signers line with one). Nothing was kept.
cli-hub-plugins-key-unreadable = Could not read { $file }.
cli-hub-plugins-never-updated = Nothing fetched yet. `agora hub plugins update --url URL` fetches the catalog's index (the project's catalog repository does not exist yet, so give its address).
cli-hub-plugins-updated-at = { $count } plugins (index serial { $serial }), fetched { $when } from { $url }.
cli-hub-plugins-no-url = No catalog address yet. Give the address of the catalog's index.json with `--url` (the project's catalog repository does not exist yet); later updates use it again.
cli-hub-plugins-updated = Plugin catalog updated: { $kept } plugins kept, { $refused } refused (index serial { $serial }). Nothing was installed or upgraded.
cli-hub-plugins-newer = The catalog has a newer { $id }: { $old } → { $new }. `agora hub plugins upgrade { $id }` shows what changes and asks before it upgrades.
cli-hub-plugins-still-off = The catalog is off, so windows do not list it and nothing is installed from it. `agora hub plugins on` turns it on.
cli-hub-plugins-failed = Could not update the plugin catalog: { $reason } Nothing was changed.
cli-hub-plugins-refused = Refused { $id }: { $reason }
cli-hub-plugins-refused-field = its entry in the index has no valid { $field }.
cli-hub-plugins-refused-unknown-field = its entry in the index has a field this version does not know: { $field }.
cli-hub-plugins-refused-duplicate = another plugin in the index has the same id.
cli-hub-plugins-shot-refused = Screenshot { $number } of { $id } was not kept ({ $reason ->
    [fetch] it could not be fetched
    [size] its size is not the one the index gives, or it is too large
    [hash] its SHA-256 is not the one the index gives
    [kind] it is not a PNG or WebP image of the kind its name says
   *[pixels] it is larger than 2560 × 1600 pixels
}); the plugin is kept.
cli-hub-plugins-index = the index { $reason }
cli-hub-plugins-signature-fetch = the index's signature (index.json.sig) { $reason }
cli-hub-plugins-fetch-address = has no usable address: it must be https:// (plain http:// only to this machine).
cli-hub-plugins-fetch-fetch = could not be reached.
cli-hub-plugins-fetch-timeout = took too long to answer.
cli-hub-plugins-fetch-status = answered with status { $status } (a redirect is not followed: give the final address).
cli-hub-plugins-fetch-too-large = is larger than { $max } KiB.
cli-hub-plugins-index-json = is not JSON.
cli-hub-plugins-index-format = is not a plugin catalog index (it needs "agora-plugin-catalog": 1, a "serial" and a "plugins" list).
cli-hub-plugins-index-newer = is in a newer format than this version of Agora reads. Update Agora.
cli-hub-plugins-index-unknown-field = has a field this version does not know: { $field }.
cli-hub-plugins-index-too-many = lists more than { $max } plugins.
cli-hub-plugins-signature-malformed = the index's signature is not an SSH signature this version reads.
cli-hub-plugins-signature-wrong-key = the index is signed by another key than the catalog key set on this Agora.
cli-hub-plugins-signature-namespace = the index's signature was made for another use, not for the plugin catalog.
cli-hub-plugins-signature-invalid = the index's signature does not match it: the index or its signature was changed after it was signed.
cli-hub-plugins-rollback = the index is older (serial { $offered }) than the last one this Agora took (serial { $seen }), so it may name versions since withdrawn.
cli-hub-plugins-serial-reused = the index has the serial of the last one this Agora took (serial { $serial }) but other contents: a signed index is never changed without a new serial.
cli-hub-plugins-not-installed = Nothing was installed: { $reason }
cli-hub-plugins-line = {"  "}{ $text }
cli-hub-plugins-install-asks = { $id } asks to see: { $capabilities }
cli-hub-plugins-install-what = { $name } { $version }, by { $author }, licence { $licence }, from the plugin catalog; its package was checked against the signed index.
cli-hub-plugins-upgrade-asks = What { $id } asks to see changes:
cli-hub-plugins-caps-added = asks to see more: { $capabilities }
cli-hub-plugins-caps-removed = no longer asks for: { $capabilities }
cli-hub-plugins-caps-same = asks for nothing new
cli-hub-plugins-caps-kept = still asks for: { $capabilities }
cli-hub-plugins-upgrade-version = { $name } { $old } → { $new }, by { $author }, licence { $licence }; its package was checked against the signed index.
cli-hub-plugins-confirm = Install it on this Agora? [y/N]
cli-hub-plugins-needs-yes = Nothing was installed: there is no terminal to ask in. Add --yes once you have read the above.
cli-hub-plugins-declined = Nothing was installed.
cli-hub-plugins-installed = Installed { $name } { $version } ({ $id }) from the catalog. Each person chooses in the window whether to show it and what it may see.
cli-hub-plugins-upgraded = Upgraded { $name } ({ $id }) to { $version }. Anyone who allowed the old version is asked again in the window if this one asks to see more.
cli-hub-plugins-install-off = the plugin catalog is off. `agora hub plugins on` turns it on.
cli-hub-plugins-install-not-verified = the catalog has not been fetched under the key set now. Run `agora hub plugins update` first.
cli-hub-plugins-install-not-in-catalog = the catalog has no plugin { $id }. `agora hub plugins update` fetches its newest index.
cli-hub-plugins-install-installed = { $id } { $version } is installed already. `agora hub plugins upgrade { $id }` takes a newer version.
cli-hub-plugins-install-not-installed = { $id } is not installed. `agora hub plugins install { $id }` installs it.
cli-hub-plugins-install-not-newer = the catalog's { $id } ({ $offered }) is not newer than the one installed ({ $installed }).
cli-hub-plugins-install-fetch = its package { $reason }
cli-hub-plugins-install-size = its package does not have the size the signed index gives.
cli-hub-plugins-install-hash = its package does not have the SHA-256 the signed index gives: it was changed after the index was signed.
cli-hub-plugins-install-mismatch = its package's description says another { $field } than the signed index.
cli-hub-plugins-install-changed = the catalog or the plugins installed on this Agora changed while you were asked. Run the command again to see what it would install now.
cli-hub-ssh-started = Keeping SSH tunnels open to { $count } machine(s) from { $file }.
cli-hub-ssh-skipped = { $count } line(s) of { $file } were not understood and are ignored. Each line is `NAME DESTINATION [PORT]`.
cli-hub-ssh-none = No SSH machines yet. Add one with "agora hub ssh add NAME DESTINATION".
cli-hub-ssh-down-log = { $name }: { $why }
cli-hub-ssh-down = { $cause ->
        [port_held] down: port { $port } on that machine is still held, most likely by an earlier connection that was cut, or its SSH server does not allow port forwarding. Next try in { $seconds } s. An earlier connection ends by itself in time; ClientAliveInterval 15 and ClientAliveCountMax 3 in its sshd_config make that a minute.
        [signin_refused] down: the machine refused the sign-in with your SSH key. Next try in { $seconds } s.
        [host_key] down: the machine’s SSH host key is not in your known_hosts, or it changed. Sign in once with ssh yourself and check the key. Next try in { $seconds } s.
        [unreachable] down: the machine cannot be reached. Next try in { $seconds } s.
       *[other] down: ssh ended. Next try in { $seconds } s. Try the same destination with ssh yourself to see why.
    }
cli-hub-ssh-unguarded = { $why ->
        [account] { $name }: its SSH account runs no command, so a cut connection cannot free its port there by itself. The tunnel works as before. ClientAliveInterval 15 and ClientAliveCountMax 3 in that machine’s sshd_config do the same.
        [settings] { $name }: your SSH settings for it share one connection between sessions or set a command of their own, so your Agora leaves that connection alone. The tunnel works as before, but a cut connection may keep its port there for a while.
       *[unknown] { $name }: ssh did not say what your settings for it are (try ssh -G with the same destination). The tunnel works as before, but a cut connection may keep its port there for a while.
    }
cli-hub-ssh-bad = That machine cannot be added. The name needs letters, digits, "." "_" or "-" and must be new; the destination cannot start with "-" or contain spaces.
cli-hub-ssh-added = Added { $name } to { $file }. Restart your Agora to open its tunnel (the machine's host key must already be in your known_hosts). Then, on { $name }, copy your Agora’s CA ({ $ca }) and run: agora node enroll --hub wss://localhost:{ $port } --ca CA_FILE --code { $code } --id { $name }   (the code is valid for 10 minutes), then: agora node run --project PATH
cli-hub-ssh-unknown = No SSH machine named { $name }. Add it first with "agora hub ssh add NAME DESTINATION".
cli-hub-ssh-install-plan = Install the local service on { $name } ({ $destination }), version { $version }, from { $base }. Steps: check what is there, get the release binary (checked before use), enroll through the tunnel, run as a user service. Nothing needs root. Continue? [y/N]
cli-hub-ssh-install-key-unreadable = Cannot read the release key at { $path }.
cli-hub-ssh-install-unsigned-hint = Omit --unsigned to verify official releases with the built-in release key when no key is pinned.
cli-hub-ssh-install-cancelled = Nothing was changed.
cli-hub-ssh-install-check = 1/4 Checking the machine…
cli-hub-ssh-install-binary = 2/4 Getting and checking the release binary…
cli-hub-ssh-install-enroll = 3/4 Enrolling the local service (the tunnel must be up: your Agora has to be running)…
cli-hub-ssh-install-run = 4/4 Starting the local service…
cli-hub-ssh-install-done = Done: { $name } is enrolled and its local service runs as a { $service } user service. Requests for your OK there still need you to trust a device on { $name } ("agora node trust").
cli-hub-ssh-install-manual = { $name } is enrolled, but it has neither systemd nor launchd for user services. Start the local service there yourself, for example: { $command }
cli-hub-ssh-install-failed = Stopped at step "{ $step }" on { $name }: { $detail } Already done: { $done }. Nothing was rolled back.
cli-hub-ssh-install-release = the downloaded release
cli-update-current = Agora { $version } is the newest release.
cli-update-available = Agora { $version } is available (this is { $current }). Run "agora update" to install it.
cli-update-local-network = macOS may ask again whether Agora may use the local network: allow it (or turn `agora` on in System Settings > Privacy & Security > Local Network), then restart the local service once more. The local service that is running keeps failing to reach an Agora on another machine until it is restarted after you allow it; `agora status` says whether it is connected.
cli-update-namespaces-profile-moved = Confined agents no longer get namespaces of their own: the AppArmor profile that gives them those names { $named }, but this program is { $program }. Run the root step again, then restart the local service: `{ $command }`
cli-update-namespaces-profile-copy = Confined agents no longer get namespaces of their own: the AppArmor profile that gives them those names { $named }, but this program is { $program }, which you own, so no profile may name it. Put this release at the root-owned path the profile names, then make the local service run that program (for the login service, `{ $named } service install`) and restart it: `{ $command }`
cli-root-update-usage = Use the root-owned program with root-step setup UID ABSOLUTE-BASELINE-DIRECTORY [stable|preview], root-step verify, or root-step repair ABSOLUTE-BASELINE-DIRECTORY.
cli-root-update-program = Run this from the root-owned Agora program in /usr/libexec/agora-step.
cli-root-update-setup-complete = The Linux root updater is ready.
cli-root-update-repaired = Recorded the verified installed version { $version }.
cli-root-update-current = Version { $version } is already installed in the root-owned copy.
cli-root-update-would-install = The updater would install version { $version }.
cli-root-update-would-restart = Version { $version } is installed and the login services are waiting for a restart.
cli-root-update-refused = The root updater could not complete the request ({ $code }).
cli-root-update-queued = The root updater has version { $version } queued. Run agora doctor to check its progress.
cli-root-update-stuck = Version { $version } is queued for the root updater, but its watcher has stopped, so nothing installs it yet. An administrator can start the updater now with `sudo systemctl start agora-root-step.service`. Then run agora doctor.
cli-root-update-inbox-unwritable = The root updater inbox is unavailable (root_update.inbox_unwritable).
cli-root-update-submit-failed = The signed release could not be queued with the root updater.
cli-root-update-other-folder = The root updater was not asked: this machine's login services run the Agora folder { $folder }, and this update ran for { $home }. To have it install the release, run agora update again for { $folder } (without AGORA_HOME, or with it set to that folder); or do the step below.
cli-root-update-folder-unknown = The root updater was not asked: the Agora folder this machine's login services run cannot be read from their registration. Reinstall them with agora service install, then run agora update again; or do the step below.
doctor-root-update-current = The Linux root updater last completed version { $detail }.
doctor-root-update-applying = The Linux root updater is applying version { $detail }.
doctor-root-update-applying-stopped = The Linux root updater stopped before it finished applying version { $detail }. Run agora update --version { $detail } to queue it again.
doctor-root-update-applying-stopped-waiting = The Linux root updater stopped before it finished applying version { $detail }, and its submission still waits, so agora update cannot queue another. An administrator can start the updater again with sudo systemctl start agora-root-step.service, or restart the machine; it then takes that submission up.
doctor-root-update-restart-pending = Version { $detail } is installed and the login services still need a restart.
doctor-root-update-marker-blocked = The root updater could not claim the update marker ({ $detail }). Check the inbox and try the update again.
doctor-root-update-blocked = The root updater could not apply the release ({ $detail }).
doctor-root-update-inbox = The root updater inbox is unavailable to this account ({ $detail }). Use the manual administrator step.
doctor-root-update-status = The Linux root updater status is unavailable ({ $detail }).
cli-root-update-watcher-inactive = The root updater is paused or its watcher failed (root_update.watcher_inactive), so this release was not queued. An administrator can start the watcher with `sudo systemctl start agora-root-step.path`; then run agora update again. If the watcher does not start, run agora doctor.
doctor-root-update-stuck = A release waits for the Linux root updater, but its watcher has stopped ({ $detail }), so nothing installs it. An administrator can start the updater now with sudo systemctl start agora-root-step.service, and then the watcher with sudo systemctl start agora-root-step.path. If the watcher stops again with “Too many open files”, the system has no file watcher left for root (fs.inotify.max_user_instances).
doctor-root-update-watcher = The root updater watcher is inactive ({ $detail }), so the next release is not installed by itself. An administrator can start it with sudo systemctl start agora-root-step.path. If it stops again with “Too many open files”, the system has no file watcher left for root (fs.inotify.max_user_instances).
doctor-root-update-service-folder = The Agora folder the login services run cannot be read from their registration ({ $detail }), so agora update does not hand releases to the root updater. Reinstall them with agora service install.
doctor-host-events-unknown = In the last hour, agents in host mode here reported { $count ->
        [one] an event name
       *[other] { $count } event names
    } Agora does not know, counted once per agent run (the newest: { $detail }); each changed nothing. A newer version of the agent may use names this version of Agora does not know yet.
doctor-host-protocol = { $mode ->
    [host] { $detail } runs in host mode: its program reports its own state and takes its wake as a notification (protocol { $protocol }; the tool says { $version }).{ $standby ->
        [true] { " " }This host advertises support for starting a turn on wake.
       *[false] { "" }
    }
   *[screen] { $detail } runs on its screen rules and the typed wake: its program { $why ->
        [missing] was not found
        [failed] could not run the host check successfully or in time
        [too_long] answered the host check with too much output
        [not_json] did not answer the host check in the expected form
        [no_version] does not say a host protocol version (an older release)
       *[no_common_version] speaks no host protocol version this Agora speaks
    }.
}
doctor-second-name-stale = { $detail } beside this program is not this program (an earlier version's copy that was not renewed, or another program); agora works the same. If it is an earlier Agora's, delete it and run the installer again.
doctor-release-host = { $why ->
    [flag] Releases are looked for at { $detail } (set by --release-url).
    [env] Releases are looked for at { $detail } (set by the AGORA_RELEASE_URL variable).
    [file] Releases are looked for at { $detail } (set in the release-url file in the data folder).
   *[default] Releases are looked for at { $detail }; the one that names the newest version is used.
}
doctor-release-host-http = The release address { $detail } is not https: what it serves is still checked under the release key, but anyone on the way can see that this machine asks for releases, or keep it from getting one.
cli-root-update-busy = The root updater is processing a submission. Wait for it to finish before retrying this release.
cli-update-root-step = One step left: run this as administrator: `{ $command }`
cli-update-root-step-restart = Then restart the local service: `{ $command }`
cli-update-root-step-done = The copy the local service runs is already this version. Restart the local service to use it: `{ $command }`
cli-update-desktop-app = The Agora app on this machine ({ $app }) updates separately. If it is older than { $version }, install { $version }'s installer: { $url } (its .sha256 and .sig are beside it). `agora update` installs nothing there itself.
cli-update-desktop-app-older = The Agora app on this machine ({ $app }) is { $have } and updates separately. Install { $version }'s installer: { $url } (its .sha256 and .sig are beside it). `agora update` installs nothing there itself.
cli-update-manifest-older = The manifests folder holds { $file }, a changed older description of { $kind } (version { $from }; the new program has { $shipped } built in), and it still replaces the built-in one. If you did not change it on purpose, run `agora manifests set-aside { $kind }`.
cli-manifests-older = { $file } replaces the built-in { $kind } with an older description (version { $from }; this program has { $shipped }). `agora manifests set-aside { $kind }` renames it so the built-in one is used.
cli-manifests-older-none = No file in the manifests folder replaces a built-in agent description with an older one.
cli-manifests-set-aside = { $file } is now { $aside } and no longer read; the built-in description of { $kind } ({ $shipped }) is used. Nothing was deleted: rename it back to use it again.
cli-manifests-set-aside-none = The manifests folder has no older description of { $kind } that replaces the built-in one, so nothing was renamed.
cli-manifests-set-aside-failed = { $file } could not be renamed ({ $reason }); nothing was changed.
cli-update-done = Updated to Agora { $version }. Running agents keep going; restart the local service to use the new version (agora down, then agora; or restart its login service).
cli-update-second-name-made = { $file } was made: `wing` is a second name of this program, so `wing run` is `agora wing run`.
cli-update-second-name-not-made = The second name `wing` could not be made beside agora; agora works the same.
cli-update-second-name-not-renewed = { $file } could not be renewed with the update; agora works the same. To make it again, delete it and run the installer.
cli-update-second-name-stale = { $file } is not this program (an earlier version's copy that was not renewed, or another program), so the update left it as it is; agora works the same. If it is an earlier Agora's, delete it and run the installer again.
cli-update-hub-kept = This machine runs your Agora, so it also keeps release { $version } for your other machines: { $count } program(s), { $megabytes } MB on this disk, checked against its signed list. It keeps the newest three releases of each channel. Your other machines can update to it from the window.
cli-update-hub-keep-failed = This machine runs your Agora, but release { $version } could not be kept for your other machines ({ $reason }). To keep it, run `agora hub releases add { $version }` here.
cli-update-agent-list-refused = The list of agents to install that comes with Agora { $version } was not kept ({ $reason }); the list this machine had stays as it was.
cli-update-rules-list-refused = The signed update of how Agora reads agents' screens that comes with Agora { $version } was not kept ({ $reason }); this machine keeps the rules it had.
cli-update-running = An update is already running. Wait for it to finish, then try again.
cli-update-folder = The update folder could not be opened safely.
cli-update-space = The update needs { $megabytes } MB in { $dir }. Free some space there and try again.
cli-update-failed = The update did not happen: { $reason }
cli-update-check-failed = Could not check for updates. The newest release could not be found.
cli-update-check-folder = A local folder cannot report the newest release. Check `--release-url file://{ $folder }` and specify the release with `--version X.Y.Z`.
cli-update-release-not-found = The update did not happen: could not find the newest release.
cli-update-too-large = The program exceeds the size limit for this update. Nothing was changed.
cli-update-checksum = The download does not match its published checksum. Nothing was changed.
cli-update-signature = The download's signature is not valid for the pinned release key. Nothing was changed.
cli-update-not-published = No address has published this release yet. Nothing was changed.
cli-update-manifest = The release's signed list does not match this download. Nothing was changed.
cli-update-manifest-version = The release's signed list is for a different version than this download. Nothing was changed.
cli-update-manifest-channel = The release's signed list is for a different kind of release (stable or beta) than this download. Nothing was changed.
cli-update-manifest-target = The release's signed list has no program for this kind of computer. Nothing was changed.
cli-update-version-mismatch = The download does not say it is the version it was fetched as (it says: { $reason }), so it may be an older release under a newer name. Nothing was changed.
cli-update-version-unknown = The download did not say which version it is (it may not be an Agora program), so it was not installed. Nothing was changed.
cli-update-same = This is already Agora { $version }.
cli-update-available-named = Agora { $version } is available (this is { $current }). Run "agora update --version { $version }" to install it.
cli-update-older = Installing { $version }, which is older than this program ({ $current }), because it was asked for by name.
cli-update-keeper-older = { $count ->
    [one] 1 of the agents that run here keeps running, in an agent keeper from an earlier version (process { $pid }). After Agora restarts here, it may know that agent's state only from its screen.
   *[other] { $count } of the agents that run here keep running, in an agent keeper from an earlier version (process { $pid }). After Agora restarts here, it may know their state only from their screens.
} { $keepers ->
    [one] That keeper ends
   *[other] Each of those keepers ends
} by itself with the last agent it has. You need not do anything.
cli-update-keeper-unknown = { $count ->
    [one] 1 agent runs in an agent keeper that { $version } does not know. It keeps running, but { $version } cannot open its terminal, and "agora down --agents" of { $version } does not end it.
   *[other] { $count } agents run in an agent keeper that { $version } does not know. They keep running, but { $version } cannot open their terminals, and "agora down --agents" of { $version } does not end them.
} Install { $current } again to have { $count ->
    [one] it
   *[other] them
} back.
cli-update-needs-key = The release has to be signed: save its key as release-key in the Agora folder (or pass --release-key FILE), or accept a checksum only with --unsigned. Nothing was changed.
cli-update-host-refused = Not taken from { $host }, release { $version }: { $why ->
    [signature] its signature did not check out.
    [size] the program exceeds the size limit for this update.
    [checksum] a file did not match its checksum.
    [manifest] its signed list was refused.
    [absent] it has not published it (yet).
   *[fetch] it could not be fetched whole.
}
cli-update-host-skipped = Release { $version } could not be had whole and checked at any address that names it, so release { $next } is tried instead.
cli-release-key-missing = The release key file { $path } does not exist. Nothing was done.
cli-adapter-failed = The adapter was not installed: { $reason }
cli-adapter-no-registry = No registry is set. Pass --registry URL, or put its address in registry-url in the Agora data folder. Nothing was changed.
cli-adapter-no-key = The registry's root key is not pinned: save it as registry-root-key in the Agora folder (or pass --root-key FILE). Nothing was changed.
cli-adapter-exists = A manifest with this name is already in the manifests folder and was not installed from a registry. Nothing was changed.
cli-adapter-about = { $name } { $version }, published by { $publisher } (key { $key }), checksum { $hash }. It runs: { $command }
cli-adapter-ask-new = You have not installed anything from this publisher before. Install it? [y/N]
cli-adapter-ask-known = Install it? [y/N]
cli-adapter-declined = Nothing was installed.
cli-adapter-installed = Installed { $name } { $version }. It starts only when an agent of its kind is started.
cli-adapter-removed = Removed { $name }.
cli-adapter-not-installed = { $name } is not installed.
cli-adapter-current = { $name } { $version } is already the newest version in the registry.
cli-adapter-none = No adapters are installed.
cli-adapter-listed = { $name } { $version } (publisher { $publisher })
cli-adapter-listed-revoked = { $name } { $version } (publisher { $publisher }, revoked in the newest registry index: remove it or find a new publisher)

cli-project-identity = Project identity: { $id } (folder: { $path }). Share .agent-project.json with the other copies of this project.

cli-panel = Your Agora’s panel is open at { $url } on this machine. Open that address in a browser; no certificate is needed. Sign in with a code from "agora hub login" on your Agora machine, as from any browser. Press Ctrl+C to close it.
cli-panel-none = This machine is not enrolled with an Agora, so there is no panel to open. Enroll it first with "agora wing enroll".
cli-panel-link = This machine's Agora service address or certificate is unreadable. Enroll it again with "agora wing enroll".
cli-panel-port-taken = The panel's port { $port } is taken by another program. Close that program and run "agora panel" again; the port stays the same so that your sign-in and device are kept.
cli-panel-no-port = The panel could not open a port on this machine.
cli-panel-port-unsaved = The panel's port could not be saved, so the next "agora panel" may use another port, and your browser would treat it as a new device and ask you to sign in again. Check that the local service folder is writable.
cli-panel-unreachable = Your Agora does not answer from this machine, so there is no panel to open. The agents here keep running.
cli-panel-kept-off = macOS keeps `agora` off your local network, so your Agora cannot be reached and there is no panel to open. Allow `agora` in System Settings > Privacy & Security > Local Network, then run `agora panel` again. The agents here keep running.
cli-panel-untrusted = The certificate for your Agora is not from the certificate this machine was enrolled with, so the panel was not opened.
cli-panel-opened = Opened it in your browser.

# ADR-0062: plain `agora` (the front door), `agora web`, `agora status`, `agora down`.
frontdoor-welcome = Welcome to Agora. What should this machine do?
frontdoor-choice-here = 1) Start Agora here: your agents run on this machine and you open them from here
frontdoor-choice-alone = 2) Just this machine, alone
frontdoor-choice-join = 3) Join an Agora that runs on another machine
frontdoor-choose = Type 1, 2 or 3 and press Enter:
frontdoor-lan-question = Let other machines of yours connect? [y/N]
frontdoor-autostart-question = Start Agora when you log in? [Y/n]
frontdoor-autostart-later = Agora will not start by itself when you log in. `agora service install` sets that up whenever you want.
frontdoor-resume-question = Bring agents back by themselves after a restart? [Y/n]
frontdoor-resume-off = Agents will not come back by themselves after a restart; the window offers to bring each one back. `agora --resume auto --save` turns it on again.
frontdoor-resume-saved = Saved. Agora uses this choice when it starts on this machine. If it is already running, it keeps its current choice until `agora down`.
frontdoor-get-started = Agora is not set up on this machine yet. Run `agora` in a terminal and answer the setup questions. (Settings are kept in { $path }.)
frontdoor-set-up-by-hand = This machine already has an Agora started by hand ({ $path }). `agora` does not take it over yet: keep using `agora hub run` and `agora wing run`, or set AGORA_HOME to a new folder to let `agora` set one up there.
frontdoor-saved = Saved in { $path }.
frontdoor-bad-machine-file = Agora could not read the settings in { $path }. Keep a copy before making changes. Check that you can read the file and correct any mistakes, then run `agora` again.
frontdoor-not-set-up = Agora is not set up on this machine yet. Run `agora` first.
frontdoor-no-port = No free port was found from { $port } on.
frontdoor-windows-path = Windows could not start Agora. The service folder path is { $length } characters long. This Windows operation needs fewer than { $limit }. Use a shorter AGORA_HOME path.
frontdoor-failed = Agora could not start: { $reason }
frontdoor-lock-busy = Another process has held { $path } for more than 10 seconds (it may be stopped or hung), so Agora did not change what runs. Find it with `agora status`, or end it, and try again.
frontdoor-lock-unsafe = { $path } (or its folder) is a link, a second name of another file, or not a plain file or folder, so Agora did not use it. Remove it, and Agora makes a new one.
frontdoor-lock-not-yours = { $path } (or its folder) belongs to another user, so Agora did not use it. Remove it, or give it back to your user.
frontdoor-role-hub = Agora service
frontdoor-address-busy = { $addr } is in use. Free that port or choose another with `agora --listen 127.0.0.1:PORT` (replace PORT with a free port number).
cli-listen-address-busy = { $addr } is already in use. Check `agora status` or choose another port with `--listen` (for example, `--listen 127.0.0.1:7445`).
status-hub-busy = The Agora service is not running here. { $addr } is in use.
status-hub-manual = The Agora service started by hand is running at { $addr }.
status-hub-unverified = { $addr } is in use. It could be an Agora service started by hand or another program.
frontdoor-role-node = local service
frontdoor-role-standby = standby copy
frontdoor-starting = Starting the { $role }…
frontdoor-in-job = The { $role } could not leave the job of the terminal that started it, so it ends when that terminal closes. Start `agora` from a terminal outside that job (or a service) to keep it running.
frontdoor-not-ready = The { $role } did not start within { $seconds } s. What it wrote is in { $log }
frontdoor-node-still-starting = It is still starting. It may be waiting for a project folder that gives no answer, such as one on a network drive that is gone; then it goes on without that folder within a minute. `agora status` says when it runs.
frontdoor-not-linked = This machine did not connect to its Agora service within { $seconds } s. What it wrote is in { $log }
frontdoor-running = Agora is running on this machine. It keeps running when you close this window; `agora status` shows it, `agora down` stops it.
frontdoor-running-in-job = Agora is running on this machine for now, but it ends when the terminal that started it closes, as said above. `agora status` shows it, `agora down` stops it.
frontdoor-web-failed = Could not sign the browser in: { $reason }. Run `agora web` again; `agora status` shows whether Agora is running.
frontdoor-web-opened = Opened Agora in your browser, signed in.
frontdoor-web-url = Open this address in your browser to sign in (it works once, for 10 minutes; if it expired, run `agora web` again): { $url }
frontdoor-web-certificate = Your browser may warn about the certificate: Agora made its own for this computer. Go past the warning only for { $address }
frontdoor-desktop-opened = Opened the Agora app ({ $app }) on your Agora at { $hub }. If it shows its connect screen, check your Agora’s certificate fingerprint there: it must be { $fingerprint }. Press Connect if it is. An app that already has an Agora saved opens that one instead.
frontdoor-desktop-failed = Could not start the Agora app ({ $app }): { $reason }. Opening Agora in your browser instead.
frontdoor-desktop-missing = The Agora app is not installed on this machine. Get it for your system from { $url } (the installer beside each release). Opening Agora in your browser instead.
status-machine = This machine's Agora ({ $path }); interface: { $ui }
status-running = The { $role } is running (process { $pid }, version { $version })
status-running-supervised = The { $role } is running (process { $pid }, version { $version }; its supervisor is process { $supervisor })
status-login-none = No login service of Agora's own starts the { $role } on this machine (`agora service install` sets one up).
status-login-other-folder = The { $role }'s login service ("{ $name }") starts the Agora in { $folder }, not the one in { $home }.
status-running-other = The { $role } is running (it was not started by `agora`)
status-running-other-build = It still runs version { $running }, and the installed program is version { $installed }. It uses the installed one after a restart (`agora down`, then `agora`).
status-running-other-build-root = It still runs version { $running }, and the installed program is version { $installed }. Its login service runs the copy that the Linux root updater keeps, so a restart does not change the version. Run `agora doctor` to see how far the root updater is.
status-running-other-build-root-stuck = It still runs version { $running }, and the installed program is version { $installed }. The new version waits for the Linux root updater, but nothing starts it. An administrator can start it with `sudo systemctl start agora-root-step.service`; a restart of Agora does not change the version.
status-standby-not-started = Standby copy: not started yet.
status-standby-stopped = Standby copy: not running.
status-takeover-refused = Not ready to take over. { $reason ->
    [cli-takeover-standby-revoked] This machine was removed.
    [cli-takeover-standby-no-copy] There is no standby copy here.
    [cli-takeover-standby-diverged] The copy could not apply the last update.
    [cli-takeover-standby-broken] This machine cannot read or write the copy.
    [cli-takeover-standby-schema] Update Agora here to read this copy.
    [cli-takeover-standby-other-group] The copy belongs to a different Agora.
    [cli-takeover-standby-newer] A newer address is already saved here.
   *[other] This machine cannot confirm the state of the copy.
  }
status-takeover-no-commit = Not ready to take over. Wait for the first update to the copy.
status-takeover-address = Not ready to take over. No usable saved address here. Check `agora hub record` on the original machine.
status-takeover-signer = Not ready to take over. This machine refused an address because it does not trust the signing device. Verify its fingerprint first.
status-takeover-terminal = Not ready to take over. Sign in here as the owner with `agora tui --hub HOST:PORT --ca FILE --code CODE` and trust this terminal after checking its fingerprint.
status-takeover-trust = Not ready to take over. This machine cannot read its trust records.
status-takeover-link = Not ready to take over. This machine cannot read its connection details.
status-takeover-folder = Cannot take over automatically. The folder { $dir } is in use or unavailable. Leave it intact and check whether another machine has taken over. If a manual takeover is still needed, use --hub-dir DIR with a new, empty folder.
status-takeover-local = Ready to take over by hand if the original machine is lost. The copy will be checked during takeover and may lack recent changes.
status-takeover-behind = Ready to take over by hand if the original machine is lost. At last contact the copy was behind by at least { $count ->
    [one] 1 update.
   *[other] { $count } updates.
  }
status-takeover-unknown = Ready to take over by hand if the original machine is lost. The number of missing updates is unknown.
status-standby-following = Standby copy: following your Agora; position { $pos } committed { $seconds } s ago.
status-standby-following-first = Standby copy: connected { $seconds } s ago; nothing committed yet.
status-standby-down = Standby copy: not connected for { $seconds } s ({ $detail }); dialling again.
status-standby-refused = Standby copy: your Agora has not served it for { $seconds } s ({ $code }); the copy is kept, asked again every 10 minutes.
status-standby-revoked = Standby copy: your Agora said { $seconds } s ago that this machine was removed; the copy is kept in { $dir }. Remove it by hand if it should go.
status-standby-withdrawn = Standby copy: deleted { $seconds } s ago; the owner withdrew this machine's permission (signed by { $device }).
status-standby-diverged = Standby copy: it did not take what your Agora sent { $seconds } s ago ({ $detail }); asking again.
status-standby-copy-broken = Standby copy: it could not be read or written { $seconds } s ago, in { $dir }.
status-stopped = The { $role } is not running
status-hub-stepped-down = This machine stepped down and no longer serves requests. Your Agora moved to "{ $name }" (epoch { $epoch }).
status-hub = listens on { $addr }; data folder { $dir }
status-hub-next = listens on { $addr } now. From the next start: { $next }. Data folder: { $dir }
status-hub-configured = configured to listen on { $next } at the next start. Data folder: { $dir }
status-hub-raise-too-slow = Version { $version } was not kept: preparing your Agora's database for it was not finished within a minute. Nothing was lost, and the version before runs. A later version tries again.
status-hub-database-kept = The last update changed your Agora's database. The one from before is kept in { $path } for { $days ->
    [one] 1 more day
   *[other] { $days } more days
} and may still hold what was removed since.
status-hub-audit-counts = Command activity log since your Agora started { $since } min ago: retries { $delayed }; writes still missing { $lost }.
status-hub-audit-unknown = Activity log write counts: unknown (your Agora has not reported them yet, or its status file cannot be read).
# ADR-0086 Amendment E (t-3558 S1): automatic takeover is only watched, never acted on. "Would have" throughout: nothing paused.
status-hub-takeover-watch-none = Automatic takeover is off. Had it been on with these { $machines } machines, your Agora would not have paused in the last { $minutes } min; it hears { $heard } of { $machines } now. It hears this machine and each machine whose standby copy is running (`agora hub standby enable` on it); a machine that is only connected is not counted.
status-hub-takeover-watch = Automatic takeover is off. Had it been on with these { $machines } machines, your Agora would have paused { $lapses ->
    [one] once
   *[other] { $lapses } times
    } in the last { $minutes } min (the longest for { $longest } s, the last { $ago } min ago); it hears { $heard } of { $machines } now. It hears this machine and each machine whose standby copy is running (`agora hub standby enable` on it); a machine that is only connected is not counted.
status-hub-takeover-on = Automatic takeover is on: your Agora serves while it hears most of its machines, and it hears { $heard } of its { $machines } machines now. Of these, it hears this machine and each one whose standby copy is running; one that is only connected is not counted.
status-hub-takeover-paused = Your Agora is paused: automatic takeover is on, and it hears { $heard } of its { $machines } machines. Of these, it hears this machine and each one whose standby copy is running; one that is only connected is not counted. It serves windows and machines again once it hears { $need }, so that only one machine ever serves it. Paused for { $ago } min. Your agents keep running.
status-hub-record-offer-refused = Your last request to turn automatic takeover off from this machine was refused { $ago } min ago: { $reason }
status-standby-silences-none = Silences of 90 s or more from your Agora: none in the last { $minutes } min.
status-standby-silences = Silences of 90 s or more from your Agora: { $count } in the last { $minutes } min (the longest { $longest } s, the last ended { $ago } min ago).
status-standby-silences-ongoing = Silences of 90 s or more from your Agora: { $count } in the last { $minutes } min (the longest { $longest } s); one has gone on for { $seconds } s now.
status-node-linked = connected to { $hub } as { $id }
status-node-linked-elsewhere = this machine is set up for { $hub }. To use its new connection, run `agora down`, then `agora` on this machine.
status-node-not-linked = not connected to an Agora
status-node-connecting = not connected to { $hub } yet: the local service started and is still trying
status-node-link-unknown = connection to { $hub } is not known: the local service has not saved it, because it is an older version or cannot write to its disk
status-node-link-unreachable = not connected to { $hub }: this machine cannot reach it ({ $reason })
status-node-link-unreachable-macos = not connected to { $hub }: macOS is blocking the way to it ({ $reason }). Allow `agora` in System Settings > Privacy & Security > Local Network, then restart the local service once more.
status-node-link-not-permitted = not connected to { $hub }: this machine did not allow the connection ({ $reason })
status-node-link-not-permitted-macos = not connected to { $hub }: macOS did not allow the connection ({ $reason }). Allow `agora` in System Settings > Privacy & Security > Local Network, then restart the local service once more.
status-node-link-refused = not connected to { $hub }: nothing is listening at that address ({ $reason })
status-node-link-certificate = not connected to { $hub }: the certificate for your Agora is not trusted by this machine ({ $reason })
status-node-link-hub-refused = not connected to { $hub }: your Agora refused this machine (code { $reason })
status-node-link-machine-certificate = not connected to { $hub }: your Agora answered but does not accept this machine's certificate ({ $reason }). Join this machine again: on the machine running your Agora, run "agora hub code", then here run "agora wing enroll" with the new code.
status-node-link-closed = not connected to { $hub }: your Agora ended the connection; the local service is trying again
status-node-link-event-refused = not connected to { $hub }: your Agora could not keep update { $reason } from this machine, because it already holds a different one with that number. The local service waits up to an hour before it tries again; its agents keep running.
status-node-link-record-unreadable = not connected to { $hub }: this machine cannot read the file that says which Agora it follows, "hub-record" in its data folder ({ $reason }). Its agents keep running. Make the file readable for your user; the connection then comes back by itself.
status-node-link-record-not-set-aside = not connected to { $hub }: this machine belongs to another Agora now, and its earlier activity record, "events" in its data folder, could not be set aside ({ $reason }). Its agents keep running. Check that the disk has room and that the folder is writable for your user; the connection then comes back by itself.
status-node-link-other = not connected to { $hub }: { $reason }
status-agents = agents running: { $count }
status-holder-refused = this machine's agent keeper (process { $pid }) is too old and not used: { $count ->
    [one] the 1 agent it keeps runs
   *[other] the { $count } agents it keeps run
} on unseen until "agora down --agents"; { $beside ->
    [yes] new agents get a new keeper
   *[no] new agents run without a keeper meanwhile
}
status-node-not-answering = It does not answer right now. If this stays, run `agora doctor`.
status-agents-held = agents that keep running if you restart it: { $count }
status-agents-kept = agents still running without the local service: { $count } (`agora` brings them back, `agora down --agents` stops them)
status-message-tools-allowed = Claude Code agents here read and send messages without asking (`agora wing message-tools ask` takes it back)
status-log = log: { $log }
status-update-auto-on = updates itself from your Agora (update.auto = { $channel })
status-update-auto-off-channel = update.auto = { $auto } does nothing: it is not the channel the local service follows (update.channel), and it never switches channels
status-update-auto-off-supervisor = update.auto = { $auto } does nothing: the local service does not run under a service that restarts into an update; restart its service once (`agora down`, then `agora`)
status-update-auto-off-unreadable = update.auto does nothing: this machine’s policy file could not be read
status-hub-record = Saved address: epoch { $epoch }, record { $serial }, confirmed by your device { $device }
status-hub-record-conflict = refused a conflicting saved address: another record of epoch { $epoch }, record { $serial }, from device { $device } ({ $when }); this machine kept the one it had
status-hub-record-other-group = refused a saved address of another Agora (epoch { $epoch }, record { $serial }, from device { $device }, { $when })
status-hub-record-trust-file = refused your Agora’s record ({ $when }) because this machine cannot read its { $file } file, so it would not follow a move of your Agora to another machine until the file is fixed. In this machine’s data folder, fix or remove the damaged line (keep the others) or restore the file from a backup; never delete the whole file
status-hub-record-untrusted = refused your Agora’s record: it is signed by device { $device } ({ $when }), which this machine does not trust as one of your own devices, so it would not follow a move of your Agora to another machine. Run `agora wing trust --from-hub` here, compare the fingerprint it shows with "This device" in that browser, and answer y
status-notice-left-in-box = an older Agora typed a notice of waiting messages into the input box of { $agents } and never sent it, so no new notice reaches them: press Enter in each one's terminal, or clear the box
status-hub-record-not-reached = following your Agora of epoch { $epoch } ({ $name }), not reached yet: this machine refuses your Agora before it and keeps trying this one
status-update-auto-last-done = last update by itself: { $version }, { $hours ->
    [0] less than an hour ago
   *[other] { $hours } h ago
}
status-update-auto-last-put-back = its last update by itself, to { $version }, did not start and was put back ({ $hours ->
    [0] less than an hour ago
   *[other] { $hours } h ago
}); that release is not applied again
down-stopped = Stopped the { $role } (process { $pid }).
down-stopped-supervised = Stopped the { $role } and its supervisor (process { $pid }).
down-failed = Could not stop the { $role }: { $reason }
down-end-by-hand = If it stays that way, you can end process { $pid } yourself. Then start Agora again with `agora`.
down-still-running = it was still running 10 seconds after being asked to stop
down-lock-busy = The process ended, but another process has held { $path } for more than 10 seconds (it may be stopped or hung), so its old lock file stays: harmless, the next start replaces it. Find that process, or end it.
down-nothing = Nothing to stop: `agora` did not start anything that is still running.
down-agents-kept = { $count ->
    [one] 1 agent keeps running. `agora` brings it back; `agora down --agents` stops it.
   *[other] { $count } agents keep running. `agora` brings them back; `agora down --agents` stops them.
  }
down-agents-stopped = { $count ->
    [one] Stopped 1 agent.
   *[other] Stopped { $count } agents.
  }
down-holder = agents' keeper
down-holder-silent = The agents' keeper does not answer. Ending its agents directly.
down-holder-forced = Ended the agents' keeper.
down-holder-unproved = An agents' keeper answers in { $path }, but it could not be confirmed which process it is. It and its agents were left alone. Run agora and stop those agents there.
down-agent-ended = Ended agent { $agent } (process { $pid }).
down-agent-unproved = Sent nothing to agent { $agent }: it could not be confirmed that process { $pid } is still the one started for it. Its terminal closes with the keeper, so it may have ended. Look at that process, and end it yourself if it is the agent.
down-agent-running = Agent { $agent } (process { $pid }) is still running after being told to end.
down-agents-unknown = Which agents it keeps could not be read, so nothing was ended. You can end the keeper yourself (process { $pid }); on Linux and macOS its agents may go on running without it.
service-description = Starts the Agora { $role } when you log in (it keeps it running).
service-unsupported = Starting Agora when you log in is not available on this system yet. Start it with `agora` after logging in.
service-registering = Registering "{ $name }" to start the { $role } when you log in. It runs: { $command }
service-path-not-interactive = This was not run from a terminal, so the PATH the service got may lack folders your shell adds when it starts (for example in ~/.bashrc). An agent whose program is only in such a folder will show as not installed. Run `agora service install` again from a terminal, or add the folder to ~/.profile.
service-installed = The { $role } now starts when you log in ("{ $name }"), and it was started now.
service-already = The { $role } already starts when you log in ("{ $name }"); nothing changed. To register it anew, run `agora service remove` first.
service-already-other-folder = The { $role }'s login service ("{ $name }") starts the Agora in { $folder }, not the one in { $home }. Nothing was changed. To start this one when you log in instead, run `agora service remove`, then `agora service install`.
service-updated = The { $role }'s service ("{ $name }") was set up with older settings; its file is updated. The running service keeps the old settings until you restart it: `systemctl --user restart { $name }`.
service-installed-running = The { $role } now starts when you log in ("{ $name }"). It runs already (process { $pid }), so it was not started again.
service-installed-not-started = The { $role } now starts when you log in ("{ $name }"), but it could not be started now: { $reason }. `agora` starts it.
service-bad-path = "{ $path }" cannot go into the login entry: it contains `%` (the system would read it as a variable) or characters it cannot carry. Move Agora or its folder to a plain path.
supervise-log-link = The log { $log } (or its folder) is a link, a second name of another file, or not a plain file of yours, so the supervisor does not write to it. Remove it, and `agora` makes a new one.
service-install-failed = Could not register "{ $name }": { $reason }
service-removed = "{ $name }" is removed: the { $role } no longer starts when you log in.
service-removing-other-folder = "{ $name }" starts the Agora in { $folder }, not the one in { $home }. It is removed now; if it runs that Agora, that one stops. The { $role } in { $home } is left as it is.
service-none = The { $role } was not set to start when you log in.
service-remove-failed = Could not remove "{ $name }": { $reason }
service-status-installed = The { $role } starts when you log in ("{ $name }").
service-status-other-folder = It starts the Agora in { $folder }, not the one in { $home }.
service-status-disabled = The { $role } is set to start when you log in ("{ $name }"), but that is turned off in this system's settings.
service-status-not-installed = The { $role } does not start by itself when you log in (`agora service install` sets that up).
service-status-failed = Could not read "{ $name }": { $reason }
service-status-running = running now (process { $pid })
service-status-stopped = not running now
service-unavailable = Starting Agora when you log in is not available on this machine: on Linux it needs systemd's per-user services (`systemctl`), which were not found; on macOS it needs your login session (log in at the screen; SSH alone is not enough). Start it with `agora` after logging in.
service-no-user-manager = Could not reach your user's service manager for "{ $name }": this session has no systemd user bus (for example `su`, or an SSH session while your user manager is not running), or on macOS no login session (an SSH session while you are not logged in at the screen). Log in on this machine and try again; nothing was changed.
service-setup-no-manager = This session cannot set up automatic startup. Agora is running now, but you will need to run `agora` when you log in.
service-in-the-way = { $path } is a link or not a plain file, so Agora does not replace it. If it is not yours to keep, remove it and try again.
service-bad-path-control = "{ $path }" cannot go into the login entry: it contains a line break or another control character. Move Agora or its folder to a plain path.
service-bad-path-relative = "{ $path }" cannot go into the login entry: it is not a full path. Run Agora by its full path, or name its folder with a full path.
service-not-ours = "{ $name }" is already set up on this machine, but not by Agora ({ $path }), so Agora leaves it exactly as it is: it neither replaces, stops nor removes it. To let Agora set it up, remove or rename that one yourself first.
service-root = `agora service` sets up a login service for your own user, so it does not run as root (with `sudo`). Run it as yourself, without `sudo`; nothing was changed.
service-no-config-folder = There is no folder for your login services: neither XDG_CONFIG_HOME nor HOME names a full path. Set HOME and try again; nothing was changed.
service-not-loaded = After reloading, systemd did not find "{ $name }" at { $path }; it reads its user units from another folder (its own XDG_CONFIG_HOME). Nothing was registered.
service-overridden = "{ $name }" would not run only what Agora wrote: systemd also reads { $paths }, which can change what it runs. Nothing was registered. Remove or move those files yourself if you do not need them, and try again.
service-drop-ins-left = These files that change "{ $name }" were not written by Agora and are left as they are: { $paths }
service-bad-path-backslash = "{ $path }" cannot go into the login entry: a folder with a backslash (\) cannot be written safely into a systemd unit. Move Agora's folder to a path without one.
service-bad-program = "{ $path }" cannot be started by systemd: the program's path contains a quote or a backslash. Move Agora to a path without one.
service-turned-off-in-settings = "{ $name }" is turned off in System Settings > General > Login Items & Extensions ("Allow in the Background"), and only you can turn it on there. Turn it on, then run `agora service install` again; nothing was changed.
service-was-off = The { $role } was set up to start when you log in ("{ $name }") but that was turned off; turning it on again.
service-already-overridden = The { $role } is set up to start when you log in ("{ $name }"), but systemd also reads { $paths }, which can change what it runs. Nothing was changed; remove or move those files yourself if you do not need them.
service-status-overridden = systemd also reads { $paths } for it, which can change what it runs
service-linger-hint = This starts Agora when you log in. To start it at boot without logging in, run `loginctl enable-linger` yourself; Agora did not do that.
supervise-not-bound = The { $role } is not started: this system did not let it be tied to its supervisor, so `agora down` could not stop it. Start it by hand ({ $role_id ->
    [hub] `agora hub run`
    [node] `agora wing run`
   *[standby] `agora hub standby run`
}) or report this.
supervise-stop-request = Supervisor: asked to stop; the { $role } was stopped with it.
supervise-stopped = Supervisor: the { $role } stopped (exit code 0); it is not started again.
supervise-already-running = Supervisor: the { $role } already runs here (it was not started by this supervisor), so another one is not started.
supervise-lost-lock = Supervisor: the { $role }'s lock no longer names this supervisor (`agora down` ran, or another took over), so the { $role } is not started again.
supervise-lock-held = Another process (process { $pid }) already looks after the { $role } on this Agora folder; this supervisor ends.
supervise-standby-not-listed = This machine no longer keeps a standby copy (`agora hub standby disable`), so the standby is not started. Remove its login service with `agora service remove` if one is left.
status-restarting = The { $role } is not running: it crashed ({ $end }) and its supervisor (process { $pid }) starts it again shortly (restart { $count } of { $max }).
status-waiting-space = The { $role } is not running: it waits for free space on its disk. Its supervisor (process { $pid }) looks every minute and starts it once there is room.
status-restarts = { $count ->
    [one] restarted once in the last { $window } minutes
   *[other] restarted { $count } times in the last { $window } minutes
  }; the last crash: { $end }, { $minutes ->
    [0] less than a minute ago
   *[other] { $minutes } min ago
  }
status-gave-up = The { $role } crashed again after { $max } restarts and was not started again ({ $end }, { $minutes ->
    [0] less than a minute ago
   *[other] { $minutes } min ago
  }). Its log says why; `agora` starts it again.
status-refused = The { $role } ended right after starting ({ $end }, { $minutes ->
    [0] less than a minute ago
   *[other] { $minutes } min ago
  }), so it was not started again. Its log says why; `agora` tries again.
supervise-end-code = exit code { $code }
supervise-end-signal = signal { $signal }
supervise-refused = Supervisor: the { $role } ended { $seconds } s after starting ({ $end }), too soon to be a crash, so it is not started again. The reason is above.
supervise-restarting = Supervisor: the { $role } ended after { $seconds } s ({ $end }); starting it again in { $wait } s (restart { $count } of { $max } in { $minutes } minutes).
supervise-gave-up = Supervisor: the { $role } ended again ({ $end }) after { $max } restarts in { $minutes } minutes; giving up. `agora` starts it again.
supervise-no-space = Supervisor: the { $role } cannot run while its disk is full. It is not started again until there is room; that is looked at every minute.
supervise-space-again = Supervisor: there is room on the disk again; starting the { $role } now.
supervise-update-restart = Supervisor: the { $role } put release { $version } in place and ended to start it; starting it again now.
supervise-updated = Supervisor: the { $role } of release { $version } started; the update is done.
supervise-put-back = Supervisor: the { $role } of release { $version } did not start in time; the previous program was put back and starts again. That release is not applied here again.
supervise-went-back = Supervisor: the { $role } of release { $version } was ended because your Agora went back from that release; the program now on disk starts again at once.
supervise-asked-restart = Supervisor: the { $role } asked to restart as it is (from the window); it starts again at once.
supervise-handoff-lost = The { $role } was stopped while its supervisor was starting (`agora down` ran), so it is not started.
cli-node-policy-unreadable = node.policy_not_understood: the policy file cannot be read, so no agent may start without asking until it can.
cli-node-policy-not-understood-named = node.policy_not_understood: the policy file has a line the local service does not understand (line { $number }: { $name }), so no agent may start without asking until it is fixed.
cli-node-policy-not-understood-line = node.policy_not_understood: the policy file has a line the local service does not understand (line { $number }), so no agent may start without asking until it is fixed.
cli-version = Agora { $version }
cli-machines-none = Your Agora shows no machine.
cli-machines-none-old = No machine is old: every machine was seen in the last 24 hours.
cli-machine-line = { $id } · { $state ->
    [online] online
    [old] old, last seen { $seen }
   *[other] offline, last seen { $seen }
}
cli-machine-named = { $id } · shown as "{ $name }"
cli-machine-cert-soon = { $id } · its certificate ends on { $date }{ $days ->
    [0] , today
    [1] , in one day
   *[other] , in { $days } days
}. It renews itself while it is connected; if it does not, run "agora doctor" on that machine, or join it again: "agora hub code" here, then "agora node enroll" on that machine.
cli-machine-cert-expired = { $id } · its certificate ended on { $date }, so it cannot connect. Join it again: "agora hub code" here, then "agora node enroll" on that machine.
cli-machine-unknown = Your Agora shows no machine named { $id }.
cli-machines-question = Forget these machines? They leave every window; one that connects again comes back. [y/N]
cli-machines-question-refuse = Forget these machines and refuse them if they connect again? Each would need a new join code. [y/N]
cli-machines-declined = Nothing was forgotten.
cli-machines-not-asked = Nothing was forgotten: this terminal cannot answer. Run it in a terminal, or add --yes.
cli-machines-hub-unreachable = The running Agora service could not be reached from its folder ({ $reason }). Machines are forgotten by the running Agora service; start it with "agora" or "agora hub run".
cli-machine-forgotten = { $id } is forgotten.
cli-machine-not-forgotten = { $id } was not forgotten ({ $code }).
cli-machine-renamed = { $id } is now shown as "{ $name }". Its id stays { $id }.
cli-machine-name-cleared = { $id } is shown by its host name again.
cli-machine-not-renamed = { $id } was not renamed ({ $code }).
cli-folder-line = { $id } · { $path }
cli-folders-none = Your Agora knows no folders of its machines yet.
cli-folder-unknown = Your Agora knows no folder { $path } on that machine. "agora hub folders --machine ID" lists the ones it knows.
cli-folders-question = Forget this folder? It leaves the known folders in every window; the machine's files are untouched, and it is listed again when its machine reports it. [y/N]
cli-folders-declined = Nothing was forgotten.
cli-folders-not-asked = Nothing was forgotten: this terminal cannot answer. Run it in a terminal, or add --yes.
cli-folders-hub-unreachable = The running Agora service could not be reached from its folder ({ $reason }). Folders are forgotten by the running Agora service; start it with "agora" or "agora hub run".
cli-folder-forgotten = { $path } on { $id } is forgotten.
cli-folder-not-forgotten = { $path } on { $id } was not forgotten ({ $code }). A folder an agent runs in is kept.

cli-metrics-token-created = Metrics token { $name }: { $token }  It is shown only now. It can read `/api/metrics` and nothing else (start your Agora with --metrics); `agora hub metrics-token revoke { $name }` ends it.
cli-metrics-token-bad-name = A token name has 1 to 64 letters, digits, dots, dashes or underscores.
cli-metrics-token-exists = A metrics token called { $name } already exists. Revoke it first, or pick another name.
cli-metrics-token-none = No metrics tokens yet. Make one with `agora hub metrics-token create NAME`.
cli-metrics-token-line = { $name } · made { $created } · last used { $used } · expires { $expires }{ $state }
cli-metrics-token-never-used = never
cli-metrics-token-no-expiry = never
cli-metrics-token-state-revoked = {" "}· revoked
cli-metrics-token-state-expired = {" "}· expired
cli-metrics-token-revoked = Metrics token { $name } is revoked. It fails at its next use.
cli-metrics-token-unknown = There is no live metrics token called { $name }.
doctor-credential = { $detail } receives { $names } from the local service when it starts (a stored secret, else the environment of the command that ran this check; the local service’s own environment may differ). Names only; this check does not know whether that login works.
doctor-credential-none-open = No separate credential is stored for { $detail }: it uses the login it keeps itself on this machine. If it says it is not logged in, make a token for it and run: agora wing secret set { $name }, then add the line "credentials.{ $detail } = { $name }" to this machine’s policy.
doctor-credential-none = No credential found for { $detail }: the local service has nothing to give it. If it says it is not logged in (a confined agent cannot see a login kept in a Keychain), make a token for it and run: agora wing secret set { $name }, then add the line "credentials.{ $detail } = { $name }" to this machine’s policy.
doctor-credential-unlisted = A value for { $names } exists on this machine, but no "credentials.{ $detail }" line in the policy lets { $detail } receive it, so it is not passed. Other agents never get it either.
doctor-credential-refused = The policy lists { $names } for { $detail }, which its description does not declare: they are not passed.
doctor-credential-environment = { $detail } gets { $names } in its environment, not on a private pipe, because a description of { $detail } in this machine's manifests folder replaces the shipped one and does not say it reads one. Other programs of this user can read an environment: remove that file, or add its credential_fd_env line, to pass it on a pipe again.
doctor-credential-one-pipe = The policy lists more than one login for { $detail } that it reads from a private pipe. An agent gets one, the one { $detail } itself takes when it has several: { $name } on the pipe, and { $names } nowhere. To give it another, leave { $name } out of "credentials.{ $detail }".
doctor-credential-malformed = The "credentials.{ $detail }" line in the policy is malformed (plain names, separated by commas, no values): nothing is passed to { $detail }.
cli-account-none = No agent account is made on this machine.
cli-account-line = { $id }  { $kind }  { $label }{ $chosen ->
        [yes] {"  "}(used for { $kind })
       *[other] {""}
    }
cli-account-added = Made account { $id } for { $kind }, with a folder of its own on this machine. Sign it in with agora wing account login { $id }, then choose it with agora wing account use { $kind } { $id }.
cli-account-chosen = { $kind } agents on this machine now start with account { $id }. Agents already running keep what they started with.
cli-account-default = { $kind } agents on this machine now start with their ordinary settings again. Agents already running keep what they started with.
cli-account-trusted = Account { $id } ({ $kind }) may be used again by an agent confined less strictly than before, or not at all. A confined agent may have written settings, hooks or plugins into its folder that such an agent will obey: do this only if you trust them.
cli-account-removed = Removed account { $id } and its folder. A sign-in it held with the provider is not revoked: do that with the provider.
cli-account-status = Account { $id }: { $status ->
        [ready] signed in.
        [needs_login] not signed in. Run agora wing account login { $id }.
        [unknown] could not be checked (its check did not answer in time or did not start).
       *[unavailable] this kind has no way to check it.
    }
cli-account-remove-needs-node = The local service is not answering, so it cannot say whether an agent still uses the account. Start it (agora) and try again.
cli-account-agent-uses = Agent { $agent } ({ $kind }) started with that account and is running or waiting to be resumed on this machine. Stop or close it first.
cli-account-kind-running = A { $kind } agent is running or waiting to be resumed on this machine and may use that account. Stop or close the { $kind } agents first.
cli-account-invalid = That is not a usable agent kind or label: a kind is one word (letters, digits, - _ .), a label is one line of at most 64 characters.
cli-account-not-found = No such account here (or it is not for that kind). agora wing account list shows them.
cli-account-too-many = This machine already has 64 accounts. Remove one first.
cli-account-in-use = That account is the one its kind starts with. Choose another, or none (agora wing account use KIND default), then remove it.
cli-account-failed = The accounts could not be read or written here. Check that the local service’s data folder is yours and can be written.
cli-account-held = The folder of that account is in use, or may not be changed here, so nothing was removed. Close the programs that have a file in it open, then try again.
cli-account-left = The account is removed, but some of its files could not be deleted. The local service tries again each time it starts; agora doctor names the folder while it is there.
cli-account-no-isolation = { $kind } cannot keep an account's settings apart on this machine (its description names no folder variable), so no account can be made or used for it.
cli-account-missing = The folder of account { $id } is gone. Remove the account, or make a new one.
cli-account-no-login = { $kind } has no sign-in command in its description. Start the agent with this account and sign in there.
cli-account-login-failed = The sign-in of { $kind } did not finish. Nothing else was changed.
cli-secret-prompt = Value of { $name } (not shown):
cli-secret-set = Stored { $name } on this machine. The value stays here: it is never sent to your Agora. To let an agent kind receive it, add a line "credentials.KIND = { $name }" to this machine’s policy and restart the local service.
cli-secret-removed = Removed { $name }.
cli-secret-not-found = No secret named { $name } is stored here.
cli-secret-none = No secret is stored on this machine.
cli-secret-unreadable = The folder of stored secrets cannot be read, so its names cannot be shown: { $folder }. Check that it is yours and that you can open it. Until then, an agent that could reach it is not started.
cli-secret-name = { $name }
cli-secret-bad-name = That is not a usable name: use letters, digits and underscores only, not starting with a digit, and not a name the system or Agora uses.
cli-secret-bad-value = The value must be one line of at most 8192 bytes, with no control characters. Nothing was stored.
cli-secret-failed = The secret could not be stored or read here. Check that the local service’s data folder is yours and can be written.
cli-history-purged = Removed the chat history this machine kept for its agents.
cli-history-purge-failed = The chat history could not be removed. Check that the local service’s data folder is yours and can be written.
cli-secret-name-collides = A secret whose name differs only in capital letters is already stored. Use that exact name, or remove it first.

# ADR-0065: `agora pair` on the hub and `agora join` on the new machine.
pair-no-hub = Your Agora is not running from { $dir }. Start it with `agora` (or `agora hub run`), then run this again on the machine that runs it.
pair-hub-unreachable = Your Agora did not answer ({ $reason }). Is it running? Start it with `agora` or `agora hub run`.
pair-minutes-usage = --minutes takes a number from 1 to { $max }.
pair-opened = Your Agora is open for new machines for { $minutes ->
    [one] 1 minute
   *[other] { $minutes } minutes
}.
pair-open-next = On the new machine, run `agora join { $address }`. The new machine shows a number, and this screen shows one too: approve only if they are the same.
pair-open-also = If that does not reach this computer from the new machine, your Agora also answers at: { $addresses }.
pair-open-next-name = On the new machine, run `agora join { $address }`, if that name leads to this computer from there: the certificate for your Agora names it, but your network decides where it leads. The new machine shows a number, and this screen shows one too: approve only if they are the same.
pair-open-names = These names are in the certificate for your Agora and may also reach it, if your network resolves them to this computer: { $names }.
pair-open-next-elsewhere = On the new machine, run `agora join { $address }`, if that address leads to this computer from there: the certificate for your Agora names it, but no interface of this computer has it now, so it may be an old address, or one that leads here through your network. The new machine shows a number, and this screen shows one too: approve only if they are the same.
pair-open-elsewhere = The certificate for your Agora also names these addresses, which are not on this computer's interfaces now: { $addresses }. One may be an old address, or lead here through your network.
pair-open-local-only = This Agora listens on this computer only ({ $listen }), so another machine cannot reach it. To let your other machines join, make it listen on this computer's address on your network: run `agora --listen { $lan }`, then `agora down` and `agora` (an Agora you started with `agora hub run` takes the same `--listen`), then `agora pair open` again. `0.0.0.0:{ $port }` instead listens on every IPv4 interface of this computer, a public one too if it has one: anyone who can reach it can try to connect (a new machine still needs your confirmation and the number).
pair-open-local-only-several = This Agora listens on this computer only ({ $listen }), so another machine cannot reach it. To let your other machines join, make it listen on this computer's address on the network they are on. This computer has several addresses: { $lans }. Run `agora --listen ADDRESS:{ $port }` with the one on that network, then `agora down` and `agora` (an Agora you started with `agora hub run` takes the same `--listen`), then `agora pair open` again. `0.0.0.0:{ $port }` instead listens on every IPv4 interface of this computer, a public one too if it has one: anyone who can reach it can try to connect (a new machine still needs your confirmation and the number).
pair-open-local-only-no-lan = This Agora listens on this computer only ({ $listen }), so another machine cannot reach it. To let your other machines join, make it listen on this computer's address on your network (ADDRESS): run `agora --listen ADDRESS:{ $port }`, then `agora down` and `agora` (an Agora you started with `agora hub run` takes the same `--listen`), then `agora pair open` again. `0.0.0.0:{ $port }` instead listens on every IPv4 interface of this computer, a public one too if it has one: anyone who can reach it can try to connect (a new machine still needs your confirmation and the number).
pair-open-local-join = Another Agora on this same computer can join now: run `agora join { $address }` there. It shows a number, and this screen shows one too: approve only if they are the same.
pair-open-no-address = The certificate for your Agora names no address another machine can dial yet. Check the address set with `agora --listen ADDRESS:PORT`. If you start the service with `agora hub run`, add `--name ADDRESS` to that command. After restarting, run `agora pair open` again.
pair-open-waiting = Waiting for a machine. Leave with Ctrl+C: your Agora stays open until its time is up, or until you run `agora pair close`.
pair-status-open = Open for new machines. It closes in { $minutes ->
    [one] 1 minute
   *[other] { $minutes } minutes
}.
pair-status-closed = Closed to new machines. Run `agora pair open` to let one join.
pair-status-waiting = { $count ->
    [one] One machine is waiting for your answer.
   *[other] { $count } machines are waiting for your answer.
}
pair-closed-now = Your Agora is closed to new machines.
pair-closed-after = Your Agora is closed to new machines again. Run `agora pair open` to add another.
pair-reopened-elsewhere = Your Agora was opened for new machines again somewhere else (it closes in { $minutes ->
    [one] 1 minute
   *[other] { $minutes } minutes
}), so this screen leaves it open. Run `agora pair close` to close it.
pair-status-unknown = Could not tell whether your Agora is still open to new machines ({ $reason }), so nothing was closed from here. Run `agora pair status` to see, and `agora pair close` to close it.
pair-time-up = The time you gave is up. Your Agora is closed to new machines.
pair-needs-terminal = Approving a machine needs you at a terminal: `agora pair open` reads your answer from the keyboard only, never from a pipe or a script. Run it in a terminal window. Nothing was opened.
pair-too-fast = That key came too soon after the question to be an answer. Read the question, then try again.
pair-input-ended = No answer can be typed here, so your Agora stays open for its time; a machine that asks waits for you in a window, or run `agora pair close`.
pair-card = New machine "{ $name }" ({ $os }, { $address }) wants to join. Number { $number }.
pair-card-ask = Is it the same number on that machine? Approve it? [y/N]
pair-card-ended = "{ $name }" is no longer asking (it stopped, ran out of time, or your Agora was closed to new machines), so there is nothing to answer.
pair-card-approved-elsewhere = Answered in a window: "{ $name }" was approved and is joining.
pair-card-denied-elsewhere = Answered in a window: "{ $name }" was denied. Nothing was given to that machine.
pair-card-next = ---- The last request ended without your answer here. A different machine is asking now: read its name and number before you answer. ----
pair-next-too-fast = That key came before you could read the new request, so it was ignored with everything typed before it. Wait two seconds, look at the name and number above, then answer.
pair-approved = Approved. "{ $name }" is joining.
pair-denied-now = Denied. Nothing was given to that machine.
pair-replace-ask = A machine named "{ $name }" has already joined. Replace it? The old one loses its access. [y/N]
pair-left-waiting = Not replaced. The request stays open on your Agora until its time is up.

join-help = To join an Agora that runs on another machine, run `agora pair open` on that machine, then run `agora join` here: it finds your Agora by itself. If it cannot, give your Agora’s address: `agora join 192.168.1.20:7443`.
join-looking = Looking for an Agora that is open for new machines...
join-found-ask = Found your Agora "{ $name }" at { $address }. Its fingerprint is { $fingerprint }. Compare it with what `agora pair open` shows on your Agora: if it is not exactly the same, answer no. Is it the same?  [y/N]
pair-fingerprint = This Agora's fingerprint is { $fingerprint }. A machine that finds this Agora by itself shows this and asks the person to compare it.
join-search-refused-macos = This Mac did not let `agora` look for an Agora on the local network (macOS answers every search with "no route"). Allow `agora` in System Settings > Privacy & Security > Local Network, then run `agora join` again. Or give your Agora’s address: `agora join 192.168.1.20:7443`.
join-search-refused = This machine refused to send the search for an Agora to the local network (a firewall or a system policy). Allow `agora` to send to the local network, then run `agora join` again. Or give your Agora’s address: `agora join 192.168.1.20:7443`.
join-none-found = No Agora service that is open for new machines answered. On the machine running your Agora, run `agora pair open` (an Agora can only be found while it is open), then run `agora join` here again. Or give its address: `agora join 192.168.1.20:7443`. Some networks do not carry this kind of search; the address always works.
join-found-list-head = More than one Agora service is open for new machines. Compare these fingerprints with what `agora pair open` shows on your Agora you mean:
join-found-item = { $n }) "{ $name }" at { $address }, fingerprint { $fingerprint }
join-which = Which one has the same fingerprint? Type its number (1 to { $count }), or press Enter to stop:
join-found-note = Looking was only a way to find an address. This machine will join only an Agora whose certificate authority has the fingerprint you confirmed, and the number below must be the same as the one on your Agora’s screen before you approve.
join-nothing-chosen = Nothing was chosen. Nothing was saved.
join-connecting = Connecting to { $address }...
join-number = Number { $number }. Approve this machine on your Agora: your Agora shows the same number. Waiting for the owner...
join-done = Joined. This machine is "{ $id }". The certificate authority fingerprint for your Agora (SHA-256) is { $fingerprint }; the owner can check it with `agora hub fingerprint`.
join-start = Start this machine with `agora`; it connects to your Agora by itself.
join-start-asks = Start this machine with `agora`; it connects to your Agora by itself. The first time, it asks whether to start when you log in, so this machine is back after a restart.
join-restart = Agora is already running on this machine. To use its new connection, run `agora down`, then `agora` here.
join-already = This machine has already joined an Agora (see { $dir }). To join another one, run `agora join ADDRESS --replace`.
join-kept-newer = While this machine waited for confirmation it was enrolled with the same Agora service under the same name again ("{ $id }"). That newer certificate is kept: the one this join got is no longer valid. Nothing was changed.
join-kept-unsure = While this machine waited for confirmation it was enrolled with the same Agora service under the same name again ("{ $id }"), in the same second as this join. Which certificate your Agora kept cannot be told, so the link that was there is kept and nothing was changed. If this machine does not connect, run the join again with --replace.
join-bad-address = That is not an address this machine can use. Give your Agora’s address like 192.168.1.20:7443 or hub.example.
join-no-key = This machine could not make its key.
join-pair-expired = Time ran out before the owner could confirm the pairing. If pairing has closed, ask the owner to run `agora pair open`. Run `agora join` again and compare the new numbers.
join-unreachable = Could not reach your Agora at { $address } ({ $reason }). Check the address and run `agora status` on that machine. Nothing was saved.
join-dial-refused-macos = Could not reach your Agora at { $address }: macOS answered "{ $reason }". If the machine running your Agora is on and your Agora is running, this Mac has not let `agora` reach the local network: allow `agora` in System Settings > Privacy & Security > Local Network, then run `agora join` again. Nothing was saved.
join-dial-refused = This machine refused the connection to your Agora at { $address } ({ $reason }): a firewall rule or a system policy. Allow `agora` to connect to it, then run `agora join` again. Nothing was saved.
join-tls13-required = Your Agora at { $address } only offers an old kind of secure connection, so this machine will not join it. Nothing was saved.
join-tls-failed = The secure connection to { $address } could not be set up ({ $reason }). Nothing was saved.
join-timeout-answer = Your Agora did not answer in time. Nothing was saved.
join-timeout-decision = Nobody approved this machine in time. Nothing was saved. Ask the owner to run `agora pair open`, then try again.
join-denied = The owner said no. Nothing was saved.
join-closed = Your Agora ended the conversation before it answered. Nothing was saved.
join-unexpected = Your Agora answered in a way this machine does not accept. Nothing was saved.
join-name-hint = The certificate for your Agora has to name the address you typed. Ask the owner to start your Agora with `--name { $name }`.
join-certificate-invalid = What your Agora sent did not check out ({ $what }). Nothing was saved.
join-store-failed = The result could not be saved: { $reason }. Put that right, then join again: the owner has to approve this machine once more.
join-settings-unsaved = This machine's settings could not be saved. Run `agora` to set it up.
frontdoor-join-address = Your Agora’s address (like 192.168.1.20:7443; Enter if you do not have it):

# ADR-0067 rung 3: reaching the hub from outside this machine (`agora remote`).
remote-password_required = No way in from outside is turned on without a screen password. Set one first with `agora password set`, then run this again.
remote-password_in_use = The screen password protects a way in from outside this machine, so it stays. Turn that off first with `agora remote off` (and start your Agora on a local address if it listens on a public one), then clear the password.
remote-tailscale_missing = Tailscale is not installed on this machine (there is no `tailscale` command). Install it from tailscale.com, sign in with `tailscale up`, then run this again.
remote-tailscale_logged_out = Tailscale is installed but this machine is not signed in to your tailnet. Run `tailscale up`, then run this again.
remote-tailscale_timeout = Tailscale did not answer in time. If it printed a link asking you to allow HTTPS for your tailnet, open it once, then run this again.
remote-tailscale_unreadable = Tailscale's answer could not be used ({ $reason }). Nothing was changed except what is listed above. Check that `tailscale status` works and that MagicDNS is turned on for your tailnet.
remote-tailscale_not_operator = Tailscale lets only root or its operator change `tailscale serve`, and this user is neither. Run `sudo tailscale set --operator={ $user }` once, then run this command again. Nothing was changed except what is listed above.
remote-serve_port_in_use = Tailscale already serves something of yours on HTTPS port { $port }, so Agora leaves it alone. Choose another port with `--port N`.
remote-names-added = The certificate for your Agora now names this machine on your tailnet: { $names }. The running Agora service picks them up within a few seconds; a stopped Agora service when it starts.
remote-serve-on = Open Agora from a phone or laptop on your tailnet at { $url } (sign in with a code and the screen password).
remote-tailscale-loopback-hint = Your Agora listens only on this machine, so other tailnet machines cannot reach it yet. Run this again with `--serve`, or start your Agora with `--listen 0.0.0.0:7443`.
remote-password-reminder = The screen password is on for every sign-in from another machine. `agora remote off` turns this off again.
remote-status-listen = Your Agora listens on { $addr }.
remote-status-not-running = No running Agora service was found here ({ $dir } has no address).
remote-status-this-machine = This machine: reachable.
remote-status-lan = Local network: { $on ->
        [yes] reachable
       *[no] not reachable
    }.
remote-status-tailnet = Tailscale: { $on ->
        [yes] reachable
       *[no] not reachable
    }.
remote-status-names = Names in the certificate for your Agora for it: { $names }.
remote-status-serve = Tailscale serve: { $url }
remote-status-public = Public internet: { $on ->
        [yes] reachable
       *[no] not reachable
    }.
remote-status-password-set = Screen password: set.
remote-status-password-not-set = Screen password: not set.
remote-status-no-password = A way in from outside this machine is on and no screen password is set. Set one now with `agora password set`, or turn the way in off with `agora remote off`.
remote-public-warning = { $cause ->
        [funnel] Tailscale Funnel is on, so something of this machine is reachable from the whole internet. Only the screen password and the sign-in code protect it. Turn it off with `tailscale funnel reset` unless you meant it.
       *[listen] your Agora listens on a public address. Only the screen password and the certificate you check on a new machine protect it; a plain address gives no other protection. Tailscale is the safer way: `agora remote tailscale --serve`.
    }
remote-off-names = The tailnet names are out of your Agora’s list; the certificate drops them the next time your Agora starts.
remote-off-serve = The Tailscale serve rule on HTTPS port { $port } is removed. Your other serve rules were not touched.
remote-off-serve-gone = The Tailscale serve rule Agora added is already gone.
remote-off-serve-damaged = Agora's record of the Tailscale serve rule it added could not be read, so it is removed. Run `tailscale serve status` and remove that rule yourself if it is still there.
remote-off-serve-foreign = The rule on HTTPS port { $port } is no longer the one Agora added, so it was left exactly as it is.
remote-off-nothing = Agora has not turned on any way in from outside this machine.
frontdoor-listen-saved = Saved { $addr }.
frontdoor-listen-restart = Run `agora down`, then `agora` to use { $addr }.
frontdoor-listen-check = If `agora status` still shows the old address in use, run `agora down`, then `agora` to use { $addr }.
frontdoor-home-file = { $path } is a file. Set `AGORA_HOME` to a folder you can write to, then run `agora` again.
doctor-remote-password-set = A way in from outside this machine is on, and a screen password protects it.
doctor-remote-password-missing = A way in from outside this machine is on and no screen password is set. Run `agora password set` now, or `agora remote off`.
doctor-remote-password-missing-tailnet = Your Agora can be reached over Tailscale and no screen password is set. Run `agora password set`.
doctor-remote-public-listen = Your Agora listens on a public address: only the screen password and the certificate pin protect it. Prefer Tailscale (`agora remote tailscale --serve`) and listen on a local address.
doctor-remote-tailnet = Tailscale works; this machine is { $name } on your tailnet.
doctor-remote-tailnet-unreachable = Tailscale is not reachable from here ({ $reason }), so the tailnet address will not work. Check `tailscale status`.
doctor-remote-names-missing = The certificate for your Agora does not name { $names } yet. Restart your Agora, or wait a few seconds if `agora remote tailscale` was just run.
remote-password_in_use_listen = Your Agora listens on a public address, and the screen password protects it, so it stays. Stop your Agora (`agora down`), start it on a local address (`agora --listen 127.0.0.1:7443`), then clear the password.
remote-hub_not_running = Agora could not find the address of a running Agora service in { $dir }. Start your Agora with `agora`, then run this again.
remote-status-public-funnel = Public internet: reachable through Tailscale Funnel.
doctor-remote-funnel = Tailscale Funnel is on for this machine, so something is reachable from the whole internet. Only the screen password and the sign-in code protect it. Turn it off with `tailscale funnel reset` unless you meant it.

# t-816: whether Windows Firewall lets other machines reach the hub (Windows only).
doctor-firewall-allowed = Windows Firewall lets other machines reach your Agora ({ $program }) on { $public ->
        [yes] private and public networks
       *[no] private networks
    }.
doctor-firewall-not-allowed = Windows Firewall has no rule that lets other machines reach your Agora ({ $program }) on private networks. Windows asks only once: in Windows Security, open Firewall & network protection, then Allow an app through firewall (Allow another app if it is not listed), and tick Private for it.
doctor-firewall-blocked = A Windows Firewall rule keeps other machines from reaching your Agora ({ $program }) on private networks. Turn that rule off under Inbound Rules in Windows Defender Firewall with Advanced Security.

# ADR-0067 rung 4: a trusted reverse proxy or tunnel in front of the hub (`agora remote proxy`).
remote-proxy_header_invalid = "{ $header }" cannot be the header that carries the client's address: use a plain header name (letters, digits and hyphens) that the proxy always sets itself, such as the one your tunnel provider documents. Nothing was changed.
remote-proxy_host_invalid = "{ $host }" is not a name your Agora can answer to: use a plain public host name such as `agora.example.com` (no address, no wildcard, no port; at most 4). Nothing was changed.
remote-proxy_addr_invalid = "{ $addr }" is not an address a proxy can connect from (at most 4). A proxy on this machine needs none. Nothing was changed.
remote-proxy-on = Your Agora now trusts a reverse proxy on this machine: it answers only { $hosts } (and this machine's own names) and takes a visitor's real address only from the "{ $header }" header. The running Agora service picks this up within a few seconds. If your proxy forwards to 127.0.0.1 with that address as Host and sends no address header, visitors look like the owner at this machine: set the public Host name and the header, and check from outside (mobile data) that the password is asked.
remote-proxy-access-hint = Your Agora is now reachable from the internet through that proxy. Strongly recommended: put an access layer with single sign-on in front of the hostname (for a Cloudflare Tunnel, Cloudflare Access), so that only people you name reach the sign-in page. The screen password and the sign-in code are the second lock, not the first.
remote-proxy-listen-hint = Your Agora also listens beyond this machine, so it can be reached without the proxy. Start it on a local address (`agora --listen 127.0.0.1:7443`) so that the proxy is the only way in.
remote-status-proxy = Trusted proxy: on, answers { $hosts }, real address from the "{ $header }" header. If your proxy forwards to 127.0.0.1 with that address as Host and sends no address header, visitors look like the owner at this machine: set the public Host name and the header, and check from outside (mobile data) that the password is asked.
remote-proxy-warning = Reachable from the internet through the trusted proxy. Only the proxy's own access rules, the screen password and the sign-in code protect it. Turn it off with `agora remote off`. If your proxy forwards to 127.0.0.1 with that address as Host and sends no address header, visitors look like the owner at this machine: set the public Host name and the header, and check from outside (mobile data) that the password is asked.
remote-status-proxy-damaged = The file that turns on the trusted proxy is damaged. An Agora that is running keeps the last good settings (its Host and Origin checks too); one that starts now trusts no proxy and checks no Host or Origin. Run `agora remote off`, then `agora remote proxy` again.
remote-proxy_busy = Another change to the reverse proxy (from the window or another command) did not end within 10 seconds. Nothing was changed; try again.
remote-off-proxy-busy = The reverse proxy was not turned off: another change to it did not end within 10 seconds. What is said above was turned off; run `agora remote off` again for the proxy.
remote-off-proxy = Your Agora no longer trusts a reverse proxy (the running Agora service notices within a few seconds).
doctor-remote-proxy-on = Your Agora is reachable from the internet through a trusted proxy ({ $hosts }, address from "{ $header }"). Put an access layer with single sign-on in front of that hostname, and turn it off with `agora remote off` unless you meant it. If your proxy forwards to 127.0.0.1 with that address as Host and sends no address header, visitors look like the owner at this machine: set the public Host name and the header, and check from outside (mobile data) that the password is asked.
doctor-remote-proxy-listen = A trusted proxy is on, but your Agora listens on { $addr }, beyond this machine. Start it on a local address so that the proxy is the only way in.
doctor-remote-proxy-damaged = The file that turns on the trusted proxy is damaged. An Agora that is running keeps the last good settings (its Host and Origin checks too); one that starts now trusts no proxy and checks no Host or Origin. Run `agora remote off`, then `agora remote proxy` again.
cli-hub-proxy-on = Trusted proxy: on. Your Agora answers { $hosts } and is reachable from the internet through it.
hold-failed = The terminal holder could not start: { $message }
cli-agent-install-about =
    About to install { $display } ({ $name }) { $version } for { $platform }, on this machine only:
      Download:   { $url }
      SHA-256:    { $sha256 }
      Signature:  { $signature }
      Publisher:  { $publisher } (key { $key })
      Folder:     { $dir }
      Then runs:  the new program with "{ $verify }" to check its version.
    The program runs as you, with your files. Nothing outside the Agora folder is changed and nothing runs as administrator.
# ADR-0142 Amendment C: a download that is a folder of files: every file is listed before the name is typed.
cli-agent-install-tree = The download is a folder: these { $count } files from "{ $root }" are written into it, and "{ $entrypoint }" is the program run.
cli-agent-install-tree-file =   { $path }
cli-agent-install-tree-program =   { $path } (a program)
cli-agent-install-signature-none = none (the checksum only)
cli-agent-install-signature-by = detached signature { $url } checked with your key "{ $key }"
cli-agent-install-ask-name = Type the agent name ({ $name }) to install it, or anything else to stop:
cli-agent-install-ask-go-back = { $installed } is installed and this is an older version. Type the version ({ $version }) to go back to it:
cli-agent-install-done = Installed { $name } { $version }. The program is at { $launcher }. Agora does not edit your shell profile; agents it starts find the program there once a later release looks in that folder. Running agents are not touched.
cli-agent-install-current = { $name } { $version } is already installed.
cli-agent-install-no-list = Give the signed list and its root key: --list FILE and --root-key HEX or FILE (or save the key as agent-list-root-key in the Agora folder). Nothing was changed.
cli-agent-install-err-index-invalid = The agent list is not acceptable ({ $code }: { $detail }). Nothing was changed.
cli-agent-install-err-list-state = The record of the newest agent list this machine accepted, { $path }, cannot be read ({ $code }: { $detail }), so no list is accepted: an older list could otherwise be put back. If you did not expect this, find out what changed that file first. To start again, remove { $path } and run the install again with the newest list from its publisher: that list is then accepted as the first one and its version recorded. Nothing was changed.
cli-agent-install-err-not-approved = Not installed: the agent name was not typed here ({ $code }: { $detail }). Nothing was changed.
cli-agent-install-err-download-failed = The download did not happen ({ $code }: { $detail }). Nothing was changed.
cli-agent-install-err-checksum-mismatch = The download does not match the checksum in the list ({ $code }). Nothing was changed.
cli-agent-install-err-signature-invalid = Could not verify the download’s signature ({ $code }: { $detail }). If the publisher key is missing, check agent-keys/<key>.pub in the Agora folder using the key name in the list. Otherwise check the verification tool and the publisher’s download.
cli-agent-install-err-disk-full = Not enough disk space to install ({ $code }). Free some space and try again.
cli-agent-install-err-verify-failed = The new program did not report the expected version ({ $code }: { $detail }). The new version was removed; the version installed before, if any, is unchanged.
cli-agent-install-err-timeout = It took too long ({ $code }: { $detail }). Nothing was changed.
cli-agent-install-err-unsupported-platform = The list has no download for this system ({ $code }: { $detail }). Nothing was changed.
cli-agent-install-err-in-progress = Another install is running on this machine ({ $code }). Nothing was changed.
cli-agent-install-err-revoked = The list's publisher { $detail } has been revoked ({ $code }). Nothing was changed.
cli-agent-install-err-downgrade = Version { $detail } is installed and the list names an older one ({ $code }). Add --go-back to go to the older version. Nothing was changed.
cli-agent-install-err-unsupported-format = This entry cannot be installed here ({ $code }: { $detail }): its download is not a program or a .tar.gz this machine can read, or the archive is unsafe or does not hold the program as one plain file. Nothing was changed.
cli-agent-install-err-not-offered = The list does not offer that agent as a download ({ $code }: { $detail }). Nothing was changed.
cli-agent-install-err-tool-missing = A program this needs is not installed: { $detail } ({ $code }). Nothing was changed.
cli-agent-install-err-io-failed = A file could not be written ({ $code }: { $detail }). Nothing was changed.
cli-agent-install-err-conflict = That name is not available ({ $code }: { $detail }): another agent already owns that program name, or the agent is named bin. Nothing was changed.
cli-agent-install-err-approval-mismatch = Not installed: what this machine would install now is not what was approved ({ $code }: { $detail }). Nothing was changed; look at it again and approve it again.
cli-agent-source-added = Kept the signed agent list version { $version } ({ $count ->
        [one] 1 agent
       *[other] { $count } agents
    }) as this machine's own, in { $path }. The window can now offer them on this machine (policy `agents.install`); each install still needs a person's confirmation.
cli-agent-source-no-root-key = No root key to check the list with: save the 64-character key as { $path }. Nothing was changed.
cli-github-post-commit-disabled = Enable local_post_commit in the local service’s github.toml first.
cli-github-post-commit-failed = The local Git watcher could not be notified.
cli-github-forget-bad-id = Give the action's id: 32 hexadecimal characters, as the window shows it.
cli-github-forget-node-running = The local service is running and writes the same record. Stop it first (agora down) and keep it stopped until this is done.
cli-github-forgot = Forgot the GitHub action { $action }. Check on GitHub that it did not happen twice before you send the item another one.
cli-github-forget-none = No GitHub action { $action } with an unknown outcome on this machine. Nothing was changed.
cli-github-forget-failed = The record of GitHub actions could not be read or written. Nothing was changed.
cli-github-not-a-project = { $path } is not a project folder on this machine. Run it in the project’s folder, or name it with --project.
cli-github-connected = This machine now reads { $repository }’s open work with its own gh login, read only. Everyone who can see the project sees the titles.
cli-github-connected-private = This machine now reads { $repository }’s open work with its own gh login, read only. The repository is private: everyone who can see the project sees its titles.
cli-github-disconnected = This machine no longer reads the project’s GitHub with its gh login. A GitHub App connection, if any, stays.

## agora agent explain: which screen rule decides a captured screen. Rule ids, regions and states are the manifest's own words.
cli-explain-header = Agent kind { $kind } ({ $source ->
        [built-in] built in
        [registry] from the public agent list
        [update] built in, with updated screen rules
       *[folder] from the manifests folder
    }), screen replayed at { $cols }x{ $rows }.
cli-explain-region = What the rules read in { $region }:
cli-explain-region-empty = (nothing)
cli-explain-region-cut = ({ $count } earlier lines not shown)
cli-explain-rule-matched = MATCH   { $id } → { $state } (priority { $priority }, { $region })
cli-explain-rule-own-missing = no      { $id } → { $state } (priority { $priority }, { $region }): its own text is not there
cli-explain-rule-all-missing = no      { $id } → { $state } (priority { $priority }, { $region }): all[{ $index }] is not there
cli-explain-rule-any-missing = no      { $id } → { $state } (priority { $priority }, { $region }): none of its "any" conditions is there
cli-explain-rule-not-present = no      { $id } → { $state } (priority { $priority }, { $region }): not[{ $index }] is there
cli-explain-rule-anchor-missing = no      { $id } → { $state } (priority { $priority }, { $region }): an anchor its region reads from is not on the screen
cli-explain-decided = Decision: { $state }, by rule { $id } (the first match, highest priority first).
cli-explain-undecided = Decision: none. No rule matched, so the local service keeps the agent's previous state.
cli-explain-held = Decision: held by rule { $id }. The local service keeps the agent's state as it is and types nothing into this screen.
cli-explain-note = These are the screen rules only. A state the agent reports itself (through its hooks, ACP or an adapter) wins over them.
cli-explain-no-rules = { $kind } has no screen rules, so no state is read from its screen and there is nothing to explain here. A state the agent reports, or the local service’s own (such as done when it exits), is outside this report.
cli-explain-unknown-kind = There is no agent kind "{ $kind }" here. "agora agent kinds" lists the kinds a running local service offers.
cli-explain-bad-file = Could not read the screen file { $path }: { $reason }
cli-explain-file-too-large = The screen file { $path } is larger than { $max } bytes, so it is not a captured screen.
cli-explain-manifest-problem = Skipped the manifest file { $path }, as the local service does: { $reason }
cli-explain-bad-size = --size takes the terminal size as COLSxROWS, for example 120x40 (each from 2 to 1000).
# ADR-0064: `agora workspaces` and `agora workspaces clean`. Each workspace line is fixed tokens for scripts (path, state, reason,
# size, free for, branch, the ignored paths that keep it); only these sentences are translated.
cli-workspaces-empty = This machine has made no workspaces that are still on disk.
cli-workspaces-summary = { $count } workspaces, { $size } in all; { $cleanable } can be removed with: agora workspaces clean
cli-workspaces-ledger-unreadable = The local service’s record of its agents could not be read, so it cannot be told which workspaces are in use. Nothing was changed.
cli-workspaces-node-unasked = The local service is running but could not be asked which agents it runs. Nothing was removed.
cli-workspaces-removed = Removed workspace { $path }
cli-workspaces-would-remove = Would remove workspace { $path }
cli-workspaces-forgotten = Workspace { $path } was already gone; it is no longer listed.
cli-workspaces-kept = Kept workspace { $path }: { $reason ->
        [changes] it has uncommitted changes or files Git may skip when checking for changes
        [submodules] it has a checked-out submodule or stored submodule data
        [unmerged] it may have commits missing from other local branches and remote-tracking branches
        [links-moved] its Git links were changed, so its repository cannot be trusted
        [moved] it is no longer where the local service made it
        [in-use] an agent works there, or a program has something in it open
        [ignored] git ignores files in it that may be needed: { $paths }
       *[other] Git could not check it
    }
cli-workspaces-clean-summary = { $removed } removed, { $kept } kept (the reason is given for each).
cli-workspaces-clean-dry-summary = { $removed } would be removed, { $kept } would be kept. Nothing was changed.

cli-hub-task-parent-notices-enabled = Parent agents will receive task acceptance notices for the shared board of { $project }.
cli-hub-task-review-enabled = Review will be used for the shared board of { $project }.
# t-2417: a folder identity names a board kept on one machine, whose Review is set in that machine's node policy, not on the hub.
cli-hub-task-review-local-board = { $project } is a board kept on one machine, so your Agora’s Review setting does not apply to it. Turn Review on for it in that machine's local service policy: board.local_review = { $project }

cli-alternates-node-required = Could not list agents on the local service. Start the local service and try again.
cli-alternates-invalid = This checkout does not have supported direct local Git alternates.
cli-alternates-agent-in-use = An agent is using the checkout, a related workspace, or one of its Git object stores.
cli-alternates-write-failed = Could not update the local service’s trusted Git alternates.
cli-alternates-trusted = Trusted the recorded Git alternates for { $path }.
cli-alternates-untrusted = Removed the checkout's trusted Git alternates.
doctor-trusted-alternates = Git alternates registered for { $detail }.
doctor-trusted-alternates-unreadable = The local service’s trusted Git alternates registry could not be read.

cli-confinement-enabled = Wrote and loaded { $file }: it lets { $program } give each confined agent a user and mount namespace of its own, and changes nothing else. Confined agents get a /dev/shm of their own from the local service’s next start (restart it). After an update moves { $program }, run this again; `agora doctor` says when.
cli-confinement-disabled = Removed Agora's AppArmor profile. Confined agents start as before from the local service’s next start.
cli-confinement-none = There is no AppArmor profile of Agora's to remove.
cli-confinement-programs-forgotten = Closed { $path } to confined agents again.
cli-confinement-programs-gone = { $path } is no longer there: taken off the list.
cli-confinement-programs-replaced = { $path } is another folder now than the one that was opened, so its permissions were left as they are: taken off the list.
cli-confinement-programs-failed = { $path } could not be closed to confined agents: you may not change its permissions now. It stays on the list; run this again later.
cli-confinement-programs-none = No program folder is kept open to confined agents.
cli-confinement-programs-agents-running = Confined agents are running: stop them first ("agora down --agents"), then run this again. Nothing was changed.
cli-confinement-programs-unreadable = The list of program folders kept open to confined agents ({ $path }) cannot be read. Nothing was changed.
cli-confinement-folder-fits = { $path } already fits confined agents: nothing was changed.
cli-confinement-folder-fitted = Changed the permissions of { $path } and of everything in it that takes them from it: only you, SYSTEM and Administrators may use it now (other accounts, such as Authenticated Users or Users, lose the access they had), and it no longer takes permissions from the folder above.
    Before: { $before }
    After: { $after }
    What it had is kept in { $record }. `agora confinement prepare-folder "{ $path }" --undo` puts it back.
cli-confinement-folder-restored = Gave { $path } (and everything in it that takes its permissions from it) back the permissions it had before `prepare-folder`. Now: { $after }
cli-confinement-folder-still-refused = A confined start would still be refused at { $path }: { $reason ->
        [label_failed] you may not change its label there.
        [broad_write_grant] it lets every user write.
       *[other] its permissions do not allow one.
    } It has permissions of its own, which this command does not change: change them by hand, or run `agora confinement prepare-folder` for it too.
cli-confinement-folder-record-unsaved = The record in { $record } could not be updated: look at that file before running --undo.
cli-confinement-folder-refused = { $reason ->
    [not_needed] Confined agents need no such step on this system: nothing was changed.
    [not_folder] There is no folder at { $path }.
    [is_link] { $path } is a link or a junction: name the folder itself. Nothing was changed.
    [drive_root] { $path } is a drive's root, which every folder on the drive takes its permissions from: this command changes only a folder below it, such as a project's. Nothing was changed.
    [profile_root] { $path } is your user profile or a folder holding it: those already fit confined agents, and their permissions stay as Windows set them. Nothing was changed.
    [system_folder] { $path } is the Windows folder, Program Files or ProgramData, or a folder in them: Windows and the programs installed there need the permissions it has. Nothing was changed.
    [other_profile] { $path } is in another user's profile (or Public): it is not yours to change. Nothing was changed.
    [unreadable] The permissions of { $path }, or the record of what it had, could not be read. Nothing was changed.
    [denied] The permissions of { $path } could not be changed: you may not change them (it is not yours), or a folder in it could not be reached. If it changed in part, `agora confinement prepare-folder "{ $path }" --undo` puts back what it had.
    [no_record] `prepare-folder` has no record of changing { $path }, so there is nothing to put back.
    [changed_since] The permissions of { $path } changed after `prepare-folder` fitted it, so they were left as they are, and its record is kept.
   *[other] { $path } could not be changed.
}
cli-confinement-refused = { $reason ->
    [not_root] This step changes the system's AppArmor profiles, so it runs only as root: run it again with sudo.
    [not_linux] This step is for Linux only.
    [no_apparmor] This system has no AppArmor with user-namespace rules (AppArmor 4), so there is nothing to change: if confined agents still get no namespaces of their own, `agora doctor` says why.
    [bad_program] That program's path cannot be written into an AppArmor profile as it is (a relative path; a quote, a backslash, or a character AppArmor reads as a pattern, such as * ? [ ] { } @, in it; or no such file).
    [program_writable] The profile goes only to a program root owns: this one, or a folder above it, can be written by others than root, and whoever can write it could put any program there and get user namespaces. Install a root-owned copy, for example `sudo install -o root -g root -m 0755 "$(command -v agora)" /usr/local/bin/agora`, and run this step for it: `sudo /usr/local/bin/agora confinement enable-namespaces`.
    [profile_exists] /etc/apparmor.d already holds a profile under this name that this step did not write (it may confine the program): it was left as it is. Look at it, and move it away if it should go, then run this step again.
    [parser_failed] AppArmor refused the profile; nothing else was changed.
   *[other] The profile could not be written or removed.
}

# ADR-0156 slice 1 (t-2286): `agora quota` on the hub's machine, signed by this machine's terminal key.
cli-quota-no-hub = No Agora service is running from { $dir }. `agora quota` changes the settings your Agora keeps, so run it on the machine running your Agora.
cli-quota-hub-unreachable = Your Agora did not answer ({ $reason }). Nothing was changed.
cli-quota-not-supported = This Agora does not keep plan limit settings yet. Nothing was changed.
cli-quota-no-key = This machine has no terminal key (tui-device.p8). Sign in once with `agora tui` from this machine as the owner, then try again.
cli-quota-bad-group = { $group } is not a group name. Use 1 to 64 lowercase letters, digits and dashes, such as team-max.
cli-quota-bad-route = { $route } is not a route. Name a group (team-max) or a machine and its agent kind (laptop/claude-code).
cli-quota-group-set = { $machine } puts the plan limits of { $kind } (its default sign-in) in group { $group }.
cli-quota-group-set-account = { $machine } puts the plan limits of { $kind } (account { $account }) in group { $group }.
cli-quota-group-cleared = { $machine } has no group for the plan limits of { $kind } (its default sign-in) now.
cli-quota-group-cleared-account = { $machine } has no group for the plan limits of { $kind } (account { $account }) now.
cli-quota-project-on = Project { $project }: its agents see plan limits.
cli-quota-project-off = Project { $project }: its agents don't see plan limits.
cli-quota-project-routes = Routes it may use: { $routes }
cli-quota-project-no-routes = Routes it may use: only those its running agents already use.
cli-quota-project-signed = Set by device { $device }.
cli-quota-project-never-set = Nobody has set this yet.
cli-quota-project-disclosure = From now on this project's agents, and every member of this project, see how much of each of its machines' plans is used, including use by your other projects on those machines. Each machine shares only if its own quota.share_to_projects is on.
cli-quota-machine-not-sharing = { $machine } did not take the group: it is not connected, or it does not share plan limits with projects (its own quota.share_to_projects setting is off). Nothing was changed.
# ADR-0156 slice 2 (t-2155): `agora quota show` and `agora task advice`, read only.
cli-quota-view-not-supported = This Agora does not show plan limits to projects yet.
cli-quota-groups-none = No machine has taken a plan limit group from you yet.
cli-quota-groups-default = { $machine }: { $kind } (its default sign-in) is in group { $group }.
cli-quota-groups-account = { $machine }: { $kind } (account { $account }) is in group { $group }.
cli-quota-groups-default-cleared = { $machine }: { $kind } (its default sign-in) has no group.
cli-quota-groups-account-cleared = { $machine }: { $kind } (account { $account }) has no group.
cli-quota-show-off = Project { $project } does not share plan limits with its agents.
cli-quota-show-title = Plan limits of project { $project }:
cli-quota-show-no-routes = No route of this project has a reading yet.
cli-quota-show-not-shared = Not shared by their own setting: { $machines }
cli-quota-show-allowed = Route { $route } ({ $kind }): could be started on { $machines }.
cli-quota-show-allowed-nowhere = Route { $route } ({ $kind }): no machine of this project could start it.
cli-quota-show-agent = Agent { $agent } ({ $kind }) on route { $route }: { $give ->
        [ok] you may give it a task
       *[other] you may not give it a task
    }.
cli-quota-show-agent-no-route = Agent { $agent } ({ $kind }), its route unknown: { $give ->
        [ok] you may give it a task
       *[other] you may not give it a task
    }.
cli-quota-route-ready = { $route } ({ $kind }): ready, { $level ->
        [ok] plenty left
        [low] getting low
       *[critical] little left
    } ({ $window } seen { $age } min ago on { $machine }, resets in { $resets } min).
cli-quota-route-fresh-not-ready = { $route } ({ $kind }): seen { $age } min ago on { $machine }, but not tied to one account, so not counted as capacity.
cli-quota-route-exhausted = { $route } ({ $kind }): used up ({ $window } seen { $age } min ago on { $machine }, resets in { $resets } min).
cli-quota-route-reset = { $route } ({ $kind }): its window reset and nothing was seen since.
cli-quota-route-never-observed = { $route } ({ $kind }): nothing seen yet.
cli-quota-route-never-observed-no-kind = { $route }: nothing seen yet.
cli-quota-route-unknown = { $route } ({ $kind }): unknown, { $reason ->
        [aged] the last reading is too old ({ $age } min)
       *[other] the reading could not be judged
    }.
cli-advice-title = Where task { $task } could go (read only; nothing is moved):
cli-advice-holder = Held by { $agent }, whose plan is:
cli-advice-lease = It still holds { $path } for { $left } min.
cli-advice-ranked = Best first:
cli-advice-listed = Not now:
cli-advice-excluded = Left out:
cli-advice-agent = { $who } ({ $kind }, { $route }){ $place ->
        [same_checkout] , in the holder's checkout
        [same_machine] , on the holder's machine
        [other_machine] , on another machine
       *[other] {""}
    }
cli-advice-start = Start { $kind } on { $who } (route { $route })
cli-advice-why = { $reason ->
        [exhausted] because its plan is used up
        [same_group_exhausted] because it shares the holder's used-up plan
        [reset] because its window reset and nothing was seen since
        [unknown] because its plan is unknown
        [not_shared] because its machine does not share plan limits
        [route_not_allowed] because the project may not use its route
        [no_access] because you may not give it a task
        [no_machine] because no machine of the project could start it
       *[other] because { $reason }
    }
cli-advice-none-ready = No place is ready now.

# ADR-0156 slice 3 (t-3205 S9): `agora task checkpoint` (read only) and `agora task transfer` (the owner's hand-on at a checkpoint).
cli-task-no-hub = No Agora service is running from { $dir }. `agora task` reads the boards your Agora shows, so run it on the machine running your Agora.
cli-task-hub-unreachable = Your Agora did not answer ({ $reason }). Nothing was changed.
cli-task-not-found-shared = Task { $task } is not on the shared board of project { $project }, or you cannot see it.
cli-task-not-found-board = Task { $task } is not on { $machine }'s own board of project { $project }, or you cannot see it.
cli-task-title-held = Task { $task } ({ $title }), held by { $holder }.
cli-task-title-open = Task { $task } ({ $title }), open: no agent holds it.
cli-task-title-done = Task { $task } ({ $title }) is done.
cli-task-no-checkpoint = No checkpoint at its current claim.
cli-task-checkpoint = Checkpoint by { $holder } at claim { $claim }, written { $age } min ago. Its own words:
cli-task-checkpoint-line = {"  | "}{ $line }
cli-task-checkpoint-commits = Commits: { $commits }
cli-task-checkpoint-branch = Branch: { $branch }
cli-task-checkpoint-paths = Files: { $paths }
cli-task-checkpoint-unchecked = Not checked yet: the other agent's copy of the project is checked when the task is handed on.
cli-task-checkpoint-check = { $reach ->
        [reachable] { $machine }'s copy of the project holds its commits and branch (checked { $age } min ago){ $released ->
            [yes] {""}
           *[other] , but the holder still held files then
        }.
        [not_reachable] { $machine }'s copy of the project does not have { $missing } (checked { $age } min ago).
       *[other] { $machine } did not check it.
    }
cli-task-last-transfer-owner = Last handed on by you from { $from } to { $to }, { $age } min ago (claim { $claim }).
cli-task-last-transfer-leader = Last handed on by the leader { $leader } for { $owner } from { $from } to { $to }, { $age } min ago (claim { $claim }).
cli-task-last-transfer-leader-node = Last handed on by the leader { $leader } from { $from } to { $to }, { $age } min ago (claim { $claim }).
cli-task-bad-id = --id takes the 32 hexadecimal characters a hand-on printed.
cli-task-transfer-repeat = Repeating hand-on { $id } of task { $task } to { $agent } at claim { $claim }.
cli-task-transfer-repeat-stopped = { $agent } has stopped since, so the request was not repeated: the first answer stands. Look at task { $task } with agora task checkpoint.
cli-task-transfer-not-supported = This Agora does not hand tasks on yet.
cli-task-transfer-done-task = Task { $task } is done; there is nothing to hand on.
cli-task-transfer-open = No agent holds task { $task }, so there is nothing to hand on. Give it to an agent instead.
cli-task-transfer-same-agent = { $agent } already holds task { $task }.
cli-task-transfer-no-checkpoint = Task { $task } has no checkpoint at its current claim, so it was not handed on. The agent working on it writes one with task_checkpoint.
cli-task-transfer-other-machine = { $agent } is not on { $machine }: a task on a machine's own board goes to an agent of that machine.
cli-task-transfer-target-unknown = { $agent } is not an agent of project { $project } that this Agora knows.
cli-task-transfer-target-unproven = Your Agora cannot yet tell { $agent } apart from an earlier agent with that id; wait until its machine reports it, then try again.
cli-task-transfer-target-stopped = { $agent } is not running. Start it first, then hand the task on.
cli-task-transfer-plan = Handing task { $task } on from { $holder } to { $agent } at the checkpoint's claim { $claim }. If no answer comes, repeat this same request with --id { $id } --claim { $claim }.
cli-task-transfer-stays = Changes the holder did not commit stay where it works; only what the checkpoint names goes with the task.
cli-task-transfer-done = Task { $task } was handed on to { $agent } (claim { $claim }).
cli-task-transfer-replayed = Task { $task } had already been handed on to { $agent } by this request (claim { $claim }); nothing changed now.
cli-task-transfer-shared-not-yet = Your Agora or the target machine does not take hand-ons on the shared board yet (they may need an update). Nothing was changed.
cli-task-transfer-machine-not-yet = { $machine } does not take hand-ons yet (it may need an update). Nothing was changed.
cli-task-transfer-stale = Task { $task } changed since this command read it (another claim or hand-on). Look at it again with agora task checkpoint. Nothing was changed.
cli-task-transfer-target-gone = { $agent } is no longer running as this command saw it. Nothing was changed.

# t-3205 S6: `agora task take-back`, the owner takes a held task back so it is open again.
cli-task-take-back-not-supported = This Agora does not take tasks back from a machine's own board yet.
cli-task-take-back-done-task = Task { $task } is done; there is nothing to take back.
cli-task-take-back-open = No agent holds task { $task }, so there is nothing to take back.
cli-task-take-back-no-claim = Task { $task } shows no claim to take back at (no checkpoint and no hand-on to its holder). Give the claim with --claim N.
cli-task-take-back-plan = Taking task { $task } back from { $holder } at claim { $claim }.
cli-task-take-back-done = Task { $task } is open again: { $holder } no longer holds it.
cli-task-take-back-machine-not-yet = { $machine } does not take tasks back yet (it may need an update). Nothing was changed.
cli-task-take-back-stale = Task { $task } changed since this command read it (another claim or hand-on). Look at it again with agora task checkpoint. Nothing was changed.
cli-task-take-back-not-held = No agent holds task { $task } now (it is open, in review or done). Nothing was changed.

# ADR-0155 slice 2 (t-2128 S5b): `agora team grant`, the owner's grant to a project's leader.
cli-team-grant-done = { $agent } may give tasks in { $project } for { $hours } hours (team version { $version }).
cli-team-grant-ended = The leader of { $project } may no longer give tasks (team version { $version }).
cli-team-grant-no-leader = { $project } has no leader running now, so there is nobody to give this to. Choose one with `agora team lead PROJECT_ID MACHINE/AGENT_ID`, and give it again after a leader restarts.
cli-team-grant-bad-hours = The leader's permission lasts 1 to 24 hours.
cli-team-grant-bad-actions = { $actions } is not a valid list of leader actions. Choose from create, give, move_on_quota and take_back_stale, separated by commas.
cli-team-grant-no-key = This machine has no terminal key (tui-device.p8). Sign in once with `agora tui` from this machine as the owner, then try again.
# t-2128 S7b (c1): `agora team reset-kept`, the owner drops what this machine kept of a shared team from the hub.
cli-team-reset-kept-usage = Usage: agora team reset-kept PROJECT_ID [--data DIR]
cli-team-reset-kept-done = This machine no longer keeps the team of { $project } it had from your Agora (team version { $version }). When the local service starts again ("agora"), it takes your Agora's next word on that team, whatever its version, and checks the leader's permission in it again.
cli-team-reset-kept-none = This machine keeps nothing of the team of { $project } from your Agora. Nothing was changed.
cli-team-reset-kept-running = The local service runs on this machine, so it keeps the team as it is. Stop it with "agora down", run this again, then start it with "agora". Nothing was changed.
cli-team-reset-kept-unreadable = { $path } could not be read, so this machine takes no team from your Agora at all. Remove that file while the local service is stopped. Nothing was changed.
cli-team-reset-kept-failed = The team this machine keeps in { $dir } could not be changed. Nothing was changed.
cli-team-grant-skip-disclosure = The leader may also give tasks to agents that act without asking for your OK.

# Local flow policy
cli-flow-usage = On this machine, run agora wing flow status, agora wing flow off, agora wing flow give or agora wing flow give_and_check. Use --data DIR if this machine uses a custom data folder.
cli-flow-status = Flow permission in { $file } is { $mode }.
cli-flow-applies = The window shows the permission when this machine reports it again.
cli-flow-failed = Could not read or update the policy file { $file }: { $reason }
cli-flow-changed = The policy file { $file } changed while this command was running. Check the file and run the command again.

doctor-session-mismatch = { $detail } · A report named a different conversation. The saved conversation is unchanged. To choose another, use Continue one when starting an agent.

cli-stop-progress = Before stopping, record progress on your claimed task with task_checkpoint or release it with task_release.

# ADR-0200 layer 1: the message a permission hook gives the agent when the person denied the tool from the window (fixed text).
cli-ask-denied = The person denied this tool use. Do not try it again another way; ask the person what to do instead.

cli-task-uncertain = The task may have changed. Check the board before trying again.

cli-reason-curl-missing = curl is not installed.
cli-reason-no-random = No random source is available on this system.
cli-reason-unexpected-answer = Your Agora returned an answer this command did not understand.
cli-reason-sign-failed = This machine's terminal key could not sign the request.
cli-reason-fetch-failed = Could not fetch { $url }.
cli-reason-no-own-program = Could not find the program's own file.
cli-reason-enroll-url = The address must start with wss://.
cli-client-unreachable = Could not reach your Agora.
cli-client-no-route = This system has no route to your Agora's address.
cli-client-refused = The code or token was not accepted.
cli-client-too-many = Too many wrong codes; wait before trying again.
pair-hub-no-answer = Your Agora did not answer. Is it running? Start it with `agora` or `agora hub run`.
cli-link-uplink = Your Agora refused the link request.
cli-link-closed = The connection closed.
cli-link-silent = Your Agora stopped answering.
cli-link-suspended = This machine went to sleep during the request.
cli-link-offers-changed = This machine's policy changed during the request.
cli-link-event-refused = Your Agora refused an event.
cli-link-record-unreadable = The saved Agora address record could not be read.
cli-link-record-not-set-aside = The previous event log could not be set aside.
cli-adapter-registry-https = The registry address must start with https://.
cli-adapter-registry-malformed = The registry sent something unreadable.
cli-adapter-registry-bad-signature = The registry signature does not match.
cli-adapter-registry-expired = The registry index has expired.
cli-adapter-registry-rollback = The registry index is older than one seen before.
cli-adapter-registry-hash-mismatch = The package does not match the registry index.
cli-adapter-unknown-package = The registry has no package named { $name }.
cli-adapter-unknown-publisher = Unknown publisher: { $publisher }.
cli-adapter-publisher-revoked = Publisher { $publisher } has been revoked.
cli-adapter-state-unreadable = The registry version state file could not be read.
cli-adapter-package-malformed = The package archive is damaged or uses an unsupported format.
cli-adapter-package-too-many-files = The package contains too many files.
cli-adapter-package-too-large = The package exceeds the size limit.
cli-adapter-package-no-manifest = The package has no manifest.toml at its top level.
cli-adapter-package-bad-manifest = The package manifest is invalid.
cli-adapter-package-refused = The package cannot be accepted ({ $code }).
cli-reason-file-too-large = The file is larger than a release file may be.
cli-reason-signature-not-text = The signature is not text.
cli-reason-no-platform-release = There is no release for this system.
cli-reason-ssh-keygen-missing = ssh-keygen is not installed.
cli-reason-standard-input = Standard input could not be read.
cli-adapter-registry-unsafe-name = The registry index names a package with an unsafe name.
