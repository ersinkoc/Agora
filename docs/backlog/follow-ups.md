# Follow-ups (from 2026-11-26)

Small leftovers, suspected bugs and flakes that used to be GitHub issues. From 2026-11-26 the repository keeps no open issues or pull
requests: work lands on `main`, and what is left is listed here or in the [roadmap](roadmap.md). An item is removed in the commit that
fixes it; one that needs a decision says **decision**, one that needs another machine says **win** or **mac**.

Sources: #1150 (the low-priority list from the 2026-11-23 reviews onward), #1125 and #895, all closed with a link here.

## Bugs and design gaps

- **The switch "Keep my themes the same on my devices" will also keep frame colours** (t-6652, ADR-0113 amendment of 2026-12-17). Its
  words say "themes", so a person who turns it off may not expect machine and project colours to stop syncing too. The wording stays
  for now; step 4 of t-6652 names colours in the hint under the switch if that is cheap in en and tr (formal Turkish), else this
  item stays. Removed in the commit that does it.
- **A node-launched `claude --resume` continues under a new id, and the node keeps the old one** (doctor audit, 2026-12-17,
  ADR-0118 Amendment D, **Accepted** 2026-12-17, option 1). Seen on gmktec-ubuntu with Claude Code 2.1.348 for agent-42 and agent-32
  ([capture](../reviews/2026-12-17-claude-resume-forks-the-session-id.md)): the next restart resumes the conversation as of the
  previous one. Until it is built, `/resume` to the newest conversation in the agent's terminal fixes one agent. Before building
  option 1, capture `--resume <held> --fork-session --session-id <new>` on a scratch agent (the maintainer's OK covers that one run).
- **Linux root updater: stale progress and interrupted submissions** (t-8317, ADR-0151 Amendment B, 2026-12-16).
  A stopped updater can leave its last phase in the protected status record. Have doctor distinguish an expired applying phase
  from an active one, with a timed fixture on both sides of the systemd timeout. A publisher interrupted before cleanup can leave
  a private temporary directory in the inbox. Prove cleanup on retry with an interrupted fake submission, a valid later submission,
  and a link outside the inbox whose target stays intact.
- **Web bundle: two more cuts, both decided against for now** (t-7222, 2026-12-15, **decision**).
  The first cut (85b22fce6, `apps/web/pruneEncode.ts`) freed 17.8 kB of the embedded dist. Measured on 157c11783, the rest of the 40 kB
  goal needs two changes the maintainer rejected for now: (a) take the Gallery and Catalog pages (`#/gallery`, `#/catalog`;
  `screens.tsx` Gallery, `gallery/CatalogGallery.tsx`) out of release builds, 14.3 kB embedded and window gzip; the Docker visual
  regression builds from them, so a release-only exclusion needs a second build mode in `scripts/screenshots-*`; (b) replace
  `Event.encode` in `net/view.ts` `holdEarly` (the early-held byte bound that mirrors the hub's) with the frame's real length, about 9 kB,
  but it changes that bound. Lazy-loading frees nothing: `check-web-size` counts every file of dist. Also measured and not worth it:
  dropping `create` (287 B), re-encoding `oak.webp` (13 kB, visible grain), unused CSS (about 3 kB), unused locale keys (about
  3.5 kB a language; most keys are built from a prefix). The limit can be raised when a feature needs it.
- **Project specialists in running flows and board handover** (t-7148, ADR-0185, 2026-12-14).
  The owner can assign a specialty to a run and reuse its brief at launch. The wire fields are defined.
  Before advertising `flow.specialists.v1`, connect the owner UI and both writers to the separately signed
  SpecialistFlowEnable, preserve it across restarts and relay, and check pins and live runs before steps,
  checks, claims and queued gives. Pause stale pins.
  Add lossless board handover before permitting joins with definitions. ProjectTeam carries only base roles.
- **Additional conversation sources** (t-7148, ADR-0186, 2026-12-14). Add documented adapter event sources
  and readers with fixtures for ordering, run identity, rotation and redaction. Other terminal agents currently
  show their retained scrollback in Conversation.

- **The Windows terminal-end fix is proven only on Windows 11 24H2+** (t-6965, 2026-12-13, **win**). `5081c7d6a` was run on WHITE
  (Windows 11 build 26300): there `ClosePseudoConsole` returns at once. On Windows 10 and Windows 11 before 24H2 it can wait
  indefinitely when the output is not drained; the waiter thread helps, but a reader stalled on a full queue can still keep the close
  from returning before the 250 ms timer and the cancels. The 250 ms grace is a margin, not a proof (a slow final frame can still be
  cut), and the node's own read of its duplicate (`into_file`) is a fourth reader the change does not cover. Run the platform tests
  and a drain-stall test (a consumer that stops reading while the agent ends) on a Windows 10 / older Windows 11 machine.
- **Returning work reopens its flow-created review card** (t-6675, 2026-12-13, **decision**). The person's Return also returns the
  pending linked review report. Its card becomes Open and unclaimed and keeps the original title and link. Another agent can take
  that stale review card. Decide whether to finish it as Done by the person or archive it, and keep the person's decision in its history.
- **A late flow review report can still require a second decision** (t-6675, 2026-12-13, **decision**). If the person accepts the work
  before the reviewer reports, the review card's later report enters Review as Pending. Decide whether its `task_complete` should
  settle the report using the person's recorded decision on that exact work report. Keep the person's identity on the decision and
  preserve the separate decision for an agent-created review card.

- **A corrupt revocations file blocks endorsing and owner signing** (t-6963, 2026-12-13): since the F2756 fix an unreadable, linked or non-text `device-revocations` file in the node's data folder makes `endorse`, the owner signer and the owner check refuse (and `untrust` too), instead of treating the list as empty and overwriting it. What a person does: the node's log has a line naming the file (`trusted devices: ... not rewritten`); fix or delete the bad line in `device-revocations` (keep the others: they stop an old endorsement coming back) or restore the file from a backup. No window word for it yet; remove this line when one exists.
- **A malformed row in the revocations or owners file is dropped and then written away** (t-6963, 2026-12-13; agent-83's read): `read_revocations`, `parse_owners` and `parse_entries` skip a non-blank row that does not parse (a bad id or timestamp) on purpose, because the same files are read by an older program that skips a line it does not know, and because a read path must not stop the node. The cost: the next rewrite of the file leaves the bad row out, so a hand-edited or damaged row is lost silently. A narrow change (keep non-blank rows that do not parse as they are when the file is rewritten, and say so in the log) touches every writer of the three files and needs its own proof per file; not done. Remove this line when it is.
- **A machine-board card read's history keeps its rows' `text` for a scoped window** (t-6485, 2026-12-12; latent): `scope.rs`
  `confine_answer` clears a `TaskRead` history row's actors but not its `text`. A machine sends only flow-step lines since t-6661, whose
  text (step, why, loop count) names no one; before it sends any other kind, clear the text of a row whose actor the window may not see,
  as the hub's own read does.
- **F2691's Windows variant needs a Windows run** (t-6472, 2026-12-12): std's `Instant` on Windows cannot go back past the machine's
  start, so a resume older than the uptime could not be placed. The fix counts it as now; prove on WHITE that a reboot within the hour
  after resumes keeps the bounds.
- **A confined agent ends at a node's restart or update on Linux and macOS by default** (t-6439 F2662, 2026-12-12). The proof is in
  [the review](../reviews/2026-12-12-evidence-audit-restart-from-window.md), and the window says which agents stop (agent-216).
  - **Linux:** built behind `sandbox.hold = on` ([ADR-0160 Amendment A](../adr/0160-a-confined-agent-starts-without-forking-the-node.md),
    t-6584 steps 1 to 6). The holder runs the node's own confining step, and the next node takes the agent up still confined.
  - **macOS:** built for terminal agents (`StartConfined`, t-9888). A confined adapter on macOS stays the node's own start and ends with
    it. A macOS node does not offer `node.holder.confined.v1` yet (the leader's decision, t-6584 step 8), so the window still says its
    confined agents stop. Before it does: macOS's real-run proof, and either a macOS holder path for adapters or a count that says
    adapters ended (the word is per machine and does not tell the two apart).
  - **Left:** the real-run proofs, then the commit that turns it on by default; Windows (not decided). With `sandbox.hold = on` a
    Linux node offers `node.holder.confined.v1`, and the window's dialogs count its confined agents as kept.
- **Claude Code's archive leaves little room under the 200 MiB download cap** (t-6182, 2026-12-11). The 2.1.332 platform archives are
  174 to 187 MB; a release past the cap would make the reviewed entry fail at download, so the next review checks the size first.
- **The Clipboard tab's Remove takes a shared item off this device's list only** (t-6188 step 4, Q4): the hub keeps it until it
  expires (15 minutes) or the person clears the shared clipboard, because ADR-0164's protocol has no per-item delete. Removing it for
  every device will use the approved per-item command. The device label will come from the sealed preview and survive reload
  (t-6693, 2026-12-13).
- **A shared flow's give carries no step note** (t-6269 S3d-3b, ADR-0169 Amendment A, 2026-12-12). On a machine's own board the node
  puts the give step's `note` (and a check's tail when the edge keeps it) into the agent's prompt; `TaskDispatch` has no field for it,
  so the hub's give of a shared card goes without it. The build uses the approved fields in ADR-0169 Amendment C (t-6624).
- **Claude Code's todo tool is not yet a plan in its Chat view** (t-5520, ADR-0168, 2026-12-11). Its edit hunks are read (from
  `toolUseResult.structuredPatch`), but no session on gmktec uses a todo tool: Claude Code 2.1.345 offers none outside team mode, so
  its keys are unknown and a todo call shows as a plain step. When a Claude Code writes one again, capture one session's keys only (as
  ADR-0150 did), then make it the PLAN row (`plan_steps`) in `claude_code` (`crates/agora-adapters/src/transcript.rs`).
- **win: the other `history_replay` probes still trap WINCH** (agent-108 on WHITE, 2026-12-11). On Windows, Git's sh loses a WINCH
  that comes while it starts `sleep` (about 1 run in 15 there), so `a_clear_the_node_applied_…` moved to polling `stty size`. `probe()`
  and the wrap test in `crates/agora-tui/tests/history_replay.rs` still trap WINCH around `sleep 0.1`; none has failed yet. If one
  flakes, move it to the same poll.
- **win: the node's refusal of a file symlink in a Git folder's logs and refs is untested on Windows** (t-5315/t-4618, 2026-12-09).
  `git::ref_paths::refuse_linked` refuses a symlinked or hard-linked log or ref file, but its symlink tests use
  `agora_platform::symlink`, which is Unix-only, so they never run on Windows; WHITE measured (agent-85) that git there follows a
  symlinked reflog and `packed-refs` with Developer Mode on. Needed: a test with a Windows symlink helper, run with Developer Mode on
  WHITE.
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

- **Packed checkpoint refs are left** (t-5325, agent-224's decision, 2026-12-11): the node removes a checkpoint's loose private refs
  through held folders (once the checkout holds the checkpoint, or after 14 days), but never touches `packed-refs`, so a checkpoint
  ref a `git pack-refs` or gc packed keeps its objects until the person deletes `refs/agora` (`git update-ref -d`, by hand). Hand-
  writing the person's packed refs is the one place a mistake corrupts them; the gain is a few objects.
- **A refused carried give does not reach the owner's window** (t-2128 window step, agent-191, 2026-12-07; needs schema, checked by
  agent-197 on 2026-12-08): a gated machine's `approval.grant_required` stays at the leader, which says in Team chat that the person must
  allow typing on that machine. The hub's `carry_leader_give` (`server/node_calls.rs`) only returns the target's answer as the leader's
  tool result and writes no row, and no event the window gets carries it (`ProjectNotice` is for accepted tasks only). The need: a new
  `Event` arm, e.g. `TeamGiveRefused { project_id, task_id, node_id, agent_id, code }` after `AgentStartRefused` (events.proto field
  65), written by the hub when a carried give's answer is an error and sent only to the project owner's windows, so the window offers
  the typing grant for that machine and agent. Record the approved design and schema in ADR-0155 before the build (t-6705).
- **Measure remaining ACP MCP chains** (ADR-0158 step 2, t-2797). Adapter and ACP agents are
  rooted at their adapter process, so an agent's MCP server must start below it. wrongstack-acp (Linux, macOS: t-5277),
  opencode-acp (macOS), and antigravity-acp on Linux (2026-12-16, signed-in `agy 1.5.24`: `agy acp` spawns `mcpServers` as direct
  children at `session/new`, depth 2 under `agora acp-bridge`, and exits them cleanly on terminate) were measured. Left:
  antigravity-acp on macOS and Windows, any ACP kind on Windows (none measured there), and opencode-acp on Linux.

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
- **macOS 27 with Tailscale running:** `a_limited_broadcast_reaches_the_vote_port_of_this_machine` fails (`send to 255.255.255.255:7446: No route to host`, OS error 65, 3/3 retries). The route lookup picks en0 (Wi-Fi), with 18 interfaces up, including 7 `utun`. Unicast and IPv6 group join pass. The cause is unconfirmed. Verify whether the vote sender also needs an explicit macOS interface bind. It already sends limited and, when available, directed broadcast per local IPv4 address using an address-bound socket ([targets](../../crates/agora/src/joincmd.rs#L107-L124), [sockets](../../crates/agora-hub/src/vote_ask.rs#L148-L158)). It ignores individual send errors and continues receiving votes ([round sends](../../crates/agora-hub/src/vote_ask.rs#L184-L205)).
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
  profile (replace the program, start a confined agent), to show the start fails and says so; never on a machine's live install. A
  drill without sudo is ready for gmktec's next signed root update (`docs/reviews/2026-12-17-t6716-root-step-runs.md`).
- **The macOS session walk can still signal a reused pid, in microseconds** (t-6236 answered by d484284b3, t-6715, 2026-12-15). `macos::kill_session_members`
  reads a process's start time before and after `getsid` and signals only when both match, but macOS has no pidfd: a pid that ends and is reused between
  the second read and `kill()` would be signalled. A job that calls `setsid` leaves the session on either system and would need separate containment.
- **A process a node killed mid-start may outlive it unrecorded, in one instant** (t-6088, narrowed by t-6465, 2026-12-12). Every
  terminal spawn is now written down before it returns (`spawn_record`), and the next start adopts or ends what it names. Only a kill
  between `SpawnPlan::spawn` getting the process back and that write (the pid is not known before the spawn) leaves one unrecorded.
- **The spawn record's hook writes its file under the supervisor's lock on two paths** (t-6472, 2026-12-12). A terminal agent started
  in a folder (`first_launch`) and a sign-in's terminal (`control/sign_in.rs`) spawn with the supervisor locked, so `SpawnRecord::note`
  syncs a file while it is held, against `ProcessHook`'s "called without the supervisor's lock" (the folder case is the item below).
  Measured (t-6714, 2026-12-13, `measure_a_note_in_a_file_backed_record`, debug build, NVMe): one `note` is a durable write of 12.6 ms
  median (p90 12.8, max 35). Kept: it is once per person-driven first launch in a folder or sign-in terminal, and moving it after the
  lock would weaken "recorded before the spawn returns" (agent-224's pick). Re-measure if either path becomes frequent.
  A sign-in's terminal is also recorded under the waiting agent's id, so after a crash it is ended as "the ledger holds no such agent".
- **A terminal agent started in a folder still spawns under the node's supervisor lock** (t-5903, t-6088, 2026-12-11). Every
  adapter agent's start, resume, restart and stop, and a terminal agent's AgentStart, resume and restart, run their process's start
  or end without the lock since t-6088 (A, B1–B3b, B1b, B1c). A terminal agent's AgentLaunch and a terminal helper an agent starts
  still spawn under it (about 3 ms); moving them would carry the start's picked conversation (`next_session`, `refuse_held`) to the
  put-back, which the numbers do not call for now ([numbers](../design/performance.md#terminal-fanout-and-the-nodes-terminal-pipeline-many-panes-and-slow-windows-t-5867-2026-12-10)).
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
    minutes when it is only a little slower. The proposal with numbers is written
    ([a smaller send buffer for windows, or an age rule](../design/performance.md#bounding-a-slow-windows-staleness-the-proposal-t-6736-2026-12-13)):
    it recommends a 1 MiB send buffer after one owed measurement (phones and full-speed windows), and says nothing is built until
    agent-224 decides.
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
- **A removed card's done children keep a parent id that no longer resolves** (t-6162, t-6718). Retention removes a done card whose
  done children stay; both are done, so nothing waits on it, and no reader fails on the dangling id. Clear it only if a reader needs it.
- **Co-owners and the hub record** (ADR-0086 step 3; kept as it is by K21, 2026-12-03). Only the hub owner's own devices (the person `owner`) sign a hub
  record, for a publish or a takeover: machines mark only those as the owner's (`agora node trust --from-hub`), and a hub must not
  accept a record no machine would follow. Letting a co-owner (a person with the owner role) take over is a change to the machines'
  owner mark and needs an ADR. The same mark gates the default login (ADR-0149, t-832 F1): the node refuses a co-owner's devices there too, though the
  hub forwards an unscoped owner's request; a decision here covers both.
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
- **Claude Code conversation switches on Windows** (t-7283, ADR-0118 Amendment B). On WHITE with Windows 11
  and Claude Code 2.1.347, the `SessionStart` reporter ran three process levels below Claude in Git Bash and two
  in PowerShell, for `startup`, `clear`, and `resume`. The current direct-parent check refuses the switch and
  keeps the held session ID. Review the Windows ancestry proposal before implementation.
- **Agent names beyond the person's windows** (kept per person by K21, 2026-12-03). ADR-0140 keeps a name given from the agent list the same on the person's
  devices (the `agent_names` settings value, opaque to the hub). Showing it in the terminal client and to other agents would need the
  hub to keep names as data it reads, which ADR-0140 left out.
- **ADR-0130 channel notices, the rest**: a channel offered from older Team chat than the window's last 50 messages is
  pending. (Agents read their project's notices with `project_notices` since 760118c38, ADR-0130 Amendment C; the recipient for
  an accepted leader-assigned task was decided, 13 (a), and built in t-6239.)
- **Hub CA for browsers, if ever** (narrowed after the guides steer people away from trusting the CA, T85): name constraints on the
  hub's CA itself would cut machines off when the leaf's names move, so it stays unconstrained. A second, browser-only CA constrained
  to the names of the moment (re-made when they change) is the shape that would fit; build it only if people keep asking to drop the
  warning without Tailscale.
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
- **A plugin's status segment shows only its marker** (t-2322 run, 2026-12-11). With three segments of plugins loaded
  from a file, the segments' room after the window's own items holds only each **Plugin · development** marker. The icon and text are
  cut to nothing at 1710 pt in the macOS desktop app and at 1000 px in Chromium and WebKit, so the person cannot read any segment.
  This follows ADR-0114 C3 (segments are cut first, the marker always shows). If the change is cheap, use a shorter marker with its
  full label in the tooltip and accessible name (t-6728, 2026-12-13).

- Holder link v1/v2 on Unix (ADR-0137 decision 3): a v3 node still takes an older holder. Drop the fallback in the next minor release (t-6783, 2026-12-13).
  Holders can live for a long time: mac's holder from the 0.3.40 era is still running (agora-ac, 2026-11-28). After the drop, the node
  refuses such a holder, and its agents are lost. No path moves running agents from an old holder to a new one. `agora doctor` now
  gives the running holder's process ID and link version for v1/v2 (t-4583). The release that drops them still needs a release note
  that says the agents end. At a quiet moment before updating, `agora down --agents` stops them and the old holder. After `agora`
  starts the node again, agents can resume from their sessions where the kind supports it.

- **The node's git in agent folders, what G019 left** (review of G019, 2026-12-02):
  - Since F2410 (cd934136b, 2026-12-04) the node's work-tree reads (`status`, `diff`, the changed-file list, the removal checks, the
    ignored-file list) refuse a checked-out submodule whose Git data is not where git puts it (`submodules_contained`, before and after
    each read; the submodule list is cached by a hash of the index and listed from a private copy of the hashed bytes). Left:
    - a submodule `.git` or the index swapped and put back between the two checks (the residual risk threat-model T8b records);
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
- **Open question: can a Codex dialog appear after the empty composer, while the node types?** ([the framed composer audit](../reviews/2026-12-04-codex-framed-composer-audit.md),
  O3, 2026-12-04). ADR-0057 gates the Enter after typing (`[[typed]]` and `input_box`). The typing itself is gated by `[[ready]]` only
  when it starts. A Codex dialog that appeared between that check and the typing would take the typed letters as its keys. The worst case
  seen is the hook review's detail screen (`hook_review_detail`), where `t` trusts a hook, which can then run outside the sandbox, and
  any prompt holds a `t`. Whether any dialog can appear after the empty composer at Codex's start needs a real Codex startup (the
  maintainer can run one; tests stay synthetic). If one can, one remedy is for the node to check the screen again while it types.
- **A machine whose update was refused as divergent has no way out** (agent-224's review of t-6238 step B, 2026-12-11). Since t-6238 the hub tells such a machine which update it refused (`EventRefused`, `hub.event_divergent`). The machine
  says so in `agora status` and `agora doctor` (`hub-event-refused`) and holds off, waiting 10 minutes and doubling up to an hour. But
  nothing resolves the divergence: every try is refused again, and the machine stays disconnected until someone repairs the hub's log or
  the machine's buffer by hand. Its agents keep running meanwhile. The build is an owner-initiated reset that sets the buffer aside
  before starting over, as after `SnapshotRequired` (ADR-0054, t-6727, accepted 2026-12-13). No path on `main` reaches a divergence today
  ([the event resend audit](../reviews/2026-12-04-event-resend-audit.md)'s R0).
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
- **WebKit's first frame is black for under 100 ms** (UI round 9, "not counted", 2026-12-09). In both themes, headless WebKit paints its
  first load frame black before the theme's surface; Chromium paints the surface at once. Likely a headless artefact. Look once in the
  desktop app (WKWebView, WebKitGTK); if it is real, give `apps/web/index.html` a `color-scheme` meta and an inline background per
  scheme, so the page has its colour before the CSS loads.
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
- **The window learns of a root step only at the services' next start** (t-6046, ADR-0151 Amendment A, 2026-12-11). The node reads
  `agora update`'s note when it says `NodeOnline` (its start and a resync), so between an update run in a terminal and the next restart
  of the services the machine's card says nothing; a restart before the install shows the step, one after it shows none. Saying it
  sooner needs a message a running node can send (NodeOnline resets the hub's view of the node): its own amendment.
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
- **Claude Code's OAuth token still reaches it in its environment** (t-5251, ADR-0162 (b), 2026-12-09). Its API key goes on a pipe
  (`credential_fd_env`), but a manifest holds one descriptor login per kind, and Claude Code also reads
  `CLAUDE_CODE_OAUTH_TOKEN_FILE_DESCRIPTOR` (seen in 2.1.337, not yet run). Passing both needs more than one descriptor per start
  (`MAX_CREDENTIAL_FD_ENV`, `PtyConfig.pass`) and a real check of the OAuth variable. (Adapter kinds keep the environment: t-5253.)
- **Codex's added context reached the rollout, but the reply didn't use it** (t-6330, ADR-0175 decision 1, 2026-12-12). On codex-cli
  0.175.0 the `PostToolUse` `additionalContext` became a `developer` message, but the model didn't name it in its reply. A blocked stop
  did keep the turn going ([the note](../reviews/2026-12-12-hook-mail-real-runs.md)). Re-check on the next Codex release. The real runs
  on Windows and macOS (Claude Code and Codex) are still owed (**win**, **mac**).
- **A phone's frame time in the 3D Office** (t-6313, 2026-12-12; **mac**). The review's "Pending numbers" still asks for a real
  phone's frame time at 5 and 12 machines (the mac GPU numbers are in). `scripts/perf-office-matrix.mjs` with `AGORA_PERF_PHONE=1`
  only emulates a phone's size on the desktop's GPU; a real device needs Safari's Web Inspector or Chrome's remote debugging.
- **A node attests a pinned specialist revision once instruction delivery exists** (t-7148 step 09a, 2026-12-16; a decision for the maintainer). The node checks a pinned give's agent identity and run id; the revision is the hub's check (`check_pins`), because the node keeps no specialist table and nothing delivers specialist text to an agent yet. Option A: the owner-signed team statement carries each member's assigned revision (a team statement field, so schema) and the node compares it with the pin.

## Windows (**win**)

- **`scripts/e2e-hub-restart.mjs` is close to its 3 s limit on WHITE (t-3387, t-4638, t-4652).** On an idle WHITE (release build,
  2026-12-09) its rounds take 1.3-2.9 s. An agent start takes 0.3 s alone (median of 20, worst 0.5 s) and 0.7 s when both
  machines start one at once (median of 40, worst 1.2 s); the 2-5 s starts seen on 2026-12-08 were the machine's load at the time,
  and did not come back idle. The node's own reconnect after a hub restart (t-4638: this machine's URLs dialled together,
  `TOGETHER_AT_MOST` 16) is back in a median of 1.4 s, worst 1.9-2.1 s over 37 reconnects, against a median of 1.6 s and worst
  2.9 s before. A round over 3 s on WHITE now means a loaded machine; look at what else ran before changing the redial waits.
  The desktop tunnel's own copy of the dial (`crates/agora-desktop-tunnel/src/lib.rs` `dial`, kept so the desktop shell does not
  link `agora-protocol`) is unchanged: a loopback name one address after the other, IPv4 first, with no bound and no race.

- **Per-agent namespaces for confined agents, what is left** (ADR-0151, built 2026-12-04/05 by gmktec/agent-2: 487e1e776, 99232c354,
  da23c54b1, 6e9da580b): on a system that refuses unprivileged user namespaces (stock Ubuntu 24.04 and later without
  `sudo agora confinement enable-namespaces`, a kernel switch, a zero limit) confined agents still share `/dev/shm`, and
  `sandbox.write = /dev/pts` still opens every terminal of the user (`agora doctor` says which applies). Where namespaces apply, a program
  that opens a new pty's slave by its name is refused (F2423's residual). The machine's card does not show it (a schema field; a
  decision line). Measured on stock Ubuntu after the root step (t-2100, gmktec, 2026-12-07; ADR-0151's build notes): every check of
  `scripts/e2e-confined-namespaces.sh` passed but a new terminal (fixed by t-4050). t-4050's own red/green ran its test binaries under
  the installed step (kernel 7.0); `scripts/e2e-confined-namespaces.sh` (13/13) and `crates/agora/tests/node_start_step.rs` (10/10) passed
  under the root-installed 0.3.82 on gmktec (2026-12-17, `docs/reviews/2026-12-17-t6716-root-step-runs.md`).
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

## Flaky tests (fix with a proof)

- Seven tests failed once each in agent-42's first workspace-test pass on gmktec (`e4ce46439`, load 47 to 72 from runaway `ssh-add`) and
  passed alone. Checked on WHITE (agent-134, 2026-12-16), tests only, the test and busy threads pinned to one of 32 cores, 5 runs each:
  - `agora-adapters` `host::tests::a_flood_past_the_start_cap_fails_the_start` (`host.rs:2852`, `took 11 s` against 10 s): reproduced (48
    busy threads: 0 of 5, took 20 to 25 s; alone 5 of 5) and fixed: the start's time limit is 300 s and the bound 200 s, since a start ended
    by the limit is not `StartTooLarge` anyway (after: 5 of 5 under the same load);
  - `agora` `tests/restore_drill.rs:299` (`the restored hub's present took 6478 ms, over the 5 s recovery target`): that 5 s is the
    approved recovery target of `docs/design/backup-restore.md`, measured in the test, so slower than 5 s under load is a finding, not a slip. Measured (agent-249, 2026-12-16): unloaded 0.5 s, with 8 busy processes
    2.4 to 2.8 s, and a starved core goes over the 5 s target. That is a real performance bound, not a test slip, and the target is not
    loosened (the maintainer, 2026-12-16: leave it as it is);
  - `agora` `tests/acp.rs:958` and `tests/hub_dial.rs:346`: not reproduced, no fix from reading.
- Three `agora-node` tests failed in one parallel run of the whole lib on WHITE (agent-134, 2026-12-15, tip `8196baa21`: 1808 passed,
  4 failed, the fourth being the checkpoint-fetch test fixed with it), then passed alone (5 of 5 each), under every CPU-only
  load tried (one core, up to 64 busy threads, 5 of 5 each) and in the same lib with `--test-threads=1` (1812 of 1812). Not reproduced under
  CPU load on WHITE; needs I/O, socket or process-start pressure, so no fix from reading the code:
  - `flow_checks::tests::a_check_past_its_limit_is_ended_with_what_it_started` at `flow_checks.rs:997` (`started.elapsed() < 3 s`: the
    check's program runs 3 s and the bound is 3 s, so a slow start or kill fails it);
  - `github::webhook::tests::webhook_queues_a_fifth_delivery_when_four_workers_are_busy` at `webhook.rs:955` (`read_to_string(..)
    .unwrap()` got `ConnectionReset`; unproven: the receiver's 750 ms `HEADER_WINDOW` ran out while the test wrote its five headers);
  - `uplink_client::tests::a_hub_that_goes_silent_is_dropped_after_the_deadline_so_the_node_dials_again` at `uplink_client.rs:5715`
    (`Err(Suspended)`, not `Silent`; unproven: `FAST`'s 250 ms `suspended_after` was reached by a paused thread, as
    `an_idle_hub_that_answers_pings_is_never_dropped` found before and fixed there with its own `Liveness`).
- `agora-node`'s `git::checkpoint_fetch::tests::a_checkpoint_without_a_branch_fetches_its_commits` (`checkpoint_fetch.rs`, `left Missing(tip)`,
  `right Reachable`) failed in the same parallel run on WHITE: the node's 3 s fetch `DEADLINE` ran out. The
  test now asks the look again, for up to 150 s, until the commits are there (WHITE, two cores and the parallel lib: 3 of 5 passed before,
  5 of 5 after). Still red when one git fetch needs more than 3 s: with the test and 16 busy threads on one core, 0 of 5 before and after
  (about 35 attempts in 150 s, each over the deadline). No test-only seam in the node's deadline (decided with agent-224).
- `agora`'s `hub_dial` test `a_task_handed_to_an_ended_agent_on_another_node_resumes_it` ("still its own": the task's owner was empty at
  `hub_dial.rs:3389`) failed once in agent-248's full `cargo test -p agora` on blackview (2026-12-15, load 20 to 22), then passed 3 of 3
  alone and the whole `hub_dial` binary 56 of 56; it also failed once in the 0.3.75 CI on macOS (agent-224). Unproven cause: the test
  checks the owner right after the resume line appears, before the hub folded the handoff's owner event. A fix waits on the view's owner
  with a deadline instead of reading it once.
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
  unknown; rerun it under load (many threads, a concurrent browser) to find the race before changing it. Tried on gmktec (agent-42,
  2026-12-15, t-7286, main of that day): 150 of 150 runs passed, six at a time beside 12 CPU-bound processes (load 12 to 18 on
  12 cores), 3.5 s alone. Not reproduced, so no fix; the memory-starved case (about 1 GB free) was not tried.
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
- `key→echo` p95 is still ~70 ms under 16 flooding panes, far over budget (`t-5963`, 2026-12-11, `a116b7de3`: `perf-panes.mjs 16` 3-run
  medians `key->echo` p50 30.1 / p95 71.0 ms); next suspect: client-side xterm write/DOM draw under flood (`back->drawn` p50 19.1 /
  p95 53.9 ms) and hub/relay-to-window frame queuing (`out->back` p50 1.9 / p95 31.9 ms). `t-6285` (2026-12-11) tested `WebglAddon`
  on Mac Apple M4 (`key->echo` `29.2/39.3 -> 29.0/39.5 ms`), `batch-raf` (`27.7/66.2 -> 34.5/79.1 ms`), and checked inactive tabs
  (`Workspace.tsx` already unmounts `!visible` tabs); DOM default kept, leaving xterm.js synchronous parse/layout or `out->back`
  queuing as the remaining bottlenecks.
- Phone touch targets under 44 px, found by the visual pass's audit (t-6672, 2026-12-13, demo data): the Terminal / Conversation switch on an agent's
  screen is 38 px high, the four frame-colour dots on a Machines card are 16 × 16, "Leave safe mode" is 16 px high and a Settings "Off" button is
  39 px wide. Each is a layout decision for its screen; remove the line when the last is fixed. Re-run `scripts/screenshots-visual-pass.mjs --audit`.
- The visual-pass script (`scripts/screenshots-visual-pass.mjs`) cannot yet take the Theme editor and import or the plugin panel on a desktop: their entries
  open the old layout's panes, and the shell reaches Theme and plugins another way (t-6672, 2026-12-13). Find that way, update the three entries
  (`theme-editor`, `theme-import`, `plugin-panel`), and remove this line; the phone's Theme shots already work.
- The terminal client's layouts have not been read against the UI vocabulary or in Turkish (t-6672; its text has): run
  `cargo run -p agora-tui --example app_demo` on mac or WHITE, in English and with `AGORA_LANG=tr`, read every screen, remove this line.
- **Hub fencing group (F2779, F2799, F2800), prepared, not pushed.** Proofs are graded in [the plan](../reviews/2026-12-13-fencing-takeover-drill-plan.md): 14a (a record's sole CA block, the superseded cache) is red/green proven; 14b (a fenced hub refuses enrollment, pairing, node queries; previous-CA expiry on an open connection) has one red-proven part and five parts that need red tests first. It waits for the takeover drill (t-6638) and goes in the next release with it; the diffs are in the pile hand-over.
- **`credentials` tests failed once in a Codex agent's full-workspace run on gmktec** (2026-12-13; agora-node `a_grant_that_reaches_the_secrets_folder_refuses_the_start` and `..._adapter_start_and_resume`, c6a147357). Not reproducible from a normal shell, through cargo, under load or with the workspace's unified features; a grant spelled through a link is refused (9c336fdca); CI's Ubuntu is green. Suspect: the agent's own sandbox around the test process. If it shows again, run the test from a shell that is not an agent, or under `strace -f -e trace=landlock_create_ruleset,landlock_restrict_self`; remove this line then (details: `docs/reviews/2026-12-13-review-card-evidence.md`).
- **A repository literally named `repo.git` folds into `repo`** (ADR-0115, 2026-12-15; suspected, no reported case). `fold_project_id` strips a lowercase `.git` as the transport suffix, so `owner/repo.git.git` and `owner/repo` become one project id. A fix that kept the literal name was pushed (366764f5c) and taken back: the web's fold, the TUI's board test and ADR-0115 all say a `.git` spelling names the same project, so the fix has to change the Rust and TypeScript folds and their tests together, with the ADR's wording.
- **A paused or wedged hub is never taken over automatically** (t-6793 A5, 2026-12-14; proven, a decision for the maintainer). The standbys' probe of the old hub's addresses (`takeovercmd::probe`) is a TCP connect, which a SIGSTOPped (or deadlocked) process's kernel still completes, so both standbys log `old_hub_answers`, never ask for a vote, and no one takes over; the woken hub stays the hub (one hub, no split brain). The plan's A5 expected a takeover while it is paused. `a5_a_paused_hub_is_not_taken_over_because_its_kernel_still_answers` in `takeover_auto_drill.rs` pins what happens (A1, a killed hub, is the control: laptop takes over in 11.6 s). Decide: keep (the probe stays a connection; a wedged hub is the person's to restart), or make the probe need an answer (a TLS handshake that completes within a second) so a wedged hub counts as lost. Either way, change the test and the plan's A5 line in the same commit, and remove this line. A2 (a hub cut from its standbys) is still unbuilt: it needs a seam for the hub's lease clock and a root-free way to cut one process from the others.
- **`Hub::step_down` checks the epoch outside the lock it then writes under** (t-6961 14b, 2026-12-14; suspected, no deterministic proof). `step_down` reads `superseded()` for "already down for this epoch or a higher one", then verifies the record and writes `SUPERSEDED_KEY` and the cache as separate steps, so two step-downs for different epochs running together could leave the lower epoch stored last. Sequential calls are guarded (`a_hub_steps_down_only_on_the_owners_record_of_a_higher_epoch`); a concurrent one needs a hook between the check and the write to show, which the code has not got. If it ever shows (a hub that stepped down for epoch 2 after epoch 3), take the cache lock across the check and both writes and add a test with that hook; remove this line then.
