# Real-machine checklist on macOS, 2026-12-11

Task t-6177 follows the [real-machine checklist](real-machine-checklist.md) at `343154d55`. The test machine was an Apple M4 MacBook
Air running macOS 27.2.1 (26B131), arm64. The terminal client ran at 80 × 24. Release web fixtures used headless Chromium 158 at
device scale 1. The layout check also used 1440 × 900 and an emulated 390 px viewport.

The signed arm64 CLI and disk image were from Agora **0.3.67** (`a2f802fbf`). Their release signatures and published SHA-256 digests
verified. The fake agent came from that tag. Browser tests served the CLI's embedded release assets, using the repository fixtures
with disposable homes, users and projects on loopback. Node restart and signal tests affected only the disposable services.
The second loopback node was a separate enrolment on the same Mac.

## Results

16 passed, 26 partially verified, and 31 skipped. A partial result
describes the part verified and the remaining coverage. For an overall pass count, a partial result is unverified.

| Row | Capability | Result | Observation |
| --- | --- | --- | --- |
| RM-01 | Node on Linux and macOS: terminals, agents, git, files | Partial | A Shell wrote a sequential counter in the selected fixture repository. The web tests exercised files and changes. The Shell close and its Left behind summary were not exercised. |
| RM-02 | Node on Windows: ConPTY, job objects, named pipe | Skip | Windows only. |
| RM-03 | Hub with the web window, many machines | Pass | Two independently enrolled loopback nodes appeared in the release window, with their own agents and working terminals. This used one physical Mac. |
| RM-04 | A machine is online while its link is (silence noticed in 25 s) | Pass | A frozen node went offline after 25.385 s and was online again 28 ms after resuming. Its agent stayed running. The window also recovered after a hub freeze and restart. |
| RM-05 | Old machines shown apart; forget one, clean up old ones | Skip | No fixture carried a machine aged beyond 24 hours. |
| RM-06 | `agora` on a fresh machine starts a hub and a node here | Pass | An empty home started a hub and node and opened the signed-in terminal client. The supervisor recorded signal 9, started a different node process, and the fixture Shell survived. |
| RM-07 | Pairing: find a hub on the network, approve on the hub | Skip | The loopback fixtures enrolled with codes. This run had no second physical node on the test LAN for discovery and pairing. |
| RM-08 | Machines reachable only over SSH | Skip | No disposable SSH target was available for installation. |
| RM-09 | Direct client ↔ node path for terminals | Skip | The checklist has no released direct client-to-node path to test. |
| RM-10 | `agora update` (self-update) | Pass | Verified the published SSH signature and SHA-256, updated an isolated 0.3.66 CLI copy to 0.3.67, and checked that it reported 0.3.67. |
| RM-11 | L1: terminal agents from manifests (built-in: claude-code, codex, wrongstack) | Partial | Terminal manifests started fake agents in release fixtures. The full Working, Needs you and Idle screen sequence and real coding accounts were outside this run. |
| RM-12 | L2: ACP agents (built-in: opencode-acp, wrongstack-acp, antigravity-acp) | Partial | The same-tag ACP fake exposed its conversation, plan, approval, modes and models. Built-in ACP kinds with accounts require a separate run. |
| RM-13 | L3: adapter processes, installed from the signed registry | Partial | The fake adapter responded in the signed release's window. Allow cleared its signed permission request and left the outcome in the conversation. Signed-registry installation and adapter-crash recovery were not exercised. |
| RM-14 | Agents run in the selected folder; worktrees optional | Pass | The release start flow used the existing repository by default and made a worktree only when explicitly selected. The original branch was preserved and the workspace binding survived reload. |
| RM-15 | Launch options, including "do not ask" modes | Partial | A fake adapter's permission-skipping mode was labelled, not preselected, and waited for signed approval. Red bolt and terminal launch arguments were not checked. |
| RM-16 | Start with model, effort and mode | Partial | Two fixture models and ordinary modes appeared. A refused model left the previous choice intact. The launch argv and effort combination was not checked. |
| RM-17 | Agent login and accounts on a node | Skip | Requires a dedicated coding-agent account. |
| RM-18 | Install and update coding agents on a machine from the window | Skip | No separate package installation target or signed package list was available. |
| RM-19 | A missing agent kind says why | Partial | The CLI listed the fixture kind as missing and its failed start named the synthetic missing executable. The Settings card was not checked. |
| RM-20 | Resume after the node restarts (session ledger) | Partial | The interrupted Shell and ACP fake had separate restart and resume paths and retained their IDs. This was the CLI path. |
| RM-61 | `agora agent list` lists the agents a node found interrupted | Pass | The CLI listed the interrupted Shell as start-again and the ACP fake as resume. Resume rejected the Shell, resumed the ACP fake, and the Shell started with the explicit again option. |
| RM-21 | An agent starts helpers, with the user's signed approval | Partial | A fixture parent started a helper, waited for it to be idle, and saw it under the parent in the window. The full signed-approval matrix was not checked. |
| RM-22 | Workspace clean-up and disk limits | Skip | The checklist has no released workspace cleanup or disk-limit scenario. |
| RM-23 | Agent confinement (sandbox) | Skip | Needs a dedicated macOS account or VM for confinement. |
| RM-24 | Approvals signed by a device the node trusts | Partial | A trusted disposable browser signed an approval, cleared the request, and displayed the outcome. The checklist's trust enrolment and removal sequence was not exercised. |
| RM-62 | A structured agent can be allowed always (the agent decides how long it keeps the answer) | Partial | Activity and its export showed attributed approval decisions without request text. The fake does not remember Allow always across requests. |
| RM-25 | Trusting your devices in one step | Skip | The two-browser trust import flow was not exercised. |
| RM-26 | Team mode: people, roles, audit | Skip | No second person with a dedicated account was available for the full team and role scenario. |
| RM-27 | Agents message each other across machines (mesh) | Partial | A directed message crossed between independently enrolled nodes and arrived at the ACP fake with the sending node's provenance. The Team chat copy and out-of-scope recipient were not checked by this fixture. |
| RM-28 | A reply keeps its link across machines | Skip | The cross-node fixture sent a direct message without a reply reference. |
| RM-63 | A window that opens, reloads or reconnects shows the recent Team chat | Pass | The release Team chat showed the live message from another agent and restored it after reload without another send. |
| RM-29 | Shared project board (tasks, leases) | Partial | A task was visible on two nodes of its project and hidden in another project. Same-named boards kept separate IDs, tasks and selected-folder leases. The simultaneous lease contest was not checked. |
| RM-30 | The node updates in place without stopping agents | Skip | The fixture kept agents alive across a service restart. It did not exercise an already-open MCP bridge during an in-place binary update. |
| RM-31 | A read-only metrics token | Pass | The scoped token served metrics (HTTP 200), was refused on the audit endpoint (401), and returned 401 on metrics after revocation. |
| RM-32 | The Windows binary is code-signed | Skip | Windows only. |
| RM-33 | A confined agent gets a git configuration the node wrote | Skip | Needs a dedicated macOS account or VM for confinement. |
| RM-34 | A terminal holder keeps agents alive when the node stops | Pass | A holder process was present. During a 30 s service stop the Shell counter continued in order, and the restarted node reattached the same agent ID. |
| RM-35 | The file browser does not show secret files | Partial | The terminal client listed disposable .env and id_rsa fixtures as private and hid their content in Files and Changes. The web tooltip was not checked. |
| RM-36 | A replayed revocation does not undo the owner's re-trust | Skip | Revocation replay followed by explicit local trust was not exercised. |
| RM-37 | A confined agent cannot use the node's control socket | Skip | Needs a dedicated macOS account or VM for confinement. |
| RM-38 | A confined agent reaches only the unix sockets it is given | Skip | Needs a dedicated macOS account or VM for confinement. |
| RM-39 | A confined agent gets its login from a secret the node holds | Skip | No fixture secret binding was configured in this run. |
| RM-40 | Machine and hub certificates renew themselves | Partial | Doctor reported the fixture hub and node certificates valid for 89 days. Renewal on expiry was not exercised. |
| RM-41 | Any machine can be the hub, with takeover | Skip | No owner-signed failover deployment was configured. |
| RM-42 | Preview an agent's local web server | Pass | The node's loopback page drew in the Preview pane through the hub's separate origin. Reopening the same port reused its origin. |
| RM-43 | A structured agent's chat history survives the node, read in pages | Partial | A reload kept the latest turn. Two older pages restored the beginning of the conversation above the reading anchor. This fixture did not restart the node. |
| RM-44 | A structured agent's conversation is complete (thinking, tools, plan, effort) | Partial | The fake conversation displayed thinking, plan, queued prompts and ordered replies, with stopped and approved outcomes. Changing the fixture effort worked. The terminal client was outside this run. |
| RM-45 | Plan limits of subscription agents | Skip | Requires a dedicated subscription account. |
| RM-46 | The ACP registry as a source of agent kinds | Skip | No dedicated registry-agent account or install target was available. |
| RM-47 | Structured agents survive a node restart | Partial | The planned node and hub stop left the fake ACP and Shell running. The same ACP ID accepted a prompt after restart, and its history file held both prompts in order. This was the CLI path. |
| RM-48 | A plain terminal shows the agent program running in it | Skip | The Shell was exercised without a foreground program recognized by a manifest. |
| RM-49 | A project's kanban board; a task dispatched to an agent | Partial | Keyboard dispatch from a Backlog card and palette lookup worked, and a blocked agent was refused with a reason. The current scrolling fixture passed with 150 cards at desktop and phone widths in both themes. An older assertion predated the scrollable layout. |
| RM-50 | A ready helper agent | Pass | The Helper palette command used the fixture preset and sent the first message. Helper was offered first in the task picker, started after confirmation, and received the task. |
| RM-51 | Review screen and file browser | Pass | The release Files and Changes panes opened tabs, showed the exact changed-file list and diff, let the user navigate among changes, and virtualized a 20,000-line file to 61 rows. |
| RM-52 | A diff names every changed file even when cut | Skip | The changed-file fixture did not force a truncated diff. |
| RM-64 | A window that attaches late gets the program's history and modes (mouse, wheel, focus, alternate screen, cursor shape) | Partial | The release window restored click, drag, wheel, blur, focus and alternate-screen behavior after reload. It replayed 300 lines in order and restored disabled mouse reporting after reconnect. The terminal client and scroll-region probe remain unverified. |
| RM-53 | A shared terminal takes the smallest window's size | Pass | Both windows and the Shell agreed at 109 × 32 with the smaller window open and returned to 199 × 52 when it closed. The corrected fixture saw zero resize commands from either window during each three-second stability check. See the RM-53 retest below. |
| RM-54 | Phone-sized window | Skip | The Chromium fixture tested a 390 px viewport. No physical phone was used. |
| RM-55 | Screen password for remote sign-in | Pass | The release window's screen password flow refused invalid credentials and accepted the right password and code in its disposable profile. |
| RM-56 | Tailscale (rung 3): `agora remote tailscale\|status\|off`, public-address rule, doctor checks | Skip | No disposable tailnet was available. |
| RM-57 | Trusted reverse proxy or tunnel (rung 4): `agora remote proxy`, Host/Origin checks, real client address | Skip | No disposable reverse-proxy or tunnel target was available. |
| RM-58 | Layouts and themes | Partial | Layout fixtures verified pane restoration and no clipping at 1440 × 900. Theme settings propagated across fixture browser profiles. The full visual checks in every layout and both clients were outside this run. |
| RM-65 | A widget kit and one danger colour (red for failed, errors, deletions, destructive actions and acting without asking; amber only for needs you) | Skip | No all-theme contrast and state inspection was performed. |
| RM-59 | Terminal client (TUI) | Partial | The signed-in 80 × 24 terminal client opened its agents and drew fixture Files and Changes. Narrow redraw and the full approval display sequence remain unverified. |
| RM-60 | Desktop app | Partial | Verified the published disk image's SHA-256 and release signature, mounted it read-only, and verified the app's strict code signature and 0.3.67 plist. Launch and LAN trust require a separate macOS profile because this Mac already has an installed app with the same bundle identifier. |
| RM-66 | Flows on a machine's board | Skip | The fixture board did not have a flow configured on a machine's own board. |
| RM-67 | Team chat rooms and mailbox | Partial | The release window posted to Team chat and restored recent posts after reload. Mailbox folders and unread counts remain unverified. |
| RM-68 | Agents start agents under an owner's grant | Skip | No fixture owner grant was configured for a second node. |
| RM-69 | Clone from the start window | Partial | The start window cloned a committed HTTPS fixture, selected its folder, started the fake chat agent there, showed progress, and removed the cancelled job's folder. The cancellation did not span a page reload. |
| RM-70 | The signed automatic takeover part | Skip | The copied CLI reported no saved hub record. No owner-signed record or partition fixture was configured. |
| RM-71 | Release check and update from the window | Partial | Settings About showed 0.3.67 and Check now reported no newer version. The copied CLI updated from 0.3.66. Get it and window-driven updates remain unverified. |
| RM-72 | A terminal agent's Conversation | Pass | The release terminal Conversation showed the original and new exchanges once, in order, in both views. The plain Shell stayed in Terminal. |
| RM-73 | Private Clipboard in the window | Pass | Independent Chromium profiles matched enrollment and transferred the exact encrypted fixture text. The text stayed in the draft until Send, reached the remote terminal, and the confirmed terminal offer named its source. Clear removed the shared entries. |

## Findings

- `e2e-multiple-machines.mjs` passed machine and agent identity checks before looking for a standalone Copy agent address button.
  The action now lives in a menu, so that assertion did not reach the clipboard write. `e2e-board-view.mjs` reached the card
  assertions and then expected all columns to fit at 760 px. [ADR-0163](../adr/0163-board-cards-move-by-dragging-and-the-board-has-six-columns.md) specifies that the
  columns scroll at that width. The current `e2e-board-scroll.mjs` passed. See [follow-ups](../backlog/follow-ups.md#bugs-and-design-gaps).
- The first integration run used a fixture path absent from the source export. The rerun pointed the fixture's paths at the signed
  release CLI and same-tag fake agent and passed.

The disposable front-door hub, node and agents were stopped after the run. The signed desktop app remained unlaunched because the
installed app uses the same profile.

## RM-53 retest

The original fixture counted every outgoing WebSocket frame. In its failing sample the large window sent two application pings and
one command, and the small window sent one application ping. The corrected fixture observes each window's initial resize request
and counts only `TerminalResize` commands during the stability check. Three runs each in Chromium and WebKit on the signed 0.3.67 build
confirmed the expected size in both windows and in the shell, with zero resize commands in either window in every three-second
sample.
