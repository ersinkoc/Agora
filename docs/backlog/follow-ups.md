# Follow-ups (from 2026-11-26)

Small leftovers, suspected bugs and flakes that used to be GitHub issues. From 2026-11-26 the repository keeps no open issues or pull
requests: work lands on `main`, and what is left is listed here or in the [roadmap](roadmap.md). An item is removed in the commit that
fixes it; one that needs a decision says **decision**, one that needs another machine says **win** or **mac**.

Sources: #1150 (the low-priority list from the 2026-11-23 reviews onward), #1125 and #895, all closed with a link here.

## Bugs and design gaps

- **Commands sent to another machine still say `agora node`** (0.3.99). The browser and hub CLI may address an older machine that does not know `agora wing`. Keep those copyable commands and the mixed local/remote takeover instruction on the old spelling until the oldest supported machine version understands `wing`; then switch the output, tests and guides together.

- **Three phone targets have less than 24 px of hit height** (t-14677, Turkish, Chromium, 390 × 844, 2026-12-24).
  The one-line task title in `BoardView` (246 × 20) and repository link in `ProjectGitHub` (334 × 20) each accept 20 CSS px.
  The 60-agent disclosure in `NetworkView` (324 × 16) accepted 17 integer sample points at a fractional top edge.
  Across their widths, `elementFromPoint` found no extension to 24 px. Two pixels above and below each centre line's
  ends hit surrounding non-button content. Check extra padding and neighbouring targets in both themes before resizing.

- **Two tests wait too short for a loaded machine** (WHITE, 2026-12-24). In a whole run on Windows both were red once, and green three
  times out of three alone; a whole run on another Windows machine was green. `agora-node/tests/skip_approval.rs`
  (`an_agent_that_does_not_report_delays_no_other_agent_and_not_the_tick`) gives the slow agent 10 s to start; the whole test takes 7 to 8 s there
  even alone. `agora-hub/src/server/replica/tests.rs` (`a_flush_is_held_only_once_its_whole_round_is_acknowledged`) waits 5 s for a flush whose
  acknowledgements are sent for 1.5 s, and got `TimedOut`. Find what each waits for before making a wait longer.
  The two port tests in `agora/tests/front_door.rs` (`two_first_starts_at_once_get_a_port_each`,
  `a_saved_port_that_another_home_takes_meanwhile_is_named_and_kept`) can be red on a busy disk too: a hub that needs more than the 20 s
  `agora` gives it was seen on blackview while another build ran.
- **Check the Settings keyboard filter on a real iPhone in landscape** (t-14532). Open Settings, Keyboard,
  focus Find a command or a key, type, then dismiss the keyboard. In a WebKit component test with a simulated
  visual viewport, the field was below the visible area at 844 × 390 and 667 × 375. The test did not simulate
  Safari panning to the field. Check visibility and scroll position on a device before changing the layout.

- **An agent session's Git process can leave an empty index lock (win, t-14204).** On WHITE on 2026-12-24 at 06:23:15,
  Windows Restart Manager identified the checkout's `.git/index.lock` owner as Git (69712), started by Git (19536),
  under Claude Code (29448) and the terminal keeper (19584). Both Git processes had ended by 06:25 and the file
  still blocked writes. The session reported no manual Git command then. No arguments or file contents were collected.
  Check whether the session's own Git reads can avoid optional writes. The node's private index cannot change those
  separate processes. Never discard a lock on age alone.

- **Defer early module hints for a returning phone** (2026-12-24). On a signed-in 390 × 844 phone in Chromium at 4× CPU
  slowdown, 300 ms latency and 1.6 Mbit/s, the first agent row accepted a tap at a median 7,316 ms cold and 911 ms warm
  (seven runs, embedded build). Hinting 30 modules after the theme script in the test browser brought cold starts to 6,866 ms
  (five runs), but the entry itself finished at 4,407 ms instead of 2,063 ms. Revisit if cold starts are frequent. Keep the
  sign-in screen fast, including in safe mode and when storage is unavailable.

- **Preview review loses typed instructions on Escape** (`PreviewPane.cancelReview`, `PreviewReview`). Consider
  offering the text to copy in the same preview session only. Never restore the selected element or send against
  a different page.
- **Everyone loses an unsent message when leaving the room** (`EveryoneRoom`). Consider keeping only the text
  before the first send. Ask for the audience, wake choice and deadline again. Never replay a broadcast or separate
  a retry from its original deadline and request key.

- **Team chat can lose the words of a post if the page reloads before the answer.** A hard reload skips a busy post
  (`TeamChatComposer.tsx`, `net/reloadDrafts.ts`). It may have arrived. If recovery changes, mark delivery as uncertain,
  check history first and never restore it as ordinary unsent text or send it automatically. The hub keeps the retry key
  for 24 hours (`crates/agora-hub/src/hub/team_chat.rs`).

- **An offline chat draft was empty once after a language change and reload** (t-13925, macOS, 0.3.97).
  In the [two-machine check](../reviews/2026-12-23-offline-machine.md), later drafts survived the same steps.
  On 246c45656 all 20 Chrome trials kept the text with the same agent offline, switching between English and Turkish.
  The last key preceded reload by 4.6–9.2 ms in ten trials and 2006–2011.1 ms in ten. If it recurs, check the agent
  and the draft handling changes by agent-169 and agent-313 before attributing the loss to reload.
- **The workspace status poll starts Git twice even when nothing changed** (read 2026-12-24 on e75ba1941, not built). Every 5 s
  (`GIT_POLL`, `crates/agora-node/src/daemon/mod.rs`) the node asks each running agent's folder for its status, idle or not: one
  `git config` for the repository's filters and one `git status`, a third (`git diff --shortstat`) when tracked files changed. With
  10 agents in 3 projects at rest that is about 72 starts a minute in shared folders, 240 with a worktree per agent. A cache of the
  filter answer across rounds was turned down: keyed on a config file's size and time, an agent could write a config of the same
  size, set the old time back and run its own filter at leisure, where today it must hit the moment between the question and the
  command; includes add to it. Polling quiet folders less often (t-14105, waits for the maintainer) gives most of the gain without
  that question: own worktrees at rest 240 → 80 a minute.
- **A full inbox has no words of its own** (t-14036, **decision**: a new error code). A post refused because the receiver's inbox has no
  room says `mesh.rate_limited` ("too many messages"), so the sender waits a minute for something that a minute does not change.
- **A kept chat agent's queued prompts end with the node that held them** (F519067, run in `hold_node_pipes.rs`
  `a_prompt_queued_behind_a_kept_agents_turn_over_its_nodes_restart`). Over a plain update the holder keeps the agent alive, but the
  next node does not hold the earlier node's queue: a prompt waiting behind the turn is dropped with its words and "Send again", never
  sent by itself. Keeping the queue over a node's restart (seconds, the agent alive) needs its order and "never sent twice" designed
  first; until then the person decides with "Send again" (agent-305, 2026-12-23).
- **A queued task prompt over a node's restart on a hub's shared board: not run** (F519067). On a board the node keeps
  (`board.local_review`) the task is open again and its prompt is never sent (`hold_node_pipes.rs`
  `a_dispatched_task_queued_behind_a_kept_agents_turn_over_its_nodes_restart`); whether a shared board's claim stays with the kept agent
  that never saw the prompt was not run (that rig has no hub).
- **A helper's account is not in the session ledger until the first supervision pass** (t-13860, read in the code, 2026-12-24). A person's start
  writes it with the start; a start by an agent (`spawn.rs`) and a resume leave it to the pass (`record_running`). A node that ends in between
  leaves a new helper's account not known: `agora node account remove` then treats it as possibly any account (the safe side), and a later
  resume chooses by the kind, not by the account it ran with. A field in `HeldTerminalStart` beside the grant's project would close it.
- **One plan account on two machines splits into two Usage cards at each reset** (t-13705, run in `usageKnownDay.test.ts`, not
  built). A fold by readings (ADR-0156 Amendment A) lasts only while both machines hold a fresh reading of a shared window, so right
  after the window resets the card separates until both report again. Read in t-13705's follow-up (agent-169, not built): the window keeps
  one reading per machine, tool and window, the latest (`view.ts` quota table, and the hub's snapshot likewise). While neither machine
  has reported since the reset, both old readings are still there and show purely that the pair agreed. But once one reports first, its
  old reading is gone, and nothing in the data tells one account from two that reset at the same instant. So keeping the fold through
  that needs memory (lost on a reload), and keeping it only in the first case would show one card, then two, then one again. The clean
  way is a mark of the account from the machine (an opaque per-account value next to the reading): schema, for the maintainer.
- **A spawn-record row whose process cannot be read stays over many starts** (t-14062). A row whose number now belongs to a process the
  node may not read (seen as possible on Windows: a process of another user) is kept for the next start, and again there. A row written
  in another boot is surely gone, but nothing tells the node the present boot cheaply on Windows and macOS (`ProcessIdentity.boot` is
  empty there). It costs one refused look at each start; nothing is ended by mistake.
- **Shared items and jobs still compare a process's name** (t-14062). `shared_items.rs` takes a kept server whose program changed its
  name in place for ended (`process_still_running`), so a second instance may start beside it; `jobs/left.rs` and `jobs/run.rs` read the
  name moments before they compare it, a narrow race. Waits for [ADR-0060 Amendment E](../adr/0060-agent-session-ledger-and-resume.md).
- **A synced list written whole by a window shows another window's change only after the next sync** (F519015's shape, read on
  663a6c014). `net/agentNames.ts`, `net/accountWords.ts`, `net/projectList.ts` and `net/frameColourAt.ts` keep the copy a window loaded
  and write it whole: a name, account word, project or frame colour changed in another window of the same browser leaves this browser's
  storage until the hub sync merges it back by its time. Nothing is lost, it is late, and the other window shows it only then. Reading
  what is stored before writing, as `net/dismissed.ts` does now, would make it at once.
