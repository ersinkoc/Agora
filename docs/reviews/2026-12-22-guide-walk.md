# Following the guides on Linux, 22 December 2026

This repeats the [14 December run](2026-12-14-guides-gmktec.md) after the change to project tabs.
All 17 pages had changed since that run, 11 since v0.3.93. Start with **Projects**, choose the project,
then choose **Tasks**, **Team** or **Flow**. A word can still occur in the translations after its button is gone.

## Scope and method

- Compared v0.3.93 with main. The development CLI was the local build from the first-hour work, before
  the later listener check in `8f4eb36c2`. Checked command spellings against the usage block on main too.
  The web build was from `d452dce94`. The recovery regression tests used the change in `6441340f6` on top of `45f215162` and again on `7fed7e1eb`.
- Fresh Linux homes, temporary repositories with an initial commit, loopback, test sign-ins and
  `agora-fake-agent`. The command runs had their own process and network namespaces. Two homes paired by
  comparing both numbers before accepting. A separate browser context represented a second person.
- The [Linux first hour](2026-12-22-linux-first-hour.md) covers the install, first start, restart, update
  and removal. See also the [Windows run](2026-12-22-windows-first-hour.md). This run did not change login
  services, install system profiles, use a provider account, publish an address or send a notification.
- “Works” below applies to the steps in the evidence column. The last column names the parts that need another
  environment or were only read. “Fixed” means the guide changed.

## Results

| Page | Result | What happened | Outside the run |
| --- | --- | --- | --- |
| [Board](../guides/board.md) | Fixed | Both windows opened Overview. Added a card, enabled Review, checked the report, read the project ID and gave a task to a running agent. A blocked card stayed put. | Live plan readings and a cross-machine parent notification |
| [Team](../guides/team.md) | Fixed | Created a member, granted copies on two nodes, signed in separately, matched the fingerprint and trusted the selected device. Changed role, revoked and removed. Verified the audit chain with its saved link and exported filtered rows. | A person's browser on another network |
| [Keep confined agents running](../guides/keep-confined-agents-running.md) | Fixed | With worktree confinement and hold on, terminal and chat survived the restart. Built-in Shell stopped. With hold off the confined processes stopped. The guide now names the exception and the doctor output. | Windows confinement |
| [WrongStack](../guides/wrongstack.md) | Fixed | Fake wstack version probe, doctor and agent start selected host mode. Corrected the diagnostic to look for. | Real WrongStack reports, wake, resume, links, approval and provider behavior |
| [Hub operations](../guides/hub-operations.md) | Fixed | Both backups, a path with spaces, restore with the old database kept, export, fresh import, restart, all ten settings checks and a local plugin package passed. Signed export and manual standby takeover both required a separate hub start on the joined peer. See below. | A stale export after a second loss, real failover and notification delivery |
| [Remote hub](../guides/remote-hub.md) | Works | Local CA and fingerprint, password prompt twice, login code, status and off. Serve refused without a password and reported the absent Tailscale command with one. | Tailnet, Funnel, public listener, proxy, tunnel, outside device |
| [Add a machine](../guides/add-a-machine.md) | Fixed | Pair, join, close, status, machines, folders, devices and standby allow, enable, follow, withdraw and disable passed. A joined terminal needs explicit sign-in below. Agent updates are on Updates. | SSH deployment, platform prompts, updater and automatic election |
| [Add an agent](../guides/add-an-agent.md) | Fixed | Fake chat, Shell, worktree start, list, stop, dry-run and cleanup. An empty account could be added, selected and reset. Checked typing, secret and adapter lists. | Provider sign-in, actual secrets, external packages, registry changes, administrator commands |
| [Conversation download](../guides/conversation-download.md) | Works | History → Download as Markdown produced conversation.md containing the supplied prompt on both builds. | Earlier provider sessions and truncation limits |
| [Flow permission](../guides/flow-permission.md) | Fixed | All three commands changed the reported status. | Native permission dialog |
| [Turkish flow trial](../guides/flow-trial-tr.md) | Fixed | Opened Turkish setup on both builds. Main passed the signed shared flow through a developer, a local check, a second reviewer, acceptance and stop. | Real agents and project tests |
| [Frame colours](../guides/frame-colours.md) | Fixed | The machine settings swatch, a second browser’s change and removal synchronized on both builds. | Physical devices |
| [Install](../guides/install.md) | Fixed | First-hour run above. Checked the offline desktop form in Chromium against the connection resources in both versions. | Native install on other systems, preview deployment |
| [Share the guide](../guides/share-the-agora-skill.md) | Works | Share the Agora guide added the agora-mesh skill on both disposable hubs. Two Shell agents in the same folder ran the guide's send and inbox lines on their own sockets. A third call created a card. | PowerShell and whether a real assistant loads a skill |
| [Plan limits](../guides/usage-plan-limits.md) | Works | Live empty Usage, 12 demo combinations of theme, width and language, and four folding tests passed. | Provider logins |
| [Guide index](../guides/README.md) | Works | Followed local links and checked manual entry. | None |
| [README](../../README.md) | Works | First hour, project init, agent prompt with wait, idle and timeout for blocked, JSON events, plugin new, pack and check. | SSH install, external agent catalog, login services and full source rebuild |

