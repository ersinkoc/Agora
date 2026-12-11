# Real-machine run on Linux, 2026-12-11

[Real-machine checklist](real-machine-checklist.md) for **Agora 0.3.67** on Blackview, Ubuntu 26.04.1 LTS, Linux 7.0.0-44-generic,
x86-64. The installed binary was copied before the run (SHA-256
`50a85a59c20819770b6faaa45455dab1bf9a07f6bf49783e408482904ccc84dc`). The fake agent was built from the
`v0.3.67` tag (`a2f802fbf05f661e205232061008c381d364aaa3`). The run used disposable data folders, loopback listeners and
generated Git repositories. Browser checks used headless Chromium 156.0.8078.4 with the web window embedded in the same binary. The
machine's existing hub, node, agents, profiles and services were left in place.

## Results

Of the 73 rows, 16 passed, 34 were exercised in part, one failed and 22 were skipped.

| Row | Result | Observation |
| --- | --- | --- |
| RM-01 Node on Linux and macOS: terminals, agents, git, files | Partial | Terminal entry, response, and the fixture Git file worked through the CLI. The embedded web window started a shell and relayed terminal input and output. Files and Changes were checked separately where shown below. |
| RM-02 Node on Windows: ConPTY, job objects, named pipe | Skip | Requires Windows for ConPTY, job objects and the named pipe. |
| RM-03 Hub with the web window, many machines | Pass | The embedded window listed both Linux machine cards as Online. Each of the two machine-qualified Shell terminals accepted input and returned its response. |
| RM-04 A machine is online while its link is (silence noticed in 25 s) | Pass | The CLI showed the silent fixture node offline after 24.9 s. The browser displayed “offline · 25 sec” at about 25.4 s, recovered after the fixture node and hub resumed, and kept the fake agent. |
| RM-05 Old machines shown apart; forget one, clean up old ones | Partial | The owner forgot one offline node in the CLI and the other node stayed online. The old-machines section requires a node that has been absent for 24 hours. |
| RM-06 `agora` on a fresh machine starts a hub and a node here | Partial | A fresh preconfigured loopback deployment started its hub and node through the normal front door. A freshly signed-in browser opened Home and retained it after reload. The interactive first-run and login service were outside this run. |
| RM-07 Pairing: find a hub on the network, approve on the hub | Partial | The owner compared the challenge numbers, refused one loopback join and approved the next, after which pairing closed. LAN discovery and approval in the window were outside this check. |
| RM-08 Machines reachable only over SSH | Skip | No disposable remote SSH login or service manager was available. |
| RM-09 Direct client ↔ node path for terminals | Skip | The checklist has no shipped direct-terminal path to exercise. |
| RM-10 `agora update` (self-update) | Pass | The pinned release key verified the public downloads. `update --check` reported 0.3.67. A second copy moved to 0.3.66 and back to 0.3.67, matching its original SHA-256 after the round trip. [Releases](https://github.com/ersinkoc/Agora/releases/tag/v0.3.67). |
| RM-11 L1: terminal agents from manifests (built-in: claude-code, codex, wrongstack) | Partial | A fake terminal manifest started and reported its working folder. The built-in programs and state transitions were outside this check. |
| RM-12 L2: ACP agents (built-in: opencode-acp, wrongstack-acp, antigravity-acp) | Partial | A fake ACP agent completed a prompt. The built-in ACP agents and their account setup were outside this check. |
| RM-13 L3: adapter processes, installed from the signed registry | Partial | The fake adapter recorded its working folder and requested approval through the embedded window. The signed Allow cleared the request and its conversation showed its answer. The registry and repeated crash backoff were outside this check. |
| RM-14 Agents run in the selected folder; worktrees optional | Partial | The fake L1 agent reported the selected repository as its working folder. A second launch reported its distinct worktree under the disposable data home. The window's picker was outside the CLI check. |
| RM-15 Launch options, including "do not ask" modes | Pass | The window required Start without asking before launch. The fake terminal then received `--fake-skip-permissions`. |
| RM-16 Start with model, effort and mode | Partial | The fake agent received `--fake-model m1 --fake-effort high` from the normal CLI launch settings. The window and the helper's card were outside this check. |
| RM-17 Agent login and accounts on a node | Partial | A synthetic account was created, signed in with its fixture command, selected, and used to start a fake agent. No vendor account was used. |
| RM-18 Install and update coding agents on a machine from the window | Partial | Doctor ran against the disposable fixture node. The run did not exercise the package installer or a vendor updater. |
| RM-19 A missing agent kind says why | Pass | Starting the fake kind with a missing executable returned `agent.program_missing` and named the program and PATH. |
| RM-20 Resume after the node restarts (session ledger) | Partial | After restarting the supervised node, its terminal agent had the same ID and process. The run did not exercise the ledger's offer to resume a stopped process. |
| RM-21 An agent starts helpers, with the user's signed approval | Skip | Signed approval for a fake adapter's request was checked in RM-24. The run did not set up and revoke an agent-origin helper start allowance. |
| RM-22 Workspace clean-up and disk limits | Partial | The workspace list included the running agent's disposable worktree and a cleanup dry run left it in place. Aging, deletion and disk limits were outside this check. |
| RM-23 Agent confinement (sandbox) | Skip | The Blackview run used a separate data folder in the same OS account. The confinement checks require a disposable OS account or VM. |
| RM-24 Approvals signed by a device the node trusts | Pass | The embedded window displayed the fake agent's permission request. The trusted browser's signed Allow cleared the request and the agent answered. |
| RM-25 Trusting your devices in one step | Skip | Two browser profiles were used for Clipboard. The device approval and removal sequence was not exercised. |
| RM-26 Team mode: people, roles, audit | Partial | The owner created a fixture viewer, granted and revoked its generated project, and checked member, owner and viewer role changes in the hub CLI. The browser and terminal-client role views were outside this check. |
| RM-27 Agents message each other across machines (mesh) | Partial | A cross-machine message appeared once in the recipient's inbox with source-node provenance. Window deduplication and the offline-delivery notice were outside this check. |
| RM-28 A reply keeps its link across machines | Pass | A cross-machine reply in the original sender's inbox retained the original message link. |
| RM-29 Shared project board (tasks, leases) | Pass | A fake agent created, claimed, and completed its task and acquired and released a path lease on its project board. |
| RM-30 The node updates in place without stopping agents | Partial | The supervised executable copy updated from signed 0.3.67 to 0.3.66 and back through the CLI. The same fake agent ID and PID survived both restarts. The window's update and bridge reconnection were outside this check. |
| RM-31 A read-only metrics token | Pass | A hub-issued metrics token returned HTTP 200 and Prometheus counters at `/api/metrics`, HTTP 401 at `/api/audit`, and HTTP 401 for metrics after revocation. |
| RM-32 The Windows binary is code-signed | Skip | Requires a signed Windows executable. |
| RM-33 A confined agent gets a git configuration the node wrote | Skip | See RM-23 for the missing disposable confinement account. |
| RM-34 A terminal holder keeps agents alive when the node stops | Partial | The holder kept the fake terminal process alive across the supervised node stop and restart. The run used the process ID and agent list as evidence. It did not measure a running counter or inspect both clients. |
| RM-35 The file browser does not show secret files | Partial | The file browser marked the generated `.env` and `id_rsa` files private and omitted their contents. The Changes and terminal-client privacy views were outside this check. |
| RM-36 A replayed revocation does not undo the owner's re-trust | Skip | The explicit local re-trust sequence after device removal was outside the run. |
| RM-37 A confined agent cannot use the node's control socket | Skip | See RM-23 for the missing disposable confinement account. |
| RM-38 A confined agent reaches only the unix sockets it is given | Skip | See RM-23 for the missing disposable confinement account. The pathname socket allow-list also needs macOS. |
| RM-39 A confined agent gets its login from a secret the node holds | Skip | No disposable confinement account and no credential-injection fixture were used. |
| RM-40 Machine and hub certificates renew themselves | Partial | Doctor reported 89 days remaining for both the node and hub certificates. The disposable certificates did not reach renewal age. |
| RM-41 Any machine can be the hub, with takeover | Skip | The loopback run did not include the separate named hub and signed transfer fixture needed for a manual takeover. |
| RM-42 Preview an agent's local web server | Partial | The generated page loaded from the hub's preview origin, different from the node's loopback port. Reopening reused that origin. The checklist's size presets and separate tab were outside this check. |
| RM-43 A structured agent's chat history survives the node, read in pages | Partial | The short chat hid Load earlier messages. Reload showed the newest turn and excluded the oldest until paging. Older pages inserted above the reading position and reached the start. Node restart and the terminal-client reader were outside this check. |
| RM-44 A structured agent's conversation is complete (thinking, tools, plan, effort) | Partial | The fake conversation displayed thinking, plan and tool states. Stop, queue and approval outcomes were displayed in the embedded window. The terminal client was outside this check. |
| RM-45 Plan limits of subscription agents | Skip | No disposable subscription or plan-limit fixture was used. |
| RM-46 The ACP registry as a source of agent kinds | Partial | The CLI listed 40 bundled ACP registry kinds. Setting `agents.registry = off` on the disposable node removed them after restart and kept the hand-written fixture kind. No registry update or install was attempted. |
| RM-47 Structured agents survive a node restart | Partial | After the supervised node restarted, the same fake ACP agent ID accepted and completed another prompt. The real ACP programs were outside this check. |
| RM-48 A plain terminal shows the agent program running in it | Skip | No fixture started a recognized agent program within an already running plain shell for foreground detection. |
| RM-49 A project's kanban board; a task dispatched to an agent | Partial | The window started a fake adapter for a backlog card and gave it the card. The ordinary Give action also dispatched a backlog card from the browser. The terminal-client dispatch and refusal sequence were outside this check. |
| RM-50 A ready helper agent | Pass | The window listed the built-in Helper, saved a preset for the fake adapter, and started it from the command search. The configured first message reached it and its answer appeared. |
| RM-51 Review screen and file browser | Partial | Changes and Files opened and showed the generated repository's fixture edits. These browser scenarios cover the read and change views with their fixture interactions. |
| RM-52 A diff names every changed file even when cut | Partial | The released node returned `diff_truncated` and both file paths over its control API. The later file's hunk was beyond the diff byte limit. The bounded-diff browser fixture did not reach the review list. |
| RM-53 A shared terminal takes the smallest window's size | Pass | Both windows and the shell agreed on the smaller size (109×32). Closing the small window restored 199×52. A trace of TerminalResize commands confirmed that the sizes settled in both rounds. |
| RM-54 Phone-sized window | Skip | No iOS or Android device was available against the isolated hub. |
| RM-55 Screen password for remote sign-in | Partial | Setting a password signed out the other browser. Changing it rejected an incorrect current password and confirmed the saved change for the correct one. Remote sign-in from another machine was outside this check. |
| RM-56 Tailscale (rung 3): `agora remote tailscale\|status\|off`, public-address rule, doctor checks | Skip | No test tailnet or second tailnet device was available. |
| RM-57 Trusted reverse proxy or tunnel (rung 4): `agora remote proxy`, Host/Origin checks, real client address | Skip | No disposable trusted-proxy or tunnel fixture was configured. |
| RM-58 Layouts and themes | Partial | Panes split and moved, a follow-approval pane advanced when the request was answered, and fixtures fitted at desktop and phone widths. A full theme and import/export sweep was outside this check. |
| RM-59 Terminal client (TUI) | Partial | The terminal client displayed the fake agent at 80×24 and stayed connected when resized to 120×40. The file readers and approvals were outside this TUI check. |
| RM-60 Desktop app | Skip | No disposable desktop workflow artifact was available for installation and LAN verification. |
| RM-61 `agora agent list` lists the agents a node found interrupted | Partial | After the fixture node and its fake terminal process stopped, the new node listed the agent as `interrupted` with `start-again`. Plain resume was refused and `--again` started a new process in the same folder. The ACP interrupted row was outside this check. |
| RM-62 A structured agent can be allowed always (the agent decides how long it keeps the answer) | Partial | The trusted embedded window offered Allow always and the fake ACP agent returned `selected:allow_always`. The terminal-client sequence and an agent that remembers a real decision were outside this check. |
| RM-63 A window that opens, reloads or reconnects shows the recent Team chat | Partial | The embedded window showed the fake agents' message once, including after each of two reloads. A second tab and a hub restart were outside this check. |
| RM-64 A window that attaches late gets the program's history and modes (mouse, wheel, focus, alternate screen, cursor shape) | Pass | The terminal replay restored history, pointer, focus and wheel behavior when a browser attached late. The test also exercised late attach behavior in the Linux terminal client. |
| RM-65 A widget kit and one danger colour (red for failed, errors, deletions, destructive actions and acting without asking; amber only for needs you) | Skip | The layout, theme and launch-confirmation scenarios ran individually. The four danger states were not checked across all six themes. |
| RM-66 Flows on a machine's board | Skip | The 0.3.67 tag contains the parser and runner. This release offers no end-to-end flow setup and execution on the board. |
| RM-67 Team chat rooms and mailbox | Pass | The post reached the two agents in its project and was absent from the other project. The room's unread count cleared after the receiving agent read its inbox. The project post remained available after reload and opened in the phone-width reader. |
| RM-68 Agents start agents under an owner's grant | Fail | The owner's More menu for the receiving machine omitted “Let agents start agents…”. The run could not sign a grant or exercise the carried start. See the finding below. |
| RM-69 Clone from the start window | Pass | The browser cloned the generated HTTPS repository, showed progress, and selected the completed folder. The shell's `pwd` matched it. The stalled clone reappeared after a reload and its cancellation removed the unfinished checkout. |
| RM-70 The signed automatic takeover part | Skip | The hub bound only to loopback. The release requires a reachable named hub and declared standby candidates for the signed takeover part. The failover drill has its own checklist. |
| RM-71 Release check and update from the window | Partial | Check now exposed a signed test release from the loopback feed. Get it downloaded and kept it in the test hub. The fixture was never installed. RM-30 covers an update on a copied executable. Hub restart and Update everything landed after 0.3.67. |
| RM-72 A terminal agent's Conversation | Pass | The fake terminal transcript appeared in Conversation in file order. The new exchange appeared once, and the pane showed the same conversation. A plain terminal had no Conversation switch. |
| RM-73 Private Clipboard in the window | Pass | Two independent browser profiles enrolled, matched the confirmation and transferred the fixture text. The receiving draft and an explicitly approved terminal paste worked. The scenario also checked clearing the shared item. |

## Start grant menu missing

On v0.3.67, start a disposable hub and two enrolled nodes with the same generated project. Open the owner's window. In Machines, open
the receiving machine's More menu. The machine was online. The menu showed Copy machine ID, Agent settings and Let this machine
take over, and omitted Let agents start agents. The action stayed absent after a full browser reload and was absent on the hub's machine card too.

Both the node and hub advertise `agent.start_grant.v1` for their link. The allow-list in `crates/agora-hub/src/projection.rs` omits
it from `NodeCapabilitiesChanged` and the machine snapshot. The window's `startGrantOffered` check therefore hides the menu entry.
This prevents the owner from starting the grant procedure in the embedded window. The fix landed on `main` in `de302a51d` (`t-6280`).

### Recheck on the 0.3.68 release candidate

The debug build at `486a01ce0` embedded the web bundle from that commit. Its SHA-256 was
`43740c95e348ec88348903e11c86372b8b94bec3bc451a5c0648f25792e8b34e`. The version string was still 0.3.67 at this
pre-release commit.

The receiving node's More menu offered “Let agents start agents…” as soon as the node was online and after a reload. The owner
signed a grant for the fixture project and Shell kind on that node. A fake requester on the first node started one fake Shell
on the second. Its machine card and agent list showed the new Shell. The owner ended the grant in the window, and the fixture
was then stopped.
