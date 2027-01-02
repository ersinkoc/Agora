# All commands

The usage lines below are the same as `agora --help`; square brackets mean optional arguments. Each entry says whether it changes your running Agora. Commands that change saved files may affect its next start.

## Start this machine

After installing Agora, open a new terminal and run `agora --version` to check the program. Run `agora` to set up
the machine. Choose **1** to start here, then press Enter to keep access local or answer `y` to let other machines
connect. Choose **2** for this machine alone or **3** to join an existing Agora. Check the result with `agora status`.

In the window, choose **Start an agent**. Pick a **Machine** and a **Working folder**. Choose **Known** or **Browse**,
or type the path and choose **Use this folder**. The button may show the folder name. If asked, follow the trust
instructions on that machine and compare the fingerprint with **Settings** → **Devices and trust** before confirming.
Pick an installed agent and choose **Start**. Run `agora manual scripting` for the first message.

The command line can show translated topic summaries. The full topics there are in English. For the offline manual,
choose **Settings** → **About and updates** → **Open the manual for this version**. Download `manual-<version>.zip`
from the release page and extract it. Open `index.html` for English or `tr/index.html` for Turkish.

- `agora [--ui tui|web|desktop|none [--save]] [--resume ask|auto [--save]] [--listen ADDR]` — Starts this machine's saved setup and opens its chosen window, starting Agora if needed.
- `agora web` — Opens the browser window and starts this machine's Agora if it is stopped.
- `agora desktop` — Opens the desktop window and starts this machine's Agora if it is stopped.
- `agora status [--data DIR]` — Shows this machine's service and connection state (including which machines the automatic takeover line counts: this machine and each running standby copy) without changing the running Agora.
- `agora down [--agents]` — Stops this machine's Agora, and with `--agents` also ends its agents. Before `--agents`, ask the agents to finish or save their work.
- `agora service install|remove|status` — Registers, removes or checks this machine's login service for Agora; removing it stops a running service.
- `agora confinement enable-namespaces [PROGRAM] | disable-namespaces | prepare-folder PATH [--undo] | forget-programs [--data DIR]` — Sets up, removes or checks local protection prerequisites without sending a command to running agents.
- `agora wing run [--socket PATH] [--manifests DIR] [--project PATH]... [--data DIR] [--worktrees DIR] [--resume auto] [--max-agents N]` — Runs this machine's agent service in the foreground and takes care of its agents while it runs.
- `agora wing trust-alternates PATH [--untrust] [--data DIR] [--socket PATH]` — Adds or removes a trusted alternate checkout root in local files; adding one checks running agents for overlap. Before changing trust, inspect the alternate checkout and save a copy of the current trust list.

## Agents and terminals

- `agora agent start KIND [--cwd PATH] [--worktree] [--project NAME] [--name NAME] [--setting ID=VALUE]... [--option ID]... [--prompt TEXT] [--accept-project-id-change] [--socket PATH]` — Starts a new agent in a chosen folder through the running Agora (see `agora manual scripting`).
- `agora project init [--cwd PATH] [--socket PATH]` — Creates project identity in the chosen folder and tells the running Agora about it.
- `agora agent stop AGENT_ID [--socket PATH]` — Stops the named running agent without stopping the rest of Agora (see `agora manual scripting`).
- `agora agent prompt AGENT_ID TEXT... [--wait [--timeout SECS]] [--force] [--socket PATH]` — Sends text to a running agent and can wait for its answer (see `agora manual scripting`).
- `agora agent wait AGENT_ID [--until working|blocked|idle|done|exited[,...]] [--timeout SECS] [--socket PATH]` — Waits for the named agent's state through the running Agora without changing it (see `agora manual scripting`).
- `agora events [--agent AGENT_ID] [--json] [--socket PATH]` — Lists events from the running Agora and can print them as JSON without changing them (see `agora manual scripting`).
- `agora agent pause --all|--project ID|--cancel PAUSE_ID [--minutes N] [--after-restart go-on|wait] [--yes] [--socket PATH]` — Pauses all agents of this machine or of a project before a restart, or cancels a pause (see `agora manual scripting`).
- `agora agent resume AGENT_ID [--again] [--socket PATH]` — Resumes a stopped agent through the running Agora, or tries again with `--again` (see `agora manual scripting`).
- `agora agent resume --paused [--socket PATH]` — Requests resumption of all paused agents on this machine, including other projects (see `agora manual scripting`).
- `agora agent list [--socket PATH] [--data DIR]` — Lists agents from the running Agora or its selected saved data without changing them (see `agora manual scripting`).
- `agora agent standby AGENT_ID on|off | show [--data DIR]` — Enables, disables or shows inbox standby for an agent's current run by asking the running Agora through its data folder.
- `agora agent kinds [--socket PATH]` — Lists the agent kinds available on this machine through the running Agora without changing them.
- `agora agent explain KIND --file SCREEN [--size COLSxROWS] [--manifests DIR] [--data DIR]` — Explains how a saved terminal screen matches an agent kind's rules without contacting the running Agora.
- `agora terminal attach AGENT_ID [--socket PATH]` — Attaches this terminal to a running agent without changing its work (see `agora manual scripting`).