## Reproducing the two command traps

1. On a new peer, `agora tui` exited 2 asking where to connect. The hub's own terminal can use its local
   hub folder. On the peer, `agora hub login` on the original machine supplied the one-use code for
   `agora tui --hub HOST:PORT --ca FILE --code CODE`. The peer's `~/.agora/link/ca.pem` matched the hub's
   certificate file. The terminal fingerprint under `v` matched the one listed by `agora node trust --from-hub`.
   Trusting just that fingerprint worked on both builds. Prepare this before losing the hub.
2. On a shared card, `agora task advice` with the full `id:` project identity reported sharing off on a fresh project.
   Group set without an owner terminal, with sharing off or without trust did not set a group. With the verified
   terminal and the test machine opted in, set, show and clear worked. Grouping and the automatic fold in Usage
   are separate. No real plan was required.

## When the replacement is still waiting for its hub

A signed record and a running hub are separate steps. In a private network, we paired a fresh replacement,
verified the terminal fingerprint, exported the original signed hub, shut it down, took over and followed
the new record after comparing its fingerprint. We ran the sequence twice with each binary. All four produced epoch 2.
In each case `machine.toml` still had only the node role. Starting `agora` alone gave connection refused.
Adding `--listen` had the same result. Service installation selected only the node and could not register it
in the isolated session without a service manager. Starting `agora hub run --listen ADDRESS:PORT` in a
separate terminal connected the peer in all four cases.

The development build’s manual standby takeover also said the hub was already running while nothing was
listening. Starting it explicitly worked. The new messages use the saved role, folder and listener. All four regression cases failed on the old hint.
With the change, a node-only machine, another folder and another listener each got the explicit command.
An exact match got `agora`. All four preserved the settings file byte for byte. Fresh English and Turkish
runs using the new binary both connected after the printed command and fingerprint check. One earlier attempt
under build load timed out before pairing. It passed with a longer startup wait in a new home.
The proposed [ADR-0086 amendment F](../adr/0086-any-machine-can-be-the-hub-one-authoritative-hub-with-takeover.md)
would make persistence an explicit choice. No roles or service registrations changed in the fix.

## Browser coverage

A temporary Chromium driver used `scripts/browser-harness.mjs`, two nodes with the same project ID and
two browser contexts. Both runs had zero page errors. The test read the navigation labels, created a card,
checked the task list through the fake agent, switched on Review and read the reported card. It opened the
Turkish setup, then signed a member in separately. It also read the Markdown download back from disk.
A separate disposable hub received the built-in guide from Settings.

Both builds passed `e2e-board-give` and `e2e-frame-colours-sync`. Main passed `e2e-flow-shared`
with a tracked-file check in place of the template's default `cargo test`. The quota checks were
`e2e-quota-narrow` and `quotaFold.test.tsx`. Home's task progress check, `e2e-home-plan`, also passed.

## Release and development differences

The project and machine paths above are the same in both windows. The old guide names were already stale
in 0.3.93. The reviewed commands did not require a new verb on main. The role-specific startup messages
are new. On 0.3.93, use the explicit hub command after a manual takeover on a joined machine even if the
message offers plain `agora`. The [first-hour report](2026-12-22-linux-first-hour.md) details the separate
startup and status differences. The address and port in these examples were local to each test network.

