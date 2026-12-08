# Follow-ups (from 2026-11-26)

Small leftovers, suspected bugs and flakes that used to be GitHub issues. From 2026-11-26 the repository keeps no open issues or pull
requests: work lands on `main`, and what is left is listed here or in the [roadmap](roadmap.md). An item is removed in the commit that
fixes it; one that needs a decision says **decision**, one that needs another machine says **win** or **mac**.

Sources: #1150 (the low-priority list from the 2026-11-23 reviews onward), #1125 and #895, all closed with a link here.

## Bugs and design gaps

- **The 3D Office's building tags lie over each other** (t-4242, mac/agent-67, 2026-12-08; R3-5's shots
  `docs/ux/screens/office-fit-1200-*.png`). At 1200 px on the demo page the Build server tag covers the top of the Windows PC tag: each
  tag sits at its building's projected point, and nothing moves a tag when two meet. Scene placement, a card of its own (R3-5 fixed
  only the text inside a tag and the "Just now" rows).
- **The pane strip's leftovers** (t-3977, agent-193, 2026-12-07; docs/ux/shell-chrome.md "Pane strip"). (1) The spec's **Restart**
  button beside the views is not built: no action restarts an agent today (a closed one resumes; a running one is closed and started
  again by hand), so it needs that action first. (2) The tool panes (`components/ToolPanes.tsx`: the terminal, Changes and Files
  views of an agent) still draw their own header row under the strip, with A−/A+ and the terminal settings in the terminal's: move
  them into the pane's ⋯ as the agent's own row did (slice C).