## Manage your Agora

- `agora hub run [--listen ADDR] [--hub-dir DIR] [--name HOST]... [--web DIR] [--metrics] [--preview-ports FIRST-LAST]` — Runs the shared service in the foreground, making this Agora available to its machines and windows. Retries a momentarily held port and exits with code 74 when the address stays in use (only the very first start with plain `agora` moves on to the next free port).
- `agora hub code [--hub-dir DIR]` — Creates a ten-minute code for adding a machine to this Agora.
- `agora hub fingerprint [--hub-dir DIR]` — Prints this Agora's certificate fingerprint from disk without changing the running Agora.
- `agora hub ca [path] [--hub-dir DIR]` — Prints this Agora's public certificate or its path without changing the running Agora.
- `agora hub token list | rotate [--hub-dir DIR]` — Shows where the script-access token is kept or replaces it without printing its value. Before rotating it, find scripts using the old token and arrange to update them.
- `agora hub user add NAME [--role owner|member|viewer] | list | role ID ROLE | remove ID | login ID [--hub-dir DIR]` — Manages people and their sign-in codes on this running Agora. Before removing a person, hand off their work and keep another owner sign-in.
- `agora hub user projects | grant|revoke ID MACHINE/PROJECT | grant|revoke ID MACHINE FOLDER [--hub-dir DIR]` — Shows or changes which projects a person can open in the running Agora. Before revoking project access, move tasks that person still owns.
- `agora hub broadcast [--project ID]… [--machine ID]… [--kind KIND]… [--wake] [--keep 1h] [--hub-dir DIR] [TEXT]` — Sends one announcement to selected agents through the running Agora, or shows the recipients it would reach.
- `agora hub fleet on|off|status [--hub-dir DIR]` — Sets or shows whether agents can see machines and agents outside their own projects in this running Agora.
- `agora hub remote-helpers on|off|status [--hub-dir DIR]` — Sets or shows whether agents can start remote helpers in this running Agora.
- `agora hub task-review enable PROJECT_ID [--hub-dir DIR]` — Enables person review of finished tasks for one project in the running Agora (see `agora manual board`).
- `agora hub task-review notify-parent PROJECT_ID [--hub-dir DIR]` — Enables parent-agent notices for one project's reviewed tasks in the running Agora (see `agora manual board`).
- `agora hub plugin add FILE|list|remove ID [--hub-dir DIR]` — Adds, lists or removes plugins available to this Agora's windows (see `agora manual plugins`).
- `agora hub audit export [--since MS] [--who ID] [--hub-dir DIR]` — Exports this Agora's activity record from its saved data without changing the running service.
- `agora hub audit verify [SEQ:HEX] [--allow-unlinked] [--hub-dir DIR]` — Checks the saved activity record's integrity without changing the running Agora.
- `agora hub standby allow|withdraw MACHINE | list [--hub-dir DIR] | run | enable | disable [--delete-copy [--yes]]` — Manages this Agora's standby copy, including grants, running state and deletion. Before `disable --delete-copy`, run `agora hub backup` and keep a separate copy of the standby data.
- `agora hub metrics-token create NAME [--expires DAYS] | list | revoke NAME [--hub-dir DIR]` — Creates, lists or revokes a token for reading this Agora's measurements, changing access when created or revoked.
- `agora hub ssh install NAME [--yes] [--unsigned] [--release-url URL] [--hub-dir DIR]` — Installs this Agora's program on a named remote machine over SSH, changing that machine rather than the running Agora here.
- `agora hub login [--hub-dir DIR]` — Creates a short-lived sign-in code for this Agora.
- `agora password set|clear|status [--hub-dir DIR]` — Sets, clears or checks the screen password for this Agora, changing active sign-ins when set or cleared. Tell people signed in from other machines to sign in again after `set` or `clear`.
- `agora remote tailscale [--serve] [--port N] | status | off [--hub-dir DIR]` — Opens, checks or closes access through Tailscale to the running Agora.
- `agora remote proxy --trust-header NAME --host NAME... [--proxy-addr IP]... [--hub-dir DIR]` — Configures a trusted reverse proxy for access to the running Agora. Before trusting the proxy header, restrict direct access to Agora and allow only a proxy you control to set it.
- `agora hub notify [--ntfy URL | --webhook URL | --test] [--hub-dir DIR]` — Shows or changes where this Agora sends notifications, and can send a test notification.
- `agora hub prices update [--url URL] | set MODEL INPUT OUTPUT [CACHE_READ [CACHE_WRITE]] | unset MODEL [--hub-dir DIR]` — Updates, sets or removes model prices for the cost report.
  If the agent gives a cost in US dollars, the report uses that amount. Otherwise it estimates the cost using the price you set for the model.
  If you have not set a price, the downloaded price takes precedence. For a model missing from that list, the report uses
  the price bundled with Agora if available.