## Name inventory

The table groups repeated examples, aliases and values. The name index was read against both versions. Commands omit the leading `agora`. Names in the command
column occur in both versions' help. Parameters such as HOST, FILE, IDs and example LAN addresses are substitutions.
The last column includes paths, switches and control names checked against the guides, source and English resources
(Turkish for the trial). It includes controls that appear only with a particular role, platform or service.
The results above distinguish observed behavior from a spelling check.

| Page | Commands and command families | Window, settings and locations |
| --- | --- | --- |
| README | `agora`, `update`, `--ui`, `project init`, `pair open`, `join`, `hub ssh install`, `doctor`, `agent prompt`, `agent wait`, `events`, `plugin new`, `plugin check`, `plugin pack`, `service install`, `agent install`, `hub takeover`, `hub run`, `hub login`, `agent start`, `hub code`, `node enroll`, `node run` | Agents, Everyone, Install, Open in Safe Mode, Reach from anywhere, Settings, Shell, Start Agora here, Start an agent, Update everything, `install.sh`, `install.ps1`, `--desktop`, `--no-desktop`, `--service`, `--no-service`, `--no-modify-path`, `--version`, `--dir`, `--base-url`, `.sha256`, `.sig`, `release-key.pub`, `~/.local/bin`, `$AGORA_HOME/release-key`, `.agent-project.json`, `--worktree`, `target/release/agora`, `https://localhost:7443/` |
| index | `manual` | Flow permission |
| add-a-machine | `hub ca`, `hub fingerprint`, `pair open`, `--listen`, `down`, `agora`, `doctor`, `web`, `pair status`, `join`, `node trust`, `--ui`, `hub login`, `service install`, `status`, `node enroll`, `tui`, `panel`, `pair close`, `hub machines`, `hub folders`, `hub devices`, `hub ssh add`, `node stdio`, `hub standby list`, `hub standby withdraw`, `hub standby disable`, `hub standby run`, `hub run`, `hub record`, `hub code`, `hub standby enable`, `hub standby allow`, `hub takeover` | Add a machine, Agent updates, Allow a new machine to join, Back to Home, Check, Check for update, Deny, Devices and trust, Flow permission, Get it from this address, Hub, Installed version, Installed version unknown, Last checked, Last updated, Machine, Machines, My machines, Needs to join again, No check recorded, No update recorded, No version check for this agent, Number, Numbers match…, Offline, Online, Permissions, Review, Review and decide, Settings, Standby, Start an agent, Start an agent here, Up to date, Update, Updates, Yes, they match, the new machine, `192.168.2.111:7443`, `ca.pem`, `~/.agora/link/ca.pem`, `standby/`, `--old-hub`, `--max-behind-positions`, `--accept-unknown-lag`, `--takeover`, `--takeover-off`, `--voter`, `--days` |
| add-an-agent | `agora`, `node trust`, `join`, `agent start`, `agent list`, `agent stop`, `agent kinds`, `manual files`, `node account list`, `node account add`, `node account login`, `node account status`, `node account use`, `node typing status`, `node secret list`, `node secret remove`, `agent source add`, `adapter list`, `adapter update`, `adapter remove`, `workspaces`, `workspaces clean`, `doctor`, `confinement prepare-folder`, `confinement enable-namespaces`, `confinement disable-namespaces`, `down` | +, Add a project, Add project, Agents, Allow, Allow always, Ask another device to approve, Asks for permission, Back to Home, Browse folders, Chat, Close agent, Context, Continue one, Conversation, Copy, Copy last reply, Create an isolated working copy, Devices and trust, Find in terminal, Fingerprint, History, Home, Idle, Installed, Keep it running, Known folders, Large editor, Load earlier messages, Machine, Name and fingerprint, Needs you, Newer, Next message, Not installed, Older, Options, Permissions, Plan limits, Previous message, Reconnected, Refresh terminal history, Resume, Runs without asking, Search questions and replies, Send, Settings, Shell, Show earlier, Start, Start again, Start an agent, Start with, Terminal, Terminal history, Ubuntu, Untested, Usage, Use this folder, Windows, Working, Working folder, You, Agent, `~/.agora/data/policy`, `--data`, `resume.restore_permissions`, `/resume`, `/clear` |
| board | `quota project`, `quota show`, `task advice`, `tui`, `node trust`, `quota group set`, `quota group clear`, `hub task-review enable`, `hub task-review notify-parent` | Accept, Add an agent, Add task, Added, A–Z, Backlog, Blocked, Column, Depends on, Description, Doing, Done, Give the task, Give to an agent, Helper, Labels, Machine, Newest, Overview, Priority, Project identity, Project settings, Projects, Read report, Return to Backlog, Review, Shell, Start a new agent for this task, Task order, Tasks, Title, To do, Turn Review on, Workspaces, Agent, Start … for this task, `workspace_status`, `task_create`, `task_list`, `task_claim`, `task_complete`, `id:`, `folder:`, `--board`, `--account`, `quota.share_to_projects`, `~/.agora/data/policy` |
| conversation-download | — | Changes, Could not download this conversation. Reopen the history and try again, Download as Markdown, Earlier saved session, History, Notice, Permission request, Preparing download…, Thinking, You, `conversation.md` |
| flow-permission | `node flow status`, `node flow off`, `node flow give`, `node flow give_and_check` | Assign tasks to agents, Assign tasks to agents and run checks, Change permission…, Copy, Copy machine ID, Flow permission, Machines, Off, Permissions, Receive tasks, Receive tasks and run checks, Rename…, Save permission, Settings, Status unavailable, Terminal commands, `~/.agora/data/policy`, `%USERPROFILE%\.agora\data\policy`, `--data`, `flow`, `off`, `give`, `give_and_check` |
| flow-trial-tr | — | Adımlar, Akış, Akış izni, Akış kur, Akış kur…, Akıştaki görevler, Akışı başlat, Akışı durdur, Başkasını seç, Başlat, Bu görev için durdur, Değişiklikleri kaydet, Durdur, Ekip, Etiketler, Geliştir, test et, incele, Geliştirici, Görev alımı, Görev alır, Görev alır ve denetim çalıştırır, Görev ekle, Görevler, Hangi işi kim yapar, Hangi kartlar, Makineler, Proje ayarları, Projeler, Süre, Sınırlar, Sıradaki, Vazgeç, İmzala ve başlat, İncelemeyi aç, İnceleyen, İzin sormadan çalışan ajanlara da görev verebilsin, İzinler, İzni değiştir…, İzni kaydet, `flow`, `give`, `give_and_check` |
| frame-colours | — | Appearance, Frame colour, Keep my themes the same on my devices, Machines, More, Safe mode, Settings, This window |
| hub-operations | `status`, `hub ca`, `hub backup`, `down`, `hub restore`, `doctor`, `hub machines`, `hub export`, `hub import`, `hub takeover`, `hub run`, `agora`, `service install`, `hub fingerprint`, `node follow`, `--ui`, `hub fleet status`, `hub remote-helpers status`, `hub notify`, `hub token list`, `hub metrics-token list`, `hub prices show`, `hub releases list`, `hub plugin list`, `hub plugins status`, `hub themes status`, `plugin check`, `hub ca path` | `machine.toml`, `hub_dir`, `--hub-dir`, `hub.db.before-restore`, `--listen`, `--yes` |
| install | `hub ca`, `hub fingerprint`, `agora`, `--help`, `service install`, `web`, `update`, `desktop`, `doctor`, `hub releases add`, `status`, `down`, `--listen`, `service status`, `service remove`, `password status`, `hub run`, `hub ca path` | Add a machine, CA certificate, Confirm, Connect, Connect to your Agora, Get it from this address, Going back, Home, Known folders, Machines, Settings, Start an agent, Stop it, The fingerprints match, Your Agora's address, `~/.local/bin/agora`, `AGORA_INSTALL_DIR`, `AGORA_HOME`, `machine.toml`, `~/.agora/hub/ca.pem`, `~/.agora/link/ca.pem`, `~/.agora/hub/hub-policy.toml`, `hub.releases.check`, `update.channel`, `update.auto`, `AGORA_RELEASE_URL`, `--release-url`, `--base-url`, `--unsigned`, `allowed_signers`, `agora-desktop-manifest.json`, `agora-manifest.json`, `agora-manifest.json.sig`, `~/.agora/logs/hub.log`, `node.log` |
| keep-confined-agents-running | `down`, `agora`, `agent list`, `doctor` | Shell, `sandbox`, `sandbox.hold`, `AGORA_WINDOWS_CONFINEMENT` |
| remote-hub | `hub ca`, `hub fingerprint`, `password set`, `hub login`, `agora`, `remote status`, `doctor`, `remote tailscale`, `pair open`, `join`, `remote off`, `service install`, `password clear`, `remote proxy`, `hub code`, `--ui`, `down` | A browser wants to sign in, Add a device, Also trust it on my machines, Another Tailscale rule, Ask again, Ask the owner to approve this browser, Code, Deny, Devices and trust, Get it from this address, Listening on, Numbers match…, Open it from another device, Open to the internet, Public names, Reach from anywhere, Screen password, Set the screen password, Settings, Sign in, Sign-in and lock, Tailscale, Tailscale address Agora set up, Turn off Tailscale access, Turn on Tailscale access, Use a code instead, Where you're signed in, Yes, they match, one, `remote.from_window`, `127.0.0.1:7443`, `.ts.net:8443`, `--port`, `SERVER-IP:7444`, `agora.example.com`, `--host`, `--trust-header`, `--proxy-addr`, `public-url`, `remote-proxy`, `ca.pem` |
| share-the-agora-skill | `agent start`, `agent list`, `node trust`, `manual mesh`, `manual board`, `mesh stdio` | A skill, Add, Every project, For, Instructions, Name, Settings, Share the Agora guide, Shared with agents, Shell, Sign and share, Start an agent, Team, Update the Agora guide, What it is, When to use it, `docs/skills/agora-mesh/SKILL.md`, `AGENTS.md`, `agora-mesh`, `workspace_status`, `send_message`, `inbox`, `task_create`, `~/.agora/m/agent-1.sock`, `~/.agora/m/agent-2.sock`, `$AGORA_HOME/m` |
| team | `manual team`, `hub user list`, `hub user projects`, `hub fingerprint`, `hub user login`, `hub audit verify`, `hub audit export`, `hub user role`, `hub user revoke`, `hub user remove`, `node untrust`, `hub user grant`, `hub user add`, `node trust` | Ask the owner to approve this browser, Code, Devices and trust, Devices of other people, Projects, Screen password, Settings, Sign in, Tasks, Team, Use a code instead, member, owner, viewer, `MACHINE/PROJECT`, `https://192.168.2.111:7443/`, `--role`, `--include-others`, `--fingerprint`, `SEQ:HEX`, `--allow-unlinked`, `--who`, `--since` |
| usage-plan-limits | `tui` | Allow merging again, Its plan limits no longer match, Not the same account, Same account on, Same account: these machines report the same limits, Their plan limits differ right now, These are one account, These machines report the same plan limits, so they are shown as one account, Usage, Usage by machine, You keep this apart from |
| wrongstack | `doctor`, `agora`, `mesh stdio`, `agent standby`, `down`, `agent resume`, `agent prompt` | Resume, `manifests/agents/wrongstack.toml`, `wstack --version --json`, `--from-agora`, `AGORA_AGENT_SOCKET`, `AGORA_REPORT_TOKEN`, `AGORA_HOST_PROTOCOL`, `AGORA_AGENT_BIN`, `--mcp-config`, `--skills-dir`, `--shared-work`, `--provider`, `--model`, `--effort`, `--yolo`, `--no-yolo`, `links.open_in`, `/resume`, `/clear` |

The desktop connect screen has its own English resources. The hook choices shown by Codex and operating system
menus such as Installed apps come from those programs. The WrongStack guide also names its own protocol fields
and environment variables. They are integration details, not buttons.

Run `scripts/check-docs.sh` for the offline command check. It compares command words and options with the
English CLI usage, including the Shell pipeline. Seven deliberately bad examples failed. It does not check
argument values, access, service availability, switched-off policies or which tab contains a control.