- **A person cannot reopen a done task, or move one to Review or Done themselves** (t-3918, 2026-12-07). The card's **Move to**
  lists only the columns an existing action reaches (give, take back, the review's Accept and Return). Reopening a done task, or a
  person moving a Backlog or Doing task to Review or Done without an agent, needs a new `BoardEdit` arm (a schema step) and a
  **decision**: ADR-0148 keeps moves to their meaning, only an agent claims and only a person accepts. Wait for the maintainer to ask.
- **The browser e2e scripts outside CI are not yet checked under the window shell** (t-3703 S5, agent-192, 2026-12-07). The 20 that CI
  runs pass under both frames (`AGORA_E2E_FRAME=shell` or `old`, read by `scripts/e2e-frame.mjs`), and so does `e2e-team` (t-3205,
  agent-193). The other 51 were not run under the shell, which they get since S5: run each, port what fails with `goPlace`, and until
  then run it with `AGORA_E2E_FRAME=old`. agent-28 checked agent-192's half (t-4097, 2026-12-08): 21 pass under both frames (the ports
  are in its commit); node-update still needs its second build (the workspace version raised two patches, `AGORA_NEW_BINARY`), phone
  passes under both frames since its disk-warning link got the 44 px target, and session-options since the node says an agent's session
  again after its start. `e2e-terminal-paste` can time out once on the first run after a build (vite's cold dependency bundle; the
  next run passes). agent-197's first batch (t-4097, 2026-12-08): activity-line,
  agent-rename, chat-history, chat-rich, chat-touch, dynamic-projects, fleet-rows, helper, home-no-stripes and integration pass under
  both frames (chat-rich, dynamic-projects and integration took the fake agent from the repository's own `target/debug`, now from beside
  `AGORA_PERF_BIN` as `browser-harness.mjs` does), explorer-no-bars passes under the shell and fails under the old frame on the item
  below, and helper-rows passes under both since the side list keeps no scrollbar room while it does not scroll (5e24c6a8e's stable
  gutter took 15 px from every row). Its second batch passes under both frames too: audit-approval-decisions, board-give,
  board-identity, board-start, board-view, changes-large, changes-shared-folder, changes, desktop-drop, directories, directory-filters,
  engine, files, language-choice and multiple-machines (changes-large and language-choice were stale under both: the pane's Full size
  button and the review's place changed with the pane strip, t-3977). Only node-update is still to run under the shell
  (`scripts/e2e-node-update.mjs`, with its second build). A window under 700 px draws neither frame's marker, so `goPlace`
  there fails after 30 s instead of skipping (agora-ac, n2). `chooseFrame` starts every test's shell on Agents, so no CI run sees a new
  person's first load (Home, nothing stored): one script should open a fresh window without it and check that Home draws.
- **Under the old frame, a narrow pane bar cuts the agent's name below the floor** (t-4097, agent-197, 2026-12-08).
  `AGORA_E2E_FRAME=old node scripts/e2e-explorer-no-bars.mjs`: a 223 px pane bar shows 38 px of "codex · teal", under its 48 px floor.
  It already fails on the v0.3.59 tag (437c97f7e), so it is not new; under the window shell the same check passes. Give the old frame's
  pane bar the name's room first (its chips give way), or retire the check's old-frame run when the old frame goes.
- **The Agents list's documented screens predate t-4238** (agent-113, 2026-12-08). `docs/ux/screens/agents-list-*.png`
  (`scripts/screenshots-agents-list.mjs`, a real hub and node with the fake adapter) still show the Needs you section above the shell's
  projects and the old line two (branch, machine, `±N`). Retake them with a build that has t-4238; `agents-list-fit-*.png` show the new list.
- **A report about an agent before its start is still dropped where it is read** (agent-28, agent-191, 2026-12-08). The node records
  an adapter agent's first reports (modes and models, session, state) from its tick, which may come before the start records
  `AgentStarted`; the hub's projection (`AgentSessionOptions` and the rest need a known agent) and the window's `net/view.ts` drop them.
  The AgentStart, folder and resume starts now say the session again right after `AgentStarted` (`say_session_after_start` in
  `control/execute.rs`, tests in `crates/agora/tests/acp.rs`). Still open: a helper another agent starts through the mesh
  (`spawn.rs`, the same shape) is not covered, and as defense in depth the hub and the window could keep such a report until the
  agent's `AgentStarted` (also the TUI).
- **The hub's published node capabilities are at their documented cap of 16** (t-3205 S8b 2d, f603fbd3d; agent-191, 2026-12-06).
  `projection::PUBLISHED_CAPABILITIES` fails a const assert at a 17th word, and `agent.activity.v1` (ADR-0161) and
  `hub.auto_takeover.v1` are coming. Only `protocol.md` (ADR-0132's `NodeSnapshot.capabilities`, "at most 16") sets the number. Nothing
  reads it: the hub's projection filters by the allow-list alone, and the window reads past 16 (`nodeUpdateView.test.ts`,
  `previewFeedback.test.ts`). So the cap can grow to 32 in the step that adds the 17th word: change protocol.md and the assert
  together, with no schema change (the list is a `repeated string`). Dropping an entry instead would hide a feature an older
  window still offers by it, so no entry should go. The first step that needs a 17th word does it.

- **The checkpoint fetch's check-then-fetch window, what t-3596 left** (t-3590 audit, 2026-12-06; the G019 entry below names the same
  window for the node's other git). Since t-3596 no program an agent writes into its checkout's config after the node's check runs:
  `core.sshCommand` (the fetch sets `GIT_SSH_COMMAND` to the person's own), `credential.helper` plain or URL-specific (the fetch empties
  the helper list and adds back the system and global ones), `core.alternateRefsCommand` (blanked) and `remote.<url>.uploadpack` (the
  fetch's own `--upload-pack`; `remote.<url>.fetch` is beaten by `--refmap=`). Still open in that window are keys that send the
  fetch, and with it the person's credentials, elsewhere rather than run a program: `remote.<url>.url` and `.proxy` (git reads
  `remote.<url>.*` for a fetch by that URL; such a key set before the check refuses the fetch), `url.<base>.insteadOf`, which rewrites
  the fetch's URL to another `https`/`ssh` host, and `http.*` (`sslVerify`, `proxy`, `extraHeader`). `http.*` needs overrides keyed by
  the fetch's exact URL, since a more specific URL wins.
- **A machine refuses a shared team's statements after the hub lost versions** (t-2128 S7b, 2026-12-06): a node keeps the highest
  team version of a shared project in `hub-teams.json` and refuses a lower statement (`team.grant_refused` `reason` `version`), so a
  hub restored from an older store, or a takeover that lost the last changes, gets refusals until a change moves its version past the
  kept one, and the node keeps the old grant's numbers meanwhile (it trusts no grant that cannot pass them). Say it in the hub's log and
  the window, or give the owner a way to reset a project's kept numbers on the node; the fail-closed direction stays.
- **`BoardCall.from_run_id`'s schema comment is stale** (t-2128 S8 plan, agora-ac, 2026-12-07): `schema/agora/v1/commands.proto` says
  it is read for `task_take_next` only ("ignored for every other tool"), but `task_claim` (ADR-0130 Amendment B), `task_checkpoint`
  (ADR-0156 slice 3 S8a) and, from t-2128 S7c, `task_give` read it too, each as the calling run its node stamps. Reword the comment in the
  next schema step (a comment-only change still needs the maintainer's schema OK).
- **A leader's give on a shared board records no provenance** (t-2128 S7c, 2026-12-07): the hub carries it without a `dispatch_ref`,
  so the claim is a legacy dispatch's: no verified provenance, and no acceptance notice to anyone when the work is accepted (a leader is
  not a person, and the notice reads a person's id). Decide whom the notice goes to (the owner who granted, or nobody), then mint a
  reference bound to the grant version as `issue_transfer` binds a transfer, re-checked at the claim.
- **A refused carried give does not reach the owner's window** (t-2128 window step, agent-191, 2026-12-07): a gated machine's
  `approval.grant_required` stays at the leader, which says in Team chat that the person must allow typing on that machine; the hub
  writes no row for a refused give, so the window cannot ask. The option recorded: notify the owner's window of a refused carried give,
  naming the machine and the agent, so it offers the typing grant there.
- **The window shows a leader's permission a machine kept out** (t-2128 window step, 2026-12-07): on the shared board the hub keeps the
  permission once a device registered on the hub signed it, but a machine that does not trust that device keeps it out (S7b), and the
  window still shows it in force. Show which machines of the project keep it, or say on the permission that each machine checks it.
- **The window does not say a node's project is missing** (t-3228 follow-up, mac, 2026-12-06): a node whose `--project` /
  `node_projects` folder is not a checkout it can open (moved, deleted, its `.git` gone, no commit yet) now starts without it, refuses
  agents there (`project.not_found`), and says so in its log, at `agora node run` and in `agora doctor` (`node-project-missing`). The
  window still shows nothing: the node only announces the projects it opened (`CheckoutDiscovered`), and no message says one is
  missing. Needs a schema addition: proposed as [ADR-0157 Amendment A](../adr/0157-a-persons-project-list-is-kept-on-the-hub.md)
  (`NodeOnline.missing_projects`, owner only), waiting for the maintainer's **decision**.
- **Two boards for a team-only machine board** (t-2981 leftover, agent-193): a one-machine project with Review off, whose team was put
  on its machine's board, shows two boards in the window: the hub's copy ("One machine", now without a Team tab) and the machine's
  board (with the team). The window cannot tell a team-only machine board from a Review board (`LocalTaskBoardChanged` and
  `LocalReviewBoardSnapshot` carry no Review flag), so it cannot fold them into one. Needs a field (schema, the maintainer's OK) or a
  hub-side rule.
- **Measure antigravity-acp's MCP chain once a signed-in agy is available** (ADR-0158 step 2, t-2797). Adapter and ACP agents are
  rooted at their adapter process, so an agent's MCP server must start below it. wrongstack-acp (Linux) and opencode-acp (macOS) were
  measured; `agy acp` answers `session/new` with "Authentication required" without a login, so its chain is not. Check it from
  `agora mesh stdio` up to `agora acp-bridge` on Linux, macOS and Windows, and wrongstack-acp and opencode-acp on the systems not yet
  measured.

- **`agora hub takeover --accept-unknown-lag` goes once every supported hub sends its head** (ADR-0086 Amendment D item 5, t-2320,
  2026-12-05): F2403 is fixed for a standby following a hub of this build (the head comes on the stream, the lag is known); a copy
  kept against an older hub still has the interim and needs the flag. Remove the flag, its audit row and its words once the oldest
  supported hub offers `hub.replica.head.v1`.
- **A confined start forks the whole node, which holds its descriptors for milliseconds** (agent-86, 2026-12-04; t-2936, 2026-12-06,
  measured on blackview). A spawn with a `pre_exec` forks, and the child holds copies of every descriptor of the node, flock'd locks
  and files open for writing included, until it execs: 3.0 ms median, 6.6 ms p99 at the live node's size today (49 MB resident, 51
  threads), 6 to 7 ms and 12 ms at 120 MB, against 0.15 to 0.25 ms for std's `posix_spawn`, which copies no memory. t-2936 moved off
  the fork what forked for no step of its own: the Codex probe at each Codex start (a bare name with a `PATH` of its own;
  `agora_platform::command`), and `detach`'s descriptor loop (one `close_range`). On Linux a node now starts the terminal agents it
  starts itself (confined ones always, unconfined ones when it has no holder) through `agora start-step` from its own image
  ([ADR-0160](../adr/0160-a-confined-agent-starts-without-forking-the-node.md) option (c), steps 1 to 3, t-3343), which copies no
  memory, and its adapters, confined or not, the same way (step 4). What still forks: the holder's own starts and its own start, a
  terminal or adapter start on macOS, and update/doctor's tests. A narrower `SPAWN_LOCK` would not
  shorten a start's window, and the node starts agents one at a time under its supervisor's lock anyway; on Linux the lock is no
  longer taken for a terminal start, whose pair is now close-on-exec from its creation (t-3337: a program started meanwhile with
  `posix_spawn` no longer inherits it). `end_with_parent` would double the window in the node (about 15 ms median), so it stays out of
  it.
- **A confined start between a root update and the node's restart may fail** (agent-188, 2026-12-06, t-3343; unverified). Since
  ADR-0160 step 3 the start step is the node's own image (`/proc/self/exe`) and gets the AppArmor profile of ADR-0151 decision 4 by
  its own `exec`, which CI's namespace job proves for the program the profile names. Once root has replaced that program and before
  the node restarts, the image has no path the profile names, so the profile may not attach: the namespace's `setgroups`/`uid_map`
  write is then refused and the confined start fails with that error (never a start without namespaces). Check it as root on a machine
  with the profile (replace the program, start a confined agent); if so, the update's notice and `agora doctor` should ask for the
  node's restart. agent-113's idea: when `readlink /proc/self/exe` ends in " (deleted)" and the probe said namespaces are given,
  `agora doctor` (or the failed start's notice) can say to restart the node without waiting for that check.
- **A terminal agent's background jobs can outlive it** (agent-86, 2026-12-04, found while fixing F2453; **decision**). A held terminal
  (`HeldTerminal`, a PTY agent or a person's Shell) is ended by its process group only: `kill_and_reap` and `try_wait` have no session
  walk, unlike a pipe agent's (F2453). When a PTY session's leader ends, the kernel sends `SIGHUP` only to the terminal's foreground
  group (and `SIGHUP` with `SIGCONT` to a group left orphaned with a stopped member); a background job running in a group of its own (an
  interactive shell gives every job one), and any job started with `nohup`, `disown` or `setsid`, keeps running after the terminal
  ends. For an agent that is a process nobody can name any more; for a person's Shell it may be on purpose. Proposal (needs the
  maintainer's decision): agent terminals get the same session walk as pipe agents (killpg, then every process whose session is the
  leader's, while the leader is not collected), and a plain Shell terminal keeps today's behaviour, its jobs left to the person; a job
  that left the session (`setsid`) is never found either way. Not built.
- **Hub delivery to 50 windows across processes still needs a quiet-host run after t-2887** (t-803, 2026-12-06). On blackview the
  [separate-process run](../design/performance.md#hub-delivery-during-local-board-churn-t-803-2026-12-04) dropped all 50 raw-drain
  modern windows at 5,165 applied events/s (47 of 50 in the 100-node run at 4,548/s). The in-process fixture there dropped 34 of 50
  legacy windows at 5,175/s. [t-2887](../design/performance.md#legacy-board-refresh-and-per-subscriber-copies-t-2887-2026-12-06)
  removed the per-subscriber event copy under the hub's lock and the refresh each legacy window built. On gmktec the in-process
  fixture dropped no window before or after. The separate-process A/B on blackview after t-2887
  ([busy host](../design/performance.md#separate-processes-after-t-2887-a-busy-blackview-2026-12-06)) ran at load 16–21: hub RSS
  fell 30–37% in every pair, but both builds dropped most windows, so it settles nothing about drops. Run it again with the resident
  agents stopped (`bash .temp_files/t2887-ab/run.sh BEFORE AFTER` on blackview). Measure a longer soak and bandwidth-limited clients
  as well, before tuning the queue or the refresh cadence.

- **A removed browser trusted again by hand acts, while the window tells it it never can** (mac/agent-40, t-937 RM-36, 0.3.52,
  2026-12-03). The owner removes browser B in the window. Then, on a machine, the owner runs `agora node trust <B's id> <B's old key>`
  by hand. B, still signed in with that key, starts agents from the window and answers approvals on that machine, and it survives a
  node restart; the device-trust log reads "revoke … remembered" then "endorse … device.revoked". The hub's own re-approval stays
  refused; the node honouring the owner's explicit hand trust is by design. But B's window says "its key can never be approved again
  … what they ask is refused", which is then untrue. Options: `agora node trust` warns, and asks again, when the key is one the owner
  removed (the node remembers the revocation); and/or the hint says "unless you trust it again by hand on a machine". To decide with
  the trust work; low (it needs the owner at the machine).
- **The direct terminal path, once a hub is used across a WAN** (M3.8, ADR-0023, 2026-12-03): measure the hairpin (window and node on
  one machine, the hub across a WAN, `scripts/browser-harness.mjs`'s remote mode with `scripts/perf-relay.mjs` or `perf-panes.mjs`)
  when a second machine far enough away is free; the estimate `2 × RTT + ~1 ms` passes the 16 ms budget beyond about 7 ms of round
  trip, and the direct path is built if the measured echo does.
- **Real clicks on the desktop app's links** (t-832 desktop audit, 2026-12-03, **human**, release checklist). The links, the plugin
  frame, the preview and **Open Agora in the browser** were run in the built app on every system, with the page's own clicks
  (t-2886: macOS 1de54f3c7, Windows b54af6bec, Linux 7fc579ec9; reviews
  [macOS](../reviews/2026-12-03-desktop-macos.md#links-the-plugin-frame-and-opening-agora-in-the-browser-2026-12-05-twelfth-run),
  [Windows](../reviews/2026-12-04-desktop-windows.md#links-the-plugin-frame-and-opening-agora-in-the-browser-2026-12-06-third-run),
  [Linux](../reviews/2026-12-05-desktop-linux.md#links-the-plugin-frame-and-opening-agora-in-the-browser-2026-12-06-t-2886)): every
  row ok. Left for a person at the machine: on Linux, L1 to L4 of the [checklist](../reviews/2026-12-04-desktop-links-checklist.md)
  and B1/B2 with real clicks; on Windows, B2 with the fixed page and B1 in the dark theme.
- **⌘+Shift+= in the built macOS app** (t-967, 2026-12-06, mac/agent-40). [ADR-0048 Amendment C](../adr/0048-desktop-app-is-a-thin-tauri-shell.md)
  is checked by unit tests only. In a built app on a Mac, press ⌘+Shift+= in a terminal and outside one: the window zooms one step
  each time, and ⌘=, ⌘- and ⌘0 still work. The driver's page evals timed out in every app built after fbdfc971c on the Mac
  (a rebuild without the change too), so this was not done by the driver; the cause of that timeout is not known.
- **Pane moves and a file drop with a real mouse on macOS** (t-3078, mac/agent-40). In the desktop app at an unlocked Mac: a pane's
  name to another's edge and into its middle, a tab's × click, and a Finder file on a Shell pasting its quoted path. The page part
  passes there in Chrome and WebKit (`scripts/e2e-pane-move.mjs`); Windows is seen working (`docs/design/file-drop.md`).
- **The system's Reduce motion switch in the macOS desktop app** (t-3844 row 8, 2026-12-07, mac/agent-67, **human**). The
  stylesheet zeroes the motion tokens under `prefers-reduced-motion: reduce`, but nobody has turned on System Settings →
  Accessibility → Display → Reduce motion at an unlocked Mac and watched the app follow it with no restart (a place change, a menu,
  the second area). The rest of the shell's macOS rows are done
  ([review](../reviews/2026-12-macos-desktop-shell.md)).
- **The desktop `.deb` is a package named `agora`** (t-4247, 2026-12-08, agent-191). Tauri names it from `productName`; it installs only
  `/usr/bin/agora-desktop`, its icons and `Agora.desktop` (checked in desktop.yml run 48023002459), so nothing clashes with the `agora`
  program in `~/.local/bin` today. If the program itself ever ships as a `.deb`, or a distribution has a package named `agora`, rename the
  app's package to `agora-desktop` first (Tauri's deb settings), and keep the `.desktop` entry's name, which `agora desktop` looks for.
- **The release workflow's desktop job has not run on a tag yet** (t-4247, 2026-12-08, agent-191). `desktop.yml` built all three on
  2026-12-08 (run 48023002459); `release.yml`'s `desktop` job and its renames are first proved at the 0.3.61 tag: check that the four
  `agora-desktop-*` files, their `.sha256` and `.sig` are attached and that `agora-manifest.json` does not list them as targets.
- **Audit retention: routine rows are kept forever** (t-815 measurements, 2026-12-03, **decision**). On blackview's hub, 21.5 days
  held 288,754 audit rows (25 MB) against 126,275 events (17 MB); of the last day's 27,110 audit rows, 75 % were `TerminalInput`. Such
  a row holds no typed content (checked by agent-113 and agent-86: only `at_ms`, who, session handle, the action name, node, outcome,
  project, agent and the device columns; `Target::for_command` maps it to its terminal only). Nothing trims the audit or the event log,
  so `hub.db`, every export and step 4's standby copy (which carries the audit in full) grow about 2 MB a day together (0.75 GB a
  year). Decide: trim routine rows by age, or roll input up into one row per terminal and minute. The audit is append-only by trigger
  (ADR-0049) and step 4 builds a hash chain over it first (ADR-0086 Amendment B), so either way is a decision of its own.
- **Node-local board retention** (gmktec/agent-2's G020 (b) recheck, 2026-12-03). The shared board has per-project active and
  archive limits (ADR-0148). The node-local broker keeps every task. Decide whether to add a retention limit for node-local boards.
  The terminal client warns when its snapshot overflow limit or column page size leaves part of a board out of view.
- **Co-owners and the hub record** (ADR-0086 step 3, **decision**). Only the hub owner's own devices (the person `owner`) sign a hub
  record, for a publish or a takeover: machines mark only those as the owner's (`agora node trust --from-hub`), and a hub must not
  accept a record no machine would follow. Letting a co-owner (a person with the owner role) take over is a change to the machines'
  owner mark and needs an ADR. The same mark gates the default login (ADR-0149, t-832 F1): the node refuses a co-owner's devices there too, though the
  hub forwards an unscoped owner's request; a decision here covers both.
- **Windows PowerShell 5.1 in a confined agent: a decision for the person** (white/agent-73, 2026-12-03, t-817). It does not start
  confined ("Requested registry access is not allowed"), before t-817 and after: it reads the user's registry hive, which grants the
  user and `RESTRICTED`, not the agent's restricting SIDs. A confined Shell uses `cmd` meanwhile, and `agora doctor` says why. The
  choice: give the agent's SID read on the few `HKCU` keys PowerShell needs, measured key by key (it changes the user's own registry
  permissions, so it is the person's to allow), or keep `cmd`. PowerShell 7 (`pwsh`) is not measured.
- **GitHub receipts against the real service** (ADR-0143, t-3217, **human**): reconciling a lost comment or review relies on
  `viewerDidAuthor` being true for entries the App installation wrote, on the review's `createdAt` against the node's clock, and on
  `body` holding the exact bytes sent. The fake GitHub assumes all three. Check them once with a real App installation: lose a
  comment's and a review's response, then Check on GitHub. A wrong assumption only leaves the action unknown.
- **GitHub comments and reviews left unknown before t-3217** (ADR-0143): an attempt journalled before then has no text hash or
  revision, so Check on GitHub cannot attribute it and it still blocks its item. The prepared record that held the text expires, so
  it cannot be filled in later. An owner's way to set such an attempt aside after looking at GitHub (a signed "I checked" decision)
  would close it.
- **GitHub check comments in the schema** (ADR-0143, t-3217, next schema slot, comment-only): `github.proto` still describes
  `GIT_HUB_DELIVERY_STATE_OBSERVED` as "the requested issue state was observed" and `check_action_id` as "for one unknown issue
  transition". Since 19829557b both also cover a comment or review attributed to its attempt (protocol.md has the text). agora-ac:
  same meaning widened, no new capability; correct the two comments.
- **Old project ids that held a remote's query** (G008, t-575, 2026-12-01): until 26e6aa54's release, a remote with a token in its query
  (`?private_token=…`) made it part of the project id, which reached the hub, its append-only event log and every window. Entries
  written before keep the old id and there is no scrub; the changelog tells the owner to revoke such a token. Whether the hub should
  offer a way to rewrite those entries is open.
- **Input behind other panes' output** (ADR-0022 "input beats output", `scripts/perf-panes.mjs` with `PERF_SPLIT`, design/performance.md
  "One key's way, timed at each point"): with a release build and five panes of one window flooding at 58 MB/s, a key's echo in a sixth
  pane is p50 24–31 ms, p95 60–83 ms in headless Chromium (t-567; the 42–59 ms of t-562 was mostly the debug build). Left: wire spikes of
  p95 18–37 ms that delay the command's answer as much (the key's way in; a hub-only trace points at the hub between reading the key from
  the window and writing it to the node), and the page drawing the echo a frame later while the others flood (not a backlog: the page's
  thread is 62 % idle). Cause of the spikes: CPU. While five panes flood, the node's threads run 4.1 CPU-s/s and wait 4.5 in the run
  queue, the hub's run 0.1 and wait 0.16–0.20 (schedstat); none of the queue changes helped (node reads first, node relay channel 8,
  hub drains 32 KiB per pass then reads first, a smaller window budget, the five panes' xterm work). Most of the node's CPU is its
  per-terminal emulator threads (`agora-terminal`, ~75 %), 27.8 ms per MB in all (the bare emulator path ~16, the node's terminal path
  ~21: `agora-bench` `node-terminal-throughput`); the floods write ~140 MB/s. Agents at nice 10 and all terminal threads at nice 10 did
  not help. Trimming what the node adds (batching what waits behind a piece) helped
  the bench and not the real path (t-569, not kept); a lower priority for quiet terminals cannot be undone on Linux without
  `RLIMIT_NICE`. Left as today's single-machine stress limit (performance.md); reopen if a faster emulator or a node on another machine
  than the browser changes the numbers. Holding the other terminals back while a person types (t-3175, performance.md): only a pause
  meets the budget (p50/p95 19.9/20.1 ms against stock 31/76), and it stops the other programs while the person types; a throttle to
  about half their rate gives 35–46/56–60. At a usual rate (10–11 MB/s together) stock is 41–51/66–72, spent on the page's drawing.
  The node may not: [ADR-0159](../adr/0159-a-typed-terminal-may-hold-back-the-others.md) was rejected (option (c), the maintainer,
  2026-12-06), so the terminals stay independent. The client-side step was measured (t-3204, performance.md): in Chrome with the
  GPU on the Mac, five flooding give 34–39/71–81, nearly all of it the page, and drawing the other terminals less often does not
  help. Left: the graphics-card renderer (Settings → Terminal, `gpu`), which `perf-panes.mjs` cannot measure, and Chromium with the
  GPU on blackview.
- **Renderer stalls on Windows with several panes flooding** (design/performance.md "Many panes in a real browser", the Windows
  part, 2026-12-01): in headless Chromium on WHITE, four or six panes flooding give 4–8 main-thread stalls of 400–500 ms (frames
  p95 ~450 ms) that land on whatever runs (a minor GC, paint, layerize, an input event), and the echo while five panes flood is
  p95 1.1–1.2 s (Linux: no stall, p95 94 ms). Not the scale (the same at 100 %), not EcoQoS, and not the machine (a Node busy
  loop saw no gap over 48 ms meanwhile), and not headless: a headed Edge 158 with its GPU gives the same stalls and an echo p95 of
  1.2–1.8 s (t-512). (The quiet echo's constant 36 ms there is most likely perf-panes' phase lock, not Windows: performance.md's
  LAN section.) Interim (2026-12-02, that day's main, measurement only): the stalls reproduce (frames p95 414–505 ms, echo p95
  0.64–1.13 s). A trace shows the renderer main thread with ~450 ms of wall time and ~0 ms of CPU time, and the GPU, browser and
  network threads idle at the same moments; a thread poller shows Chromium threads in the Ready state (runnable, waiting for a CPU)
  for 150–1,086 ms while about 25 of the 32 logical CPUs ran the idle thread. Not a job CPU-rate cap (a run started outside every job
  stalls the same), not memory, not core parking. Every Chromium process ran at priority class BelowNormal, inherited from the node:
  the Windows logon task starts `agora supervise node` at Task Scheduler's default priority 7 (BelowNormal), and the node, `agora
  hold` and every agent and build under it inherit that. 2026-12-06 (white/agent-85, headed Chrome 158 with the GPU, release
  build, performance.md "Headed Chrome with the GPU, a release build, and what the stalls are not"): not the priority (Normal,
  BelowNormal and a run outside the task tree via WMI with memory priority 5 stall alike, so the logon task keeps its priority), not
  one CCD against the other (pinned runs stall the same), not EcoQoS (state 0), and not the machine (a two-thread wake probe beside
  a run saw no gap over 50 ms). The renderer's thread gets no CPU for ~450 ms inside trivial work; that is Chromium's on Windows,
  and nothing in Agora can shorten it. Left to do, only with the person's OK: a machine-wide context-switch trace (ETW, recorded
  as an administrator) during a flood, to see why that thread is not scheduled; then report it to Chromium if it is theirs.

- **Explicit `Users` entries on an elevated runner's folders** (t-783, CI run 46859972288): on the Windows runner (an elevated
  administrator) a test folder and its `.git`, created under a `target	mp` whose entries are all inherited, hold the volume's `Users`
  and `Everyone` entries as explicit copies by the time a confined start is refused (only `CREATOR OWNER` stays inherited), so
  `icacls /inheritance:r` keeps them and the retry is refused again. As a normal user on WHITE they stay inherited, also after
  replaying `change_acl_here`'s grant and revoke. `confined_git_commit` now removes them and resets the children, and the sandbox
  recipe says how; what makes them explicit (elevation, git, or the node's start) is not known yet.

- **Board handoffs and members** (**decision**, narrowed): a member now gets the hub board's `HandoffCreated` and `MessagePosted`
  (stamped `producer_id: "hub"`, hub-wide agent keys) when the sender is theirs, and for a handoff when both ends are, as the node's
  copies already did (ADR-0103's both-ends rule, applied to the hub's keys the way leases were). The maintainer may still narrow it:
  `HandoffCreated.summary` is shared-board task text, and a member otherwise sees no board (`TaskChanged` stays hidden).

- **ADR-0118: hooks on Windows, and Codex's hooks unchecked parts.** Claude Code's shipped manifest has `[hooks]` since 2026-11-30
  ([the note](../reviews/2026-11-30-claude-code-hooks-macos.md)) and Codex's since t-2321 (2026-12-05, `-c` arguments, one review per
  machine; ADR-0118 step 6). On Windows, Codex gets its hooks through PowerShell since 1695ac852 (t-2569, unconfined agents only);
  every other agent, and every confined one, gets none there until a check of how each tool runs a hook command. For Codex, all six
  names in `codex.toml`, `PostToolUse` included, ran on 0.174.0 on macOS against a fake model endpoint with no login
  ([the note](../reviews/2026-12-06-codex-hooks-macos.md)); not checked: a login run on macOS or Windows, and a confined agent's hooks.
  Codex ignores an unknown hook event name without an error, so recheck the six names when Codex changes its hooks.
- **Agent names beyond the person's windows (decision).** ADR-0140 keeps a name given from the agent list the same on the person's
  devices (the `agent_names` settings value, opaque to the hub). Showing it in the terminal client and to other agents would need the
  hub to keep names as data it reads, which ADR-0140 left out.
- **ADR-0130 channel notices, the rest** (the hub and the owner's window are built): members' reads with access checked per page wait
  on members seeing the shared board at all (a scoped view holds no board today: its own decision); agents' reads through the board
  and the dispatcher half (decisions 2 and 3) need their exact messages approved first; a channel offered from older Team chat than the
  window's last 50 messages.
- **Hub CA for browsers, if ever** (narrowed after the guides steer people away from trusting the CA, T85): name constraints on the
  hub's CA itself would cut machines off when the leaf's names move, so it stays unconstrained. A second, browser-only CA constrained
  to the names of the moment (re-made when they change) is the shape that would fit; build it only if people keep asking to drop the
  warning without Tailscale.
- **Lowering confinement per project or kind** (ADR-0047 decision 1, decided 2026-11-30): `sandbox.project.<id>` and `sandbox.kind.<kind>`
  only raise the default, and no exemption lowers it; a policy file the node cannot read refuses every start (done). An agent the holder kept running from
  before a line raised its level stays as it was launched until its next launch (a running process cannot be confined later). The
  window cannot say so: no message carries an agent's confinement, and after a take-up not even the node knows the level a held run
  was launched with. Since t-577 the node's ledger records both levels and `agora agent list` says when a restart would confine a run
  more; the window needs two schema fields (the maintainer's OK):
  [design/confinement-restart-to-apply.md](../design/confinement-restart-to-apply.md).
- **Durable node handoff writes**: the node writes, syncs and prunes records while it holds the broker mutex. Measured 2026-11-30 on
  blackview (NVMe, load average 4, three runs of 1024 inserts of 30 KiB records): an insert (file and folder synced) takes 6-8 ms at
  p50 and p99 under 10 ms, but its worst was 0.35-1.1 s (a sync stall), during which every mesh call on that node waits; pruning a
  full store takes 27 ms, an idle prune under 0.2 ms. On a Mac (Apple Silicon, APFS, `F_FULLFSYNC`, load 2.5, mac/agent-40): 8 ms
  p50, about 10 ms p99, 13-27 ms worst, and 70 ms for a full prune. Deliveries are rare, so it stays for now. Moving the write out means dropping
  both locks around it (mesh before store is the order every path takes), with the id and its bytes reserved in the store and the
  number taken before the write; revisit if a slow disk (an SD card, a Windows machine with real-time scanning) shows stalls. On gmktec-ubuntu
  (NVMe, ext4, 2026-11-30; `handoff_store::tests::measure_insert_and_prune_times`, run with `--ignored --nocapture`): 12.5 ms p50,
  14-18 ms p99, at worst 35 ms idle, and with a loop writing and syncing 1.5 GB files beside it 12.6 ms p50, 49-52 ms p99, at worst
  68 ms; a full prune 24-37 ms. No stall of blackview's size there, so the write stays under the lock until one is seen again.
- **Fleet answer** (F182x, suspected, narrowed): two clones differing only in case on one older node get commands in the latest
  clone's spelling. (An offline machine's last `agents_running` beside no listed agents is the spec, now said in mesh-tools.md; a
  `Repo.GIT` remote folds on the case-insensitive hosts, ADR-0115, and stays exact elsewhere by design.)
- **The 3D Office in the macOS desktop app: camera input and the WebCrypto key** (t-634, mac/agent-40, 2026-12-01; **human** at the
  Mac): drag, wheel and arrow keys on the canvas, the project filter and flights between two buildings passed in Playwright WebKit and
  in Safari 27.2 (before/after pictures of the paused canvas), not yet in the desktop app's WKWebView, which needs someone at the Mac
  to answer the keychain prompt. The same run checks that prompt: after "Always Allow" the app still logged `Cannot store WebCrypto
  master key, error -60008`, so the key may not be kept and the next start may ask again.
- **Title rules** (#1204): the stale title after a denied or escaped approval and after Esc mid-turn is not captured (**human**: real
  captures).
- `prompt.prepare` has been shown in a real browser only refusing: the demo window has no hub, so it cannot type to an agent. Placing
  the text, the plugin line, Send held until the person comes, the read-to-end hold and the extra question are covered in jsdom
  (`pluginDraft.test.tsx`). Add a real-browser run against a hub with a structured fake agent (agora-ac's review of 18e26b43).
- Plugin actions (ADR-0114 Amendment B, T82) rest on `navigator.userActivation` in the engine. Before the release that ships them, run
  `scripts/e2e-plugin-gesture.mjs` and `scripts/e2e-plugin-actions.mjs` once in the desktop app's own webviews (WKWebView on macOS,
  WebView2 on Windows, WebKitGTK on Linux), not only in Playwright's builds (agora-ac's review of 7b0292c4). Done: the gesture
  proof in WKWebView (2026-11-30) and in WebView2 (2026-12-01, 14 runs of 16: the first two after the app first started failed the
  "click elsewhere" check, not seen again; `docs/ux/plugins.md`. That check then clicked through a locator, whose checks run script
  in the page first and gave Chrome's window activation before the click; since 2026-12-04 it clicks with the mouse only, which may
  have been the cause there too), and in WebKitGTK (2026-12-01, under the hub's frame policy once it
  named the page's own origin). Left: the actions script in all three, and a WebView2 run with the operating system's own input.
- **Plugin notices in the foreground macOS desktop window** (t-2322, 2026-12-05). Chromium confirmed that the notice appears without
  taking focus. The native WKWebView fixture drew three of four status segments and hid notices while the window reported itself
  hidden and unfocused. The foreground fixture timed out before it could verify the notice. Repeat the check in an active macOS
  desktop window using a synthetic plugin with `notice.show` granted.

- Holder link v1/v2 on Unix (ADR-0137 decision 3): a v3 node still takes an older holder, until the release that drops the fallback.
  Holders can live for a long time: mac's holder from the 0.3.40 era is still running (agora-ac, 2026-11-28). After the drop, the node
  refuses such a holder, and its agents are lost. No path moves running agents from an old holder to a new one. So the release that drops
  v1/v2 needs both:
  - a release note that says plainly the agents end: at a quiet moment before updating, `agora down --agents` stops them and the old
    holder. After `agora` starts the new holder, they resume from their sessions where the kind can resume. It is not lossless;
  - a `doctor` check that names a running holder older than v3.

- **The node's git in agent folders, what G019 left** (review of G019, 2026-12-02):
  - A change undone between the check before a command and the one after it (t-688 checks both) is not seen: a `.git`, `objects` or
    `refs` swapped for a link and back, or an alternates file written and removed, timed by the agent (inotify on its own `.git`).
    Closing it needs the Git folder held open (fd-based pinning) or git itself refusing links in its folder; record the decision.
  - Since F2410 (cd934136b, 2026-12-04) the node's work-tree reads (`status`, `diff`, the changed-file list, the removal checks, the
    ignored-file list) refuse a checked-out submodule whose Git data is not where git puts it (`submodules_contained`, before and after
    each read; the submodule list is cached by a hash of the index and listed from a private copy of the hashed bytes). Left:
    - a submodule `.git` or the index swapped and put back between the two checks (as above);
    - a process without the node's data folder (the command line), or an index over 64 MiB, lists the live index on every call and
      keeps nothing;
    - an untracked nested repository (`nest/.git` naming another Git folder) still makes `status`/`ls-files --others` open that
      folder's `HEAD`. The answer is only whether `nest/` is listed as one entry, a yes/no on "is there a repository there", never
      its contents;
    - the index read and hash on every status poll: +2.8 ms per poll for 4.6k files on blackview. On WHITE (2026-12-06, debug
      build, a static clone of this repository, 5.5k files, 636 KB index) the check takes a median of 1.9 ms per call, so about
      3.8 ms per poll. That is about 1% of `status()` itself, whose median is 296-343 ms there (two git processes). Rounds with and
      without the check differ only by that noise, in both directions.
  - What a refused folder loses: a folder whose `.git` names a Git folder outside it (a submodule, a separate git dir), a linked
    worktree `git_dirs` cannot verify (a moved worktree with a stale back-pointer), or a Git folder with links inside (an old `repo`
    layout) is no longer read by the node at all: no changes, no log or status, and it cannot be added as a project
    (`discover_checkout` says it is not a repository). Allowing a verified superproject path for submodules would bring that case back.
- t-947 4b (replication): the table feed sends `settings` whole on any change (265 KB on blackview), and busy keys (task pickup outcomes,
  dispatch provenance, owed board notices) can change every 5 s round: up to about 53 KB/s to each standby on a busy hub. Sending only
  the changed keys needs a later schema item (an additive field or a new message meaning "replace only these keys"; today a
  non-append `ReplicaTable` replaces the whole table). The board is kept by card from store version 27 (t-3461); the row delta of
  [the settings delta supplement](../reviews/2026-12-06-replica-settings-delta-schema-supplement.md) is what is left, and waits on the
  maintainer.
- ADR-0142 Amendment B (t-948, 49f171137): the hub reads a kept release's files (`releases::read_bounded`) only as regular files of
  their own, checked without following a link before the open and again on the opened handle, but with a plain `open`: a link
  swapped in between the two is followed. That needs write access to the hub's private releases folder, so it is accepted for now
  (agent-113, 2026-12-04). Closing it means passing the platform's no-follow opener in, as `proxy::read_from` takes one.
- **Open question: can a Codex dialog appear after the empty composer, while the node types?** ([the framed composer audit](../reviews/2026-12-04-codex-framed-composer-audit.md),
  O3, 2026-12-04). ADR-0057 gates the Enter after typing (`[[typed]]` and `input_box`). The typing itself is gated by `[[ready]]` only
  when it starts. A Codex dialog that appeared between that check and the typing would take the typed letters as its keys. The worst case
  seen is the hook review's detail screen (`hook_review_detail`), where `t` trusts a hook, which can then run outside the sandbox, and
  any prompt holds a `t`. Whether any dialog can appear after the empty composer at Codex's start needs a real Codex startup (the
  maintainer can run one; tests stay synthetic). If one can, one remedy is for the node to check the screen again while it types.
- A download install needs `/bin/cp` or `/usr/bin/cp` (`agora-platform` `unix.rs` `copy_in_child`, F2451). A system with neither
  (NixOS) fails with NotFound. Fallback: `posix_spawn` of the node's own copier. Low; no fix now (agent-113, 2026-12-04).
- **A divergent event ends the node's link with no code** ([the event resend audit](../reviews/2026-12-04-event-resend-audit.md), S5,
  2026-12-04). When the hub holds another event at a node's (producer, seq), the store's error ends the link and is only written to the
  hub's log (`node link ended: … store: divergent event …`). The node sees a dropped connection, redials and sends the same event again,
  forever, and the person is told nothing. The hub should answer with a stable error code that the node shows in its status and the
  doctor, and then the node should hold off. That needs a protocol decision, since an error frame on the uplink may be a schema matter.
  No path on `main` reaches the divergence today (the audit's R0).
- **Drop the twin suffix now that each agent shows its number?** (agent-191, 2026-12-05, t-2346, **decision**). Two agents of one kind
  and colour on a machine get a twin suffix in their name ("shell · rose 2"). Since 471f726f8 the window also shows each agent's number
  after its name, so such a row reads "shell · rose 2 #2". The name is shared by the window, the TUI and the mesh, so dropping the
  suffix in only one client would split them. If it goes, it goes everywhere at once.
- **ADR-0155 point 11: a role preset does not pin the guide's version yet** (t-2126, 0a7a2f9b0 and 3f808eae9, 2026-12-05). The
  window's role presets (`apps/web/src/net/teamStart.ts`) and the Agora guide (`apps/web/src/net/guide.ts`) are built, but a preset does
  not name the guide's text it expects, and starting from one does not check that the shared `agora-mesh` is that text. Today the Team
  tab says when the shared guide is another release's. Build it together with owner-made presets (ADR-0122 share items), which ADR-0155
  defers.
- **ADR-0155 slice 3: an older window keeps a handed-over project's team twice** (t-2931 slice 3d-2, agora-ac's P3, 2026-12-06). When
  a node-local board is handed to the hub, the hub states the shared team with `full`, which only a window with
  `Subscribe.team_restatements` takes; such a window must also drop that machine's team of the project when the machine's board
  turns `Promoted` (apps/web `team.ts`, gmktec/agent-22). A window without the flag keeps the node's stale team until it reconnects.
- **ADR-0155 slice 3: a second machine's team cannot join a board that writes a team** (t-2931 slice 3d-2, agora-ac's F1,
  2026-12-06). The hub refuses a `BoardJoinV2` that brings a team when the shared board's team is past version 0 (set on the hub, or
  another machine's joined team), so roles are never lost and the version never moves back; that machine keeps its board and team.
  A merge rule (the union of members at a version past both, refused on two leaders) needs a decision (`docs/backlog/decisions.md`).
  Until then the owner clears that machine's roles (a joined team with no members joins such a board as no team), lets the board
  join, and sets them again on the shared board.
- **`agora team`: the end-to-end test against the real writer** (t-2158, d29032ff8, 2026-12-05). The CLI sends TeamRoleSet and
  TeamUnbind with an empty target node (`writer_target()` in `crates/agora/src/teamcmd.rs`), so the hub has to route them to the
  writer itself (agent-188's hub slice of t-2125). Its tests stop at the `team.v1` fence. When that hub slice is on main: update the
  `writer_target()` comment, and add a test in `crates/agora/tests/team_cli.rs` that runs `lead`, `role`, `unbind` and `show` against
  a disposable hub and node with the writer on.
- **The typing OK bar (t-3728; slices 1–5 on main, the last the restore card, t-3818).** Leftovers:
  - **No keyboard path to Allow.** The bar's choices and Allow keep the keyboard in the terminal (a press is a mouse press), so a
    keyboard-only user cannot reach them from the terminal. Add a key (or a focusable bar on a chord) that does not take keys meant
    for the program.
  - **Extend and the restore card re-sign what the hub lists** (agora-ac, t-3818 review, N1). Every row's scope, commands and signer
    come from the hub's GrantList answers. In a client whose code the hub does not serve (the desktop app, T55's distinction), a
    compromised hub could list a fake typing-only grant under one of the person's device ids (a `node` scope, say), then "lose" it
    after a restart, and the restore card would offer to sign it with one press (Extend likewise for a listed grant). The words show
    its reach ("All on box2"), so it is not silent. Stronger: offer only what this device itself signed, recorded locally when it
    signs (scope, commands, end).

## Windows (**win**)

- **Run `check_own_file`'s tests on Windows** (gmktec/agent-22, 2026-12-07; agent-191). `agora node typing ask|free` refuses a
  policy file that is a link, has a second name or belongs to another user (`agora_platform::check_own_file`). The Windows half
  (`symlink_metadata`, then an open with `FILE_FLAG_OPEN_REPARSE_POINT`, `link_facts`, `owned_by_this_user`) passes
  `cargo clippy -p agora-platform --target x86_64-pc-windows-gnu --all-targets -D warnings`, but nothing has run it: WHITE was offline.
  Run `cargo test -p agora-platform --test own_file` and `cargo test -p agora --test cli typing` on WHITE, and remove this line.
- **A process a bounded git starts in its first instant is not in its job** (agora-ac, 2026-12-07, after `child_tree`). On Windows
  `git::bounded` puts git into a kill-on-close job right after it starts (`agora_platform::child_tree`), so whatever git starts before
  that call returns stays outside the job and outlives a deadline. The full fix gives the job at creation (`PROC_THREAD_ATTRIBUTE_JOB_LIST`,
  or `CREATE_SUSPENDED`, assign, resume), which std's `Command` cannot do on stable today.
- **The checkpoint fetch should set `GCM_INTERACTIVE=never`** (after the 0.3.58 tag; agora-ac, white/agent-85, 2026-12-07). The fetch
  keeps the person's system and global credential helpers on purpose (stored credentials for a private https remote), and already
  passes `credential.interactive=never` and `GIT_TERMINAL_PROMPT=0`. But Git Credential Manager's own `GCM_INTERACTIVE` beats the git
  setting, so a person who set it to `always` could see a GCM window on a 401 during a background fetch (until the deadline). Add
  `.env("GCM_INTERACTIVE", "never")` to the fetch command, with a test under the seam.
- **`scripts/e2e-hub-restart.mjs` is still just over its 3 s limit on WHITE (t-3387).** After t-3387 a node on the hub's machine is
  back in a median of about 2 s (it was 20-25 s), but the worst round of 8 is 3.1-3.5 s (two Chrome runs, debug build). What is
  left is the redial cycle on Windows, where a refused connection is given up only at `LOOPBACK_ATTEMPT`: `localhost` 0.5 s, the
  host name 1 s (11 addresses on WHITE, two rounds of `TOGETHER_AT_MOST` = 8), then the wait of up to 1.5 s. Not changed on
  purpose: the redial waits are shared by every platform and by hub load (agent-113). Candidates if it matters: raise
  `TOGETHER_AT_MOST` to 16, or dial the record's addresses together with the link URL when all of them are this machine's.
  The desktop tunnel's own copy of the dial (`crates/agora-desktop-tunnel/src/lib.rs` `dial`, kept so the desktop shell does not
  link `agora-protocol`) is unchanged: a loopback name one address after the other, IPv4 first, with no bound and no race.
- **A CA before a takeover already overwritten is not repaired (t-2260).** Before the fix, a node that pinned the same takeover
  record more than once (it pins at every offer, and `reconcile` may pin from a CA read before an offer) wrote the new CA over
  `ca.pem.before-<epoch>`. The fix stops new overwrites; a link folder that already holds the new CA there keeps failing the
  proof-only notify of the old hub until the file is deleted 90 days on. `offer` still compares against the CA the process started
  with, so it pins again at every offer (now harmless): a follow-up can compare against the folder's current CA instead.
- **CI HKCU read by the confined token: a test fixture fault, hosted proof pending (t-1110).** On Windows runs `47406773627` and
  `47507288547`, the confined CMD printed only `HKCU-SOFTWARE-READ`. The test's script was `reg.cmd`, and a bare `reg` in it, run in
  its own folder, found the script itself before `reg.exe` wherever `NoDefaultCurrentDirectoryInExePath` is unset (as on the hosted
  runner; WHITE confirmed it without registry access). So `reg.exe` never ran there. The test now names its script `hkcu-probe.cmd`
  and calls `%SystemRoot%\System32\reg.exe`; the synthetic AccessCheck control passed on the hosted runner. Remove this item when a
  hosted Windows run passes `a_confined_agent_reads_no_key_of_the_users_registry`.

- **Per-agent namespaces for confined agents, what is left** (ADR-0151, built 2026-12-04/05 by gmktec/agent-2: 487e1e776, 99232c354,
  da23c54b1, 6e9da580b): on a system that refuses unprivileged user namespaces (stock Ubuntu 24.04 and later without
  `sudo agora confinement enable-namespaces`, a kernel switch, a zero limit) confined agents still share `/dev/shm`, and
  `sandbox.write = /dev/pts` still opens every terminal of the user (`agora doctor` says which applies). Where namespaces apply, a program
  that opens a new pty's slave by its name is refused (F2423's residual). The machine's card does not show it (a schema field; a
  decision line). Measured on stock Ubuntu after the root step (t-2100, gmktec, 2026-12-07; ADR-0151's build notes): every check of
  `scripts/e2e-confined-namespaces.sh` passed but a new terminal (fixed by t-4050). t-4050's own red/green ran its test binaries under
  the installed step (kernel 7.0); `scripts/e2e-confined-namespaces.sh` and `crates/agora/tests/node_start_step.rs` still need the
  root-installed step built from a tree with t-4050 (a person, or the 0.3.60 update on gmktec).
- **ConPTY and Windows process review** (t-582, 2026-12-01, a static read; white/agent-73, see docs/reviews/2026-12-01-review-debt.md):
  (W1, a resize after the console was closed, W2, the process running before it was in its job, and W3, a bare program name looked up
  on the caller's PATH, W4, a kill that skipped the job once the root exited, and W6, a pipe's name left free after a failed
  connect, are fixed.) W5 (low, winproc.rs, `spawn_detached_with`): the empty input and the log are made inheritable for the one
  `CreateProcessW` call that lists them (`PROC_THREAD_ATTRIBUTE_HANDLE_LIST` takes only inheritable handles), so a child that another
  thread starts through std in that same moment inherits them too: std serialises its own starts with a lock outside code cannot
  take. Both files are closed right after the call, so at most that child keeps them open. Not fixed (agent-113, 2026-12-01): closing
  it needs every start in the process to go through one lock of ours; worth revisiting only if Agora ever starts processes from many
  threads at once.
  Measured on WHITE (2026-12-04, `cargo test -p agora-platform --lib -- --ignored w5_inheritable_window --nocapture`, 93b0192e7):
  with detached starts back to back, 90% of the std children started meanwhile inherited the log (control without a start: 0 of
  5120). Inheritable copies made only around `CreateProcessW` gave 91%: the window is the call itself (1-20 ms per detached start),
  so only a process-wide start lock or a broker parent (ADR-level) would close it.

- **A confined Windows agent's npm package on a big tree** (agora-86's nit on the bare-program grant, 2026-12-01; option A, agent-113):
  a bare-named program's folder is now read on itself and its direct files only (no walk), and an npm shim's one package as a tree.
  Measured on WHITE (debug build), with 100,000 files in another package of the same `node_modules`: start 0.7 s and stop 0.02 s,
  against 19-41 s each for the inherited entry on the whole folder (`NO_PROPAGATE_INHERIT_ACE` does not avoid that walk: same times).
  Left:
  - the package's own tree is still walked at each start and stop. WHITE's global packages hold 2,000-20,000 files each, and one
    holds 152,000, which costs as the whole folder did. If that is too much before confinement is on by default: a lasting
    "program readers" SID in every agent's restricting list, given once (option B, needs an ADR-0050 amendment);
  - a program named by path in such a folder still gets its whole folder as a tree.

- **Node.js agents cannot spawn when confined** (was #895; ADR-0105). Cause in libuv's `src/win/pipe.c` (the server end of the stdio pipe
  is created with NULL security attributes). Filed upstream as libuv/libuv#5464 with a fix proposed in libuv/libuv#5467. Done when a
  Node.js release carrying the fix is verified confined on Windows (ADR-0105 decision 4); until then the docs say Node-based agents do not
  work confined on Windows. Bun 1.4.5 fails the same way (2026-12-01), so Bun-built agents (Claude Code, WrongStack, opencode) wait on a
  Bun release with the fix too. Node 26.13.0 does not have it yet.
- **Windows confinement with real agents** (M2.3, [review of 2026-12-01](../reviews/2026-12-01-windows-confinement-real-agents.md)): no
  shipped real kind works confined. Left besides the pipes above: a tool's home under the profile must be opened by the owner, and Codex's is refused
  with `label_failed`; msys (Claude Code's shell tool) and Windows PowerShell 5.1 do not start at Low integrity; an ended confined agent's
  view says only "Finished", with no reason. The [2026-12-04 option (b) recheck](../reviews/2026-12-01-windows-confinement-real-agents.md#2026-12-04-recheck-after-option-b-t-799)
  confirmed the PowerShell 5.1 registry and Git Bash/MSYS startup limits. The [2026-12-05 run without the profile](../reviews/2026-12-01-windows-confinement-real-agents.md#2026-12-05-real-kinds-at-current-main-without-the-profile-t-799)
  (t-799): with their homes in `sandbox.write`, Codex and Claude Code start confined and draw their first screens; a project or home on a
  data volume's default ACL is refused with `label_failed` (ADR-0050 Amendment B, decision 2; since t-2858 `agora confinement prepare-folder` fits such a folder when the person runs it); Windows' own TLS
  (schannel) fails confined with `SEC_E_NO_CREDENTIALS` while plain HTTP works (t-2847: schannel refuses any restricted token; confined
  git now uses OpenSSL, and other schannel programs stay without HTTPS unless ADR-0050's token changes); Codex's sign-in
  menu is read as Idle (a screen rule). Signed-in agents and the real tool homes remain unmeasured.
- **Holder link G2:** widen `holder_link_write_bound`'s window if it ever flakes (none seen).
- **Shutdown-safe state:** a real log-off / `shutdown /r` run of #1231's session-end window (on hold until the maintainer says go).
- **Performance budgets missed on Windows 11** (ADR-0022, tracked, not relaxed): the node's first start after a boot, 2 760 ms against
  200 ms (warm it is 65–79 ms since 2026-11-30, `docs/design/performance.md`; the first start after a boot needs a reboot to measure
  again); keystroke → echo p95 18.21 / 17.45 ms against 16 ms: conhost's own paint throttle (measured alone on WHITE 2026-12-04,
  `cargo test -p agora-platform --lib -- --ignored conpty_echo_latency --nocapture`, a90fa4273). An echo takes 0.1 ms unless conhost
  painted within the last ~15.6 ms; with a fixed gap of 2/8/14/40 ms between keys it waits 13.0/7.0/1.2/0.1 ms (p50). Agora's reader
  adds ~0.1 ms, and timeBeginPeriod(1) in the node changes nothing (per-process resolution; conhost is another process). Option, not
  a task: a bundled conhost (OpenConsole.exe) would need its own measurement and an ADR.

## Previews (ADR-0088)

- The hub relay carries `Origin` unchanged and rewrites `Host` to `localhost:<port>` (the maintainer, ADR-0088 Amendment A point 8).
  A TLS-terminating reverse proxy on the loopback in front of a hub is not recognised by the node's probe (it shows its own
  certificate); its owner can deny that port (`preview.denied_ports`), but nothing refuses it by itself.
- If members ever get preview commands (today `command_allowed` refuses every `Preview*` command to a member), the node's
  `PreviewList` and `PreviewClose { all }` must filter by the signing device: their answers name every forward (review of 7f16c518).
- A local client that reads its control connection slowly still holds that connection's other streams while a preview send waits; the
  hub link avoids it with a local connection per preview connection.
- **Hub step 3, left:** `PreviewSuggested` reaches the owner and, since 2026-11-30, the person who started the agent from a window
  (point 7; the hub remembers starters in memory only, the last 4096, so after a hub restart a suggestion goes to the owner alone until
  the agent is started again; an agent started on the node itself or by another agent has no starter but the owner); the keystroke round trip under a preview was measured on
  loopback only (`crates/agora-hub/tests/preview_priority.rs`: p95 2.8 ms at 1.9 GB/s toward the node); over a slow link the kernel's
  send buffer can still hold preview bytes ahead of a command (bounded by the credit windows): measure on a real remote node and, if
  needed, cap the link's send buffer or pace preview frames.
- The default budgets are "no limit" for the rate and the forward's total (only the chunk, the window and the connection caps hold):
  choose real defaults once previews run against real dev servers.

## OS shutdown notices (**decision**)

- A macOS power-off notice, so the node writes its state before anything is signalled, as Linux's logind delay lock does since K19
  (`agora_platform::watch_os_shutdown`, docs/architecture.md "Shutdown and reboot").

- **The window's "not installed" reason does not name the node's PATH** (#1262 part 2, 2026-12-03). `install_dirs` (WrongStack's
  `~/.wrongstack/bin`) and the `agora service install` warning cover the reported case, and `agora doctor` now finds programs as the
  node does. But the start window and Settings → Agents still say only "cannot find the program on PATH", and the CLI's doctor runs
  with the shell's PATH, not the node's. Showing the node's own PATH, or "found in a folder not on it", needs a field in the kinds
  answer (`AgentKinds`): a schema decision.


## Flaky tests (fix with a proof)

- `scripts/e2e-team.mjs` failed once in three runs under the window shell on d4ded20b4 + t-3205 S11c (blackview, agent-193,
  2026-12-07): after "Leader not running", **Make leader** answered "Someone changed the team first" and the leader dialog stayed open
  (line 347's wait for it to close). The old frame passed the same tree, and the shell passed it 2/2 right after. The window may have
  read the team before the hub's statement of the unbound run reached it; find the version it sent, with the hub's log, before a fix.
- `scripts/e2e-team-chat-reload.mjs` failed once in agent-113's local-ci at dcf76d723 (blackview, 2026-12-07). The run used a
  clean clone with its own target, with other cargo runs going beside it. The error was "no relay socket for agent-1" after
  `relaySocket`'s 15 s wait: the fake agent's relay never listened. A fresh rerun on dcc3e76a2 passed 8/8, and CI's web job
  passed it on 34827b88c. Not reproduced. If it shows again, print the fake agent's stderr and the node log for agent-1 before
  widening the wait.
- **CI's "The same pane moves under WebKit (t-3078)"** (`E2E_ENGINE=webkit node scripts/e2e-pane-move.mjs`): run 47679689550 on
  e23df23bc failed in `startStack`'s login, "page.waitForSelector: Timeout 10000ms exceeded" for "Start an agent", after only the
  page's `interactive-widget` notice. The step passed in all 5 runs before it since it was added (the last on bf13e0577), and no
  login or first-screen change lies between them. Not reproduced on blackview (t-3523; Playwright 1.64.0 and webkit-2370 as in CI, in
  a container): 18/18 runs pass, the window shows 145–169 ms after submitting, 412–511 ms with one CPU, 198–273 ms with two, also
  right after the WebKit plugin-sandbox step as in CI. A stall, not a slow first load, so the wait was not raised: the harness now
  fails with how long it waited, the page's address, whether the hub and node still run, the requests that failed and the page's
  text. Read that on the next red run.
  The next red came in CI run 47718007661 on 6e87c908f (2026-12-07): "no "Start an agent" 10004 ms after submitting … at /; hub running,
  node running; failed requests: none". The page still showed the sign-in form ("Sign in to your Agora … agora hub login … Code Sign
  in"), so the window never left sign-in after the code was submitted, and no request failed. The next step is to find whether the
  submit reached the hub. On a timeout, the harness should also print the sign-in request's status and the code field's value.
  81978e09a added those (the code typed, the form's submit events, POST /api/session's count and answer). The Mac (agent-67,
  2026-12-07, fda4366a4, Playwright 1.65.1 with webkit-2388, macOS's own WebKit) did not reproduce it in 38 runs: 15/15 idle
  (8.0–8.1 s), 15/15 with all 10 cores busy (load ~16), and 8/8 in CI's order (the plugin sandbox under WebKit, then the pane moves)
  with 40 busy loops (load ~50). CI's is Linux WebKit (1.64.0, webkit-2370), so a Linux-only stall may never show on a Mac. Read the
  next red by the two ways the window stays on the form with no failed request: `SignInCard` sends POST /api/session only when its
  React state `code.trim()` is set, and `signIn()` is a bare `fetch`. "POST sent 1x, answered no answer" means the request stalled in
  WebKit's network stack. "submit events 1, POST sent 0x" with a code typed means the form's state was empty at submit: a remount or
  the fill racing React's handler. Printing the field's value again after the timeout would tell those two apart (suggested to
  agent-192's harness port).
- **`agora-node`'s `git::tests::a_checkpoint_is_reachable_only_with_every_commit_and_its_branch`** (WHITE, 2026-12-06, t-3387's
  full `cargo test -p agora-node`): it failed once at `git.rs:5152` (the `checkpoint_reach(...).expect("reach")` of the test's own
  repository); it passed alone right after. Probably a `git` child that was slow under the full run's load (Windows). Fix with a
  proof if it shows again: print the error `checkpoint_reach` returned.
- WHITE only, in a full parallel run (t-2154, 2026-12-05): in `cargo test -p agora-hub -p agora-node -p agora`,
  `start_attach_stop_from_the_command_line` (`crates/agora/tests/cli.rs`) lost the first letter of its typed `stty size` (the shell ran
  `tty size`). It passes alone, 3 of 3. It looks like timing under load (a key sent before the shell reads input), not a code change;
  fix with a proof if it shows on another machine or in CI.
- `crates/agora-node/tests/agent_spawn.rs:1538` `a_helper_acts_without_asking_only_when_the_signed_decision_names_it`: the signed
  decision's resolve answered `protocol.invalid_message {field: approval_id}` (the request had left the queue) once in a full local
  `cargo test -p agora-node` on blackview (2026-12-04, 2a27afea4's tree, 4 test threads); 3 of 3 alone, the file 21/21, the next full
  run green. Mechanism proven (agora-86, by injection: the parent probe killed after the refused signatures gives exactly this, with
  `AgentExited` then `ApprovalResolved {approved: false}` then a new `AgentStarted`): the parent exits, so its waiting start is withdrawn
  (ADR-0057, `daemon/node.rs`, a crash the supervisor restarts included), so the decision finds no request and is refused; product as
  built. Why the parent exited is still open; not reproduced in 63 runs (loaded whole file, 8 single runs in parallel). On a failed
  decision the test now prints the node's events for the request and the parent (its exit code, a restart) and what still waits. The
  named candidate is fixed (t-3688): the fake probe ended with success on a byte of its input that is not UTF-8 (`read_line` into a
  `String`), and now reads its input as bytes (`agora-fake-agent` `tests/cli.rs`
  `the_probe_stays_up_on_input_that_is_not_utf8`, red before the fix). Nothing in this test is known to type such a byte to the
  parent, so the flake's cause is not proven: if it fails again, the exit code it prints says whether the probe still ended on its own
  (0: the end of its input or a read error) or was ended.
- `crates/agora/tests/front_door.rs:1356` `a_stop_that_reaches_the_node_twice_at_once_still_stops_it_cleanly` (blackview,
  2026-12-05, agent-113): failed once in a `cargo test --workspace` run beside the local-ci browser steps (machine loaded, about
  1 GB free memory), on 471f726f8 plus t-2305; 3 of 3 alone, and the full local-ci workspace run on 789db3b82 passed it. Cause
  unknown; rerun it under load (many threads, a concurrent browser) to find the race before changing it.
- `crates/agora/tests/helper_signin.rs` `a_sign_in_on_the_agents_terminal_reaches_nothing_agora_keeps` (blackview, 2026-12-02,
  t-805): the first combined Cargo run stopped at `Running tests/helper_signin.rs` / `running 1 test`, with shell exit status
  `143` and no assertion or test result. The isolated retry passed in 21.94 s and the next CLI suite reached a pass for this test
  in 17.01 s. The source of the interruption is unknown.


- `scripts/e2e-plugin-gesture.mjs --engine webkit` on macOS (Playwright WebKit, mac/agent-40, 2026-12-01, on the frame-origin
  policy of 8083277c): 1 of 3 runs had timing misses, which the script before 8083277c shows too; the sandbox checks passed 45/45.

- `crates/agora-node/tests/agent_spawn.rs:639` `a_decision_as_the_request_is_made_finds_it_and_frees_the_caller`: "the start did not
  reach the approval queue: Timeout" (its 30 s wait on `pause_next_filing`) once on Ubuntu CI (run on 0fbbe5ab, a test-only change in
  the agora crate). Not the decision's slot release (the test reads the reply only after the decision returned; a 3 s pause after
  the outcome in `Spawner::decided` still passes). The test now says which start, whether the parent still runs and what the call
  answered; read that on the next red run.

- `crates/agora-node/tests/supervisor.rs` `a_program_started_by_hand_in_a_plain_terminal_is_read_with_its_kinds_rules`: "the
  renamed program never finished" (its 20 s wait for "Done.") once on Ubuntu CI (run on 60ff6f5e). Suspected, not proven: the program
  copied just before was busy (ETXTBSY) when the shell ran it. The test now waits until both copies start and prints the screen when
  it times out; remove this entry if it stays green, or read the screen if it fails again.

- `crates/agora/tests/hold_node.rs` `a_reattached_idle_agent_is_idle_not_unknown_even_when_its_screen_says_nothing`: "timed out waiting
  for the idle state" (the 20 s `wait_for`) once on Windows CI (run on 1aa60f2e, a test-only change to another test), after passing on
  the four Windows runs before it. Its agent is a PowerShell one-liner; a slow PowerShell start on a loaded runner is the likely cause.
  It failed before any node restart; 5 of 5 alone on WHITE (3 s each), the other 15 hold_node tests passed in that run. The failure
  now prints the state and the screen (dd5e0ef8); read them before widening the wait.

- `apps/web` e2e "The same plugin sandbox checks under WebKit": `a plugin taking the focus while not in use cannot keep it` failed once
  on CI run 46261157676 (88840a0c, a node-only commit): `stopped: ""; frames left 1`. Again on run 46306576945 (97e05651, a test-only
  commit), the same words. On gmktec-ubuntu (t-2728, 2026-12-05, Playwright 1.64.0 and WebKit 27.2 WPE, web build from `40a3b2c1b`),
  sandbox passed 46/46, gesture 15/15, and actions 21/21. In the full run and an isolated repeat, the frame held the keyboard in 0 of
  20 samples and the shortcut opened `/?safe#/demo`. The two CI failures remain open.
  The gmktec-ubuntu Chromium failures on 2026-12-01 were reproduced with the assertion from `02fbc08a` (t-2271, 2026-12-05).
  That assertion required every Chromium run to stop the frame, even when the safe-mode shortcut worked. On Chromium 159.0.8154.6
  the old check failed with one frame still mounted and the shortcut at `/?safe#/demo`. With `c0bc66fe9`'s assertion, the same browser
  passed all 46 checks: the frame held the keyboard in 0 of 20 samples, and the shortcut opened safe mode. The old assertion already
  allowed the frame to stay mounted on WebKit.

- `crates/agora/tests/front_door.rs:330` `status_says_not_connected_while_the_hub_refuses_the_node` failed once on Windows CI (run on
  d9f36145, a doc-comment-only commit): "The node could not leave the job of the terminal that started it … did not start within 20 s".
  Again on Windows CI (run on d9f36145, a docs-only commit): "The node did not start within 20 s", after its note that it could not leave the terminal's job.
  The first failed 15 s after the suite began, before the 20 s wait could run out, and no "could not start" line followed: the spawn
  worked and the lock's process (the supervisor) was seen ended. Candidates: the supervisor missing the 5 s `HANDOFF` for the front
  door's lock write, a refusal by the node child, or a binding failure under CI's job; each leaves a line in `node.log`. The front
  door tests now print `logs/` when a start fails: read it on the next sighting before changing anything. Passes 11/11 on WHITE.
  2026-12-06 (t-3357, white/agent-85): not reproduced on WHITE under load (120 runs of the test alone, 8 at once, plus 30 runs of the
  whole suite, 3 suites at once, while browser runs went on), with the same "could not leave the job" path as CI. The suite's other
  failures in those runs came from running suites side by side: `free_port` handed two suites the same port, so a front door met
  the other suite's hub (`BadSignature`) or a hub never started (no `ca.pem`); one suite at a time, as CI runs it, cannot do that. Most
  likely left: the supervisor giving up on the front door's handover (`supervise-handoff-lost` in `node.log`, 5 s `HANDOFF`) on a slow
  runner. Still: read `node.log` on the next sighting first.

- `tests/self_report.rs:103` (both hook-report tests: agent-1 did not reach the wanted state within the 40 s wait), once in a full
  local `cargo test -p agora` run on blackview (2026-11-29, load average about 7, right after `npm run build` in `apps/web`), passing
  alone after. (The same run's `plugin_kit.rs` scaffold mismatch is not the web build: `tsc -p plugins` has `noEmit` and Vite does not
  touch `plugins/`, so a starter file was edited in the shared checkout between the build and the test; never seen elsewhere.)

- `tests/self_report.rs:281` `a_question_on_screen_replaces_a_hook_working_at_once`: the screen said `Unknown` before `Blocked`
  (`seen` was `[(Unknown, false), (Blocked, false)]`), once in a full local `cargo test -p agora-node` run (2026-11-30, alongside
  other cargo work); passed five times alone after. Not a tick that read the screen before the question was drawn: while the hook's
  working holds, a screen with no opinion changes nothing and sends no event (`Agent::screen_over_hook`), and every run has such ticks
  during its `sleep 1`. In this test only a node fact sends `(Unknown, false)`: the program exiting non-zero and being restarted. No
  repro on gmktec-ubuntu (2026-11-30: 60 runs, 12 at a time; 96 runs of the file, 16 at a time beside 20 busy loops). The failure
  now prints every event (exit, restart) as well; read that on the next sighting.

- CI run 46218523033 on 2ad100e4 (a TUI-only commit), once: `agora-node` `tests/agent_spawn.rs`
  `a_helper_acts_without_asking_only_when_the_signed_decision_names_it` on Ubuntu (line 1450: `agent.not_found` where
  `agent.option_invalid` was expected, the first `agent_start` right after the parent's launch; the same family as the
  `agent.not_found` races below). No repro on gmktec-ubuntu (2026-11-30): the whole of `agent_spawn.rs` 24 times, 6 at a time beside
  12 busy loops, all green.

- `hub_streams::a_negotiated_handoff_returns_one_receipt_and_rejects_a_different_run` (tests/hub_streams.rs, the inbox count `== 1`):
  1 in 1 full `agora-node` run on blackview on 2026-11-29. Not a late write: the receipt is answered only after the record is stored
  and published under the mesh lock. No repro on 2026-11-30 (64 runs alone, 8 at a time; 24 runs of the whole file, 4 at a time). Left:
  the run hook binding the inbox again (the shell ended, or another run). The failure now prints the files and the shell's events.

- A start through `systemd-run --user --scope` that fails at once leaves the agent not running until its restart; it bit two tests
  (6f40e075b, 343d16c62, the second being `agent_spawn.rs` `a_decision_handled_as_the_node_stops_starts_no_helper`). One cause is
  found and fixed (t-3936): the scope was named by the agent id and the start's nanosecond only, so two nodes or supervisors in one
  test process starting an agent of one id at once got one unit name, and systemd-run refused the second ("already loaded"). Seen in
  `control::bound_prompt`'s fixture, 1 in 6 runs at 8 threads, none in 12 after the fix. If a start still fails at once with the
  unique name, print systemd-run's error before anything else; a retry without systemd-run stays a fallback idea. Also seen once
  beside a second cargo run (agent-191, 2026-12-07, 3/3 alone): `workspace_node.rs` line 214, the first `by_hand` check that both
  worktrees are kept in use; its tests' nodes give their agents the same ids, so the fix may cover it. Not reproduced; the panic
  line was not kept.

- `crates/agora/tests/hub_dial.rs` `a_clients_terminal_is_relayed_through_the_hub_with_input_and_close`: 1 in 1 full
  `agora-platform` + `agora-node` + `agora` run on WHITE (Windows, 2026-11-28, 19094f5d + the M2.6 Hello/watch fix, 6 jobs), then 3 of
  3 alone and the whole file 37/37. Not looked into yet.

- `crates/agora-node/tests/detection_gate.rs` `a_flickering_screen_is_said_idle_once_under_the_gate`: 1 in 2 full `agora-platform` +
  `agora-node` + `agora` runs on WHITE (Windows, 2026-11-28, the M2.6 link version 3 branch, 6 jobs; 11.4 s against 7.8 s alone), then 3 of
  3 alone and passing in the next full run; on the Mac once in the 0.3.54 gate's full workspace run (2026-12-04), where the ungated
  control saw `[working, idle]`, missing all seven glimpses of the box. Cause found for the control: a glimpse was 150 ms, and the
  node's screen check backs off while the screen stays the same (`agora-adapters/src/pacer.rs`: 100 ms, 200 ms after four alike
  checks), so a tick stretched by a loaded machine skips it (about 2 to 6% in a model of the pacing with stretched ticks; 26 runs on
  the Mac, under load and 16 at once, did not show it). Glimpses are now 350 ms (still under the gate's 600 ms), 0% in the same model.
  Which assertion failed on WHITE was not kept: if it fails again, note it. A second `idle` for the gated agent would mean a 350 ms
  frame outlasted 600 ms (a fake-agent sleep stretched by 250 ms or more).

- **Terminal history can lose a row on resize re-subscription** (ADR-0100, t-682 and t-689, parked 2026-12-02).
  The PTY probe in `crates/agora-tui/tests/history_replay.rs` clears the display with ED 2 on SIGWINCH. The node moves the old
  screen into history. If the TUI re-subscribes after that clear, it reads the new repaint with zero history and misses the raw
  clear that would add the row locally. On macOS, the probe's `sleep 0.45`–`0.55` reproduced the gap in 5 of 36 runs.
  On Linux at `5bdcabbb`, `sleep 0.50` with numbered redraws and a wait for the node's second redraw *before* feeding the pane
  reproduced it twice. The node's history ended in `probe redrawn 1` and the pane's ended in `probe ready`.

  Keeping the stream fixes the missed raw clear but can leave a shell's screen, cursor, and history out of sync. The node's
  repaint positions each row independently, losing soft wraps. A real shell's three-row logical line present at the 60-column
  repaint disagreed at 90 and 45 columns. A screen-only refresh after draining fixes the visible screen and cursor but retains
  the differing history. Draining first also leaves a gap. In 40 of 40 gated trials on Linux an ED 2 written after a quiet
  drain was queued on the old stream but missed by the pane. The clear was visible at the node 97–138 µs after drain, and
  the direct local snapshot returned at 204–279 µs. Those intervals exclude the relay and are observations, not timing bounds.

  Carrying wraps only within the repaint is insufficient. At 10×5, feed `hard line\r\n0123456789abcdefghijABCDEFGHIJklmnopqrstKLMNOPQRSTend`.
  The newest history row contains `0123456789` and continues onto the screen. The kind 4 replay in
  `crates/agora-node/src/history.rs` restores the text but ends without that wrap. Even a contiguous autowrap repaint that
  restores all live rows and the cursor leaves `0123456789` separate when widened to 20. The node joins it to `abcdefghij`.
  With scroll margins 1–3 on a five-row screen, writing `0123456789X` from column 1 of row 5 gives Alacritty a wrap on row 5
  with no following row. Chromium xterm marks row 5 as a continuation of row 4 for the same bytes. Capture side is
  `Repaint::capture` in `crates/agora-node/src/terminal.rs`. Revisit in an ADR-0100 amendment for stream position and replay,
  wrap-preserving history at the kind 4/live boundary, and the cross-emulator limit.

- Windows `control.rs` timing: one more test seen on 0.3.40's main runs, name not recorded (the stuck-write test's 5 s budget is
  now 20 s).
- t-601 B (deferred): a node that was cut off (`link.unreachable`, macOS Local Network) could say so when it links again (the outage's
  code and length), so the window can explain a past gap. A new hello field or event: ADR and schema first. Low value once the link is
  back; the window's hint (below) covers the time it matters.
- t-601: the window's Local Network hint (a Mac out of reach after `restarting` into an update) needs that stage seen live. A window
  opened or reloaded after the restart shows the plain Offline card: the hub keeps no update progress in its projection or `Snapshot`.
  No protocol for it until it is needed.
- M7.8 (2026-12-02): the first real update of each OS from a published release, through the window, once the release after 0.3.50 is
  cut (the rehearsal used test keys and loopback): on macOS whether an ad hoc program swapped in asks for Local Network again on a LAN
  hub address; a put-back is reported only by programs from that release on.