- `agora hub prices auto on [--url URL] | auto off | show [--hub-dir DIR]` — Shows or changes automatic model-price updates in this Agora.
- `agora hub themes on|off|status | update [--url URL] [--hub-dir DIR]` — Turns the shared theme catalog on or off, checks it, or updates it for this Agora's windows.
- `agora hub plugins on|off|status | update [--url URL] | key set FILE | install ID [--yes] | upgrade ID [--yes] [--hub-dir DIR]` — Turns the shared plugin catalog on or off, checks or updates it, or manages its keys and installed plugins.
- `agora hub ssh [add NAME DESTINATION [--port N]] [--hub-dir DIR]` — Lists or adds SSH-connected machines to this Agora.

## Backup and recovery

- `agora hub backup [FILE] [--keep N] [--hub-dir DIR]` — Saves a private copy of this Agora's database while it runs, without changing its live state. Names the two certificate files to keep with it (`hub/ca.pem` and `hub/ca.key`) and warns when the backup lies in this Agora's own folder.
- `agora hub restore FILE [--hub-dir DIR]` — Replaces this Agora's stopped database with a saved backup, changing the state it will use at its next start. Run `agora hub backup` while Agora runs, then `agora down` before restoring. Reports how far the backup reaches, notes that tasks made, taken or reported after it are gone, and jumps new task numbers ahead.
- `agora hub export FILE [--hub-dir DIR]` — Exports this Agora's database for a move without changing its running state.
- `agora hub record [--takeover-off | --takeover MACHINE[,…] [--voter MACHINE[,…]] --days N [--yes]] [--hub-dir DIR]` — Shows or changes the signed address and takeover choices that this Agora and its machines rely on.
- `agora hub takeover --from FILE [--listen ADDR] [--name N]... [--replace] [--yes --old-hub NAME] [--hub-dir DIR]` — Takes over from an exported record on a replacement machine, changing which Agora the machines follow. Back up the old state and stop the former service before taking over.
- `agora hub takeover --from-standby [--listen ADDR] [--name N]... [--yes --old-hub NAME [--max-behind-positions N] [--accept-unknown-lag]] [--hub-dir DIR]` — Takes over from a standby copy, changing which Agora the machines follow. Keep a recent backup and make sure the former service cannot still answer before taking over.
- `agora wing follow FILE [--yes --fingerprint FP] [--data DIR]` — Moves this machine's saved connection to the replacement Agora named by a signed record. Save the current connection and compare the replacement certificate fingerprint through a separate channel first.
- `agora hub import FILE [--replace] [--hub-dir DIR]` — Imports an exported database into a stopped Agora, changing the state it will use at its next start. Stop the destination Agora and back up its existing database before importing.
- `agora hub machines [forget NAME | forget --old] [--refuse-return] [--yes] [--hub-dir DIR]` — Lists or forgets machines in the running Agora; `--refuse-return` also blocks a forgotten machine from reconnecting. Before `--refuse-return`, save the machine's connection details and plan to enroll it again if needed.
- `agora hub machines rename ID "Name" [--hub-dir DIR]   (an empty name shows the host name again)` — Changes the display name of one machine in this Agora without changing the machine's own name.
- `agora hub folders [--machine ID] | forget --machine ID PATH [--yes] [--hub-dir DIR]` — Lists or forgets folders this Agora knows about.
- `agora hub devices [forget DEVICE_ID] [--hub-dir DIR]` — Lists devices or removes an already revoked device from this Agora's list; its revocation still applies.
- `agora hub releases add VERSION [--channel stable|preview] [--release-url URL] [--release-key FILE] | list | remove VERSION [--hub-dir DIR]` — Adds, lists or removes versions that this Agora offers to its machines for updates.