- **A future cold hub replay may outgrow startup waits** (t-13904). The [synthetic year review](../reviews/2026-12-23-a-year-of-data.md#the-first-restart-after-an-update) measured 8,000,012 events in a release build: 5.59–5.65 s with cached pages and 6.764 s after verified cache eviction, below the 20 s front-door and 60 s supervisor waits. Again on 2026-12-23 with the published 0.3.98 on blackview (t-14062, 8,000,000 events, 759 MB): 5.2–5.4 s, of which 4.9 s are one thread's user time; dropping the file from the cache added 0.2 s, builds at nice 19 next to nothing. It is slow when no processor is free: 17.1 s sharing one core with two busy programs of normal priority, and 16.8 s in one [update rehearsal](../fordevs/update-rehearsal.md) whose hub ran at nice 10. Look again when a release cold start exceeds 15 s. A local progress marker cannot prove that a standby will not take over.
  - Profiled on 2026-12-24 (t-14091, [figures](../design/performance.md#where-a-whole-replay-spends-its-time-t-14091-2026-12-24)): the
    copies the read made are gone, 19% less processor time. Tried or read and left out, so not again without something new: read,
    decode and fold on three threads (25–40% slower, 2026-12-15); moving a message into its ring instead of copying it (no gain);
    skipping kinds before the decode (nearly every common kind changes the view, and each event counts for the forged check and its
    machine's last-event time). The fold is the largest part and is spread over all kinds.
  - **Question for the maintainer: may a replay checkpoint outlive an update?** Only the first start after an update replays the whole
    log. From a checkpoint a start took 55–64 ms where the whole log of 1,100,000 events took 0.95–0.98 s (t-13514), and it stays near
    that however long the log is. Today a checkpoint is read only by the version that wrote it. Two things in it depend on the build.
    Its layout is already guarded: `FORMAT` has to be raised when a view struct changes, and a test fails until it is. Its content is
    not: it is what this build's `View::apply_at` and task history made of the events, so a release that reads an event differently (a
    new field filled from old events, a corrected rule) would go on with the older reading, silently, until the log is replayed whole.
    A version number of its own would therefore promise "the same events give the same view", and that promise is broken by an edit no
    test sees today. A way: a fixed made-up log with every kind in the tests, whose view's hash is stored beside the number, so a
    changed fold is red until the number is raised; a change no such log shows would still pass, so also a whole replay in the
    background after an update that is compared with the running view and replaces the checkpoint when they differ. That costs one
    replay of processor time per update, beside the running hub, instead of a wait. It needs an ADR (it amends ADR-0135) and nothing
    is built. Until a hub has several million events the gain is a second or two, once per update,
    so the advice is: not now (agent-305, 2026-12-24).
- **A running node needs a restart when re-enrollment changes both hub address and CA** (F519240, t-13914). The [backup guide review](../reviews/2026-12-23-backup-guide.md) kept a fake agent running but found the machine offline for 61 s after both changed; `agora down` then `agora` connected it and preserved that agent. Changing only the CA at the same address, or only the address with the original CA, connected without a restart in scratch. After enrollment, have the CLI check whether the running local service actually connected to the new link, then print the clear restart sentence in English and Turkish only if it did not; test all four combinations and a stopped node. A live switch when **both** differ is deferred: it needs local consent, an event-transfer policy, grant and approval reset, and takeover serialization for a route used rarely.
- **Decide which activity history follows a machine to somebody else's hub** (t-13914, **decision**). The [scratch transfer and source audit](../reviews/2026-12-23-backup-guide.md#what-goes-to-an-unrelated-hub-after-enrollment) found that a fresh, unrelated hub accepted all 13 previously recorded node events plus newer ones after explicit enrollment and restart. The active event log has a 64 MiB cap and no age limit; it can include folder names, task and message text, and approval details. Choose between keeping transfer with clear words, asking at enrollment to a foreign CA whether to bring retained history, or starting a new event line while keeping the old one locally. No event deletion or protocol change before that decision.
- **A person's message to an agent whose mail a restart deletes is lost without a word** (t-13886, read, not built). A start that
  removes the inbox file of a run nobody takes up now tells each sending agent (`reason=deleted_at_restart`), but a message the person
  wrote to that agent from a window (provenance `person:<id>`) is in the same file and nobody is told: the person is no mesh address.
  A way: say it in the window on the agent's row after the start, from the same plan.
- **Handle interrupted installer and release scratch files** (t-13756). The shell installer uses an exit trap and
  the PowerShell installer uses `finally`. A hard kill can leave their staging directories, as it can for an update
  that had to use the system temporary directory. Give those files a private owner before considering recovery.
  Do not scan shared temporary storage. Also clean the temporary block in `scripts/fold-changelog.sh` on early exit.
- **Who may read an ended chat agent's conversation after its node restarted** (t-13973). A limited device and a grant for one project
  are refused (the node finds an agent's project among the agents it runs, and an ended one is not there), and
  `chat.earlier_history`, the conversation before a "Start again", still answers `agent.not_found` for it. Widening either needs a
  security read of its own: the ledger names the agent's project.
- **"Find in terminal" over an ended agent's history that is gone** (t-13964, a proposal). When the machine no longer has an ended
  agent's output, the history page still offers its find field over nothing. Hiding it there removes a control, so it waits for the
  maintainer: before, the find field over "This agent's output is no longer available on its machine."; now, that line alone.
- **Show whether the standby can take over in the owner's window** (t-13685, **decision**). The window knows how recently
  the copy followed and whether it has seen a signed address, but only the standby knows which address it accepted and
  which signing devices it trusts. The owner checks with `agora status` there today. Showing that result in the window
  needs an ADR and approval for an additive schema change so the standby can report a reason code and the time it checked.
- **A forced stop during file-by-file publication may need a fresh destination** (t-13685). Preparation and the
  confirmation question leave the destination free for a retry. Where the destination already exists or the filesystem
  lacks exclusive rename, a kill during the final writes can leave files there. Keep those files and check for a completed
  replacement before retrying with a fresh `--hub-dir`. See [the publication order](../design/hub-takeover.md).
- **A person cannot change the board of a project on one machine in the window** (t-13725, **decision**). Without Review and without a
  team, `apps/web/src/components/BoardView.tsx` (`editable`) offers no new card, move, edit or finish, so a card that the machine lost at a
  restart (F518958) stays "Doing" there with no way to remove it. It belongs after [ADR-0125 Amendment
  D](../adr/0125-review-a-task-before-accepting-it.md): editing cards that the machine forgets would be worse. The edits would go to
  `crates/agora-node/src/mesh_server/server.rs` `edit_own_board`, which serves only a board on the board store today.
- **An idle Agora still wakes a laptop more than 200 times a second, all its processes together** (t-13731, t-13895, t-13912). The table
  [which threads wake it](../design/performance.md#which-threads-wake-an-idle-agora-t-13895-2026-12-23) names each one, what it looks at and the
  risk. Left are the two links, the largest (80 to 90), the keeper and the inbox writer; the links and the writer need the benchmark that is
  described under that table first.
- **State, Git and file events still cost a commit each** (t-13731). `crates/agora-hub/src/event_run.rs` `quiet` lets six kinds share one. An
  agent's state, a folder's Git status and its changed files could follow, each with its own proof that the hub does nothing after them but
  store and show; so could the changes of a board, which are the busiest stream measured.
- **The window's size is at 98.3 % of its budget** (measured by agent-313 for 0.3.96). The next larger change will meet the size check. Do
  not raise the budget for it: first look at what loads at the start and could load later (t-13718 measures that).
- **An agent whose folder was deleted and made again shows the new folder's files under its old project** (t-13863, by reading, not run). An
  agent keeps the project it was started in, but Changes and Files read its folder by path (`agent_worktree` in `control/execute.rs`, which
  refuses a link in its place, not another repository). A running node did so before, and a kept agent does now too. Who may look goes by
  the project, what they see by the path.
- **A Git that does not answer for a node's own project holds up its start** (t-13820, by reading). `daemon/node.rs` `checkouts_of` asks for the
  projects of `node run --project` four at a time, before the control socket and with no time limit. The window needs their ids at once; a
  limit would have to say what a project is called until Git answers.
- **Unread messages after a full restart** (t-13642, **decision**). An agent that resumes the same conversation after
  `agora down --agents` gets a new inbox. The [Linux rehearsal](../reviews/2026-12-23-update-rehearsal.md) found the old
  messages in history only. `crates/agora-node/src/inbox_store.rs` binds them to a run. Decide whether unread messages
  should follow a conversation and, if so, how to verify who may read them in the new run.

- **Decide how to explain a refused replacement on a volume with fixed permissions** (t-13631).
  Before enabling `files.write`, decide what the window should say if a volume reports every file as
  writable by everyone and cannot store the narrower mode required by T53. The writer refuses the
  replacement before rename. The mode decision has unit coverage, with no run on a real FAT volume.

- **Make account and metrics-token audit atomic with the change** (t-13611 follow-up). `users.rs` and `metrics_token.rs` save the change and its activity log entry in separate transactions. A later retry and a CLI warning cover a failed log write, but keeping both in one transaction, as certificate renewal does, would give one result for both. The CLI has its own store connection, so its warning is local to that command and does not enter the running hub's status count. The hub can also call `Plugins::new(store)` in `plugin_catalog.rs` without a status-count callback; a failed write there is logged but not added to that count.

- **Some window work still waits on the hub store on a runtime worker** (t-13504 follow-up). Session checks now yield while the store connection is busy, but the reply audit and GitHub grant verification in
  `crates/agora-hub/src/server/commands.rs:1332,1400,1503`, unanswered audit completion in
  `crates/agora-hub/src/server/client.rs:1791`, and the takeover check in
  `crates/agora-hub/src/server/accept.rs:220` still call into the store. In a single-worker measurement, 100 finished audit writes under a repeated 20/25 ms hold delayed another window's heartbeat by up to 29.1 ms; one write under a 500 ms hold delayed it by 500.9 ms. Moving the write off the worker needs a pending-row handoff through cancellation and an uncontended direct path. See the [window access wait report](../reviews/2026-12-23-window-access-wait.md).
- **Window access queue under 64 competing windows** (t-13504 follow-up). The fair queue kept a second window's heartbeat live during a 500 ms store hold, but raised route p95 by roughly 50–75 ms under a repeated 20/25 ms hold on Linux; remeasure and tune if this load becomes typical.
- **An audit first write can be lost when the hub crashes before a routed command answers** (t-13600 follow-up, T108). Answer-time retry and the local `agora status` loss count cover completed replies; they cannot recover a command whose process died before its answer. Counts reset at hub restart; a full disk can also refuse the count file, leaving stale counts for that run until a later write succeeds and the hub log as the remaining signal. The hub writers covered in t-13612 count and log a failed row without retry; whether any of those rows should get a retry remains open. CLI catalog commands log a failed row or show a local warning, and do not enter the running hub's count.
- **What one window has read, the other still marks as new** (t-13484). The "New" mark of a finished agent and the closed agents cleared
  from the list are each window's own, so a phone marks what was read on the computer. Making them the person's needs a state in the
  hub and a schema change. See the [two windows report](../reviews/2026-12-22-two-windows.md).
- **A silent link on a phone** (t-13424). A message held by a silent link says nothing for about 10 seconds. Try this and the
  [draft recovery limits](../ux/image-paste.md) on a real phone. See the [phone report](../reviews/2026-12-22-phone-daily-use.md).
- **A flow step's note that holds a blank line shows its second part as the check's output** (audit t-13522, F518991, Low). A card's
  `TaskFlowRun.last_note` joins the edge's note and the check's output with a blank line (`card_note` in `agora-mesh` flow_drive.rs), and
  the window splits at the first one, so a note with a blank line of its own (the format allows it) shows its second part in the
  output box. The full fix is a separate field for the output, to go along with the next flow schema change.
- **The hub is not told that events were dropped on a full disk** (t-13332). A node keeps up to 4 MiB of events in memory while its
  disk refuses them. Past that it drops the oldest and says its agents' state afresh, but nothing tells the hub or the person that
  something is missing in between. See the [full disk report](../reviews/2026-12-22-full-disk.md).
- **The hub keeps freed memory in many allocator pools: measured, no cap** (t-14134, Linux). After an hour of fast everyday use the hub
  had gone from 24 to about 60 MB; nothing it holds grows. With one pool its worst keystrokes took about twice as long under heavy output,
  and two pools were not shown to cost nothing, so it keeps the default
  ([figures](../reviews/2026-12-24-does-anything-grow.md#fewer-pools-measured-no-cap)). Not measured: an hour with two pools.
- **Wake the supervisor on events where possible** (t-13360). At 40 idle agents the loop used 21–24%
  of node cycles on WHITE. Before changing its 100 ms cadence, provide wakeups for held and local process
  exits and preserve the deadlines for retries, approvals and restarts. Compare the
  [measured response times](../design/performance.md#how-much-of-the-idle-node-goes-to-the-inbox-writer-t-13360).
- **Agents of a keeper that was silent at the node's start wait for the next start** (t-13472). They run on and are shown as interrupted,
  still running, and keep their mail (t-13655); new agents run in the node itself meanwhile and end with it. Taking them up later in the same run needs the sweeps
  of the start (hooks files, kept sessions, job recipes) to spare them first. The window cannot say either of this truthfully yet:
  ADR-0202 decision 3 (Proposed).
- **A few Mesh waits still look ten times a second** (t-13368). A quiet connection and one that waits in `inbox_wait` sleep now. What is
  left: a run that stands by in its `Stop` hook (`stand_wait`), a connection with an open `ask`, job or helper wait, a host-mode run's
  connection, and on Windows a quiet connection. Once the look a second behind `inbox_wait`'s wake has found nothing for some weeks, it can
  be rarer. See [the measurements](../design/performance.md#agents-that-wait-for-messages-t-13368).
- **Check the working symbol's animation cost with a busy sidebar** (t-13190). Chromium recorded 10,208 animation
  invalidations in 50 keys. Moving opacity to the wrapper with containment helped Chromium frame p95 but gave no
  gain in WebKit. Repeat with a textContent observer and both engines before changing the animation. See the
  [40-agent measurements](../reviews/2026-12-22-window-long-session.md#how-much-work-did-the-echo-observer-add).
- **Start and remove on a login service that macOS loaded itself at login: not tried** (t-13285, agent-36). Agora now knows such a job
  as its own (`path = (submitted by smd.<pid>)`), so `agora service remove` reaches `launchctl bootout` and a start `kickstart`. Only a
  real login makes such a job; try both on a test account's own entry after logging out and in.
- **Check both Git outputs if an unreadable path appears deleted again** (t-13036, F517860). With long paths disabled on
  Windows, Git exited successfully for a 357-character path the node could read. The patch said `deleted file mode` and the
  raw list said `D`. Enabling long paths for the command fixed that case. A directory warning alone can concern an unrelated
  folder. With no names the web client reads the patch alone and does not show `paths_truncated`. Look for a second reproducer
  before changing how Changes handles read warnings.
- **Which id Claude Code's hooks report after it moves a running conversation in place is not measured** (t-12337, agent-249).
  The node keeps the held (launch) id for the live run, so if the hooks name the new file's id instead, decision 6 refuses them.
  A person would see the agent's card stuck on a stale state (hook states stop, only the screen speaks) and its stand mail stop,
  until its next resume (which runs under a new id and heals it). On blackview no Claude agent's hook states have reached the hub
  since 12-17/18 (agent-279's count, m-…875); whether that is this or another cause is open. Measure at the next login-change fork:
  the session ledger's `session_mismatch` flag for that run says the hooks named another id.
- **A "Continue one" of a conversation Claude Code moved in place, picked by its launch id, shows only the turns before the move**
  (t-12337, t-12392). The agent's own resume follows the move and its Chat view and last reply read the moved file, but the session
  list offers the launch id's file, which ends at the move; another agent that continues it gets the conversation up to there.
- **A moved conversation Claude Code refuses to resume is retried until the restart limit** (t-12337, agent-249's S3). The node never
  falls back to the launch id, as that would silently lose the turns since the move; a person sees a resume failing as for any
  refused id. If it happens, a fallback that asks the person first would be the place to change it.
- **The agent card's back side lacks three actions the design listed** (t-11470, deferred by the maintainer, "not now"): Move to
  another project, the agent's own preview, and setting its colour. The back side has the rest; these wait for his go.
- **A real Claude Code question can still read as not waiting from the screen when quoted text sits in its last rows** (t-12312,
  agent-249's read). The six blocked rules give way to "· esc to interrupt" or a whole prompt box (a rule, the `❯` row, a rule) in
  the bottom 12 non-empty rows, and a real question draws neither, but a dialog short enough to leave quoted text of either above it
  in those rows (the shortest captured one, `menu.screen`, has 6) reads as not blocked from the screen. The hooks' `PermissionRequest`
  still says blocked for a permission question or AskUserQuestion. The same quoted words also keep the `[[ready]]` rules (which
  exclude "Esc to cancel" and "Enter to confirm") from typing into an idle agent until its screen changes. Unverified on 2.1.353:
  the exclusions rest on the 2.1.319–2.1.351 captures.
- **The desktop icon's strokes soften at 16 px** (t-12286, agent-272). The wing is recognisable, but its strokes are only
  1.07 px wide and run together. Try a dedicated 16 px drawing for the PNG and the matching ICO entry with a smaller inset
  and a stroke near 3.4 on the 24-unit grid. Compare it at native size on the taskbar before changing the other sizes.
- **`AgentSnapshot.model`'s comment in `schema/agora/v1/client.proto` still lists ADR-0123's old order** (t-12073, 2026-12-20). The
  model reported since the start now comes before the launch setting `model` (ADR-0123 Amendment A). The field's shape and meaning
  are unchanged, so only the comment is stale. It waits for the next schema edit with the maintainer's OK. Also left from t-12073:
  one recent WrongStack session file on blackview names two models in its `llm_response` lines. Whether that is a switch or a helper
  writing into the same file was not checked (content was not read). If it is a helper, the chip would show its model while it works.
- **The refocus check of ADR-0200's card is owed** (t-12689, from the ADR's "Owed after the push"). With a real Claude Code on Linux and
  a card open in Needs you, give the window the focus again and see that the card stays and still answers. It needs a person with a login
  there; no code waits for it.

- **WrongStack's shared helpers live in the scope of the agent that started them** (t-11976; measured again for t-12405 on Linux with
  WrongStack 1.8.19, a sandbox home and a stub model, 2026-12-22). A stopped agent leaves its six helpers to the other clients, which keep
  the same helpers, and its scope stays only while they run. After the last client they end by themselves: 1.0 s for five and 5.0 s for
  the session catalog when `--from-agora` started them, and the scope ends with them. `wrongstack-acp`'s end after 1 s too, by the
  variables its manifest sets (t-12713); one that a WrongStack outside Agora started stays 300 s. So nothing stays for good.
  `end_own_scope` stays false: true would end helpers another agent uses two seconds after the stop. Not measured on Windows and macOS.

- **Check terminal scrolling on an iPhone and an Android phone** (t-12031). In WrongStack, drag down for earlier messages and up
  for newer ones. Check that a tap or sideways drag does not scroll and that a long press still selects text. The desktop browser
  tests simulate touch events and cannot check native selection on a phone.
- **A quiet terminal can reopen blank after a node crash** (t-13213, ADR-0079 decision 4). After a forced stop following 1.2 MiB
  of output, none of 20 Mac runs showed the earlier rows within 15 seconds. The holder starts reading after the old node exits.
  It cannot replay output the old node already read. A clean stop hands over the screen. A full-screen program can redraw on
  resize, and new output still arrives. Do not send a key to force a redraw. A past frame in a live pane could mislead someone
  about the current prompt. Revisit a labelled read-only view or a waiting message only with reliable crash and run identity.
- **On Windows a program that sets only focus reporting loses its focus events after an unclean take-up** (a known limit, harmless;
  t-12031, t-12310 fixed Linux and macOS). ConPTY's capture (t-12320, WHITE): it sends its own `?1004h` first, passes a program's
  `?1004h` on, never its `?1004l`, and drops our focus reports while the program has 1004 off. If it is ever reported as a real
  problem: count 1004 where a `?1004h` came after the pseudo console's first output, so a focus-only file may outlive the program's own
  `?1004l` (harmless, as ConPTY drops the events then), and never write a focus-only file over a richer one (t-12031's reason).
- **Which real ACP agents take a prompt of images alone** (ADR-0199 Amendment B, "Measurement the build owes"; agent-272, 2026-12-20).
  The node sends the image blocks with no text block, proved with `agora-fake-agent` only. A person's run per chat kind (claude-code,
  codex, gemini, opencode, ...) records whether each answers it or refuses it (`adapter.turn_failed`); the record goes into the ADR.
- **Should the hub limit command bytes per window over time?** (decision, ADR-0199, t-11788, 2026-12-20). A frame carries up to
  1 MiB. The hub limits outstanding commands to 256 per window and queued commands to 1,024 per node. These counts do not bound
  the byte rate of uploads. The node checks each image chunk against 512 KiB after relay. Decide on a byte budget that keeps
  typing responsive during large uploads.
- **When can a chat agent release an image sent inline?** (decision, ADR-0199, t-11700, 2026-12-20). A consumed image still
  counts toward the agent's 32 MiB and 64 files until the agent ends. Decide whether to reclaim space after the adapter confirms
  delivery of the image bytes. A queued prompt still needs its file. Keep completed chunk retries idempotent and retain files
  sent by path for the life of the agent.
- **A window opened after a browser started learns of it only on the node's next renewal** (ADR-0196 D2, t-11594). The hub keeps no
  view of browsers, so the node says each running browser again every 5 minutes, a stored event each time. A field on the agent's
  snapshot (hub view) would show it at once and drop the renewals; it is a schema change and needs the maintainer's OK.
- **WrongStack Desktop leaves a services host behind at each of its updates** (t-11462's second finding, 2026-12-19; cause named by
  WrongStack's agent on 2026-12-22, from its source). On blackview seven `wrongstack-desktop-native --session-host` processes ran on
  2026-12-22, one per Desktop build, each on a program file an update had replaced. Agora did not start them, and they do not belong to
  its agents, as this row said before. WrongStack ends such a host after 60 s without a window, terminal or engine from its commit
  85fb0640ea on (after 1.8.20; proven on Windows, not run on Linux or macOS); hosts of older builds stay until a person ends them or
  the machine restarts. Left here: look once more after the first WrongStack release with it.
- **A WrongStack agent joined the mesh again 21 s after `agora agent stop`** (agent-289, 2026-12-19 13:41, from blackview's lines; no
  Agora wake or resume in `mesh-notices.log` or `node.log`). What brought it back is not known. Agora's side is checked (t-11866): a
  stopped agent's endpoint is gone (no socket file, no broker entry, a connection to the old path refused) and only the node's own start
  or resume opens one; while an agent runs, ADR-0158 serves only its own processes there; a connection held across the stop is ended with
  the endpoint. A join after a stop therefore needs a start or resume, whatever asked for it. One such resume is by design: a dormant
  agent (`go_dormant`, ADR-0167 Amendment B) is resumed for mail when `mesh.wake_resume` is on, so rule that out first when a stopped
  agent comes back.
- **The real-turn check of an image path is owed for Claude Code, Codex and WrongStack** (ADR-0199, t-11671, 2026-12-20; WrongStack
  t-12335, 2026-12-21): their manifests say `[paste] image = "path"` from the tools' documented behaviour (and `codex --image` at
  launch), and for WrongStack 1.8.18 from a reading of its source (white/agent-167), but nobody has pasted an image into a running
  Claude Code, Codex or WrongStack pane and seen the model describe it. One person with a login, once per kind: paste an image into the
  pane, send, ask what is in it; if the tool ignores the path, set the kind's `[paste]` back to `none`. For WrongStack also on macOS,
  where the node's data folder may lie under a linked folder (`/var` → `/private/var`): WrongStack refuses a path that is a link
  itself (lstat), which a linked parent folder should not trip. The window types the path as plain text, so a kind that ignores it
  fails in plain sight.
- **Linux `worktree-offline` still reaches unix sockets and takes inbound TCP** (t-10728, t-12328). TCP connections are refused
  by Landlock, and every other IP socket plus io_uring by the seccomp filter of ADR-0047 Amendment B. Still open:
  - Pathname unix sockets stay as reachable as under `worktree`, so a docker socket, the user's D-Bus, an SSH agent or a local name
    service (systemd-resolved's varlink, avahi: a lookup through one carries a name out) can reopen the network. No kernel right
    exists for them before Landlock ABI 9 (Linux 7.1; from there they are refused, t-12834).
  - So do abstract unix sockets below ABI 6.
  - From ABI 9 a kept agent can lose its own mesh socket until it is started afresh (t-12834, by reading): one kept from before that
    change whose process was restarted, at the next node restart; and one an older node started after a downgrade while its folder
    from the newer node was still there. `agora doctor` speaks of the machine, not of such an agent.
  - A TCP socket that calls `listen` without `bind` is bound to a free port without Landlock's check, and a process outside connects
    to it (measured on Linux 7.0).
  A full block would be an empty network namespace in
  namespace mode (ADR-0151), with a unix socket kept for a local model. Not built: no decision yet. The window's label
  "Confined to its folder, no network" (`agent-confined-offline`) claims more than Linux does (agent-249's review S1): the machine's
  offline mode (`OfflineConfinement`) is not in its snapshot, so the label cannot say which machine it is; carrying it needs a schema
  field (asked of the leader with t-10724's NodeSnapshot fields).
- **The linker's identical-code folding for the Linux binary** (t-10993, 2026-12-19; a build setting, so a decision of its own, not
  option D). `-C link-arg=-Wl,--icf=all` with rust-lld (stable) makes the 474c794e4 `release-lto` binary 738,560 smaller (`.text`
  567,632, unwind tables 170,840): it folds 550 KB of identical code, 203 KB of it `prost`. `--icf=safe` folds nothing (byte-identical:
  rustc gives the linker no address-significance tables). Two risks are unmeasured: performance, and code (ours, a dependency's or
  linked C) that relies on two functions having different addresses. Linux only (LLD). An unverified lead beside it: rustc is believed to
  share generics by default at `opt-level` `s`/`z` (not checked here), so a package-level `s` on the protocol-heavy crates may be a stable form of the shared
  generics above; it needs a build before anyone claims it.

- **Linux root updater: a stopped run's claimed submission waits for an administrator** (t-8317 review, ADR-0151 Amendment B,
  2026-12-18). A run that systemd stops after renaming `ready` to `processing` leaves the claim, and every later `agora update` is
  refused as busy until an administrator starts `agora-root-step.service` or the machine restarts (doctor says so). Letting the
  account withdraw a claimed submission once the applying phase has expired would need an Amendment B change and a root-side read
  of the pending record; decide before building it.
- **xterm still measures an uncommon character once per font in a document** (t-10970, t-12075, t-12085).
  `apps/web/src/terminal/widthCache.ts` measures 254 common characters and variants in one layout, through xterm 6.0.0's private fields
  (`widthCache.test.ts` pins them), and a document's terminals of one font share the widths. Any other character is measured alone the
  first time it is drawn, which forces the page's style (5 to 10 ms while other panes redraw). Propose a batch measure or a shared cache to
  xterm.js (its own FIXME in `WidthCache.ts`), and drop ours when a release has it.
- **Web bundle: two more cuts, both decided against for now** (t-7222, **decision**). (a) Take the Gallery and Catalog pages (`#/gallery`,
  `#/catalog`) out of release builds, 14.3 kB: the Docker visual regression builds from them, so it needs a second build mode. (b) Replace
  `Event.encode` in `net/view.ts` `holdEarly` with the frame's real length, about 9 kB: it changes that bound. Not worth it, measured on
  157c11783: `create` (287 B), `oak.webp` again (13 kB, visible grain), unused CSS (about 3 kB), unused locale keys (about 3.5 kB a language);
  lazy loading frees nothing, since `check-web-size` counts every file. The limit can be raised when a feature needs it.
- **Web bundle: the sign-in entry is over its budget, counted with what it imports** (2026-12-23, **waits for the maintainer**).
  `scripts/check-web-size.mjs` measures the entry as its one file: 199,774 of 207,000 gzip on dfa45df57. The bundler splits seven chunks
  out of it that the sign-in screen loads too (React's runtime, the English words, the icons and four more), 217,068 bytes in all, and
  the check counts them with the window (763,803 of 776,000, of which 746,509 are the window's own). The sum, 963,577, is within the
  session's 987,000. A check that counts the entry with its chunks, with the sign-in and window budgets moved to 220,000 and 767,000
  (sum unchanged), waits for the maintainer's word; until then a change of the chunk graph moves bytes between the two budgets
  unseen (moving the gallery out of the window was measured that day: +2.3 kB in all, read as the window 113 % full; dropped).
- **Project specialists in running flows and board handover** (t-7148, ADR-0185, 2026-12-14).
  The owner can assign a specialty to a run and reuse its brief at launch. The wire fields are defined.
  `flow.specialists.v1` is advertised since ADR-0185 step 14 (t-9230), after the owner UI, both writers, restarts, relay, the pin and
  live-run checks and the stale-pin pause were built. Left: the real-machine checks of
  `docs/reviews/2026-12-16-specialist-acceptance.md` (real agents on two machines), and lossless board handover before permitting
  joins with definitions. ProjectTeam carries only base roles.
- **Additional conversation sources** (t-7148, ADR-0186, 2026-12-14). Add documented adapter event sources
  and readers with fixtures for ordering, run identity, rotation and redaction. Other terminal agents currently
  show their retained scrollback in Conversation.

- **Returning work reopens its flow-created review card** (t-6675, 2026-12-13, **decision**). The person's Return also returns the
  pending linked review report. Its card becomes Open and unclaimed and keeps the original title and link. Another agent can take
  that stale review card. Decide whether to finish it as Done by the person or archive it, and keep the person's decision in its history.
- **A late flow review report can still require a second decision** (t-6675, 2026-12-13, **decision**). If the person accepts the work
  before the reviewer reports, the review card's later report enters Review as Pending. Decide whether its `task_complete` should
  settle the report using the person's recorded decision on that exact work report. Keep the person's identity on the decision and
  preserve the separate decision for an agent-created review card.

- **A confined agent still ends at a node's restart or update on Windows, and a confined adapter on macOS** (t-6439 F2662,
  2026-12-12). The proof is in [the review](../reviews/2026-12-12-evidence-audit-restart-from-window.md), and the window says which
  agents stop (agent-216). On Linux every confined agent, and on macOS a confined terminal agent, now keeps running by default
  (`sandbox.hold`, [ADR-0160 Amendment A](../adr/0160-a-confined-agent-starts-without-forking-the-node.md), the default-on commit;
  `sandbox.hold = off` goes back). A Linux node offers `node.holder.confined.v1`, and the window's dialogs count its confined agents
  as kept.
  - **macOS:** real run (t-10675, 2026-12-18, a debug build of 61ce34dd7 on macOS 27.2.1, a supervised scratch node, `kill -TERM` as the
    restart): a confined terminal agent and its keeper kept their pids, the agent stayed sandboxed with no node, the next node took it
    up (`confined_by: seatbelt` in its record), and stopping it removed its Git file. A confined adapter stays the node's own start and
    ends with it. The window counts only such an agent as stopping on a Mac whose keeper has kept a confined terminal agent
    (`node.holder.confined_terminals.v1`, ADR-0160 Amendment B, `b364d403a`); before the keeper's first one it still counts them all, so
    it over-warns and never under-warns. A holder path for adapters was not taken (a macOS `StartConfined` in pipes mode would be about
    350-450 production lines and as many of tests).
  - **The macOS start-step tests:** six of `node_start_step`'s tests (the adapter ones, the mesh one and the replaced-program one)
    need `START_STEP_SUPPORTED`, which only Linux has. They used to return early and report `ok` on macOS; they are `ignored` there
    now, with the reason. A runtime skip in another test file (`skipped:` on stderr) still reads as `ok`.
  - **Left:** Windows. [ADR-0160 Amendment C](../adr/0160-a-confined-agent-starts-without-forking-the-node.md) is Accepted (t-11636,
    2026-12-20): the node makes the token from the holder's own token, and the holder starts the agent and holds its pseudo-console and
    job. Step 0 passed on WHITE ([the review](../reviews/2026-12-20-windows-confined-agent-across-a-node-restart.md#step-0-2026-12-20)).
    The build goes behind `AGORA_WINDOWS_CONFINEMENT=1` until Windows confinement is switched on (ADR-0050). Built and on (the node
    switch `KEPT_START` since step D, 2026-12-21): the platform part (slice 1), the link frames (2), the holder's start (3), the
    node's request and check (4a), the node's kept start with its records and hook grant (4b), the take-up and the sweep (5), the docs.
    Step D, a real node restart on WHITE ([the review](../reviews/2026-12-20-windows-confined-agent-across-a-node-restart.md#step-d-2026-12-21)),
    passed once its one finding was fixed: the node start took its kept agents up before it set its holder, so none was kept.
  - **What the kept start leaves** (t-11636 slice 4b, 2026-12-21, agent-249's read, and step D):
    - **Not run on a real node yet:** the hook grant for a process and job the holder made (step D's kind had no hooks), and a real
      Claude Code under confinement (below).
    - The take-up of a kept agent's record (`confined_by: token`, the job's name) is built (slice 5b, behind the same switch): the
      SID read from its token, the endpoint made again for it, decision 5's check after the take-up, and its ledgers taken back once its
      job is over. A node start also takes back a ledger the live holder owns whose SID no process in its kept jobs holds (slice 5c,
      M3: a node that died between naming the holder and `Keep`, or a kept agent that ended while no node ran).
    - **A taken-up kept agent's hook settings grant is not taken over** (slice 5b, agent-249's S3 of the slice 5 plan): its journal
      record names the holder, and the sweep at the holder's end takes it back. Until then it grants the live agent's own random SID,
      and after the agent ends a SID no running token holds and none is given again (ADR-0050 decision 5).
    - **A tool that moved since its launch fails the take-up's check** (slice 5b, agent-249's condition 3): the node's look at the
      agent's profile resolves its program now (`launch_program`), so a tool that moved its own folder since (Claude Code moves its
      version folder on an update) gives grants the agent's ledger does not hold the same way, and the agent counts as unconfined.
      Not measured in step D (its agent was `cmd`): owed, with a real Claude Code under confinement and the person's yes.
    - **A taken-up kept agent's Git launch file is not taken over** (slice 5b): the node's look names it only when it is this node's
      own launch file, so the check can match its grant, but `LaunchFile::take_over` is Unix only, so the file stays when the agent
      ends, as a held agent's does on Windows today.
    - **A kept agent whose take-up check failed keeps its grants until the next node start** (slice 5c, agent-249's condition 3): it
      runs on unconfined in its kept job, its record names only that job, and no node holds a taken-up end for it, so its ACL ledger
      is taken back by the sweep of the next node start after it ends (or the sweep at the holder's end), not when it ends. Its grants
      name a random SID no other token holds (ADR-0050 decision 5).
    - **Owed: a real staging of a kept start that ends while its child runs on** (slice 5c, agent-249's S1): the Windows test proves the
      SIDs are read from every process in a kept job, child included, but cmd's `start` starts nothing under the test's restricted
      token, so "the parent ended first" is covered by the node's table only. Stage it with a child the test's own helper binary
      starts by `CreateProcess`, not cmd.
    - **The sweep has one caller, the node start's `take_up_held`** (slice 5c, agent-249's S3): it runs before the node has a holder of
      its own, so no kept start of this node runs meanwhile. A second caller (a session reopen, a later sweep) needs agent-249's
      review of the sweep again.
    - **The sweep takes nothing back while the holder lists an agent the node does not take up** (slice 5c, agent-249's (a)): such an
      agent may be a kept start whose record was never written, so its ledger's SID cannot be told apart. Those ledgers wait for a
      later node start with no such agent, or the sweep at the holder's end.
    - A node that dies between `Keep` and its ledger record: the next session ends the agent it does not track
      (`end_unadopted_all`), and its grants wait for the sweep at the holder's end.
    - The node's list of kept agents' grants waiting for their job's end is memory only (64 at most; a full list refuses new kept
      starts): after a node restart they wait for the sweep at the holder's end, and an agent no node tracks is ended by the next
      session, never orphaned.
    - A login on a descriptor (ADR-0162 (b)) is not carried by a kept start: such an agent starts on the node, as today.
  - **A confined adapter on Windows is not kept either, and the kept start does not change that** (t-11636 slice 4a, 2026-12-20): a
    confined start on pipes is refused on Windows today (`confine_command` has no Windows arm), so the node asks the holder for kept
    terminal agents only. The holder answers mode 1 (pipes) already; the node's side waits until a confined adapter runs on Windows
    at all.
- **The real-turn check of Claude Code's task plan is owed** (ADR-0168 Amendment B, t-12009, 2026-12-20): the fold that makes Claude
  Code's `TaskCreate`/`TaskUpdate`/`TaskGet`/`TaskList` calls its plan takes their keys from Anthropic's published Agent SDK
  reference, not from a session (t-11616: no real session files), so nobody has seen a real turn's task list become the plan in the
  Chat view. One person with a login, once: start Claude Code in Agora on a model that offers its Task tools (the default where any
  are offered), ask for a task of three or more steps, and look for the plan card in the agent's Chat view and its steps' ticks as the
  work goes on. If the calls show only as steps, a record's keys differ from `task_update`/`task_result` in
  `crates/agora-adapters/src/transcript.rs`. Known limit, not a bug: a task made before the node began reading shows only once
  something names it.
- **The real-turn check of Claude Code's todo plan is owed** (ADR-0168, t-12000, 2026-12-20): the reader takes a `TodoWrite` call's
  keys (`todos`, `content`, `status`) from Anthropic's published Agent SDK reference (`TodoWriteInput`), not from a session (t-11616:
  no real session files), so nobody has seen a real Claude Code turn's todo list become the plan in the Chat view. One person with a
  login, once: start Claude Code in Agora on a model that offers its todo tools, with `CLAUDE_CODE_ENABLE_TASKS=0`, ask for a task of
  three or more steps, and look for the plan card in the agent's Chat view. If the call shows only as a step, the record's keys differ
  from `todo_plan` in `crates/agora-adapters/src/transcript.rs`.
- **A shared skill's header lines that only a lenient reader takes as keys** (t-5148, 2026-12-09). `skill_header_ok` gives a header
  that holds, after a key, an indented line shaped like `allowed-tools: Bash`, or `description:b`. PyYAML cannot parse such a header, so
  a strict reader sees no key. Claude Code retries a header that fails to parse ("changed its line endings and quoted values"), and
  what that retry reads from these lines was not shown: it needs the real agent, which audit probes do not run. Close it with a red
  proof against the agent's own reader (a person's run, or a reader the agent's makers publish). Not a stricter node rule without that
  proof (agent-204, 2026-12-09): one could refuse legitimate nested values. Record: `docs/reviews/2026-12-09-evidence-audit-shared-items.md`.

- **The desktop app twice saved the hub `agora desktop` asked for with no Connect** (t-4246, WHITE, 2026-12-08, unexplained). The saved
  hub did not answer, a scratch hub was up, and `hub.json` became the scratch one. Ten watched starts since did not repeat it. At the
  next sighting read `connect.log` (apps/desktop/README.md): its `connected` line says which process saved the hub and why (`submit`,
  `saved`, `other`).

- **A candidate's vote requests reach only members on its LAN or link** (ADR-0086 Amendment E, t-3558). It asks by IPv4 broadcast and the
  IPv6 group; nothing holds the members' addresses, so one on another network (a VPS, a VPN) counts as not answering. On a Mac a process
  without the Local Network permission (a node run by launchd) is refused the limited broadcast (OS error 65, t-10660) while a LAN
  address's directed broadcast gets through; a machine whose only IPv4 address is a Tailscale `/32` has none, reaches nobody and finds
  only its own vote. A way: the hub tells each standby the others' addresses as it sees their replication connections, kept with the copy,
  and the candidate also sends to those (a schema message: an ADR note and the maintainer's OK).
- **Remove `agora hub takeover --accept-unknown-lag`**, its audit row and its words, once the oldest supported hub offers
  `hub.replica.head.v1` (ADR-0086 Amendment D item 5). Until then a copy kept against an older hub needs it.
  Check: the oldest release the update path still accepts.
- **macOS session cleanup can fall back to PID-based signaling** (t-6236, t-6715). Where macOS allows audit-token signaling,
  the kernel verifies the process identity when it delivers the signal. On arm64 macOS 27.2.1 (t-10558, 2026-12-19), a
  probe kept the PID of a disposable child and changed the token's process generation. The API returned `ESRCH`, and the child's
  blocked `SIGUSR1` was not pending. The unchanged token delivered it. This exercised the identity check without waiting for PID
  wraparound. Once a token was captured, the walk never signals that PID by number, whatever the token signal answered (t-12059).
  Only where no token can be held (the API is missing on an older system, or the process cannot be named) does the walk check
  start time before and after the membership lookup, and a small race remains between the last check and the PID-based signal. In the 2026-12-18
  measurement, the first PID reuse followed 98,446 process starts (62 s at 1,580 starts/s). An ended process also keeps
  its PID until its parent collects it. A job that calls `setsid` leaves the session and would need separate containment.
- **On macOS, `kill_process_if_same` ends a recorded agent's process group by number** (t-12071). A process that leads no group of its own
  is checked and ended through its audit token (captured before the identity check, so a reused PID is refused by the kernel). A
  process that leads its group (an agent's terminal does) is ended with `killpg(group)` after the identity check: a group cannot carry
  a token. The window is a leader that ended with its whole group, its PID then given to a new process that leads a group of its own,
  all between the check and the signal; the system does not give a PID out again while a group by that number lives, so a surviving
  member closes it. Left as is.
- **A process a node killed mid-start may outlive it unrecorded, in one instant, on macOS and on Linux without the start step** (t-6088,
  t-10976). Every terminal spawn is written down before it is answered, and the next start adopts or ends it. Linux's start step runs
  nothing before the row is written, and Windows' own starts end with the node. Left: a node's own start on macOS (and a Linux test build
  without the step), about 0.1 ms between the spawn's return and the row's write. Closing it needs a gate in the fork's `pre_exec`: the
  child sends its pid on a second pipe and waits until the row is written. More unsafe code than the instant calls for now (agent-249).
  Refused: finding such a process by a marker in its environment, which reads every other program's secrets at each start (possible on
  macOS, t-10984).
- **A terminal agent started in a folder still spawns under the node's supervisor lock** (t-6088, t-10623): its AgentLaunch, and a terminal
  helper an agent starts, about 3 ms; every other start, resume, restart and stop runs without it. Moving them would carry the picked
  conversation, a reused id and a prompt's room to the put-back. Measure again if such launches become frequent (an agent starting helpers
  in a loop). A helper in a separate worktree shows about 25 ms after its asker's `MAX_HELPERS` check, so a burst may pass that limit by a
  little; count starting helpers there if it shows.
  On a slow disk (gmktec, 2026-12-23, e88880fa8) the lock is not held over a sync: with 300 ms for every `fsync` a list never waited more
  than 6 ms. With 300 ms for every write, create and rename too, it waited once in each start, up to 2.7 s; by the calls seen, for the
  start's lines in `events.log` and the endpoint's lock file. Not measured: a start in a separate worktree, and a helper's.
- **Hub delivery to many windows: what is left** (t-803, t-4538, t-5189; numbers in [performance.md](../design/performance.md)):
  - **A slow window can be far behind before it is dropped.** Up to 5.3 MB wait in the kernel's buffers (Linux): 13 to 21 s at 256 KiB/s,
    minutes when it is only a little too slow. The
    [proposal](../design/performance.md#bounding-a-slow-windows-staleness-the-proposal-t-6736-2026-12-13) is a 1 MiB send buffer, after
    one owed measurement (phones and full-speed windows); not built. An ordinary phone link is fine (t-13668).
  - **Group commit of a node's events** is designed and parked: build it when ingest misses the offered rate or real groups reach 8 events
    ([design](../reviews/2026-12-09-hub-group-commit-design.md)).

- **The direct terminal path** (M3.8, ADR-0023, t-6740): measure a key's echo with window and node on one machine and the hub across a WAN
  (`browser-harness.mjs`'s remote mode) once such a machine is free. Built only if the echo passes 16 ms, expected beyond about 7 ms of
  round trip.
- **Real clicks on the desktop app's links** (t-2886, **human**, release checklist). Every row passed with the page's own clicks on all
  three systems. Left for a person: on Linux L1 to L4 of the [checklist](../reviews/2026-12-04-desktop-links-checklist.md) and B1/B2; on
  Windows B2 with the fixed page and B1 in the dark theme.
- **Pane moves and a file drop with a real mouse on macOS** (t-3078, **human**). In the desktop app: a pane's name to another's edge and
  middle, a tab's × click, and a Finder file on a Shell pasting its quoted path. The page part passes in Chrome and WebKit
  (`scripts/e2e-pane-move.mjs`).
- **Reduce motion in the macOS desktop app** (t-3844 row 8, **human**): turn on System Settings → Accessibility → Display → Reduce motion
  and see the app follow without a restart (a place change, a menu, the second area).
- **The desktop `.deb` is a package named `agora`** (t-4247; Tauri takes it from `productName`). Nothing clashes today. Only if the
  program itself ships as a `.deb`, or a distribution has an `agora` package: repack ours after the build as `agora-desktop`, with
  `Replaces:` and `Conflicts: agora (<< the version)` (with `Breaks` alone, plain `dpkg -i` stops), keep the name `Agora.desktop`, which
  `agora desktop` and `agora update` look for, and test the old and the new package with `dpkg -i` and `apt install`.
- **Co-owners and the hub record** (ADR-0086 step 3, ADR-0149; kept as it is by the maintainer, K21). Only the owner's own devices may
  sign a hub record or read the default login; a co-owner's are refused by the nodes. Changing it needs an ADR on the machines' owner
  mark.
- **GitHub receipts against the real service** (ADR-0143, t-3217, **human**): reconciling a lost comment or review relies on
  `viewerDidAuthor` being true for entries the App installation wrote, on the review's `createdAt` against the node's clock, and on
  `body` holding the exact bytes sent. The fake GitHub assumes all three. Check them once with a real App installation: lose a
  comment's and a review's response, then Check on GitHub. A wrong assumption only leaves the action unknown.
- **A lost GitHub comment can be matched to an old one whose attempt was pruned** (t-5261, held: no proof). Check on GitHub takes a comment
  written no earlier than the issue's `updatedAt` at preparation, and skips those another attempt in the journal holds. A delivered attempt
  leaves the journal after 30 days, or sooner for room (F2580). A new attempt with byte-identical text that never landed would then be
  taken as delivered by the old comment, if GitHub gives the issue that comment's time exactly, which only the real service can show (see
  "GitHub receipts against the real service"). Either keep a pruned attempt's provider id claimed (persisted data changes), or make the
  rule strict, which changes ADR-0143's text and needs the maintainer.
- **Input behind other panes' output** (ADR-0022, `scripts/perf-panes.mjs` with `PERF_SPLIT`; all runs and what was tried in
  [performance.md](../design/performance.md)). With five panes of one window flooding, a key's echo in a sixth missed the 16 ms budget in
  every run: p50 24 to 39 ms, p95 45 to 83 ms, and 47 to 70 / 119 to 127 on a loaded gmktec. On the Mac the wire was not the cost, the
  page's drawing was; on a loaded Linux machine the threads also wait for the CPU. Holding the other terminals back is rejected
  ([ADR-0159](../adr/0159-a-typed-terminal-may-hold-back-the-others.md)). Not measured: five flooding panes with the graphics-card
  renderer on a real display (`PERF_HEADED=1 PERF_GPU=1`).

- **Agents whose own state reports are missing** (ADR-0118). Without them the state is read from the screen.
  - **A confined agent on Windows**: its hooks run in Git Bash or PowerShell 7, and neither starts confined (Amendment E found no way).
  - **Claude Code on Windows without Git Bash**: the node has the PowerShell form (`windows_powershell_min_version`), and the shipped
    manifest leaves it off until a report is seen to reach a node there. The Windows Sandbox refuses the unsigned `agora.exe`, so
    this waits for code signing or a machine without Git Bash.
  - **Codex signed in**, on macOS and Windows: not run. Codex ignores an unknown hook name silently, so check the six names when it
    changes them.
  - **Every other kind**, until a check of how it runs a hook command.
- **ADR-0130 channel notices, the rest**: a channel used only in Team chat older than the window's recent messages cannot be chosen
  for a board's notices (the saved one is always offered, `BoardNotices.tsx`). Choosing one needs either a field where a person types a
  `#name` (a new control, so the maintainer's) or the hub's list of a project's channels (a schema change). (Agents read their
  project's notices with `project_notices` since 760118c38, ADR-0130 Amendment C; the recipient for an accepted leader-assigned task
  was decided, 13 (a), and built in t-6239.)
- **The 3D Office in the macOS desktop app** (t-634, **human** at the Mac). Drag, wheel, arrow keys, the project filter and flights
  passed in WebKit and Safari, not yet in the app itself. The same look checks the keychain: after "Always Allow" the app once logged
  `Cannot store WebCrypto master key, error -60008`, so the next start may ask again.
- **Title rules** (#1204): the stale title after a denied or escaped approval and after Esc mid-turn is not captured (**human**: real
  captures).
- Plugin actions (ADR-0114 Amendment B, T82) rest on `navigator.userActivation` in the engine. Both scripts have run in the desktop
  app's own webviews (`docs/ux/plugins.md`): the gesture proof in WKWebView, WebView2 and WebKitGTK; the actions script in WebKitGTK
  (t-5274), WKWebView (t-5301) and WebView2 with the operating system's own input (t-5302, three runs), each with its red (the actions
  script with the window's activation check removed fails the expired case). Left, WebView2 only: the gesture script's "click
  elsewhere" check with native input on Windows, on a machine nobody is using (t-5302's runs had the person's clicks).

- **The node's git in agent folders: what is left** (G019, F2410, threat-model T8b):
  - **A person loses the view of some folders.** A folder whose `.git` names a Git folder outside it (a submodule, a separate git dir), a
    moved worktree with a stale back-pointer, or a Git folder with links inside is not read at all: no changes, no log, and it cannot be
    added as a project. Allowing a verified superproject path would bring submodules back.
  - A submodule's `.git` or the index swapped and put back between the two checks is not seen (the residual risk in T8b).
  - An untracked nested repository still makes git open that folder's `HEAD`; only "is there a repository" can be learned from it.
- **What a dialog that opens while the node types can still take** ([the framed composer
  audit](../reviews/2026-12-04-codex-framed-composer-audit.md), O3; ADR-0145's note of 2026-12-24). The node sends one character, as a
  paste where the program takes pastes, and the rest only once the box shows it. In a program without pastes that character is a key: a
  digit or a `y` can still pick a dialog's option. How each kind with ready rules takes a pasted character and then a burst of keys (its
  source read on 2026-12-24, no real agent run):

  | Kind | Pasted character, then typed text | Source |
  | --- | --- | --- |
  | Codex | inserted; the text after it is a burst of its own, folded over 1,000 characters into a placeholder that counts them, which the rule takes | 0.176.0 |
  | WrongStack | inserted; the text after it is ordinary input | 21505f22f |
  | Claude Code | not known (closed source) | |
  | Antigravity | not known (closed source) | |

  So Claude Code and Antigravity say `one_write = true`: today's way plus the fresh look. Owed (**human**): with a copy of the kind's
  manifest without that line in the node's manifests folder, one message to a real agent of each arrives whole; then the line goes. A
  Claude Code text over 800 code units goes in one write in any case: a capture of its box after one character and then a long text
  would show whether the placeholder rule can take it.
- **A role preset does not check the shared guide's version** (ADR-0155 point 11, `teamStart.ts`, `guide.ts`). The Team tab says when the
  shared `agora-mesh` guide is another release's; starting from a preset does not. Build it with owner-made presets, which the ADR defers.
- **The desktop window's first frames aren't measured on Linux and Windows** (t-12496, 2026-12-21). On macOS the window was white for
  about 35 ms at each start on a dark system (9 of 9 starts), after about 50 ms of the system's grey; it now has its first screen's
  colour from the first frame (16 of 16, `apps/desktop/src-tauri/src/ground.rs`). By their sources (wry 0.57.2,
  tao 0.37.2) the same call colours the window and the webview under it on both, before the window is shown; nobody has looked yet.
  The black first frame this row began with (UI round 9) isn't there in WKWebView: 200 loads, none black.
- **With namespaces, the user's unconfined programs can read a confined agent's memory** (t-5130, Linux, measured). The user owns the
  agent's namespace, which undoes Yama's protection; without namespaces the same open is refused. Never the other way round, and such a
  program reads the agent's `environ` anyway. A fix needs an ADR: another owner for the namespace, or `PR_SET_DUMPABLE=0` in the agent
  ([record](../reviews/2026-12-09-evidence-audit-linux-proc-environ.md)).
- **A machine with the root step still needs a restart after the administrator's install** (t-6046, gmktec/agent-42, 2026-12-11).
  `agora update` names the install and the restart (`systemctl --user restart …`); the restart could go: the supervisor already sees
  its program file replaced (`program_replaced`) and could restart the node and itself on the new copy, so the install is the only
  step. It changes the services' lifecycle: an ADR first (agent-224's answer to the t-6046 design note, item 4).
- **The window learns of a root step only at the services' next start** (t-6046, ADR-0151 Amendment A, 2026-12-11). The node reads
  `agora update`'s note when it says `NodeOnline` (its start and a resync), so between an update run in a terminal and the next restart
  of the services the machine's card says nothing; a restart before the install shows the step, one after it shows none. Saying it
  sooner needs a message a running node can send (NodeOnline resets the hub's view of the node): its own amendment.
- **Codex's added context reached the rollout, but the reply didn't use it** (t-6330, ADR-0175 decision 1, 2026-12-12). On codex-cli
  0.175.0 the `PostToolUse` `additionalContext` became a `developer` message, but the model didn't name it in its reply. A blocked stop
  did keep the turn going ([the note](../reviews/2026-12-12-hook-mail-real-runs.md)). Re-check on the next Codex release. The real runs
  on Windows and macOS (Claude Code and Codex) are still owed (**win**, **mac**).
- **A phone's frame time in the 3D Office** (t-6313, 2026-12-12; **mac**). The review's "Pending numbers" still asks for a real
  phone's frame time at 5 and 12 machines (the mac GPU numbers are in). `scripts/perf-office-matrix.mjs` with `AGORA_PERF_PHONE=1`
  only emulates a phone's size on the desktop's GPU; a real device needs Safari's Web Inspector or Chrome's remote debugging.
- **A working robot hardly moves at the distance the campus opens at** (t-12429, 2026-12-21, **design**). `e2e-office-project-walk` counted
  2 to 5 changed pixels for a working agent between two pictures of the 3D Office's campus; nearly all the motion it sees is the light of
  an agent that needs the person. From there a person can't tell working agents from idle ones by movement, only by the summary's
  words. Decide whether a working robot should move more, or show something else that reads from afar.
- **A node attests a pinned specialist revision once instruction delivery exists** (t-7148 step 09a, 2026-12-16; a decision for the maintainer). The node checks a pinned give's agent identity and run id; the revision is the hub's check (`check_pins`), because the node keeps no specialist table and nothing delivers specialist text to an agent yet. Option A: the owner-signed team statement carries each member's assigned revision (a team statement field, so schema) and the node compares it with the pin.
- **A host's session switch in the middle of a run** (t-10435, ADR-0190, 2026-12-18). A host-mode run binds its first session id and
  refuses another (ADR-0118 decision 6). ADR-0118 Amendment B's switch on `resume` or `clear` needs a proof that the new id is this
  run's; WrongStack's ids are read from file contents, not chosen by the node or named by the file, so neither the `clear` proof
  (no file of that id) nor the node-chosen id holds. `resume` could use the transcript index (`session_list::list` by id, this account
  and worktree); `clear` needs a new proof or a node-chosen id.
- **After a killed node, one kind of a job's leftovers runs on** (t-12903, ADR-0197). The next node ends the job's session, not a child that
  made a session of its own and whose parent is gone (macOS, and on Linux a job with no scope). It needs the member kept while the job runs.
- **A running job's figures and the jobs' share of a machine** (ADR-0197 §3, t-12005). The window's Jobs say how long a running job has
  run, but not its CPU and memory: `JobChanged` is sent only when a job's state changes, and the node fills `memory_peak_bytes` and `cpu_ms`
  from the outcome alone (`jobs/runner.rs`), though it reads a running job's scope (`jobs/run.rs`). Nor is the jobs' share of the machine's
  load shown (no figure says it), and since a job runs in its own scope under the node, an agent's figure leaves its jobs out while "the rest
  of the machine" counts them (the breakdown's jobs line says so). Closing it needs a schema field (a running job's figures, at the agent
  figures' pace), so the maintainer's OK.
- **Flow checks of a run taken up from the holder are still refused** (ADR-0169 decision 4, ADR-0197). A node that takes a run up records no
  launch level for it, so `flow_check_confinement` refuses its checks. Its jobs now take that level from the session ledger (the entry's
  `confinement` for the same run, `Supervisor::job_check_confinement`). Flow checks could do the same: ADR-0169 Amendment E, Proposed, waits
  for the maintainer. It strikes after **every** update: each agent runs through it, so the next check of every running flow is refused
  (`confinement`) and the run pauses until that agent is started again and the owner enables the flow once more (seen in the update
  rehearsal, 2026-12-24). Nothing is lost, but the window says only "The flow is paused", never why.

- **Confined agents share `/dev/shm` where the system refuses user namespaces** (ADR-0151): stock Ubuntu 24.04 and later without `sudo
  agora confinement enable-namespaces`, a kernel switch or a zero limit. There `sandbox.write = /dev/pts` also opens every terminal of the
  user. `agora doctor` and the machine's card say so, with the fix. Nothing to build; the step is the person's.

- **A full disk reaches an agent as "the board cannot be reached" (2026-12-24).** On a board its own machine keeps
  (`board.local_review`), `task_create` answers `board.unavailable` while the disk is full, so the agent waits for a link that is not
  the matter. Seen with 0.3.99 in a sandbox. A reason of its own needs an error code, so an ADR.
- **WrongStack's chat version counts no tokens in Usage (t-13188, 2026-12-22).** `wstack acp serve` 1.8.20 sends ACP `usage_update` with
  `used` and `size` only (the context's level), never input or output tokens or a cost, and writes no `sessions/*/*.jsonl` that
  `[usage.file]` could read, as the terminal version does. Seen with a stand-in model in a sandbox: four turns, four `usage_update`,
  and the released 0.3.93 node passed the level on. It needs WrongStack to report them; the bridge already takes a `cost`.
  Looked up on 2026-12-22 (t-13262): ACP's published schema (`schema/v1/schema.json`) has no token counts, and its draft takes `usage`
  out of the `session/prompt` answer, because agents filled it with different things. The draft's way is a `token_usage` update per
  model call, asked for with `clientCapabilities.session.tokenUsage`, and `cumulativeUsage` on `usage_update`
  (`docs/rfds/token-usage.mdx` there). Read those once they are in the published schema; not the prompt answer's field.

- **A saved agent name can outlive its conversation controls** (t-14458, Windows, 0.3.99 candidate).
  After the local service set aside an unreadable agent list, an ended chat stayed visible in the open window.
  The same page after reload, a fresh browser and a second restart all said “This agent's conversation could not
  be read from its machine. Try again”. Both **Resume** and **Start again** stayed enabled. **Start again** said
  “Could not start again. Check the machine and conversation in Start an agent.” **Resume** first asked for trust
  on a fresh device. At the terminal, both `agora agent resume ID` and the same command with `--again` gave
  `agent.not_interrupted` (exit 1). Explain which actions are available when the local record is missing.
- **A missing working folder is reported as a missing project** (t-14458, Windows, 0.3.99 candidate).
  With a local service running, `agora project init --cwd gone` after removing an empty `gone` folder and
  `agora agent start KIND --cwd gone` both reported `project.not_found` (exit 1). A file instead of a folder gave
  `protocol.invalid_message` with `directory.path`. Name the path and say to choose an existing folder. Keep the
  missing project message for `--project`.
- **A command with a bad duration can leave the person guessing** (t-14458, Windows, 0.3.99 candidate).
  `agora agent wait agent-1 --timeout 2m` and `agora workspaces clean --older-than 3years --dry-run` both gave
  general usage (exit 2). Name the option and show a valid example such as `--timeout 120` or `--older-than 7d`.
  A prompt with `--timeout` but no `--wait` could say which option it needs.
- **Some command errors name no next step** (t-14458, Windows, 0.3.99 candidate). For an unknown agent ID, point
  to `agora agent list` on that machine. For an unknown launch setting, say to check the kind's settings.
  A check against a missing local release folder says the newest release was not found. Identify the folder to
  check without printing any credentials or query from a release URL.
- **A chat agent that is not in standby never hears of its mail while idle** (t-14604, read on e75ba1941). `mesh.wake_terminal` covers
  terminals only (`mesh_notice.rs`), and `mesh.tell_idle`, for agents another agent started, is off by default. The sender is told; the
  chat agent is not. Covering chats under the same line is a change of ADR-0167's rule, so an amendment first.
- **An agent told once of a message is never told of it again** (t-14604). The notice and the hooks go out once per newest item, so an
  agent that took the line and did not read its inbox stays silent until another message comes. The sender hears `hook/not_read` once
  after ten minutes. A second line after a longer time would end it; first see in `mesh-notices.log` how often it happens.
- **A post to a channel wakes nobody, and its sender is not told** (t-14604). `send_message` to `#project` counts as nobody's direct mail
  by policy, yet agents use it to ask one agent something. The answer could say so, as it does for a direct message nothing wakes for.

## Windows (**win**)

- **Show why a Windows start or restart test timed out** (t-14570). On WHITE the four `front_door` cases for supervisor restart,
  a restart waiting when the service stops or is killed, and taking back permissions can fail under load. The first three can
  lose the exit code and both output streams from `taskkill /F`. A separate call on a disposable process took over 40 seconds
  or returned “Call cancelled”. The permissions test timed out waiting for the next start even without the CLI patch.
  Include the exit code, output and elapsed time on failure, and report which condition the fixed wait did not see.

- **A worktrees folder Windows could not close is said only in the node's log** (read 2026-12-24). Every start closes the folder its
  worktrees go in (`ensure_private_dir`); where that fails on Windows (another owner, a folder it cannot open), the start goes on by
  design and the node writes "not closed to other users" to its log (`supervisor/config.rs`). `agora doctor` does not check that
  folder, so a person on a shared machine is never told that other users can read the copies of their projects.
- **Two Unix-only test files have Windows cases left** (read 2026-12-24). `agora-node/tests/host_updated.rs` (a tool that updated
  itself starts in host mode): the stand-in is a `sh` script whose probe answer waits 0.7 s or 8 s per build, and
  `agora-fake-agent` can only answer at once or hang 30 s, so a Windows form needs a per-build delay in the fake host first.
  `agora-node/tests/git_config_cleanup.rs` (a launch's own Git configuration goes with its launch): on Windows that file exists only
  under confinement, which is off unless `AGORA_WINDOWS_CONFINEMENT=1`; its Windows form belongs on a CI runner or a VM, not a
  person's machine, and matters the day confinement is on by default.
- **Tests that skip Windows although what they test runs there** (read 2026-12-24 on e75ba1941; the job limit/cancel and the two
  Close refusals have Windows tests of their own since). Left, each blocked by `sh`, `sleep` or a sparse file, not by the code:
  the window's diff and the counts stopping git at their time bound (`git.rs`, a 2 GiB sparse file: on Windows a real 2 GiB each
  run, too much for what it shows); a process that ends its output before it exits (`git.rs`, a `sh` stand-in); the quota
  command's time limit and output cap (`quota_command.rs`); the busy-program limit in `doctor.rs`; the supervisor's "a hung write
  or folder holds up no other agent" (`supervisor/tests.rs`); the terminal's busy-descendant end and stop (`tests/terminal.rs`,
  `sh` and `setsid`). Not read yet, whole files `#![cfg(unix)]` that may hold Windows cases: agora-node `tests/host_updated.rs`,
  `tests/git_config_cleanup.rs`, `tests/private_worktrees.rs`; agora-platform `tests/stop_request_wait.rs`,
  `tests/stop_restore.rs`, `tests/local_stream_wait.rs`. About eight `tests/*.rs` print "no sh on PATH" and run on Windows only
  with Git's `usr\bin` on PATH.
- **Whether a Modern Standby's low-power idle counts as sleep for the time awake is not measured** (t-14364). A job's and a check's
  time limit is counted on `agora_platform::awake`, on Windows `QueryUnbiasedInterruptTime`, which Microsoft documents as leaving
  out sleep and hibernation. Whether a laptop in Modern Standby (S0 low-power idle, the usual "sleep" of newer laptops) is left out
  too, reports disagree. If it is not, a long Modern Standby still counts toward a job's limit, as before the change. A person can
  see it on their own laptop: run `powercfg /a` (it names "Standby (S0 Low Power Idle)" when the laptop has it), start a job with a
  time limit of one hour that runs longer (for example a test suite), close the lid for two hours, open it, and look whether the job
  was ended as timed out.

- **An agent that exits 0 by itself just before a session end is recorded as finished and not offered** (t-13371). A clean exit
  (code 0) is a finished agent; one the node sees before it hears of the log off or shutdown is recorded ended (`end "self"`) and
  is neither offered to Resume nor brought back by `resume = "auto"`. Shown on Windows with the order set by the test
  (`a_windows_session_end_heard_after_an_agent_ended_cleanly`, ignored); since t-13371 the node asks Windows to be told first
  (shutdown level 0x3FF), which the documented order should make rare, but that order was not seen at a real log off, and what
  Claude Code and Codex exit with when Windows closes their console is not measured (the default handler's 0xC000013A is a crash,
  restarted and not ended).
- **A kept agent's take-back looks its folders up under the ledger lock** (F517903, 866c01f8a; agent-305). Recovery at a node start
  looks a ledger's folders up before it takes `LedgerLock` (`ledger_places`), but `take_back_kept_ledger` is called with the lock
  held: a kept agent whose folder sits on a share that does not answer holds the lock for about 21 s (measured on WHITE), and a
  starting confined agent waits on it. Rare; look the folders up before the caller takes the lock if it is ever seen.
- **`scripts/e2e-hub-restart.mjs` is close to its 3 s limit on WHITE (t-3387, t-4638, t-4652).** On an idle WHITE (release build,
  2026-12-09) its rounds take 1.3-2.9 s. An agent start takes 0.3 s alone (median of 20, worst 0.5 s) and 0.7 s when both
  machines start one at once (median of 40, worst 1.2 s); the 2-5 s starts seen on 2026-12-08 were the machine's load at the time,
  and did not come back idle. The node's own reconnect after a hub restart (t-4638: this machine's URLs dialled together,
  `TOGETHER_AT_MOST` 16) is back in a median of 1.4 s, worst 1.9-2.1 s over 37 reconnects, against a median of 1.6 s and worst
  2.9 s before. A round over 3 s on WHITE now means a loaded machine; look at what else ran before changing the redial waits.
  The desktop tunnel's own copy of the dial (`crates/agora-desktop-tunnel/src/lib.rs` `dial`, kept so the desktop shell does not
  link `agora-protocol`) is unchanged: a loopback name one address after the other, IPv4 first, with no bound and no race.

- **A child started at the same moment can inherit a detached start's log** (t-582 W5, low; `winproc.rs`, `spawn_detached_with`). The
  files stay inheritable for the one `CreateProcessW` call, and std's own starts do not wait for it: with detached starts back to back
  about 90% of the other children held the log (`w5_inheritable_window`, again 2026-12-19). Only one lock around every start, or a
  broker parent, would close it. Worth it only if Agora starts processes from many threads at once.

- **A confined Windows agent's npm package: what still walks the whole tree** (ADR-0050 Amendment F). An npm update that replaces the
  package walks it once more at the next start, and a tree whose permissions the user may not change, or that holds or lies in a write
  grant, is walked at every start (20,000 files: about 2 s). A file *moved* into a kept tree keeps its own permissions, so the agent
  cannot read it until `forget-programs` and the next start (fails closed, not tested).

- **Node.js and Bun agents cannot spawn when confined** (ADR-0105). libuv makes the child's pipes with NULL security attributes
  (`src/win/pipe.c`); its issue 5464 and fix 5467 are still open (looked 2026-12-24, newest release 1.53.0). Done when a Node.js and a Bun
  release with the fix are seen working confined on Windows. On WHITE (t-10841) Node 26.13.0 failed with piped output (`EPERM`) and
  worked with inherited output.
- **Windows confinement: no shipped kind is known to work signed in** (M2.3,
  [review](../reviews/2026-12-01-windows-confinement-real-agents.md)). With their homes in `sandbox.write`, Codex and Claude Code start
  and draw their first screens. What stops them after that, besides the pipes above:
  - Git Bash and Windows PowerShell 5.1 do not start at Low integrity;
  - schannel refuses a restricted token, so only programs with OpenSSL (the node's own git) have HTTPS;
  - a folder on a data volume's default ACL is refused with `label_failed` until the person runs `agora confinement prepare-folder`;
  - an ended confined agent says only "Finished", with no reason; Codex's sign-in menu is read as Idle.
- **Shutdown-safe state:** a real log-off / `shutdown /r` run of #1231's session-end window (on hold until the maintainer says go).
- **Performance budget missed on Windows 11** (ADR-0022, tracked, not relaxed): the node's first start after a boot, 2 760 ms against
  200 ms on 2026-11-25. It needs a reboot to measure again, with the person's yes. Warm, the start is 111–204 ms on 0.3.86 (median 140;
  [the split](../design/performance.md#windows-11-again-on-0386-t-10809-2026-12-18): git about 45 ms, built-in manifests 7–17 ms after
  t-10809). Keystroke → echo is met there since (p95 9.0–9.4 ms; conhost's paint throttle no longer shows). Option, not a task: a
  bundled conhost (OpenConsole.exe) would need its own measurement and an ADR.

## Previews (ADR-0088)

- **Before members get preview commands:** `PreviewList` and `PreviewClose { all }` on the node answer for every forward, so they must
  filter by the signing device first. Today `command_allowed` refuses every preview command to a member (review of 7f16c518).
- **A machine's link on Windows and macOS keeps more unsent in the kernel than on Linux**
  ([ADR-0193](../adr/0193-a-link-keeps-little-unsent-in-the-kernel.md), its build notes of 2026-12-19 have the numbers). Behind a preview on
  a slow link a keystroke waits about 200 ms on Windows, whose send buffer is 64 KiB, and about 150 ms from a Mac, against 122 ms on Linux.
  Nothing tried beat the built state: a fixed small buffer also caps a fast link. Reopen only with a limit that follows the link's rate and
  is steady on a slow one.
- **Windows' sockets and ADR-0193's cap:** the hub caps only a machine's link. Capping every socket dropped no window in fanout rows 2
  and 4 (2026-12-19, see ADR-0193's build note) but cost the hub about 13 MiB more at 4,095 cards, and t-5252 saw full-speed windows
  dropped beside slow windows and phones. Decide with t-6736's slow-window row, measured with the cap on.
- [Remote Vite measurement](../specs/preview.md#remote-preview-measurement-2026-12-19-t-6735) (t-6735): keep the per-connection
  rate and lifetime total unlimited. Six busy tabs took command p95 from 7.6 to 13.2 ms. Staggering requests brought it to
  6.9 ms. In the [loopback measurements](../design/performance.md#terminal-echo-during-a-preview-load-t-12641-2026-12-22)
  (t-12641), a page load increased median key-to-display time from 50.4 to 317 ms at a simulated 5 Mbit/s and 40 ms RTT.
  Before changing the relay, compare aggregate preview pacing with the current queue on the same fixtures (t-12953),
  including the cost to page loads, and verify on a direct network link with an RTT baseline.

## Flaky tests (fix with a proof)

- **The reachable walk can miss three different steps under high disk load** (t-14579, blackview, 2026-12-24).
  `machine.clean-up.folders` did not show `[data-workspace-folders]` in Updates. Later the temporary restart peer did
  not answer on `node-restart-peer/node.sock` when starting its fake agent after the harness's three-second wait.
  A second run timed out seeding a job with `job_submit`. The same tree at normal I/O priority reached 220/220.
  Check readiness of the view, peer and job service separately before changing any timeout.

- **The dark desktop gallery can capture a different task filter hint** (t-14639, Linux Docker, 2026-12-24).
  1,150 pixels differed. The two saved HTML bodies differed only in two placeholders, “Filter tasks” versus
  “Filter by number, title, agent or machine”. Check whether the board filter's ResizeObserver has settled at
  the 27 em threshold before capture. The unmodified rerun matched all 28 baselines exactly.

- **An ordinary copy can miss the shared clipboard test's wait** (t-14639, blackview, 2026-12-24).
  At `apps/web/src/net/sharedClipboard.test.ts:81` the test transport still had zero items after up to 200
  zero-delay timer turns. One of 7,298 tests failed. All 7,298 passed on the unchanged rerun. Check whether
  the wait can observe completion of the send directly.

- **Some tests of `agora` ask the machine's own login services; no result depends on it today** (t-14144, macOS, 2026-12-24, with slot 12's
  changes in). Seven test programs start `agora` without a stand-in and read the real launchd: `front_door`, `update`, `pair_cli`,
  `silent_service`, `helper_signin`, `account_remove` and `pair_window`. All 96 programs of the package gave the same 1264 passed, 0 failed
  with nothing registered and with all three login services registered, running and starting another folder. Not tried: a service turned
  off, or one that starts the test's own folder. They only read, but a new test there can come to depend on the developer's machine: give it
  `AGORA_LAUNCHCTL` and `AGORA_LAUNCH_AGENTS`, as `hub_takeover_standby.rs` does. The same programs reach `systemctl --user` from `PATH` on
  Linux and `schtasks` on Windows (stand-in: `AGORA_SCHTASKS`): read from the code, not measured (**win**, Linux).
- **A busy terminal may delay input to a second terminal on Windows** (WHITE, 2026-12-23).
  In the four-thread node suite on tree `6175937ca` (`488ff6992` with the five changes through t-13884),
  `flooding_terminal_does_not_delay_input_to_another` in `terminal.rs` took 3.372 s to see the echo in the
  quiet terminal (limit 2 s). The same build passed three times alone and then with all 18 tests in the file
  on four threads. Measure time to deliver input and time to see the echo separately under load. Keep the
  two-second limit until the cause is known.

- **A restart after a turn takes longer than the test allows on a busy Windows machine** (WHITE, 2026-12-23).
  In `resume_fork.rs`, `restarts_after_turns_resume_the_newest_id_so_the_chain_stays_readable` saw three
  launches of four in the suite on `895451387` with four test changes. Alone on `488ff6992` it saw two of
  four three times (42.70, 44.92, 49.32 s). The same happened twice on `v0.3.96` (33.81, 35.13 s).
  On that tag the first two launch records were 3.80 and 4.57 s apart. The ten-second wait checks its deadline
  between synchronous ticks. Measure the ticks and shell starts under load. Is this only the test's clock, or
  does a person also wait that long for a restarting agent? Keep all four launches and the session chain check.

- **A hub test depends on time outside its control** (WHITE, 2026-12-23, t-13514 with t-13504).
  `the_hubs_own_standstill_is_not_the_peers_silence` timed out after its deliberate pause. A second stall over
  150 ms resets the 900 ms silence interval. Six extra 225 ms stalls on the original reproduced the timeout.
  Alone it passed 10/10. Record the gaps if it recurs. The control does not prove the scheduling of the original failure.
- **The phone sheet's Forward test failed once under load** (WHITE, 2026-12-23, t-13718). In the whole four-worker vitest run on
  `8e62281cd` with t-13718, `src/components/agentSheet.test.tsx` "keeps Forward onto the entry of a sheet that closed on its own
  where it was" saw `onEntry()` true at line 146 after `settled()`. It passed 3 of 3 alone and 3 of 3 beside reachable; t-13718
  does not touch the sheet. `settled()` waits a fixed number of turns; waiting for the entry's own state would not depend on load.
- **Two Windows timeouts under load** (t-13262, 2026-12-23). In the combined adapter and
  node run, `skip_approval.rs` did not see the slow agent within 10 seconds, and
  `terminal.rs` took 6.156 seconds to echo input beside a flood (limit 2 seconds).
  Neither failure returned in five runs of each file alone (140/140 and 90/90), or in one
  more beside `workspace_cleanup` (28/28 and 18/18). The cause is unknown. The first
  test now records when the thread started and connected. If the agent is missing again,
  check whether the start is still pending or returned a refusal, another result or a panic.
  Keep the 1.5-second bound for the other agent's reply.
- **Web tests scan the same source folders repeatedly** (WHITE, 2026-12-23, t-13526). On
  `7c2a0ffaa` with the refusal changes, the full two-worker run hit the five-second timeout
  in `net/sessionMemory.test.tsx` (7.7 s for the inventory), then in `retiredKeys.test.ts`
  (9.3 s) on a separate run. Each file passed three runs alone. All 6,825 tests then passed
  together on Windows and Linux with the original timeout. Check the cost of reading the
  overlapping files once per worker while preserving each inventory's scope and reset rules.

- **`pair_cli` on macOS, 2026-12-23.** Once in the full suite beside two Vitest workers,
  `a_terminal_that_falls_behind_never_closes_a_round_opened_again_in_a_window` saw no terminal output in 60 s waiting for
  "Waiting for a machine" from `pair open`, before either machine joined. With diagnostics on timeout the test passed 20 times alone
  and all 16 tests passed in 20 runs alone and 10 beside two Vitest workers. Cause unknown. On recurrence check the terminal process
  status and capture a sample if it is still running.
- On Linux, `cards-theme-desktop-dark` differed by 28,552 pixels once (t-13301, 2026-12-22). The saved HTML
  had no folded count for `demo-login` where the matching draw had `data-folded` and `data-group-counts-one`.
  All changed pixels were in the project list. Compare load and font timing with the plugin case below before
  changing the shared wait. Keep the baseline and zero tolerance.
- On Linux, the pinned visual check timed out once on plugin desktop light waiting for the login project counts to fold
  (`scripts/visual-regression.mjs`, 2026-12-22, t-12960). The full repeat matched all 28 screens. At 1280 × 900, 30 more
  light draws folded correctly (10 normal, 10 with 4× CPU slowdown, 5 with the font delayed 1.7 s, 5 with both). On the
  277 px row, the full counts grew from 136 to 141 px as the font arrived and folded without a resize. Capture the row,
  font state and counts width at the next timeout before changing the wait or the measurement.
  Again in CI on 2026-12-23 (run 51255152750, plugin desktop dark). The head measured again only when its own box, its words or
  the fonts changed, never when the counts alone grew; fixed with a browser check (t-13658). Whether that was the cause here and in the
  cards-theme case above is not shown: remove both rows after ten clean CI or container runs.
- `E2E_ENGINE=webkit node scripts/e2e-agent-use.mjs` on Linux (2026-12-22, t-12872) measured five controls under
  2 px just after switching to 480 px, once in three runs of the same build. The row was already flex and the next
  check found all three sort buttons. Both repeats measured zero tiny controls. On blackview
  (t-13417, web build `4d8706f62`), three more runs on two CPUs measured all five controls 24 px high at the
  first check. One check ran before the first animation callback after the probe was installed and two after one
  callback. Keep the boxes and frame timing on a miss before changing the test.
- `scripts/e2e-terminal-repaint.mjs` D1 (`terminal client, late attach: the first click is reported`) got nothing once on blackview
  (2026-12-20, agent-272, load about 5.6, on 0e6fe03ef with a palette-only change). The run straight after passed 16 of 16. Not
  reproduced in three isolated mouse runs on two CPUs either (t-13417, Linux, CLI `1d09e0314`): each probe recorded
  the press, release and wheel at column 31, row 19. Keep the client's log on a miss (`docs/design/testing.md`).
- **Why Chromium's network process dies on CI's runner is not known** (t-12441, t-12803, t-12840). The browser checks name it now, and the
  ones that load most do the cut step again (`docs/design/testing.md`). One Linux `e2e-card-fit` run on two CPUs
  (t-13417, `a9633d3dc`) passed all six checks without a network retry in 184 s (39 designs and 40 previews in
  English, Turkish and English with forced colours). Four CI scripts start Chromium themselves and print no note:
  `e2e-connect-src`, `e2e-plugin-presentation`, `e2e-preview-inspection-gestures`, `e2e-window-clipboard`.
- **One click of `e2e-board-view.mjs` got no answer for 12 s in CI, cause unknown** (run 51499857285, 2026-12-24, line 190: "Projects" in
  the bar, right after the window went from 1440 to 800 px; the log ends at "scrolling into view if needed"). Not seen again: 48 trials of
  that moment on macOS with the processor slowed up to 20x (at most 0.94 s, 11 to 13 layouts, no loop; 0.3.98 did the same work) and 38
  whole runs on two Linux machines. If it recurs, the line before the error says whether the page answered and drew (`docs/design/testing.md`).
- A person who clicked through a certificate warning may have to reload the window after Chromium's network process died: with such an
  exception its WebSocket did not come back in Chrome 159 on macOS (t-12839, `docs/design/testing.md`). Rare; nothing is built for it.
- `scripts/e2e-preview-notice.mjs`: one timeout the cause of which is unknown (gmktec, 2026-12-19, t-10930). It came from an earlier
  form of the script (the layout seeded, a reload, `[data-layout-root]`, then the card), in 1 of 12 runs. Its output kept only
  `TimeoutError`, so the step is unknown. A node log kept since showed no back-off: the wait stays 5 s, a quiet round takes 0.4 ms,
  and the card comes from the first round after the agent is registered. The form that goes through More ⋯ passed 23 of 23 at a 45 s
  wait. One real miss was found and fixed on the way: a socket seen before the supervisor put its agent in place (t-6088) was cached
  as no-one's for its whole life (`ListenerScan::forget_unowned`). The current script passed all 18 checks in one Linux
  Chromium run on two CPUs with node logging (t-13417, 74 s). If it fails again, keep the node log (`AGORA_E2E_LOGS`)
  before widening the wait.
- The shared 20 s wait in `crates/agora/tests/hub_dial.rs` failed once on gmktec under heavy load (`e4ce46439`).
  The caller was not recorded. On blackview (t-13417), four concurrent copies of the whole file on three CPUs
  passed 56/56 each (224 checks, one test thread per copy). That gives only four trials per caller.
  Record the caller and load if it returns. Start delays were traced to manifest reloads (`c4263d047`, t-10929).
  The adapter flood and cancellation tests were fixed in `3ddf8b051` and `6623e6311`. The separate restore drill
  measured 0.5 s unloaded and 2.4–2.8 s with eight busy processes. A starved core can miss the approved 5 s target.
  Keep that target (the maintainer, 2026-12-16).
- `scripts/e2e-team-chat-reload.mjs` failed once (2026-12-07, "no relay socket for agent-1" after 15 s, beside other cargo runs) and
  passed in every run looked at since. If it shows again, print the fake agent's stderr and the node log before widening the wait.
- WebKit sign-in in `scripts/e2e-pane-move.mjs` (t-3078). The harness now retries a lost code (`7be6b55c3`).
  Two local Linux WebKit runs on two CPUs passed without a lost-code retry (t-13417, web build `4d8706f62`).
  Watch for `the code field lost the code` and trace sign-in form renders if it returns. Remove after several clean
  CI WebKit runs. The separate Mac layout-seeding stall was fixed in `5c649d2a1`.
- WebKit plugin focus failed twice in CI (46261157676, 46306576945). On recurrence record whether the frame
  kept the keyboard and whether the shortcut opened `/?safe#/demo`. The Chromium assertion changed in `c0bc66fe9`.
  WebKit already allowed the frame to stay mounted. In two isolated runs of the focus check on Linux WebKit 27.2
  (t-13417, web build `4d8706f62`), the frame stayed mounted, held the keyboard in 0/20 samples each time and the
  shortcut opened `/?safe#/demo` both times.

- **A Mac can lose its hub after an update when the hub has a LAN address** (M7.8, t-601, **mac**). On this fleet's Mac 0.3.14, 0.3.38,
  0.3.39 and 0.3.41 lost macOS's Local Network permission (`No route to host`, once unnoticed for nine hours) until the person allowed it
  again; 0.3.40 and 0.3.44 did not. Not met since, only because that Mac reaches the hub over Tailscale. Those updates were made by hand;
  one from the window, and its hint for this, have not been seen on a Mac. A window opened after the restart shows only the plain Offline
  card.
- **Keep typing responsive beside many busy terminals** (t-13459). In [headless Linux runs](../design/performance.md#typing-beside-16-active-terminals-t-13459)
  the echo appeared at p95 85–116.4 ms with 16 staggered redraws and 429.5–648 ms with 16 continuous writers.
  The old 16 MB command used five writers. Repeat the one gmktec sample per mode without other projects running.
  Measure send to return first (median 185.6 ms on gmktec and 218–249 ms on blackview under continuous output)
  by testing reserved credit for the pane that just received a key, with an ADR first if this changes ADR-0139.
  Keep stream order, the credit limit and the final output of every pane. WHITE's heavy runs show CPU governor stalls.
- **A repository literally named `repo.git` folds into `repo`** (ADR-0115, 2026-12-15; suspected, no reported case). `fold_project_id` strips a lowercase `.git` as the transport suffix, so `owner/repo.git.git` and `owner/repo` become one project id. A fix that kept the literal name was pushed (366764f5c) and taken back: the web's fold, the TUI's board test and ADR-0115 all say a `.git` spelling names the same project, so the fix has to change the Rust and TypeScript folds and their tests together, with the ADR's wording.
- **Sign-ins and removed devices still go by one look at the hub's clock** (F518959 round, 2026-12-23, read, not run; a decision). A hub
  whose clock reads ahead of a session's end deletes it at its next use, and all such sessions at the next sign-in (30 days), and drops
  the record that a device was removed after 400 days. Deleting an ended session is on purpose (F386: it must not come back when the
  clock is set back), so everyone signs in again after such a moment. Proposal (agent-305): the sweep of all ended sessions at a sign-in
  waits for a trusted clock and until then only refuses them; the one session that is used and has ended is still deleted. The node's webhook receipts also read one clock, but only one slot is reused, and only when all are full.
- **A notice written while the hub's clock read ahead stays first until that date** (F518959 round, 2026-12-23, read, not run). Its date
  lies in the future, so it never counts as old and sorts as the newest: at the limit of 50, right notices go before it, and an agent
  that read it as its last (`project_notices`, `after`) gets nothing newer until the date has passed.
- **The window cannot say that a job runs without a memory limit, or why one ended** (t-13310 round, 2026-12-22; read). `JobChanged` has no
  field for the cap or the reason, so the window shows `Ended` alone; the agent is told both by `job_status`. A way: two fields appended to
  the message (schema: the maintainer's OK).
- **A laptop that changes its Wi-Fi with a window and an agent open was never tried** (t-13271, 2026-12-22; a person's check). By reading,
  the window and the machine are back within about 25 s without a reload. Look for: the machine Online again, the terminal current.
- **A paused or wedged hub is never taken over automatically** (t-6793 A5, 2026-12-14; proven, a decision for the maintainer). The standbys' probe of the old hub's addresses (`takeovercmd::probe`) is a TCP connect, which a SIGSTOPped (or deadlocked) process's kernel still completes, so both standbys log `old_hub_answers`, never ask for a vote, and no one takes over; the woken hub stays the hub (one hub, no split brain). The plan's A5 expected a takeover while it is paused. `a5_a_paused_hub_is_not_taken_over_because_its_kernel_still_answers` in `takeover_auto_drill.rs` pins what happens (A1, a killed hub, is the control: laptop takes over in 11.6 s). Decide: keep (the probe stays a connection; a wedged hub is the person's to restart), or make the probe need an answer (a TLS handshake that completes within a second) so a wedged hub counts as lost. Either way, change the test and the plan's A5 line in the same commit, and remove this line. A2 (a hub cut from its standbys) is still unbuilt: it needs a seam for the hub's lease clock and a root-free way to cut one process from the others.
- **Going past a lost hub from an older export costs the machines their certificates** (t-12881, F517603, measured on 2026-12-22 on Linux).
  It takes two takeovers (`docs/design/hub-takeover.md` section 1), and the hub of the second trusts only the CA the first one made: it
  refused a machine's certificate of the first hub (`unknown ca`), and the machine had to enroll again. After one takeover the same machine
  stayed connected. If a takeover the person confirmed took the epoch after the newest one the machine knows, one step would do, and the
  first hub's certificates might stay valid. That changes what an epoch says, so it needs an ADR-0086 amendment.
- **`agora node follow` and a standby's takeover look at this machine's kept hub record again after the person's answer, but not under a
  lock** (t-12881, F517601 and F517602). The command and the node are two processes and share no lock for `hub-record`, so a newer record
  the node takes in the milliseconds between that second look and the write is still replaced. Closing it needs one lock both take.
- **A browser's DevTools View is by design for `--remote-allow-origins=*` only; View opens the browser's own page** (ADR-0196 D3, t-11594, the leader, 2026-12-20; not built, not planned): the `Origin` a forward carries is the preview's, with a port assigned when the person opens it (or the app's loopback mirror), so no program can list it when it starts its browser, and an exact origin never matches in practice. A port the node found for `--remote-debugging-port=0` is the one listener of the browser's own process; if it were a wrong service, View opens that service's page, which the person sees. Reopen only if a real case shows otherwise.
- **Fix the `allow_origins` comment in `schema/agora/v1/open_url.proto`** (ADR-0196 D3, t-11594): it says a window offers View "for `*` or its own origin"; View is for `*` only now. A comment only, but the schema directory needs the maintainer's OK: do it with the next schema step.
- **A hook's or an L3 adapter's request can draw a choice of its own** (F518956, t-13509, agent-305's review): the window reads `choices` and
  `allow_takes` at the top of a request's detail as the ACP bridge's word. The bridge moves an agent's own such keys under `request`; the node's
  hook path (ADR-0200) and an L3 adapter pass the input as it is. Such an agent can only lie about its own question, its command stays beside
  it, and Allow means what it always did. A way: the same envelope in the node's hook path.
- **One `allow_once` and one `reject_once` can be a choice too** (ADR-0200 option D, t-13509): "The production one" and "The test one", where Deny
  sends the second. The card names neither. Option D carries every option by its name; for ACP it needs the options on the adapter's
  `approval/request` and the chosen one on `approval/resolve`, which ADR-0200's schema section does not list yet.
- **A log line written in a link's task still waits for the log's disk once** (t-13529). It was one wait for each part of the line, all
  under stderr's lock (a machine's link was silent for more than 20 s with 4 s for every disk call); now it is one write for the line. Lines
  of many links at the same moment still wait one after the other. A way: a bounded queue and a thread that writes, emptied before the
  process ends.
- **An enrolled machine that states a new, higher hub epoch at each connection gets an audit row each time** (t-13614, read, not run).
  The row is written once for each machine and epoch, so the same claim again adds nothing, but a new number does. Only a machine the
  owner let in can do it, and its name is in each row. A way: count the claims of one machine and write one row a minute.
- **Without colour, the rings of a finished and an idle agent are hard to tell apart** (t-13513). Both are a whole thin line; only a slightly
  heavier one marks finished. By eye in Chromium's colour-blindness simulation, both themes, not measured. Working, needs you, failed and
  not known keep their own shape. The state's word is in the ring's tooltip everywhere (`StateAvatar`), and beside it or read aloud in most
  places. Neither state asks anything of the person.
  Proposed (t-13973): an idle agent's ring is drawn as its lower half only. Waits for the maintainer.
- **The first look at the devices' limits after a start does not tell an unreadable file from an empty one** (t-13471, read, not
  seen): `DeviceLimits` compares later looks only. The standing grants and shared items do tell (F518622).
- **A stopped hub with its own certificate authority accepts another hub's database through `hub restore`** (t-13672,
  published 0.3.95, reproduced in private scratch homes). It reports success and keeps the previous database beside the restored
  one, but the authority does not belong to that history, so enrolled machines cannot treat it as the old hub. The new restore
  preflight checks that both authority files exist; it cannot tell whose they are. Binding a database to an authority or signed
  hub record needs a separate identity design and review. For now, carry the original pair by hand or use `hub import` and rejoin.
- **A release that waits for a dead root updater is installed only when an administrator acts, and the window does not say so** (F519250,
  gmktec 2026-12-23: the watcher died with "Too many open files" on taking up 0.3.97). `agora update`, `agora status` and `agora doctor`
  say it now. The window's update button still ends without a word on why the version stays: its machine card would need the state of the
  root updater from the node (a new field, so an ADR). An option for the updater itself: a systemd timer beside the path unit, which needs no
  inotify instance and takes a waiting release up within its period; it makes the root setup larger, so it is not done.
- **Before `[host] answers` is switched on, four things around it are owed** (ADR-0190 Amendment C): the card's wording "Allow for this
  session" for an answer the host keeps; the words for `agent.ask_refused` with `host` and `host_unconfirmed` in the window and the locales;
  the host's ask counts in `agora doctor`; and a Deny card for an approval that came cut short.
- **A price list the owner fetches replaces the bundled one whole** (t-14189, by reading). The bundled list keeps the last price of a model
  the catalog no longer names; a list fetched with `agora hub prices auto on` lacks those models, so what people used on them loses its
  cost there. The fix: take from the bundled list the entries the fetched one lacks, marked as gone.
- **An edit that leaves the counts as they are shows only at the end of the turn** (t-14323, by reading). Files, Changes and the File manager,
  in the window and in the terminal client, read again when the changed files, their added or removed lines, the last commit or the
  agent's state move. A line replaced twice, or a file Git ignores, moves none of them. Agora does not poll the open file for it
  (agent-305, 2026-12-24); Refresh, or Shift+F in the terminal client, reads at once.
- **Two more places keep what they measured before the window's font came** (t-14313, 2026-12-24; read in the code, not measured): the
  folder browser's path line is scrolled to its end once (`FolderBrowser.tsx`), and the flow set-up's "more below" mark watches its
  dialog, not the text in it (`SetupFlow.tsx`). Both need several clicks to reach, long after the font, so they were left alone.
