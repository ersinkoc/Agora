# Follow-ups (from 2026-11-26)

Small leftovers, suspected bugs and flakes that used to be GitHub issues. From 2026-11-26 the repository keeps no open issues or pull
requests: work lands on `main`, and what is left is listed here or in the [roadmap](roadmap.md). An item is removed in the commit that
fixes it; one that needs a decision says **decision**, one that needs another machine says **win** or **mac**.

Sources: #1150 (the low-priority list from the 2026-11-23 reviews onward), #1125 and #895, all closed with a link here.

## Bugs and design gaps

- **A flow's message to the person on a machine's own board is only in the node's log** (t-6003 Q9, t-6005 S5, 2026-12-11). That board
  has no inbox for the person (`docs/specs/flows.md` "Running a flow on a node's board"); the window shows nothing of it. (A card the flow
  set aside there now says "Blocked by the flow" in Backlog.)
- **A clone can be stopped only from the window that started it** (t-5890 step 3, agent-226, 2026-12-11). A member who reloads the
  page, or opens the project in another window, sees the clone's outcome when it ends but cannot press Stop on it: the hub passes a
  member's stop only for a clone that very window session asked for (`CloneWatch::asked_in`), since a machine stops a clone by its id
  alone. The owner's full window stops any. Keeping who asked (the person) for the clone's life would let the same person's other
  windows stop it too.
- **git is given a clone's target by its path** (t-5890 step 3, agent-226, 2026-12-11; T133 residual). The node makes or checks the
  target folder through the parent's open handle, then runs `git clone -- ADDRESS TARGET` by path; now that a member clones into their
  project, an agent of that project could swap a folder above the target for a link in the moment git starts and move where git writes.
  A fix hands git the folder the node holds (on Linux `/proc/self/fd/N` of the held target, on macOS and Windows a held handle's own
  path checked again after git ends), or clones into a node-made folder outside the project and moves it into place through the handle.
- **A flow's checks used this hour are not shown** (t-6005, ADR-0169 decision 7, 2026-12-11). The board's flow line and the Flow page say
  "up to 20 checks an hour" because no message carries how many checks the writer ran this hour (`FlowInfo` and `FlowChanged` hold the
  state and the end only); the tasks taken are counted from the cards. Show "6 of 20 checks this hour" once the schema carries the use.
- **ADR-0163 leaves a machine's own board for later** (t-5512, 2026-12-11). A machine's own board (ADR-0095 Amendment A) has no To do
  stage, reopen, Mark done or Send to review: the hub refuses a stage or `waits` from a node (`valid_agent_task_fields`), so the step that
  brings them must loosen that check for a person-set stage (ADR-0163 Build order step 2). (Add inside To do on the hub's board is done.)
- **A release download stopped halfway leaves its staging folder** (t-5509 slice 2b, 2026-12-10, found by agent-227). `agora hub
  releases add`, `agora update` on the hub's machine (C0) and the hub's `ReleaseKeep` download into `<hub>/releases/agora-update-<hex>/`
  and rename it into place; a stop or a crash in between leaves the folder (up to every target's program). Nothing lists or serves it
  (`releases::kept` takes only version names), but nothing removes it either, and a sweep at the start of one could remove another's
  that is still running. A sweep of folders older than the longest download (`KEEP_WAIT`) would do.
- **Copy last reply counts WrongStack's note beside tool results as the person's** (t-5520 S4b, agent-41, 2026-12-11). WrongStack 1.8
  sometimes puts a note of its own (a text part, with no `origin`) in the same `user` message as tool results, and the `[reply]`
  rules take any person's-role message with text as a new turn, so the reply copied is cut there. The Chat view reads such a
  message for its results alone (`wrongstack.jsonl.v1`). A `[reply]` rule that a message holding `tool_result` parts never starts a
  turn would fix it for every kind (an engine change).
- **Claude Code's todo tool is not yet a plan in its Chat view** (t-5520, ADR-0168, 2026-12-11). Its edit hunks are read (from
  `toolUseResult.structuredPatch`), but no session on gmktec uses a todo tool: Claude Code 2.1.345 offers none outside team mode, so
  its keys are unknown and a todo call shows as a plain step. When a Claude Code writes one again, capture one session's keys only (as
  ADR-0150 did), then make it the PLAN row (`plan_steps`) in `claude_code` (`crates/agora-adapters/src/transcript.rs`).
- **Docs shots `office-needs-sidebar-1280-{dark,light}.png` show the old Needs you line** (t-5495/t-5498 polish, 2026-12-11). The Office's
  campus line beside an open sidebar now names who waits (main-window.md), but these two shots from t-4478 still read "1 in the
  sidebar". No script makes them (t-4478 took them by hand at 1280 in the Office with the sidebar open): retake them that way.
- **win: the node's refusal of a file symlink in a Git folder's logs and refs is untested on Windows** (t-5315/t-4618, 2026-12-09).
  `git::ref_paths::refuse_linked` refuses a symlinked or hard-linked log or ref file, but its symlink tests use
  `agora_platform::symlink`, which is Unix-only, so they never run on Windows; WHITE measured (agent-85) that git there follows a
  symlinked reflog and `packed-refs` with Developer Mode on. Needed: a test with a Windows symlink helper, run with Developer Mode on
  WHITE.