## People, teams and tasks

- `agora pair open [--minutes N] | close | status [--hub-dir DIR]` — Opens, closes or checks the period in which a new device can pair with this Agora.
- `agora team show PROJECT_ID [--json] | lead PROJECT_ID MACHINE/AGENT_ID | role PROJECT_ID MACHINE/AGENT_ID ROLE | unbind PROJECT_ID MACHINE/AGENT_ID [--hub-dir DIR]` — Shows or changes the agents and roles on a project's team in the running Agora (see `agora manual team`).
- `agora team grant PROJECT_ID [--hours N] [--actions ACTION,...] [--include-skip-permissions] | grant PROJECT_ID end [--hub-dir DIR]   (Defaults to create,give. You can also choose take_back_stale and move_on_quota. With move_on_quota the leader can hand a task to another project agent at a checkpoint when a plan runs out.)` — Grants or ends a project's time-limited permission for its leader to make selected task changes (see `agora manual team`).
- `agora team reset-kept PROJECT_ID [--data DIR]` — Clears this machine's saved copy of one project's team while its local service is stopped (see `agora manual team`). Stop the local service and copy its saved team file before clearing it.
- `agora quota project PROJECT_ID [--share on|off [--route ROUTE]... [--no-routes]] | group set MACHINE KIND GROUP [--account ID] | group clear MACHINE KIND [--account ID] [--hub-dir DIR]` — Shows or changes how usage limits and account groups are shared with a project in this Agora.
- `agora quota show [--project PROJECT_ID] [--hub-dir DIR]` — Shows a project's plan-limit routes or the owner's machine groups without changing Agora.
- `agora task advice TASK_ID --project PROJECT_ID [--board MACHINE] [--kind KIND] [--role ROLE] [--hub-dir DIR]` — Ranks where a task could go and shows excluded choices without moving it.
- `agora task checkpoint TASK_ID --project PROJECT_ID [--board MACHINE] [--hub-dir DIR]` — Shows a task's current holder and last handoff point without changing the running Agora.
- `agora task transfer TASK_ID --project PROJECT_ID --to MACHINE/AGENT_ID [--board MACHINE] [--id HEX --claim N] [--hub-dir DIR]` — Transfers a task at its holder's saved handoff point to another live agent in the running Agora.
- `agora task take-back TASK_ID --project PROJECT_ID [--board MACHINE] [--claim N] [--hub-dir DIR]` — Takes a held task back to the open board and tells its agent to stop, changing the running Agora.

## Joining and this machine

- `agora join [ADDRESS] [--id NAME] [--yes --fingerprint FP]... [--include-others] [--replace] [--data DIR]` — Joins this machine to an existing Agora and saves its connection and trust details.
- `agora wing enroll --hub URL --ca FILE|- --code CODE|- --id NAME [--yes --fingerprint FP]... [--include-others] [--replace]` — Registers this machine's local service with an existing Agora using a code and certificate.
- `agora panel` — Opens a local browser connection to the Agora this machine joined and remembers its local port.
- `agora wing trust DEVICE_ID PUBLIC_KEY_HEX [--data DIR]` — Adds one owner's device key to this machine's local trust list, affecting which approvals it accepts.
- `agora wing trust --from-hub [--yes --fingerprint FP]... [--include-others] [--replace] [--data DIR]` — Offers this machine the owner's trusted devices from the running Agora and records any you approve locally.
- `agora wing untrust DEVICE_ID [--data DIR]` — Removes a device key from this machine's local trust list, changing which approvals it accepts.
- `agora wing typing ask | free | status [--data DIR]` — Shows or changes whether typing into this machine's agents from a window needs a grant, updating local policy that the running Agora reads.
- `agora wing message-tools ask | allow | status [--data DIR]` — Shows or changes whether Claude Code agents on this machine ask before they read and send messages between your agents; `allow` needs your own yes in a terminal.
- `agora wing flow status | off | give | give_and_check [--data DIR]` — Shows or changes whether flows can assign tasks or run checks on this machine.
- `agora wing secret set NAME | list | remove NAME [--data DIR]` — Stores or removes secrets for this machine's agents, or lists their names; the values stay on this machine.
- `agora wing reset-buffer [--data DIR]` — Moves aside this machine's unsent updates while its local service is stopped. Stop the local service and save a copy of its unsent updates first.
- `agora wing account add KIND LABEL | list | use KIND ID|default | status ID | login ID | trust ID | remove ID [--data DIR] [--manifests DIR]` — Adds, selects, checks, signs in to, trusts or removes this machine's agent accounts in local files.
- `agora history purge [--data DIR]` — Deletes saved agent chat history from this machine's selected data folder without changing live agent processes. Export any transcripts you need before purging them.
- `agora workspaces [--data DIR] [--worktrees DIR] [--socket PATH]` — Lists this machine's agent workspaces and why they remain, without changing the running Agora.
- `agora workspaces clean [--older-than 7d] [--dry-run] [--data DIR] [--worktrees DIR] [--socket PATH]` — Removes old unused workspaces that have no work to keep; `--dry-run` only shows them. Run with `--dry-run` first and copy any listed folder you still need.

