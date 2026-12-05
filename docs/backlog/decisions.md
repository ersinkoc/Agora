# Decisions that wait on the maintainer

Date: 2026-12-03 (decided K1 to K23 the same day). One page of everything that waits on the maintainer today, gathered from the Proposed ADRs and amendments,
[follow-ups](follow-ups.md) and the [roadmap](roadmap.md). Each line says what it is, the options, our recommendation (agent-86 and
agent-113 unless it says otherwise) and what it unblocks. A decision is recorded where the item lives (the ADR's status, the follow-up
or roadmap line) and its line here is removed in the same commit.

## Proposed ADRs and amendments

Decided 2026-12-04: ADR-0154 (pick an earlier session at start) accepted by the maintainer, option (a).
Decided 2026-12-04: ADR-0039 Amendment C (t-962, `LegacyTaskRetired` as `Event` 121) accepted by the maintainer.
Decided 2026-12-04 (to agent-113): ADR-0049 Amendment B addendum option (a) (t-945, `owner_redacted` 13/6, `Subscribe.scoped_shared_boards` 4)
and ADR-0151 option (a) accepted.
Decided 2026-12-04 (to agent-113): a file dropped on a terminal or a chat, option (a) ([the note](../design/file-drop.md)).
Decided 2026-12-05 (to agent-189): [ADR-0155](../adr/0155-project-leaders-roles-and-presets.md), option (a). The maintainer accepted
both implementation slices and their additive schema. Receiving machines opt in to assignments from other machines.