- **Changes lists changed files from a names-only source (numstat)** (t-5389, UI round 9 finding 1, 2026-12-09). The Changes place
  shows one row per folder and nothing under it, so a person clicks again to see what changed (shot:
  `docs/screenshots/ui-round9-2026-12-09/changes-chromium-1440-dark.png`; frame 1 in `docs/ux/mockups/2026-12-round9/`). Listing the
  files under each row needs their names with +/− counts, and `git.diff` (`GitDiff`) answers only the whole diff, up to 512 KiB a
  folder: a list from it would load megabytes over the hub per window. Needs a names-and-counts answer from the node (git's
  `--numstat` with the ADR-0071 names), which is a schema change (an ADR and the maintainer's OK) before the window can use it.
- **A shared skill's header lines that only a lenient reader takes as keys** (t-5148, 2026-12-09). `skill_header_ok` gives a header
  that holds, after a key, an indented line shaped like `allowed-tools: Bash`, or `description:b`. PyYAML cannot parse such a header, so
  a strict reader sees no key. Claude Code retries a header that fails to parse ("changed its line endings and quoted values"), and
  what that retry reads from these lines was not shown: it needs the real agent, which audit probes do not run. Close it with a red
  proof against the agent's own reader (a person's run, or a reader the agent's makers publish). Not a stricter node rule without that
  proof (agent-204, 2026-12-09): one could refuse legitimate nested values. Record: `docs/reviews/2026-12-09-evidence-audit-shared-items.md`.

- **The desktop app twice saved the hub `agora desktop` asked for with no Connect** (t-4246, white/agent-85 on WHITE, 2026-12-08; seen
  twice, unexplained). With a saved hub that did not answer, `hub.json` became the asked hub (localhost:17446) once during the 0.3.61
  check and once at 13:35:08, while a CDP script that had timed out waiting for the form touched nothing. Five watched runs since, with
  no input (two right after force-killing the previous instance), never connected by themselves. Both times a scratch hub was up and
  `agora desktop` had started the app minutes before. By the code only the `connect` command writes `hub.json`, and only two callers
  reach it: the form's submit and the saved hub's own start (`apps/desktop/ui/shell.js`); the "Use … instead" button fills the form
  in and connects nothing. Guesses: a stray Enter, or a second app process `agora desktop` started. Since t-4542 the app writes
  `connect.log` beside `hub.json` (apps/desktop/README.md, "The connect log"): each start with the hub asked for, and each `connect` with
  its cause (`submit`, `saved`, `other`), its end, and which pid wrote `hub.json`. Tried on WHITE with it (a test build, a saved hub that
  did not answer, a scratch hub at localhost:17446 asked for): a second instance started while the first ran, and four more each started
  right after force-killing the one before; every start tried only the saved hub (`cause=saved`, `connect-failed code=unreachable`) and
  `hub.json` stayed the saved hub. Not reproduced. At the next sighting, read `connect.log`: a `connected` line for the asked hub says
  which pid saved it and with which cause (`submit` is a Connect or an Enter in the form; `other` is a caller this list does not know).

- **The checkpoint fetch's private-ref write: its lock wait and a stale lock** (t-5325 review, agent-205, 2026-12-09). `write_ref`
  waits up to 2 s for `<ref>.lock` (and on Windows retries the rename for 2 s) without looking at the fetch's deadline, so a publish
  can end up to 2 s a name past it: bound both waits by the deadline. A stale lock (left by a crash, or planted by the agent) blocks
  that checkpoint's fetch until the person removes it, but `PrivateRefRefusal::Locked` reaches only the node's log as an internal
  error: give it a code and a Fluent line that names the file.
- **A cleanup of the checkpoint fetch's private refs must remove them through held folders** (t-5325, 2026-12-09): nothing deletes
  `refs/agora/checkpoint/...` today; they keep the fetched objects until the person deletes them. Any cleanup of `refs/agora/*`
  goes through `git/private_ref.rs` (a ConfinedDir unlink), never `git update-ref -d`, `branch -D`, prune or gc, which unlink the
  ref's log by path and so delete through a folder link planted at the log's place. [The design](../design/checkpoint-fetch-config-snapshot.md)
  says how, with its red test.
- **A machine refuses a shared team's statements after the hub lost versions** (t-2128 S7b, 2026-12-06): a node keeps the highest
  team version of a shared project in `hub-teams.json` and refuses a lower statement (`team.grant_refused` `reason` `version`), so a
  hub restored from an older store, or a takeover that lost the last changes, gets refusals until a change moves its version past the
  kept one; the fail-closed direction stays. The refusal now says both versions and reaches the hub's log and audit trail (agent-41,
  2026-12-11). Still to do (agent-224's plan): `agora team reset-kept <project>` on the machine while its node is stopped, and a
  Proposed ADR for the window's line "This machine keeps a newer team version (N) than the hub (M)" (a published event).
- **`BoardCall.from_run_id`'s schema comment is stale** (t-2128 S8 plan, agora-ac, 2026-12-07): `schema/agora/v1/commands.proto` says
  it is read for `task_take_next` only ("ignored for every other tool"), but `task_claim` (ADR-0130 Amendment B), `task_checkpoint`
  (ADR-0156 slice 3 S8a) and, from t-2128 S7c, `task_give` read it too, each as the calling run its node stamps. Reword the comment in the
  next schema step (a comment-only change still needs the maintainer's schema OK).
- **A leader's give on a shared board records no provenance** (t-2128 S7c, 2026-12-07): the hub carries it without a `dispatch_ref`,
  so the claim is a legacy dispatch's: no verified provenance, and no acceptance notice to anyone when the work is accepted (a leader is
  not a person, and the notice reads a person's id). Decide whom the notice goes to (the owner who granted, or nobody), then mint a
  reference bound to the grant version as `issue_transfer` binds a transfer, re-checked at the claim.
- **A refused carried give does not reach the owner's window** (t-2128 window step, agent-191, 2026-12-07; needs schema, checked by
  agent-197 on 2026-12-08): a gated machine's `approval.grant_required` stays at the leader, which says in Team chat that the person must
  allow typing on that machine. The hub's `carry_leader_give` (`server/node_calls.rs`) only returns the target's answer as the leader's
  tool result and writes no row, and no event the window gets carries it (`ProjectNotice` is for accepted tasks only). The need: a new
  `Event` arm, e.g. `TeamGiveRefused { project_id, task_id, node_id, agent_id, code }` after `AgentStartRefused` (events.proto field
  65), written by the hub when a carried give's answer is an error and sent only to the project owner's windows, so the window offers
  the typing grant for that machine and agent. It needs an ADR-0155 amendment and the maintainer's OK.
- **Two boards for a team-only machine board** (t-2981 leftover, agent-193): a one-machine project with Review off, whose team was put
  on its machine's board, shows two boards in the window: the hub's copy ("One machine", now without a Team tab) and the machine's
  board (with the team). The window cannot tell a team-only machine board from a Review board (`LocalTaskBoardChanged` and
  `LocalReviewBoardSnapshot` carry no Review flag), so it cannot fold them into one. Needs a field (schema, the maintainer's OK) or a
  hub-side rule.
- **Measure antigravity-acp's MCP chain once a signed-in agy is available** (ADR-0158 step 2, t-2797). Adapter and ACP agents are
  rooted at their adapter process, so an agent's MCP server must start below it. wrongstack-acp (Linux, macOS: t-5277) and
  opencode-acp (macOS) were measured; `agy acp` answers `session/new` with "Authentication required" without a login, so its chain is
  not. Left: antigravity-acp from `agora mesh stdio` up to `agora acp-bridge` on Linux, macOS and Windows, and on Windows any ACP
  kind (none measured there), opencode-acp on Linux.

- **A command-line way to sign a record's takeover part** (ADR-0086 Amendment E, t-3558 S3, agent-226, 2026-12-10). Only the owner's
  window signs the list and its end (S3b). A terminal on the hub's machine could do it as `agora hub standby allow` signs a grant
  (`tui-device.p8`), for an owner without a window open there.
- **`AGORA-VOTE1` and `AGORA-VOTE1A` overlap** (ADR-0086 Amendment E, t-3558 S6a; agent-224, 2026-12-11). A request is the prefix
  `AGORA-VOTE1` and then a random nonce, so one whose nonce began with `A` read as an answer (`AGORA-VOTE1A`) and every voter left it
  unanswered: 1 round in 256 got no vote. The candidate now never sends such a nonce (`vote_ask::nonce_on`), which keeps the voters
  released with S5a working. A later wire version should tell a request from an answer by tags neither of which is a prefix of the
  other.
- **A candidate's vote requests reach only members on its LAN or link** (ADR-0086 Amendment E, t-3558 S6a, agent-226, 2026-12-10;
  agent-224's answer 1). A candidate asks as `AGORA-FIND1` finds hubs: IPv4 broadcast and the IPv6 group. Nothing holds the members'
  addresses, so a member on another network (a VPS, a machine on a VPN) never gets the request and counts as not answering. A way:
  the hub tells each standby the other members' addresses as it sees their replication connections, kept with the copy, and the
  candidate also sends to those (a schema message, so an ADR note and the maintainer's OK).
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
  terminal or adapter start on macOS, and update/doctor's tests. On macOS (t-4600, measured on the Mac 2026-12-08, the live node's
  shape: 40 MB touched, 47 threads; p50 / p99 ms) the fork itself is cheap and does not grow with memory: 0.73 / 0.93 at 40 MB and at
  120 MB. The window was the close-on-exec step: with no `close_range` it called `fcntl` on every number up to the soft
  `RLIMIT_NOFILE` (65,533 calls on a node started from a shell), so an adapter start took 6.0 / 6.5 and a terminal start 6.6 / 7.0.
  Since t-4600 the child marks only the descriptors the kernel lists as open (`proc_pidinfo(PROC_PIDLISTFDS)`, the loop kept as the
  fallback): 0.70 / 0.87 and 1.17 / 1.42, at any limit. ADR-0160's start step is not ported to macOS: it would save at most the
  fork's 0.7 ms. The step cannot simply go either: a descriptor left without close-on-exec reaches a program std starts with no
  step, and macOS has no `pipe2` or `SOCK_CLOEXEC`. A raw `posix_spawn` with `POSIX_SPAWN_SETSID`, `POSIX_SPAWN_CLOEXEC_DEFAULT`,
  `addfchdir_np` and the terminal opened by path does every terminal step but `RLIMIT_CPU` in 0.22 ms, checked by a probe, but std
  cannot pass those flags: a child type of its own, only if a sub-millisecond window ever matters
  (comms `log/2026-12-08-2350-macos-t4600-start-window.md`). A narrower `SPAWN_LOCK` would not
  shorten a start's window, and the node starts agents one at a time under its supervisor's lock anyway; on Linux the lock is no
  longer taken for a terminal start, whose pair is now close-on-exec from its creation (t-3337: a program started meanwhile with
  `posix_spawn` no longer inherits it). `end_with_parent` would double the window in the node (about 15 ms median), so it stays out of
  it.
- **A confined start between a root update and the node's restart may fail** (agent-188, 2026-12-06, t-3343; unverified). Since
  ADR-0160 step 3 the start step is the node's own image (`/proc/self/exe`) and gets the AppArmor profile of ADR-0151 decision 4 by
  its own `exec`. Once root has replaced that program and before the node restarts, the image has no path the profile names, so the
  namespace's `setgroups`/`uid_map` write may be refused and the confined start fails (never a start without namespaces). Since t-4575
  `agora doctor` asks for the node's restart then (`confined-namespaces-node-replaced`) and such a failed start answers
  `agent.node_restart_needed`, both from `agora_platform::program_replaced`. Still owed: the real case, as root on a machine with the
  profile (replace the program, start a confined agent), to show the start fails and says so; never on a machine's live install.
- **A terminal agent's background jobs can outlive it** (agent-86, 2026-12-04, found while fixing F2453; **decision**). A held terminal
  (`HeldTerminal`, a PTY agent or a person's Shell) is ended by its process group only: `kill_and_reap` and `try_wait` have no session
  walk, unlike a pipe agent's (F2453). When a PTY session's leader ends, the kernel sends `SIGHUP` only to the terminal's foreground
  group (and `SIGHUP` with `SIGCONT` to a group left orphaned with a stopped member); a background job running in a group of its own (an
  interactive shell gives every job one), and any job started with `nohup`, `disown` or `setsid`, keeps running after the terminal
  ends. For an agent that is a process nobody can name any more; for a person's Shell it may be on purpose. Proposal (needs the
  maintainer's decision): agent terminals get the same session walk as pipe agents (killpg, then every process whose session is the
  leader's, while the leader is not collected), and a plain Shell terminal keeps today's behaviour, its jobs left to the person; a job
  that left the session (`setsid`) is never found either way. Not built.
- **An agent's launch still holds the node's supervisor lock for about 30 ms** (t-5903, 2026-12-10). Since t-5903 a start makes its
  worktree without the lock. Its spawn (`first_launch`, median 28 ms, p90 39), and an adapter agent's whole start, run without it for
  AgentStart since t-6088 B1 and B2, and still under it for AgentLaunch, the helpers agents start, resumes and restarts. An adapter's
  stop ends it without the lock since t-6088 A (t-6088 B3, B1b) ([numbers](../design/performance.md#terminal-fanout-and-the-nodes-terminal-pipeline-many-panes-and-slow-windows-t-5867-2026-12-10)).
- **Hub delivery to 50 windows: what t-4538 left** (t-803, t-4538, t-5189, 2026-12-09). Since t-4538, no window drops in the six
  t-803 rows on a quiet gmktec ([numbers](../design/performance.md#windows-read-the-boards-adoption-without-the-hubs-lock-t-4538-2026-12-09)).
  A 30-minute soak and slow windows were measured in t-5189 and need nothing
  ([numbers](../design/performance.md#what-t-4538-left-the-legacy-windows-memory-and-slow-windows-t-5189-2026-12-09)). Still open:
  - Legacy windows (no `local_review_boards`) reach the edge of the 100 ms catch-up budget: a p95 of 87–112 ms against 49–84 ms for
    modern ones, the same median. The tail is the whole board each one gets again, at most once a second. They also cost the hub about
    1.2 MiB each at 4,095 cards against 0.7 MiB for a modern one. 53.5 B per card of that is `LegacyTasks.review`. The rest is mostly
    the refresh snapshot each window is sent (114–256 KiB). Since t-5298 that snapshot is encoded once for every window. This
    measured no change in RSS, CPU or delay
    ([numbers](../design/performance.md#a-refresh-encoded-once-for-every-window-t-5298-2026-12-10)): the tail is the whole board
    sent and encrypted for each window. Both end when legacy windows are gone.
  - A window that reads slower than the stream is dropped only once the kernel's socket buffers in front of its 1,024-event queue are
    full (about 5.3 MB on Linux), so before that it can be up to that much ÷ its read rate stale: 13–21 s at 256 KiB/s, and for
    minutes when it is only a little slower. Bounding it (a smaller send buffer for windows, or a rule on the age of what is queued)
    needs a proposal with numbers first.
  - Ingest holds the hub's lock per event, mostly for the store's per-event commit: about 0.055–0.07 ms on blackview since the WAL
    checkpoint left the lock (t-5140, 08f8827be, [numbers](../design/performance.md#the-hubs-wal-checkpoint-off-its-lock-t-5140-2026-12-09)), from
    0.10–0.14; on gmktec the t-803 rows' catch-up p50 fell by about a third.
    Group commit of a node's batch (t-5140 A) is designed and parked: build it when an ingest row misses the offered rate or real nodes'
    groups reach 8+ events ([design, lock audit, batch sizes](../reviews/2026-12-09-hub-group-commit-design.md)).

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
  app's package to `agora-desktop` first, and keep the `.desktop` entry's name, which `agora desktop` looks for.
  - **No deb-only setting:** Tauri has none for this (agent-113, 2026-12-08). tauri-bundler 2.10.4, which tauri-cli 2.12.4 in
    desktop.yml pins, takes the control file's `Package:` from `productName` (kebab case). It also names the `.desktop` file, the
    `.deb` and the AppImage from it, and `DebConfig` has no name field.
  - **Renaming through Tauri:** it would also rename `Agora.desktop` and the AppImage, which `agora update`'s Linux lookup
    (511b0779b) reads.
  - **The way out, if ever needed:** repack the `.deb` after `cargo tauri build` in desktop.yml and release.yml: `dpkg-deb -R`, then
    `Package: agora-desktop` with `Replaces:` and `Breaks: agora (<< the version)`, then `dpkg-deb -b`.
  - **Today:** left as is (agent-191), since the condition has not happened.
- **`agora update` does not read the version of an AppImage under the release's own name** (t-4247, t-4396, 2026-12-08). macOS reads the
  bundle's `CFBundleShortVersionString`, Windows the program's product version (agent-113), Linux a Tauri-named AppImage's name or the
  `.deb`'s dpkg record (agent-28). An AppImage under the release's own name (`agora-desktop-linux-x86_64.AppImage`) still gives nothing:
  its version is only inside the image (its packed `.desktop` entry), so the link there is worded "if it is older than X".
- **Node-local board retention** (gmktec/agent-2's G020 (b) recheck, 2026-12-03). The shared board has per-project active and
  archive limits (ADR-0148). The node-local broker keeps every task. Decide whether to add a retention limit for node-local boards.
  The terminal client warns when its snapshot overflow limit or column page size leaves part of a board out of view.
- **Co-owners and the hub record** (ADR-0086 step 3; kept as it is by K21, 2026-12-03). Only the hub owner's own devices (the person `owner`) sign a hub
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
- **A lost GitHub comment can be matched to an old one whose attempt was pruned** (t-5261 round 2, 2026-12-09, held: no proof).
  Check on GitHub takes a comment as the attempt's when it was written no earlier than the issue's `updatedAt` at preparation
  (inclusive, as ADR-0143's note says). It skips comments that another attempt in the journal holds. A delivered attempt leaves the
  journal after 30 days, or sooner when the journal needs room (F2580), and its comment is then held by no one. Suppose a new attempt
  has byte-identical text, its response was lost, and it never landed. If the item has been quiet since the old comment, the new
  attempt would be taken as delivered with the old comment's id. That contradicts the ADR's "the one way to misattribute is another
  writer". It happens only if GitHub sets the issue's `updatedAt` equal to that comment's `createdAt`. That cannot be checked
  without the real service (see "GitHub receipts against the real service"). There are two fixes:
  - keep the provider ids of pruned attempts as claimed for as long as a check may read them back (a change to persisted data);
  - make the comment rule strict (`createdAt` after `updatedAt`). This changes the ADR's text, so it needs the maintainer.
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
  per-terminal emulator threads (`agora-terminal`, ~75 %), 27.8 ms per MB in all; the floods write ~140 MB/s. None of
  it is the node's own work around the emulator (t-4633, performance.md "Where the node's terminal path's extra goes"): the bench's
  ~16 against ~21 was its own reader waking for every piece, which the real node's consumers never need, and the actors' cost is the
  emulator under six terminals' parallel load. Agents at nice 10 and all terminal threads at nice 10 did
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

- **Board handoffs and members** (narrowed; kept as it is by K21, 2026-12-03): a member now gets the hub board's `HandoffCreated` and `MessagePosted`
  (stamped `producer_id: "hub"`, hub-wide agent keys) when the sender is theirs, and for a handoff when both ends are, as the node's
  copies already did (ADR-0103's both-ends rule, applied to the hub's keys the way leases were). The maintainer may still narrow it:
  `HandoffCreated.summary` is shared-board task text, and a member otherwise sees no board (`TaskChanged` stays hidden).

- **ADR-0118: hooks on Windows, and Codex's hooks unchecked parts.** Claude Code's shipped manifest has `[hooks]` since 2026-11-30
  ([the note](../reviews/2026-11-30-claude-code-hooks-macos.md)) and Codex's since t-2321 (2026-12-05, `-c` arguments, one review per
  machine; ADR-0118 step 6). On Windows, Codex gets its hooks through PowerShell since 1695ac852 (t-2569), and Claude Code through Git
  Bash since t-5183 ([the note](../reviews/2026-12-09-claude-code-hooks-windows.md), 2.1.340); both for unconfined agents only, and
  Claude Code only where the node finds Git Bash. Still none there: a confined agent (no grant of one exact file below the node's
  folders on Windows), a Claude Code agent on a machine without Git Bash (a `"shell": "powershell"` form is possible, gated on a checked
  minimum version, since an older one would run it in bash), and every other kind until a check of how its tool runs a hook command.
  For Codex, all six names in `codex.toml`, `PostToolUse` included, ran on 0.174.0 on macOS against a fake model endpoint with no login
  ([the note](../reviews/2026-12-06-codex-hooks-macos.md)). Both kinds' shipped hooks reached the node under macOS worktree
  confinement, with Claude Code 2.1.337 and Codex 0.175.0 ([the confined run](../reviews/2026-12-09-confined-hooks-macos.md), t-5231).
  A Codex login run on macOS or Windows remains unchecked. Codex ignores an unknown hook event name without an error, so recheck
  the six names when Codex changes its hooks.
- **Agent names beyond the person's windows** (kept per person by K21, 2026-12-03). ADR-0140 keeps a name given from the agent list the same on the person's
  devices (the `agent_names` settings value, opaque to the hub). Showing it in the terminal client and to other agents would need the
  hub to keep names as data it reads, which ADR-0140 left out.
- **ADR-0130 channel notices, the rest**: agents' reads through the board need their exact messages approved first. The recipient for
  an accepted leader-assigned task needs a decision. A channel offered from older Team chat than the window's last 50 messages is
  also pending.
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
- Plugin actions (ADR-0114 Amendment B, T82) rest on `navigator.userActivation` in the engine. Both scripts have run in the desktop
  app's own webviews (`docs/ux/plugins.md`): the gesture proof in WKWebView, WebView2 and WebKitGTK; the actions script in WebKitGTK
  (t-5274), WKWebView (t-5301) and WebView2 with the operating system's own input (t-5302, three runs), each with its red (the actions
  script with the window's activation check removed fails the expired case). Left, WebView2 only: the gesture script's "click
  elsewhere" check with native input on Windows, on a machine nobody is using (t-5302's runs had the person's clicks).
- **Plugin notices in the foreground macOS desktop window** (t-2322, 2026-12-05). Chromium confirmed that the notice appears without
  taking focus. The native WKWebView fixture drew three of four status segments and hid notices while the window reported itself
  hidden and unfocused. The foreground fixture timed out before it could verify the notice. Repeat the check in an active macOS
  desktop window using a synthetic plugin with `notice.show` granted.

- Holder link v1/v2 on Unix (ADR-0137 decision 3): a v3 node still takes an older holder, until the release that drops the fallback.
  Holders can live for a long time: mac's holder from the 0.3.40 era is still running (agora-ac, 2026-11-28). After the drop, the node
  refuses such a holder, and its agents are lost. No path moves running agents from an old holder to a new one. `agora doctor` now
  gives the running holder's process ID and link version for v1/v2 (t-4583). The release that drops them still needs a release note
  that says the agents end. At a quiet moment before updating, `agora down --agents` stops them and the old holder. After `agora`
  starts the node again, agents can resume from their sessions where the kind supports it.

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
  A merge rule (the union of members at a version past both, refused on two leaders) was not taken: the maintainer chose to keep
  refusing (option (a), 2026-12-06). The owner clears that machine's roles (a joined team with no members joins such a board as no team), lets the board
  join, and sets them again on the shared board.
- **The window's shell clips about 1,400 px more than it shows at 1440 px** (t-5499, 2026-12-09). On the Board at 1440 × 900 with the right
  sidebar open, `div.shell` (overflow hidden) holds content 1368–1472 px taller than its box; nothing scrolls and nothing on screen is cut
  in the shots, so the part is out of view. Not seen at 1024 (the sidebar folded). Find which part it is (`scripts/e2e-board-scroll.mjs`
  logs it as "clipped (no scroll)") and whether it should be there at all.
- **WebKit's first frame is black for under 100 ms** (UI round 9, "not counted", 2026-12-09). In both themes, headless WebKit paints its
  first load frame black before the theme's surface; Chromium paints the surface at once. Likely a headless artefact. Look once in the
  desktop app (WKWebView, WebKitGTK); if it is real, give `apps/web/index.html` a `color-scheme` meta and an inline background per
  scheme, so the page has its colour before the CSS loads.
- **Under WebKit a live agent pane's header has no running-time chip** (seen in t-5483's and t-5476's shots, 2026-12-09). A terminal
  agent's pane on a throw-away hub, link live: Chromium shows "⏱ 0 s" after the branch and the people icon, headless WebKit shows
  nothing there, on main as well (`layout/builtinPanels.tsx`, the `elapsed` chip needs `startedMs`). Not yet known whether WebKit lacks
  `startedMs` at that moment or the chip row folds it away; look once with the chip row's fit and the agent's `startedMs` logged.
- **In namespace mode a confined agent's memory is open to the user's unconfined processes** (t-5130, gmktec/agent-28, 2026-12-09).
  Measured on gmktec with the probe at `Yes` (sysctl `apparmor_restrict_unprivileged_userns` 0 for the run): an unconfined agent opened
  a confined agent's `/proc/<pid>/mem`; in the fallback the same open is refused (EACCES). The agent's user namespace is owned by the
  user's uid, so every unconfined process of the user holds `CAP_SYS_PTRACE` in it, and Yama scope 1 lets such a holder attach (read
  from the kernel source, not measured apart). Unconfined to confined only: a confined agent is still refused by Landlock, and an
  unconfined process of the user already reads the agent's `environ`, its login included. What it undoes is Yama's protection of the
  agent's memory. Fix directions, each an ADR: a user namespace owned by another uid than the user's, or `PR_SET_DUMPABLE=0` in the
  agent after its setup (T16; [the record](../reviews/2026-12-09-evidence-audit-linux-proc-environ.md)).
- **The window does not say when namespace mode ended because the profile names another program** (t-5130, gmktec/agent-28,
  2026-12-09). The profile ADR-0151 point 4 writes names the program by path, so an install that moves `agora` (on gmktec the profile
  names `/usr/libexec/agora-step/agora`, 0.3.58, while the node runs `~/.local/bin/agora`) starts every confined agent in the
  fallback. Since t-5157, `agora doctor`, the last line of `agora update` and the node's log at its start say so, with the command;
  the machine's card and the window still say nothing. Owed (schema): show it where the window shows the machine's confinement.
- **A machine with the root step still needs a restart after the administrator's install** (t-6046, gmktec/agent-42, 2026-12-11).
  `agora update` names the install and the restart (`systemctl --user restart …`); the restart could go: the supervisor already sees
  its program file replaced (`program_replaced`) and could restart the node and itself on the new copy, so the install is the only
  step. It changes the services' lifecycle: an ADR first (agent-224's answer to the t-6046 design note, item 4).
- **A confined agent reads every process's arguments on Linux** (t-4668, agent-207, 2026-12-09). `/proc/<pid>/cmdline` has no ptrace
  check, so Landlock cannot refuse it. What the node puts there today (read from the manifests and the launch code, not measured):
  - a kind's flags and paths (`--mcp-config <file>`, `--plugin-dir <path>`, a model);
  - a resumed session's id (`claude --resume <id>`);
  - on the node's own resume, its fixed resume sentence (ADR-0060 Amendment A).

  No login goes there (ADR-0084), and a first prompt is typed into the terminal. **Can another agent use a session id to resume or read
  that conversation?** No: the id names a file in the account's folder (`~/.claude/projects/...`, `~/.codex/sessions/...`) and grants
  nothing. An agent that may read that folder can already list every session in it. That holds for any unconfined agent, and for a
  confined one whose grants or account folder (ADR-0134 Amendment A) reach it. An agent that may not read the folder cannot resume or
  read the session with the id either. So the id adds no reach: what is shared is the account folder, by the owner's choice of grants
  and accounts. Closing arguments would need a `/proc` of the agent's own (a PID namespace, or `hidepid`), an ADR.
- **A leader's give leaves no "given by" or "leader changed" on the card** (t-4725, agent-207, 2026-12-09). ADR-0155's acceptance
  flow shows a card the old leader gave as "given by A (former leader)" and a give dropped on a leader change as open again with
  "leader changed". The two-node test (`crates/agora/tests/hub_dial.rs`) shows the give and the drop. The hub stores neither line:
  a leader's give carries no provenance (decision 13 in [decisions](decisions.md)), and a dropped give is a `DispatchFailed` with no
  text. Recording the reason is a schema step, so no card until item 13 is decided.
- **Claude Code's OAuth token still reaches it in its environment** (t-5251, ADR-0162 (b), 2026-12-09). Its API key goes on a pipe
  (`credential_fd_env`), but a manifest holds one descriptor login per kind, and Claude Code also reads
  `CLAUDE_CODE_OAUTH_TOKEN_FILE_DESCRIPTOR` (seen in 2.1.337, not yet run). Passing both needs more than one descriptor per start
  (`MAX_CREDENTIAL_FD_ENV`, `PtyConfig.pass`) and a real check of the OAuth variable. (Adapter kinds keep the environment: t-5253.)

## Windows (**win**)

- **The Windows `agora.exe` is over ADR-0022's 40 MB budget** (t-4458, 2026-12-08). 0.3.61's is 48.1 MB against 42.6 on Linux and 36.8 on
  macOS; storing the web app deflated (t-4458) takes about 4.1 MB off every platform, which leaves Windows near 44 MB, and fat LTO
  (about −2.3 MB on Linux) would not close it. White/agent-85's breakdown (WHITE, the same release profile; local build 48.13 MB):
  .text 33.5 MB, .rdata 8.8 MB (5.5 of it the web app, before t-4458), and the x64 unwind tables .xdata 4.6 + .pdata 1.2 MB, which
  are the 5.5 MB Windows adds (ELF's .eh_frame holds the same more compactly). Fat LTO gives 46.2 MB (−1.9, link time about 9 min
  against 5); `panic = "abort"` 34.9 MB, but 17 `catch_unwind` sites in node, hub, TUI and the binary contain panics today, so it is
  not taken. .text by crate (post thin LTO): agora-node 9.5, agora-hub 6.0, the agora binary 6.0, agora-tui 2.9, agora-adapters 1.7,
  SQLite 1.4 MB. No cheap cut is left: after t-4458 Windows is about 44 MB, and the rest is an ADR-0022 decision for the maintainer,
  never relaxed silently: [decisions](decisions.md) item 19 (a per-platform budget, fat LTO for releases only, or both).
- **`scripts/e2e-hub-restart.mjs` is close to its 3 s limit on WHITE (t-3387, t-4638, t-4652).** On an idle WHITE (release build,
  2026-12-09) its rounds take 1.3-2.9 s. An agent start takes 0.3 s alone (median of 20, worst 0.5 s) and 0.7 s when both
  machines start one at once (median of 40, worst 1.2 s); the 2-5 s starts seen on 2026-12-08 were the machine's load at the time,
  and did not come back idle. The node's own reconnect after a hub restart (t-4638: this machine's URLs dialled together,
  `TOGETHER_AT_MOST` 16) is back in a median of 1.4 s, worst 1.9-2.1 s over 37 reconnects, against a median of 1.6 s and worst
  2.9 s before. A round over 3 s on WHITE now means a loaded machine; look at what else ran before changing the redial waits.
  The desktop tunnel's own copy of the dial (`crates/agora-desktop-tunnel/src/lib.rs` `dial`, kept so the desktop shell does not
  link `agora-protocol`) is unchanged: a loopback name one address after the other, IPv4 first, with no bound and no race.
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

## Agent discovery

- **The window's "not installed" reason does not name the node's PATH** (#1262 part 2, 2026-12-03). `install_dirs` (WrongStack's
  `~/.wrongstack/bin`) and the `agora service install` warning cover the reported case, and `agora doctor` now finds programs as the
  node does. But the start window and Settings → Agents still say only "cannot find the program on PATH", and the CLI's doctor runs
  with the shell's PATH, not the node's. Showing the node's own PATH, or "found in a folder not on it", needs a field in the kinds
  answer (`AgentKinds`): a schema decision.


## Flaky tests (fix with a proof)

- `crates/agora/src/mcpbridge.rs`'s `the_servers_own_stream_is_carried_or_left_and_the_session_ends_with_a_delete` failed once in a
  whole `cargo test -p agora` on blackview under load (agent-226, 2026-12-11, `0bb4f4369` + t-5890 step 3, which changes no bridge
  code): `read_to_string(dir.join("pid"))` found no file (mcpbridge.rs:1013). The test stops the listener 200 ms after it starts, and
  under load the fake curl had not written its pid by then. It passed 3 of 3 alone. Wait for the pid file before stopping.
- `crates/agora-node/tests/terminal_chat.rs`'s `a_terminal_agents_conversation_streams_from_its_session_file` timed out once in a
  whole `cargo test -p agora-node` on blackview with another cargo run beside it (agent-226, 2026-12-11, `0bb4f4369` + t-5890 step 3,
  which changes no chat code): "the answer never arrived: []" after its 30 s (the test took 51 s against the usual 5). It passed 3 of
  3 alone. A fix reproduces it under load first; the window covers the node's start, the agent's start and the first read of its file.
- `crates/agora-node/tests/usage_files_last.rs`'s `what_an_agent_wrote_just_before_it_exited_is_still_reported` failed once in a whole
  `cargo test -p agora-node` on blackview with two other cargo runs beside it (agent-226, 2026-12-11, `b4dd54823` + t-6004 S4b-2a, which
  changes no usage code): no usage reported in its 20 s (`left: 0`, the test took 42 s against the usual 1). It passed 5 of 5 alone.
  The window covers the node's start, the agent's start and exit, and the last read after it; under load the start alone may take it.
  A fix reproduces it under load first, then waits on the agent's exit and only then gives the last read its own time.
- Under a load average of 15–19 on blackview (the WrongStack app's cargo, a Docker visual and two gates; agent-225, 2026-12-11, t-6088
  A's gate on 1ae81124e, which touches none of them), five tests failed once and passed alone at once: `agora-node`'s
  `github::webhook::tests::webhook_slow_connection_does_not_delay_a_delivery` (webhook.rs:869) and
  `webhook_queues_a_fifth_delivery_when_four_workers_are_busy` (webhook.rs:946), `agora`'s
  `mcpbridge::tests::the_servers_own_stream_is_carried_or_left_and_the_session_ends_with_a_delete` (mcpbridge.rs:1014), and
  `tests/remote_cli.rs` `remote_off_leaves_a_rule_the_person_changed` (430) and
  `the_tailnet_names_reach_the_running_hubs_certificate_and_doctor_sees_them` (749). Each waits on a clock (a worker, a stream, a
  child process). Unproven which waits are too short; a fix needs a run that fails under the same load (8 copies on 2 CPUs) first.
  A sixth, in t-6088 B2's gate (load 5–8, 2026-12-11): `agora-node`'s `tests/lease_renewal.rs`
  `an_agent_taken_up_after_a_node_restart_keeps_its_lease_renewed` (479), 3/3 alone at once (a renewal waited for within the lease's
  TTL).
- `agora-node`'s `control::bound_prompt::terminal_tests` (four of them: `a_direct_key_during_echo_gets_through_and_prevents_the_reviewed_enter`,
  `a_replaced_terminal_releases_the_old_pastes_notice_hold`, `expired_input_releases_a_claimed_job_while_the_writer_is_blocked`,
  `expired_input_releases_the_typing_hold_before_the_line_unblocks`) failed together once in a whole `cargo test -p agora-node --lib` on
  blackview at a load average of about 15, with a second cargo run and the maintainer's own beside it (agent-226, 2026-12-11,
  `1ae81124e` + t-6004 S4b-1, which changes no control code): "no answer in time", "the input line did not claim the job", "typing slot
  did not become free=false". The run took 445 s against the usual 240. Alone they passed 3 of 3 (11/11), and the whole lib passed on
  the next tree. Their waits seem shorter than a starved terminal thread needs; a fix reproduces it under load first (8 copies on 2
  CPUs, as for CI timing failures) and then waits on the state instead of a fixed time.
- `crates/agora/tests/update.rs`'s `update_on_the_hubs_machine_keeps_the_release_for_its_nodes` failed once with ETXTBSY ("Text
  file busy") at `Command::new(&program).output()`, right after `fresh_copy` wrote the program (agent-227, 2026-12-10, blackview with
  a second cargo run beside it, `913faf830` + t-5509 2a/2b, which do not touch the test or `agora update`'s start). It passed 3/3
  alone. Likely the known race: another test thread forks while the copy's write handle is open, so the child holds it. A fix proves
  the race, then copies in a child process or retries the spawn on ETXTBSY for a short time (as the `linux.rs` entry above suggests).
- `agora-hub`'s `checkpoint::tests::under_a_writer_that_never_pauses_the_log_starts_over_and_its_file_stays_bounded` failed once
  under load (agent-226, 2026-12-10, the whole `cargo test -p agora-hub --lib` on blackview beside another gate, `1169f3db8` + t-3558
  S6, which changes no checkpoint code): "the log grew to 135832312 bytes", the never-started-over size. It passed alone 3 of 3 and in
  the next whole run. A starved checkpoint thread seems never to reach its pass in the writer's 8,000 commits; a fix makes the test
  wait for one pass (or count them) instead of hoping one runs.
- `apps/web`'s `src/net/skipApproval.test.ts` "importing the gallery does not make a machine called "demo" capable" timed out at
  vitest's 5 s twice in `npx vitest run src/i18n src/net` (134 files, default workers) on gmktec while a `cargo test -p agora-node`
  ran beside it (agent-42, 2026-12-10, `c28d51a8c` + t-5890 s1, which changes no web code). It passed alone (24/24) and with
  `--maxWorkers=2`. The test's `await import('../screens')` loads the whole gallery; under load that import alone takes the 5 s.
  Unproven as the cause: a fix measures the import under load, then gives the test its own timeout or imports less.
- `scripts/e2e-pane-move-webkit.mjs` step M11 ("the tab docks below the terminal") failed once in agent-224's whole browser run on
  `494eb227b` (blackview, 2026-12-10), then passed 3 of 3 alone: flaky under load. Unproven; a fix needs the run that fails and a wait
  on the dock's own state instead of a time.
- `apps/web`'s `src/themes/sync.test.ts` "reads on sign-in, merges with this browser and writes the union; another device sees the
  same themes and choice" failed once in a whole `npx vitest run` on the Mac (agent-67, 2026-12-09, t-5281's tree, which does not
  touch themes: 4183 passed / 1 failed) with `expected 'user-1' to be 'slate'`, and once in three runs of that file alone. The laptop
  read the phone's choice before it was written: the test waits by `tick()`, not for the phone's write. Unproven. A fix needs a proof
  that holds the phone's write back until the laptop's `refresh()`, then a wait on that write instead of the tick.
- `agora-platform`'s `linux::program_replaced_tests::a_running_copy_is_replaced_once_a_new_file_is_renamed_over_its_path` failed
  once with ETXTBSY ("Text file busy") at the spawn of its copied `/bin/sh` (`linux.rs`, the `.spawn().unwrap()`). It happened in a
  whole `cargo test -p agora-platform` run on blackview (agent-205, 2026-12-09, t-5136's Linux gate on its step 1 tree, where this
  test is the same as on main; 203 passed / 1 failed). The test passed alone 3 times out of 3 and the whole lib passed 3 times out
  of 3 after it. Suspected cause: another test's fork ran
  while `std::fs::copy` still held the copy open for writing, so that test's child kept a write descriptor to it when the copy was
  executed. Unproven. A fix needs a proof that sets up that order, for example a fork held open across the copy. One shape would be
  to retry the spawn on ETXTBSY for a short time.
- **Docker visual's `pack-{export,import,keys}-desktop-{dark,light}` are not byte-stable, but never fail** (blackview, agent-205,
  2026-12-08, t-4543, on 7bf84fc75 with current baselines). In three back-to-back `--update` runs, these six shots differed byte
  for byte between runs, and the other 20 never did. Each pair differed by 3–31 pixels, max channel Δ 1–4, and pixelmatch at the
  harness's 0.1 threshold counted 0 for every pair, so the compare stays green. The earlier 2231 vs 2237 counts were taken against
  stale baselines. The blur is ruled out: with `backdrop-filter: none` the runs still differed (3–6 pixels, Δ 1). The pixels are
  anti-aliased rounded-corner edges while a dialog is open: the top bar's search box and its Ctrl O chip under the overlay, and the
  theme cards' corners and checked box inside the opaque dialog. Watch for two things. An `--update` run rewrites these six PNGs
  even when nothing changed, so commit only the baselines a change really moved. If a compare ever counts pixels here with no change
  behind them, probe one variable at a time (viewport-only capture, an opaque overlay, Chromium raster flags) before any wider
  threshold.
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
  CI runs 48140582386 (463abbdfd) and 48147149952 (5746e90b6), back to back on 2026-12-08, failed here with `code typed: "", submit
  events: 1, POST /api/session sent 0x`: the field was read back empty straight after `page.fill`, so a render took the value and the
  form submitted nothing (the second branch). Not reproduced on blackview (8/8 under WebKit 2388). `startStack` now fills the code
  again until the field holds it 100 ms after a fill (up to 20 fills) and prints `the code field lost the code Nx` when it had to
  (t-4513). Remove this item after CI's WebKit steps pass a few runs; if the refill line shows, find what re-renders the sign-in form.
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

- **Two soft-wrap gaps the repaint keeps** (ADR-0100 Amendment A, accepted there with no fix planned; t-5171 fixed the wraps within
  the screen). A wrap at the kind 4/live boundary: the replay in `crates/agora-node/src/history.rs` ends without it (at 10x5,
  `hard line\r\n0123456789abcdefghijABCDEFGHIJklmnopqrstKLMNOPQRSTend` leaves `0123456789` apart when widened to 20, where the node
  joins it to `abcdefghij`). And xterm.js against Alacritty at scroll margins (margins 1-3 on five rows, `0123456789X` from row 5
  column 1: Alacritty wraps row 5 with no next row, Chromium's xterm marks row 5 a continuation of 4).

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
- **A right click on an agent in the Office** (t-5511, 2026-12-09). The 3D Office's canvas prevents the browser's menu and opens
  none of its own; a picked avatar could open that agent's menu (`useAgentMenu`), as its card does elsewhere.