## Windows, updates and extensions

- `agora tui [--hub HOST:PORT --ca FILE --code CODE] [--hub-dir DIR]` — Opens a terminal window onto the running Agora without changing its agents.
- `agora update [--check] [--version X] [--release-url URL] [--release-key FILE] [--unsigned]` — Checks for or installs a signed update. The local service and standby copy use the new program after they restart.
- `agora adapter install NAME [--registry URL] [--root-key FILE] [--yes] [--manifests DIR] | update [NAME] [--manifests DIR] | list | remove NAME [--manifests DIR]` — Installs, updates, lists or removes agent adapters on this machine without running them now.
- `agora agent install NAME --list FILE [--root-key HEX|FILE] [--go-back]` — Installs one agent program from a signed list on this machine without starting it.
- `agora agent source add FILE` — Adds a source for this machine's agent program list without contacting the running Agora.
- `agora wing github forget ACTION [--data DIR] | connect [--project NAME|PATH] | disconnect [--project NAME|PATH] | post-commit [--data DIR]` — Connects a project to its GitHub repository or disconnects it. `post-commit` asks this machine's local service to look for new commits and sends nothing to GitHub. `forget ACTION` clears the record of an action whose outcome is unknown; stop the local service first (see `agora manual github`).
- `agora plugin new ID [FOLDER] | check FOLDER|FILE | pack FOLDER [--out FILE] [--write-hashes] [--watch]` — Creates, checks or packs a plugin on this machine without contacting the running Agora (see `agora manual plugins`).
- `agora doctor [--data DIR] [--manifests DIR] [--socket PATH] [--hub-dir DIR] [--release-url URL]` — Checks this machine's setup and connections without changing the running Agora. Names a damaged or unreadable `github.toml`, agent record or Agora certificate, a data folder open to other users, and unreadable policy lines (never their values).
- `agora manifests older [--json] [--manifests DIR] | set-aside KIND [--manifests DIR]` — Lists this machine's own agent descriptions that are older than the ones built into Agora, or puts one aside under a new name so the built-in one is used.
- `agora manual [TOPIC] [--json]` — Prints a manual topic or its list without changing the running Agora.

To check release files in a local folder, use `agora update --check`. Supply `--release-url` with the folder's
`file://` address and `--version X.Y.Z` with the exact version. A local folder cannot report the latest version.

If `agora doctor` warns that other users can open the folder for agents' working copies, check the permissions on
the path it names. Agora tries to restrict access the next time it starts an agent there. If the warning persists,
follow the instructions for that system.

**Finishing a Linux update.** If `agora update` queues the release for the Linux updater, follow its progress with
`agora doctor`. After installation the updater tries to restart the running local service and standby copy.

If the command asks for a manual installation, have an administrator run the install command shown. Then use the account
that runs Agora to run the full `systemctl --user restart` command shown, including the service names. If only the
restart command appears, the copy is already installed.

After an update from a terminal, the machine card can be out of date until the service starts or reconnects and sends its
state again. Run `agora status` on that machine to check the running version. If the protected copy is still behind,
restarting alone will not update it. Run `agora doctor` to see what remains.

## Started by agents or Agora; no need to run manually

- `agora open-url ADDRESS` — Passes an agent's request to open an address to the running Agora; Agora launches this helper command for the agent.
- `agora wing stdio [--socket PATH]` — Carries a machine connection over standard input and output to the running Agora; connection tooling starts it.
- `agora mesh stdio --socket PATH` — Carries an agent's collaboration connection over standard input and output to the running Agora; the agent's tool starts it.

## Example

`agora --help` lists the commands without changing your running Agora.