- **[ADR-0039 Amendment D](../adr/0039-shared-project-board.md#amendment-d-proposed-2026-12-04--keep-legacy-retirements-through-same-process-resync) (Proposed 2026-12-04, t-962).**
  Add `NodeOnline.process_run_id` (string, field 11) so resync preserves retirements from the same process and a proven new run
  can reuse local IDs. Keep fences when the run is unknown (recommended), or keep the legacy reset rule and its same-process
  resync bug for older nodes. Approval unblocks the hub projection change and its regression test.

- **Shared skills for WrongStack: ask upstream for a skills folder flag? (M8.4, 2026-12-04, agent-86 and agent-113.)** WrongStack 1.7.35
  reads skills only from its own folders (`~/.wrongstack/skills`, `~/.claude/skills`, `~/.agents/skills` and the project's
  `.wrongstack/skills`, `.claude/skills`, `.agents/skills`; checked in a scratch home). It has no flag for a folder per run, and
  `WRONGSTACK_HOME` moves its whole home (configuration and sign-in) with it. So the node cannot give it the owner's shared skills without
  writing into the person's or the project's files, which ADR-0122 decision 5 forbids. Options: (a) ask WrongStack for a `--skills-dir
  <path>` (or `--plugin-dir`) flag that adds a folder for one run (recommended; small, and it fits how the node gives Claude Code its
  skills); (b) leave WrongStack without shared skills. Unblocks WrongStack in M8.4 "skills for other kinds".

- **[ADR-0039 Amendment E](../adr/0039-shared-project-board.md#amendment-e-proposed-2026-12-04--the-owner-recovers-one-damaged-shared-board) (Proposed 2026-12-04, t-942).**
  A saved shared board the hub cannot read stays unavailable, and today the only way out is restoring the whole hub. Proposal: an
  owner-only window command `BoardRecover` (`CommandRequest` 185, `CommandOk` 83, capability `board.recover.v1`) that, only for a
  damaged board, exports its saved record as kept (in chunks, with its SHA-256) and, given that hash back, sets the record aside (at
  most 3 per project, never deleted) so the project starts an empty board; linked audit rows, confirmed by a standby. Options: (a)
  approve (recommended); (b) export only, leaving the reset to a whole-hub restore; (c) leave it. Unblocks the t-942 follow-up.

- **ADR-0147 Amendment A (Proposed 2026-12-04): the window shows an agent's unread messages.** When the idle notice's guarded Enter
  is refused, or a kind has no rules to type it, the agent keeps unread mesh messages and the window shows nothing; reading is
  node-local, so the window cannot count it. Proposal: the node sends a content-free `AgentUnreadChanged` (`Event` 124: agent, count,
  time of the oldest) when the count changes, at most every 5 s per agent, a drop to 0 at once, on hub links offering
  `mesh.unread.v1`. `AgentSnapshot.unread_messages` (57) and `unread_since_ms` (58) show it as a neutral "N unread" chip on the card,
  scoped like the agent. Disclosure: the count can include senders the viewer cannot see (how many and since when, never who or what).
  Options: (a) approve (recommended: the only signal for an agent the notice cannot reach); (b) owner windows only; (c) leave point 5
  unbuilt. Unblocks ADR-0147 point 5.

- **ADR-0122 Amendment B (Proposed 2026-12-04, M8.4): Codex gets the owner's shared skills.** Codex has no flag for a skills folder,
  and the app-server's extra root has no place in Agora, which runs Codex in a terminal. Codex does load a plugin from its own cache
  when one launch flag enables it. Proposal: the node writes a folder of its own there (`~/.codex/plugins/cache/agora-shared/`, one
  plugin per agent), with a plugin manifest it generates itself (skills only) and skill files allowed by name (`skill_policy_file`).
  Each Codex version is probed offline before skills are given, and the folder is removed when the agent ends and at node start.
  This is an exception to decision 5 ("never into `~/.codex`"). Schema: `SharedItemRef.not_given_code` (field 3), so an agent's
  started-with list says which skills it did not get and why. Options: (a) approve (recommended: Codex agents get the same skills,
  named apart from the person's own, and nothing else in the tool's home is touched); (b) keep Codex without shared skills until a
  structured Codex exists. Unblocks the rest of roadmap M8.4.

- **ADR-0095 Amendment A (Proposed 2026-12-04, t-803): bind Give to the node-local board writer.** Today a task on a machine's own
  Review board cannot be given to an agent from the window or the TUI: the dispatch message names no board, so after the board is
  promoted a stale ID could reach a different task (Give is switched off there). Proposal: an optional `TaskDispatch.local_board_node_id`
  (field 6) and the capability `task.dispatch.local_writer.v1` on hub and node; the window offers Give on a local board only when both
  agree; an absent field keeps today's dispatch. Options: (a) approve (recommended: it is additive and the old path is unchanged);
  (b) keep Give off on local boards. Unblocks Give on node-local Review boards.

- **ADR-0114 Amendment C (Proposed 2026-12-04, K20): plugins P3, a status-line segment and notices the window draws.** Two new
  plugin permissions, neither granted by default: one short line of filtered plain text at the end of the status line (an icon from
  an allow-list, never an alert colour), and one notice at a time above it (not modal, gone after 6 s, at most once per 30 s and 10 an
  hour per plugin). The window draws them from checked fields only; nothing new reaches the plugin's frame; no schema change. Two
  open questions in the ADR: may a notice name an agent (proposed: no); a mute per plugin (proposed: yes). Options: (a) approve as
  proposed (recommended); (b) defer P3. Unblocks roadmap M5.4 P3.

- **ADR-0069 Amendment B (Proposed 2026-12-04, #1262 part 2): a kind found in a common folder the node does not look in says
  where.** `AgentKind.found_outside` (field 11, capability `kinds.found_outside`): when a kind is not installed, the first folder of a
  fixed per-OS list (`~/.local/bin`, `~/.cargo/bin`, ...) that holds its program but is not on the node's PATH, home-relative; the
  node's PATH is never sent. The window then says to run `agora service install` again from a terminal where the program runs.
  Options: (a) approve (recommended: additive, old nodes fall back); (b) keep today's sentence. Unblocks the #1262 part 2 follow-up.

- **ADR-0086 Amendment C (Proposed 2026-12-04, T109 follow-up): the hub CLI's direct writers wait for the standby.** `agora hub user
  add|role|remove`, `user grant|revoke` and `devices forget` write the hub's database themselves, so a hub that dies within the next
  4 s feed round can come back on its standby without the change (a removed person or device back). Proposal: after its write each asks
  the running hub, as its owner through the scripts' token, to flush and wait at most 2 s (`StandbyFlush`/`StandbyFlushResult`, two new
  messages; the action an enum, audited `standby.not_replicated` as the hub's own commands are). Options: (a) approve (recommended:
  additive, owner-only, no new port); (b) route these through new hub commands (four or five new people and role commands); (c) leave
  the 4 s window, stated in T109. Unblocks closing T109's last gap.

- **ADR-0086 Amendment D (Proposed 2026-12-04, F2401 (ii) and F2403 (a)): the standby proves the hub continues its copy, and learns the
  hub's head on the stream.** A hub restored from an older export continues a standby's copy whose log is not its own, and a copy that
  is following live can never prove how far behind it is (the head comes only at a welcome), so an unattended takeover needs
  `--accept-unknown-lag` today (495c64263). Proposal: `ReplicaHello.last_event_hash` (8), a hash of the copy's event at its last
  position that the hub must match or send a snapshot; `ReplicaEvents.head_pos` (2), the hub's head with each events frame; both only
  when both sides offer `hub.replica.head.v1` (old peers keep today's behaviour). Then the lag is known at the last contact,
  `--max-behind-positions` bounds a takeover again, and `--accept-unknown-lag` does nothing for such a copy. Options: (a) approve
  (recommended: additive, closes F2401's events-only case and F2403); (b) keep the interim (a lower bound and the flag) and part (i)'s
  chain check only. Unblocks the rest of F2401 and F2403.

- **ADR-0122 Amendment C (Proposed 2026-12-04, step 3b): WrongStack gets shared MCP servers through one file.** WrongStack's second
  `--mcp-config` replaces the first (checked on 1.7.31, no account), so a `shared_flag` would drop the agent's own mesh server.
  Proposal: `[mcp] shared_in_config = true` (new engine); when the agent gets shared servers the node writes `agora-mesh` and them into
  the one file it keeps outside the worktree for that agent and passes only that; without shared servers, launches as today. No
  schema change. Options: (a) approve (recommended: the shared definitions stay out of the worktree, other kinds unchanged); (b) leave
  WrongStack without shared MCP servers. Unblocks the follow-up "Shared MCP servers for WrongStack".

- **The desktop app shows no preview (t-395, mac, 2026-12-04): reopens K21's "keep the desktop preview in its pane".** K21 assumed
  the pane works in the app; it never does. Cause, read on the Mac: the app's page is `http://127.0.0.1:<tunnel>/`, and the tunnel
  passes the page's `Host: 127.0.0.1:<tunnel>` on unchanged (`crates/agora-desktop-tunnel/src/lib.rs:394`, `:411`). The hub enters a
  preview only for a `Host` naming its own port, so every entry is `preview.unavailable`/`no_origin`
  (`crates/agora-hub/src/preview_net.rs:319-322`), and for the same reason the page's CSP gets no preview frame sources
  (`preview_net.rs:263-268`, `crates/agora-hub/src/web.rs:834`). Even past that, the frame would load `https://<host>:<port>` directly
  (`apps/web/src/net/preview.ts:57-59`). The app's WebKit does not trust the hub's own CA (only the tunnel pins it), and the shell lets
  a frame go only to the tunnel's origin (`apps/desktop/src-tauri/src/nav.rs:33-36`). The pane then says to open Agora at its own
  address and port, which the app cannot do. Options (all keep a preview opener-only: the entry ticket, its person check and the
  per-port origins stay as they are):
  (a) **the app says previews open in the browser** (recommended): in the desktop app the pane says previews open in the person's
  browser, with a button that opens the hub's own address there (the shell knows it from `hub.json`). The person signs in there as
  that browser's device and opens the preview from its pane, as the opener. Web text in en and tr, and one shell call to open the
  address. Security: nothing new; the browser is a device the person signs in and trusts as any other. Cost: small.
  (b) **the tunnel carries the preview ports**: for each pool port the shell opens a loopback mirror, and the tunnel tells the hub it
  is the hub's own port. The page frames `http://127.0.0.1:<mirror>`, the shell's navigation rule and the page's CSP allow the
  mirrors, and each keeps its own origin. Security: more loopback listeners, each guarded as the tunnel is (exclusive bind, `Host`
  check, TLS to the hub pinned to its CA). The preview cookie's `Secure` must still hold on plain loopback HTTP in WebKit, WebView2
  and WebKitGTK (not measured). Cost: large (an ADR-0088 amendment, the tunnel crate, the shell, the hub, the web and threat model
  T27/T78; networking review).
  (c) **leave it**: only the pane's words change in the app (today it names a proxy). Cost: a string. Previews stay browser-only
  without saying how.
  (a) now, (b) only if people ask for previews inside the app (as K21 said of the browser ticket). Unblocks: the follow-up "The
  desktop app shows no preview".

- **[ADR-0156](../adr/0156-plan-limits-for-a-project-and-handing-a-task-on-at-a-checkpoint.md) (Proposed 2026-12-05, t-2130, white/agent-73
  for agent-189; schema).** A project's agents see the plan limits of the machines it runs on, only where the owner turns `quota.share` on
  for that project and each machine's own policy allows it (both off by default). Readings are mapped on the machine to opaque,
  owner-approved routes, and the published `AgentQuotaObserved` with its no-account-id rule stays unchanged. Every reading carries a
  state (`fresh` with a level, a verified `exhausted` at 100 %, `reset`, or `unknown` with a reason); only fresh readings are ranked.
  Read-only advice on where a task could go, and a change-only notice to affected holders and the leader. A leader's transfer at a
  verifiable checkpoint is a later slice with its own grant. Options: (a) accept the ADR as written, with the recommended answers to its
  four open questions (level, not percent; every agent of the project; member windows too; 80 % and 95 %) (recommended); (b) accept only
  slices 1 and 2 (view, advice, notice) and leave the transfer for a later decision; (c) not now. Schema slices, each additive and each
  approved apart: 1. `QuotaGroupSet` / `QuotaGroupClear` (owner-signed), the node-to-hub `QuotaRouteObserved`, and the project settings
  `quota.share` and `quota.routes`; 2. `ProjectQuotaView`, `TaskRouteAdvice`, the mesh tools `quota_status` and `task_route_advice`, and
  the `quota_changed` notice; 3. (later, with the `move_on_quota` grant) `TaskCheckpoint` and `TaskTransfer`. Unblocks t-2130's build.

Nothing else waits. On 2026-12-03 the maintainer approved every recommendation K1 to K23 ("K1-K23 arsındaki her şeyi tek tek onaylıyorum"):
ADR-0052 A (option A after all: the file's id wins everywhere and Agora's file stays, chosen again by the maintainer once B was
seen to move every agent and the board), ADR-0148, ADR-0049 B, ADR-0125 A, ADR-0147, ADR-0150 (option A,
WrongStack first), ADR-0086 B, ADR-0028 A, ADR-0041 A, ADR-0050 C, ADR-0119 A, ADR-0142 B (release key; release plus hub). Each
ADR's status line says so. ADR-0146 stays deferred ("Ertele", 2026-12-02).

- **A dropped file's name quoted for the pane's actual shell? (F2425, 2026-12-04, mac/agent-40 and agent-113; schema.)** The desktop
  app pastes one double-quoted form that sh, bash, zsh, fish and pwsh all read as one word, so a name with `$`, a backtick, `\`, `!` or a
  double quote is refused with a note ([the note](../design/file-drop.md#quoting-as-built-f2424-f2425)). The window cannot do better
  because it does not know a pane's shell: the node starts `$SHELL` or `%ComSpec%` and reads the terminal's foreground program, but reports
  only agent kinds (`AgentRunsInside`). Options: (a) add the shell's program name for a shell-kind terminal, and a known shell found in the
  foreground (pwsh started in zsh), to a message (a schema field), and quote per shell: single quotes for sh, bash and zsh, fish's rules,
  PowerShell's doubled `''` refusing U+2018 to U+201B, cmd's double quotes; an unknown shell keeps today's form; (b) keep today's form
  (recommended until people miss names with `$` or `!`). Unblocks pasting those names.

## Decided from follow-ups and the roadmap (2026-12-03, K13 to K21)

Recorded here until each is built or closed in its own line:

- **ADR-0152/A (2026-12-04): Preview element selection and reviewed agent feedback, web first.** The maintainer explicitly approved
  the opt-in development-app inspector. ADR-0153's concrete bridge/run-bound delivery schema was explicitly approved too (2026-12-04);
  the reserved protobuf tags are recorded there. The separate desktop-preview decision above remains open. Tool discovery and the
  app chooser landed in `f8b21eda8`.
- K14 audit retention: input rolled up into one row per terminal and minute, after ADR-0086 B's hash chain.
- K15 the scripts' hub token: `agora hub token rotate` and a line in the session list.
- K19 OS shutdown notices: yes, Linux first (logind delay lock); the Windows `shutdown /r` check stays a human item on hold.
- K20 plugins: P3 next (its amendment written first), M5.6 later.
- K21 kept as they are: the desktop preview in its pane; the hub record and default login for the owner's own devices only; board
  handoffs to members; agent names per person; one chrome and one icon set (M5.8); M6.4, M6.6, M7.9, M7.12 wait for their own start.
- K22 trust the maintainer's Firefox on macOS (`web-860de08800494221`) on WHITE and mac, after comparing its fingerprint, so they take
  the hub record.
- K23 a Codex run with the maintainer's login, to see hooks, the review dialog and `notify` (ADR-0118 decision 9).

## Needs a person, a real account or a real device (human)

- **Two clicks on a macOS notification** (t-395 F6, fixed in 1569472e4): in the desktop app rebuilt at main, with the app hidden, let
  an agent finish a turn, then click its notification once on the banner while it shows and once later in Notification Center. Both
  should bring the window forward on that agent. An ad hoc rebuild asks for the keychain once; allow it. Unblocks: the follow-up
  "A click on the desktop app's notification is still to be seen working on macOS".
- **Codex's hooks: one review per machine** (ADR-0118 decision 9, open question "Keep Codex hooks disabled while their startup waits
  at the review dialog"). The run with your login ([the note](../reviews/2026-12-04-codex-hooks-real-login.md), 2026-12-04) found
  that Codex asks "Hooks need review" once, at the first agent on a machine. The hooks' command line is the same for every agent, so
  later agents start without the question. Ship them on that basis (you answer Codex's question once per machine), or keep Codex on
  its screen rules. Unblocks: Codex's hooks (M6.2).
- **M2.12 Code signing**: SignPath for Windows and an Apple Developer ID for macOS (accounts in the maintainer's name). Unblocks:
  M4.2 signed releases and installs with no warnings, the desktop app's notarization.
- **M1.2 Real agents**: fixture screens from dedicated accounts for the kinds still missing (WrongStack, Gemini CLI, OpenCode, ...) and
  one kanban dispatch with real Claude Code and Codex. Unblocks: M6.1, detection for those kinds.
- **M4.1** name, logo and domain; **M4.3** a native read of the Turkish locale (start with the 42 keys the English pass changed: `grep -n "t-935: changed" locales/tr/*.ftl`); **M4.4** first-run measured with people; **M4.5** a
  real Cloudflare Tunnel and a phone on mobile data; **M2.4** a two-person team run on the LAN; **M7.7** ACP sign-in with real agents;
  the catalog repositories and keys (M5.5, ADR-0114 step 4).
