# Follow-ups (from 2026-11-26)

Small leftovers, suspected bugs and flakes that used to be GitHub issues. From 2026-11-26 the repository keeps no open issues or pull
requests: work lands on `main`, and what is left is listed here or in the [roadmap](roadmap.md). An item is removed in the commit that
fixes it; one that needs a decision says **decision**, one that needs another machine says **win** or **mac**.

Sources: #1150 (the low-priority list from the 2026-11-23 reviews onward), #1125 and #895, all closed with a link here.

## Bugs and design gaps

- **An offline chat draft was empty once after a language change and reload** (t-13925, macOS, 0.3.97).
  In the [two-machine check](../reviews/2026-12-23-offline-machine.md), later drafts survived the same steps.
  On 246c45656 all 20 Chrome trials kept the text with the same agent offline, switching between English and Turkish.
  The last key preceded reload by 4.6–9.2 ms in ten trials and 2006–2011.1 ms in ten. If it recurs, check the agent
  and the draft handling changes by agent-169 and agent-313 before attributing the loss to reload.
- **A handoff the other machine refuses says that machine is offline** (t-14036, read, not built). `board_for_node` in
  `crates/agora-hub/src/server/node_calls.rs` answers every refusal of the receiver's machine with `node.offline`, also when the
  machine is online and, for instance, the receiver's inbox has no room (`mesh.rate_limited`). The task goes back to the giver as it
  should; only the reason is wrong. A way: pass the machine's own code on where the giver can act on it, and add it to the list of codes
  in [mesh-tools.md](../specs/mesh-tools.md) that reach the agent.
- **A full inbox has no words of its own** (t-14036, **decision**: a new error code). A post refused because the receiver's inbox has no
  room says `mesh.rate_limited` ("too many messages"), so the sender waits a minute for something that a minute does not change.
- **The takeover drill leaves its standby supervisor running** (seen 2026-12-23 on blackview, not looked into). After the test
  `a2_a_hub_cut_off_stops_serving_before_a_standby_may_ask_and_serves_again_when_healed` (`crates/agora/tests/takeover_auto_drill.rs`) the
  standby's `agora supervise` process was still there. Its cleanup should end it, also when the test fails.
- **A kept chat agent's queued prompts end with the node that held them** (F519067, run in `hold_node_pipes.rs`
  `a_prompt_queued_behind_a_kept_agents_turn_over_its_nodes_restart`). Over a plain update the holder keeps the agent alive, but the
  next node does not hold the earlier node's queue: a prompt waiting behind the turn is dropped with its words and "Send again", never
  sent by itself. Keeping the queue over a node's restart (seconds, the agent alive) needs its order and "never sent twice" designed
  first; until then the person decides with "Send again" (agent-305, 2026-12-23).
- **A queued task prompt over a node's restart on a hub's shared board: not run** (F519067). On a board the node keeps
  (`board.local_review`) the task is open again and its prompt is never sent (`hold_node_pipes.rs`
  `a_dispatched_task_queued_behind_a_kept_agents_turn_over_its_nodes_restart`); whether a shared board's claim stays with the kept agent
  that never saw the prompt was not run (that rig has no hub).
- **One plan account on two machines splits into two Usage cards at each reset** (t-13705, run in `usageKnownDay.test.ts`, not
  built). A fold by readings (ADR-0156 Amendment A) lasts only while both machines hold a fresh reading of a shared window, so right
  after the window resets the card separates until both report again. A way, to decide first: keep a fold made by readings for one
  window's length after the reset while no reading contradicts it (docs/reviews/2026-12-23-usage-and-history.md, "Seen").
- **A spawn-record row whose process cannot be read stays over many starts** (t-14062). A row whose number now belongs to a process the
  node may not read (seen as possible on Windows: a process of another user) is kept for the next start, and again there. A row written
  in another boot is surely gone, but nothing tells the node the present boot cheaply on Windows and macOS (`ProcessIdentity.boot` is
  empty there). It costs one refused look at each start; nothing is ended by mistake.
- **Shared items and jobs still compare a process's name** (t-14062). `shared_items.rs` takes a kept server whose program changed its
  name in place for ended (`process_still_running`), so a second instance may start beside it; `jobs/left.rs` and `jobs/run.rs` read the
  name moments before they compare it, a narrow race. Waits for [ADR-0060 Amendment E](../adr/0060-agent-session-ledger-and-resume.md).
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
- **Two web timing tests fail under load** (t-13602). In a whole vitest run with three workers on WHITE, `src/net/fleetMap.test.ts`
  "lays out 100 agents quickly" took 5.1 ms against its 4 ms limit, and `src/net/markdown.test.ts` "reads a long line of spaces in
  linear time" took 235 ms against 200. Both are green run alone. A limit measured against a baseline taken in the same run, or a
  count of steps instead of time, would not depend on the machine's load.
- **The window's size is at 98.3 % of its budget** (measured by agent-313 for 0.3.96). The next larger change will meet the size check. Do
  not raise the budget for it: first look at what loads at the start and could load later (t-13718 measures that).
- **`mesh_notice` `a_dialog_on_screen_gets_nothing_typed` failed once** (gmktec, 2026-12-23, in the whole agora-node suite): no skipped try
  within 30 s. Green 24 of 24 alone, eight at a time, and in three whole runs of its file side by side. Cause unknown.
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
- **A terminal agent taken up from the holder still cannot ask through Needs you** (ADR-0200 layer 1, ADR-0118 Amendment E's build
  note, t-12359). The take-up writes the hooks file afresh (`extras_for`) with a new ask binding, while the running tool keeps the one
  it read at its launch, so its question is refused `binding` and its own dialog decides, though its state reports come back with
  the token. A fix passes the binding through the holder as the token is, or keeps the launch's binding for the run.
- **Which id Claude Code's hooks report after it moves a running conversation in place is not measured** (t-12337, agent-249).
  The node keeps the held (launch) id for the live run, so if the hooks name the new file's id instead, decision 6 refuses them.
  A person would see the agent's card stuck on a stale state (hook states stop, only the screen speaks) and its stand mail stop,
  until its next resume (which runs under a new id and heals it). On blackview no Claude agent's hook states have reached the hub
  since 12-17/18 (agent-279's count, m-…875); whether that is this or another cause is open. Measure at the next login-change fork:
  the session ledger's `session_mismatch` flag for that run says the hooks named another id.
- **A "Continue one" of a conversation Claude Code moved in place, picked by its launch id, shows only the turns before the move**
  (t-12337, t-12392). The agent's own resume follows the move and its Chat view and last reply read the moved file, but the session
  list offers the launch id's file, which ends at the move; another agent that continues it gets the conversation up to there.
- **A moved conversation whose earlier file is gone shows only the turns since the move** (t-12392, agent-305's S1). The Chat view
  hides the copies in the moved file because the earlier file holds the originals. Claude Code cleans up old session files, and then
  nothing shows those turns; before t-12392 the copies did. Show them as the moved file's own when the earlier file cannot be opened.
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
- **A stand before the first report after a forked take-up is refused** (t-10311, agent-249, 2026-12-18). A run taken up under the id
  its launch wrote down (ADR-0118 Amendment D's t-10311 note) moves the held id at its first report; a Stop-hook stand that names
  that id before any report is still refused (`session`). One refused stand, since state reports come with every turn. If a capture
  ever shows a run whose first contact after a take-up is a stand and that then never reports, add the same `forked` case to
  `stand_facts`, bound to the same launch and with the same token check.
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
- **Code cuts for the Linux binary (ADR-0022 Amendment C, option D)** (t-10866, t-10993, 2026-12-19). The maintainer took option B:
  the Linux limit is 42,000,000 bytes. The published 0.3.87 executable (41,380,600) is 619,400 under it; main at 474c794e4 is about
  41,544,000 (about 456,000 under, some 1.5 releases of the recent growth). t-10993 measured the cuts on that tree (`release-lto`
  unstripped, then `strip`; each figure is the stripped file's change, and the figures do not add up):
  - `Manifest`'s derived TOML reader: with no reader at all the binary is 721,280 smaller; of the removed code 547,399 bytes are the
    reader (`visit_map` alone 226,132), 49,240 toml code only it uses, and 62,725 `validate` and other manifest code a replacement still
    needs. So at most about 650,000, less what a hand-written reader over toml's `Table` costs (not measured). Each type is read once:
    nothing is duplicated.
  - `prost`: 3,043,184 bytes, of which 1,601,828 are copies under one name at different addresses, but most are not byte-identical.
    Sharing generics across crates (`-Zshare-generics`, nightly only, measured not proposed) saves 651,776 for the whole program; no
    stable code lever for `prost` alone was measured (non-generic per-message wrappers would be a large refactor).
  - The largest closure of `Node::start_inner` (`{closure#76}`, the `agora-supervise` loop, 131,129 bytes) is needed code inlined once:
    moving it out moves the bytes. Estimated, not built.
  - The stable sort in `LocalBoards::handover_rows` (22,898 bytes; preserve the order of tied rows) is not measured.

- **The linker's identical-code folding for the Linux binary** (t-10993, 2026-12-19; a build setting, so a decision of its own, not
  option D). `-C link-arg=-Wl,--icf=all` with rust-lld (stable) makes the 474c794e4 `release-lto` binary 738,560 smaller (`.text`
  567,632, unwind tables 170,840): it folds 550 KB of identical code, 203 KB of it `prost`. `--icf=safe` folds nothing (byte-identical:
  rustc gives the linker no address-significance tables). Two risks are unmeasured: performance, and code (ours, a dependency's or
  linked C) that relies on two functions having different addresses. Linux only (LLD). An unverified lead beside it: rustc is believed to
  share generics by default at `opt-level` `s`/`z` (not checked here), so a package-level `s` on the protocol-heavy crates may be a stable form of the shared
  generics above; it needs a build before anyone claims it.

- **The window's start path: two splits priced, neither taken** (t-10969, 2026-12-19; the leader: record, not now). The cached first load
  at CPU ×4 is 243 to 248 ms against 500 ([numbers](../design/performance.md#which-load-is-the-cached-first-load-t-10969-2026-12-19)),
  and the first reload after a release, on which V8 writes its code cache (~40 ms per MB of start-path script at ×4: index 26 ms,
  `windowMain` 44, `teamActions` 50), is about 400 to 430 ms. Two splits would make both smaller:
  - **P1, the protocol after the first paint.** `teamActions` (1,116 KiB) is 1,055 KiB of generated protocol (`src/gen/agora.js`,
    already without verify or convert, `encode` pruned to what is sent). Loading it behind the shell's first paint, through one loader
    for the 11 files that import it, would save about 50 ms of the first reload and 20 to 30 ms of every cached load (its own set-up is
    17 to 20 ms). The connection then starts after the paint, so live data comes no sooner. About 2 to 3 days; estimated, not measured.
  - **P2, the screens a start never draws, behind `React.lazy`.** About 300 KiB of `windowMain` (1,077 KiB): Phone 31 KiB, CardThemes
    29, FleetConsole 19, ThemeEditor 18, NetworkView 18, SharedSettings 16, FileManager 16, FleetMap 14, PluginsDialog 13,
    CatalogGallery 13, PackDialogs 12, the settings pages and the install and update dialogs. Estimated at about 12 ms of the first
    reload and 5 to 10 ms of a cached load; about a day, with a visual check of each one's loading moment. Polish, one screen at a time.

- **Linux root updater: a stopped run's claimed submission waits for an administrator** (t-8317 review, ADR-0151 Amendment B,
  2026-12-18). A run that systemd stops after renaming `ready` to `processing` leaves the claim, and every later `agora update` is
  refused as busy until an administrator starts `agora-root-step.service` or the machine restarts (doctor says so). Letting the
  account withdraw a claimed submission once the applying phase has expired would need an Amendment B change and a root-side read
  of the pending record; decide before building it.
- **xterm still measures an uncommon character once per font in a document** (t-10970, 2026-12-19). `apps/web/src/terminal/widthCache.ts` fills each
  terminal's width cache in one layout for 254 common characters and variants through xterm 6.0.0's private fields (`widthCache.test.ts` pins them).
  Any other character is still measured alone the first time a terminal with that font draws it in the document, which forces the page's style (5 to 10 ms while
  other panes redraw). Upstream, a batch measure or one cache shared by a page's terminals (xterm's own FIXME in `WidthCache.ts`) would
  cover every character and let `widthCache.ts` go; propose it to xterm.js, and drop ours when an xterm release has it.
  Since t-12075 the terminals of a page that share a font take the widths the first one measured (a page-wide map keyed by the
  font, sizes, weights, spacing and pixel ratio; nothing kept or copied while the fonts load). Since t-12085 the map is one per
  document, and a character outside the 254 is measured alone once a document (by the first terminal of its font that draws it): the
  others of that font take its width, and a refill measures it with the 254 in one layout. That first lone measure stays; upstream's batch
  measure would remove it.
- **Web bundle: two more cuts, both decided against for now** (t-7222, 2026-12-15, **decision**).
  The first cut (85b22fce6, `apps/web/pruneEncode.ts`) freed 17.8 kB of the embedded dist. Measured on 157c11783, the rest of the 40 kB
  goal needs two changes the maintainer rejected for now: (a) take the Gallery and Catalog pages (`#/gallery`, `#/catalog`;
  `screens.tsx` Gallery, `gallery/CatalogGallery.tsx`) out of release builds, 14.3 kB embedded and window gzip; the Docker visual
  regression builds from them, so a release-only exclusion needs a second build mode in `scripts/screenshots-*`; (b) replace
  `Event.encode` in `net/view.ts` `holdEarly` (the early-held byte bound that mirrors the hub's) with the frame's real length, about 9 kB,
  but it changes that bound. Lazy-loading frees nothing: `check-web-size` counts every file of dist. Also measured and not worth it:
  dropping `create` (287 B), re-encoding `oak.webp` (13 kB, visible grain), unused CSS (about 3 kB), unused locale keys (about
  3.5 kB a language; most keys are built from a prefix). The limit can be raised when a feature needs it.
- **Web bundle: the sign-in entry is over its budget, counted with what it imports** (2026-12-23, **waits for the maintainer**).
  `scripts/check-web-size.mjs` measures the entry as its one file: 199,774 of 207,000 gzip on dfa45df57. The bundler splits seven chunks
  out of it that the sign-in screen loads too (React's runtime, the English words, the icons and four more), 217,068 bytes in all, and
  the check counts them with the window (763,803 of 776,000, of which 746,509 are the window's own). The sum, 963,577, is within the
  session's 987,000. A check that counts the entry with its chunks, with the sign-in and window budgets moved to 220,000 and 767,000
  (sum unchanged), waits for the maintainer's word; until then a change of the chunk graph moves bytes between the two budgets
  unseen (moving the gallery out of the window was measured that day: +2.3 kB in all, read as the window 113 % full; dropped).
- **Web timing through the browser harness is not the product's** (2026-12-23). `scripts/browser-harness.mjs` gives the hub `--web DIR`,
  served raw: a first load at 200 ms and 1 Mbit took 35 s there and 9.3 s through the embedded window (1,075,584 bytes over the wire,
  everything gzip, assets kept for a year). Its hub's certificate is self-signed, and Chromium keeps no HTTP cache for an origin with a
  certificate error, so a second load cannot be measured there either. A timing script that needs the product's numbers starts the
  hub without `--web`, on a binary whose window is embedded, and a second load needs a certificate the browser trusts.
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
- **A takeover vote's request may reach nobody on the LAN (t-10660, macOS 27.2.1, 2026-12-18):** the request goes out as the limited broadcast
  (255.255.255.255) and, per address, the network's directed broadcast ([targets](../../crates/agora/src/joincmd.rs#L107-L124)). On a Mac a
  process without the Local Network permission, such as a node or hub run by launchd, is refused the limited broadcast (`No route to host`,
  OS error 65) with any socket binding, `IP_BOUND_IF` included, while the directed broadcast of a LAN address gets through. A machine whose only
  IPv4 address is a Tailscale `/32` has no directed broadcast either: its request reaches no member on the LAN, they count as not answering,
  and the person sees a round that finds only the machine's own vote (no majority, so no takeover) although the others are up. No fix yet: a
  way is to send to the members' known addresses (the item above) when the broadcast paths give nothing.
- **`agora hub takeover --accept-unknown-lag` goes once every supported hub sends its head** (ADR-0086 Amendment D item 5, t-2320,
  2026-12-05): F2403 is fixed for a standby following a hub of this build (the head comes on the stream, the lag is known); a copy
  kept against an older hub still has the interim and needs the flag. Remove the flag, its audit row and its words once the oldest
  supported hub offers `hub.replica.head.v1`.
- **Which starts still fork and briefly inherit descriptors** (agent-86, 2026-12-04; t-2936, 2026-12-06,
  measured on blackview). A spawn with a `pre_exec` forks, and the child holds copies of every descriptor of the node, flock'd locks
  and files open for writing included, until it execs: 3.0 ms median, 6.6 ms p99 at the live node's size today (49 MB resident, 51
  threads), 6 to 7 ms and 12 ms at 120 MB, against 0.15 to 0.25 ms for std's `posix_spawn`, which copies no memory. t-2936 moved off
  the fork what forked for no step of its own: the Codex probe at each Codex start (a bare name with a `PATH` of its own;
  `agora_platform::command`), and `detach`'s descriptor loop (one `close_range`). On Linux a node now starts the terminal agents it
  starts itself (when it has no holder) through `agora start-step` from its own image
  ([ADR-0160](../adr/0160-a-confined-agent-starts-without-forking-the-node.md) option (c), steps 1 to 3, t-3343), which copies no
  memory, and its adapters, confined or not, the same way (step 4), and its flow checks (step 4c, t-10811: measured on gmktec at
  the node's shape, 8.9 ms median through a fork, with another thread's mapping stalled 2.9 ms at p99, against 2.6 ms and 0.05 ms
  through the step; 25 ms against 2.6 at 120 MiB). What still forks: the holder's own starts and its own start (a 3 MiB process,
  1.4 ms), a terminal, adapter or flow-check start on macOS, and update/doctor's tests.
  On macOS (t-4600, measured on the Mac 2026-12-08, the live node's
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
- **A process a node killed mid-start may outlive it unrecorded, in one instant, on macOS and on Linux without the start step**
  (t-6088, narrowed by t-6465 and t-10976, 2026-12-19). Every terminal spawn is written down before it is answered (`spawn_record`), and
  the next start adopts or ends what it names. On Linux the node's own starts go through the start step, which runs nothing before the
  node wrote the row and sent its plan, so there is no such instant; Windows' own starts end with the node (its job object), and a
  start through the holder is ended at take-up when it cannot be adopted. Left: a node's own start on macOS, and on Linux without the
  step (a test build), where a kill between the spawn's return and the row's write (about 0.1 ms since t-10976's write without syncs)
  leaves one unrecorded. Closing it there means a gate in the fork's `pre_exec`: `std`'s spawn returns only once the child ran its
  program, so the child would send its own pid on a second pipe to a gate thread, which writes the row and lets it go on. That is more
  unsafe code than the instant calls for now (agent-249, 2026-12-19); an environment scan was refused (it reads unrelated programs'
  secrets, and the marker is inherited).
  Measured on macOS (t-10984, 2026-12-19): `KERN_PROCARGS2` reads the argument and environment block of every one of the user's own
  processes (604 of 604 here), so the scan would work, but a plain byte match for the marker also hits shells whose command line holds the
  text (it has to read the environment part only), and it reads every other program's secrets at each node start: still refused
  (agent-249, the leader). The fork-path gate above stays the way, if the instant is ever to be closed.
- **A terminal agent started in a folder still spawns under the node's supervisor lock** (t-5903, t-6088, t-10623, 2026-12-18). Every
  adapter agent's start, resume, restart and stop, and a terminal agent's AgentStart, resume and restart, run their process's start
  or end without the lock since t-6088 (A, B1–B3b, B1b, B1c). A terminal agent's AgentLaunch and a terminal helper an agent starts
  still spawn under it (about 3 ms); moving them would carry the start's picked conversation (`next_session`, `refuse_held`), a reused
  id and a prompt's room to the put-back, which the numbers do not call for now. A launch in a separate worktree makes that worktree
  without the lock since t-10623 (it held the lock 27–28 ms, now 4 ms;
  [numbers](../design/performance.md#terminal-fanout-and-the-nodes-terminal-pipeline-many-panes-and-slow-windows-t-5867-2026-12-10)).
  Re-measure if a terminal agent's launch becomes frequent (an agent starting helpers in a loop). Since t-10623 a helper in a separate
  worktree becomes visible about 25 ms later after its asker's `MAX_HELPERS` check (made before the lock, as before), so a burst of
  such starts from one asker may pass that limit by a little more than before (agent-42's read); count starting helpers there if it
  shows.
  On a slow disk (2026-12-23, gmktec, release build of e88880fa8, a scratch node with one agent, four starts from the command line,
  `agora agent list` asked all the time, since it takes the lock): with 300 ms for every `fsync` a start took 1.3–2.0 s and the list never
  more than 6 ms, so the lock is not held over a sync. With 300 ms for every write, create and rename too, the list waited once in each
  start, 1.8–2.7 s (two runs, the longest 2.7 s in both). By the calls seen, not by a stack: the start's own lines in `events.log` (four a
  start) and the endpoint's lock file. A plain write waits like that only when the kernel holds writers back. Not measured: a start
  in a separate worktree and a helper an agent starts.
- **Hub delivery to 50 windows: what t-4538 left** (t-803, t-4538, t-5189, 2026-12-09). Since t-4538, no window drops in the six
  t-803 rows on a quiet gmktec ([numbers](../design/performance.md#windows-read-the-boards-adoption-without-the-hubs-lock-t-4538-2026-12-09)).
  A 30-minute soak and slow windows were measured in t-5189 and need nothing
  ([numbers](../design/performance.md#what-t-4538-left-the-legacy-windows-memory-and-slow-windows-t-5189-2026-12-09)). On the
  0.3.86 tip (t-10801, [numbers](../design/performance.md#hub-delivery-to-50-windows-on-the-0386-tip-t-10801-2026-12-18)) no window
  dropped, the rate held and the hub stayed under 175 MiB; the legacy windows' tail (113–349 ms at 4,095 cards) is closed with nothing
  built, as it ends with the pre-0.3.53 clients. Still open:
  - A window that reads slower than the stream is dropped only once the kernel's socket buffers in front of its 1,024-event queue are
    full (about 5.3 MB on Linux), so before that it can be up to that much ÷ its read rate stale: 13–21 s at 256 KiB/s, and for
    minutes when it is only a little slower. The proposal with numbers is written
    ([a smaller send buffer for windows, or an age rule](../design/performance.md#bounding-a-slow-windows-staleness-the-proposal-t-6736-2026-12-13)):
    it recommends a 1 MiB send buffer after one owed measurement (phones and full-speed windows), and says nothing is built until
    agent-224 decides.
    In a [board-only measurement](../design/performance.md#board-freshness-on-a-slow-phone-connection-t-13668-2026-12-23)
    with 40 agents and one task per second, the simulated phone showed all 180 changes within 456 ms on a 1 Mbit/s link
    with 200 ms round trips. The event stream used about 2 kbit/s, so the overloaded case above remains open.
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
  - **The rename is safe for upgrades with one dpkg rule** (agent-1, 2026-12-18, a note, no code). The app's own code already copes:
    `linux::desktop_app_version` finds the installed package under either name (`agora` or `agora-desktop`) by whose file list holds the
    program, the release's `.deb` asset is already named `agora-desktop-linux-amd64.deb`, and `agora update` only names the installer, it
    never runs dpkg. The risk is dpkg's: a machine with the old `agora` package installed and the new `agora-desktop` both own
    `/usr/bin/agora-desktop`, `Agora.desktop` and the icons, so the new package needs `Replaces: agora (<< NEWVER)` (or dpkg refuses to
    overwrite) and `Conflicts: agora (<< NEWVER)` (so `dpkg -i` removes the old one; with only `Breaks`, apt removes it but plain `dpkg -i`
    stops). No `Provides` is needed (nothing depends on the name; there are no maintainer scripts). Test it on a Linux machine: `dpkg -i`
    the old `.deb`, then the new one, and `apt install ./new.deb`.
  - **Today:** left as is (agent-191), since the condition has not happened.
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
  Re-measured on the Mac at 0.3.85 tip, release-lto, headless Chromium (t-10629, 2026-12-18; 40 MB a pane so the floods outlast the keys,
  62 MB/s together): a key's echo is p50 28.2 / p95 45.4 ms with five panes flooding against 33.8 / 36.2 quiet. The wire is not the
  cost: key to the node's output 0.1 / 0.2 ms, output back at the page 0.7 / 7.6 ms (quiet 1.6 / 2.1), and the page's drawing the echo
  25.4 / 39.8 ms (quiet 31.8 / 34.3, the headless frame pacing). Input does not queue behind the other panes' output in the node or the
  hub; no change.
  On gmktec (t-10990, 2026-12-19, ADR-0139 Amendment A's measurement, six panes, five flooding, load 8 to 18, each key matched to its
  echo on a timed hub build): out → back p50 47–70 / p95 119–127 ms, of it 8–12 / 46 until the echo is queued on the hub, 0.5–7.5 /
  29–34 queued there for room, and 32–41 / 56–82 after the hub sent it. Echoes past the credit are therefore not built (the ADR).

- **Board handoffs and members** (narrowed; kept as it is by K21, 2026-12-03): a member now gets the hub board's `HandoffCreated` and `MessagePosted`
  (stamped `producer_id: "hub"`, hub-wide agent keys) when the sender is theirs, and for a handoff when both ends are, as the node's
  copies already did (ADR-0103's both-ends rule, applied to the hub's keys the way leases were). The maintainer may still narrow it:
  `HandoffCreated.summary` is shared-board task text, and a member otherwise sees no board (`TaskChanged` stays hidden).

- **ADR-0118: hooks on Windows, and Codex's hooks unchecked parts.** Claude Code's shipped manifest has `[hooks]` since 2026-11-30
  ([the note](../reviews/2026-11-30-claude-code-hooks-macos.md)) and Codex's since t-2321 (2026-12-05, `-c` arguments, one review per
  machine; ADR-0118 step 6). On Windows, Codex gets its hooks through PowerShell since 1695ac852 (t-2569), and Claude Code through Git
  Bash since t-5183 ([the note](../reviews/2026-12-09-claude-code-hooks-windows.md), 2.1.340); both for unconfined agents only, and
  Claude Code only where the node finds Git Bash. A confined Windows agent is given its hooks file by handle since t-10581
  (ADR-0050 Amendment D; `self_report.rs` `a_confined_windows_agents_hooks_file_is_granted_by_handle_and_read`: it reads the file and
  runs each hook), but its hooks cannot report: they run in Git Bash, and msys does not start under Windows confinement
  (`0xC0000142`, ADR-0050), nor does PowerShell 7, and ADR-0050 Amendment E's measurement found no way to let it (2026-12-19: a
  standard user may not open `HKCU\Software\Policies` to the run, and PowerShell 7 reads more of the hive). A limit. Still none:
  a confined agent's reports on Windows, a Claude Code agent on a machine without Git Bash,
  and every other kind until a check of how its tool runs a hook command. For Claude Code without Git Bash the node
  has the native `"shell": "powershell"` form and its per-launch version gate (`[hooks] windows_powershell_min_version`, engine 40,
  since 0.3.78), but the shipped manifest sets no floor until delivery to a node is seen on a machine without Git Bash. Claude Code
  2.1.348 ran all five hook events with that form in a Windows Sandbox with no Git Bash (agent-135, 2026-12-16), but the Sandbox
  refuses `agora.exe` (Device Guard error 4551: the release binary has no Authenticode signature), and WHITE cannot hide its Git Bash
  (the node looks in `C:\Program Files\Git\bin` first) (t-6723, 2026-12-18). A signed `agora.exe` would unlock the Sandbox proof.
  For Codex, all six names in `codex.toml`, `PostToolUse` included, ran on 0.174.0 on macOS against a fake model endpoint with no login
  ([the note](../reviews/2026-12-06-codex-hooks-macos.md)). Both kinds' shipped hooks reached the node under macOS worktree
  confinement, with Claude Code 2.1.337 and Codex 0.175.0 ([the confined run](../reviews/2026-12-09-confined-hooks-macos.md), t-5231).
  A Codex login run on macOS or Windows remains unchecked. Codex ignores an unknown hook event name without an error, so recheck
  the six names when Codex changes its hooks.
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
- **The desktop window's first frames aren't measured on Linux and Windows** (t-12496, 2026-12-21). On macOS the window was white for
  about 35 ms at each start on a dark system (9 of 9 starts), after about 50 ms of the system's grey; it now has its first screen's
  colour from the first frame (16 of 16, `apps/desktop/src-tauri/src/ground.rs`). By their sources (wry 0.57.2,
  tao 0.37.2) the same call colours the window and the webview under it on both, before the window is shown; nobody has looked yet.
  The black first frame this row began with (UI round 9) isn't there in WKWebView: 200 loads, none black.
- **In namespace mode a confined agent's memory is open to the user's unconfined processes** (t-5130, gmktec/agent-28, 2026-12-09).
  Measured on gmktec with the probe at `Yes` (sysctl `apparmor_restrict_unprivileged_userns` 0 for the run): an unconfined agent opened
  a confined agent's `/proc/<pid>/mem`; in the fallback the same open is refused (EACCES). The agent's user namespace is owned by the
  user's uid, so every unconfined process of the user holds `CAP_SYS_PTRACE` in it, and Yama scope 1 lets such a holder attach (read
  from the kernel source, not measured apart). Unconfined to confined only: a confined agent is still refused by Landlock, and an
  unconfined process of the user already reads the agent's `environ`, its login included. What it undoes is Yama's protection of the
  agent's memory. Fix directions, each an ADR: a user namespace owned by another uid than the user's, or `PR_SET_DUMPABLE=0` in the
  agent after its setup (T16; [the record](../reviews/2026-12-09-evidence-audit-linux-proc-environ.md)).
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
  `confinement` for the same run, `Supervisor::job_check_confinement`); flow checks could do the same, but decision 4 lists a taken-up run
  as refused on purpose, so enabling them is an ADR change for the maintainer.

- **Per-agent namespaces for confined agents, what is left** (ADR-0151, built 2026-12-04/05 by gmktec/agent-2: 487e1e776, 99232c354,
  da23c54b1, 6e9da580b): on a system that refuses unprivileged user namespaces (stock Ubuntu 24.04 and later without
  `sudo agora confinement enable-namespaces`, a kernel switch, a zero limit) confined agents still share `/dev/shm`, and
  `sandbox.write = /dev/pts` still opens every terminal of the user (`agora doctor` says which applies). The machine's card says so,
  with why and the fix (t-10724). Measured on gmktec without the root step (the person's own copy of 0.3.86, 2026-12-18,
  `scripts/e2e-confined-namespaces.sh ~/.local/bin/agora expect-fallback`, 3/3): `userns_restricted`, the machine's `/dev/shm`, and an
  agent with a terminal grant starts. Where namespaces apply, a program that opens a new pty's slave by its name now gets one of its own
  devpts (F2423's residual, gone since t-4050; t-10805). Measured on stock Ubuntu after the root step (t-2100, gmktec, 2026-12-07; ADR-0151's build notes): every check of
  `scripts/e2e-confined-namespaces.sh` passed but a new terminal (fixed by t-4050). t-4050's own red/green ran its test binaries under
  the installed step (kernel 7.0); `scripts/e2e-confined-namespaces.sh` (13/13) and `crates/agora/tests/node_start_step.rs` (10/10) passed
  under the root-installed 0.3.82 on gmktec (2026-12-17, `docs/reviews/2026-12-17-t6716-root-step-runs.md`); the same script, with t-10805's by-name check, 14/14 under the root-installed 0.3.86 (2026-12-18).

- **WrongStack's chat version counts no tokens in Usage (t-13188, 2026-12-22).** `wstack acp serve` 1.8.20 sends ACP `usage_update` with
  `used` and `size` only (the context's level), never input or output tokens or a cost, and writes no `sessions/*/*.jsonl` that
  `[usage.file]` could read, as the terminal version does. Seen with a stand-in model in a sandbox: four turns, four `usage_update`,
  and the released 0.3.93 node passed the level on. It needs WrongStack to report them; the bridge already takes a `cost`.
  Looked up on 2026-12-22 (t-13262): ACP's published schema (`schema/v1/schema.json`) has no token counts, and its draft takes `usage`
  out of the `session/prompt` answer, because agents filled it with different things. The draft's way is a `token_usage` update per
  model call, asked for with `clientCapabilities.session.tokenUsage`, and `cumulativeUsage` on `usage_update`
  (`docs/rfds/token-usage.mdx` there). Read those once they are in the published schema; not the prompt answer's field.

## Windows (**win**)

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
  so only a process-wide start lock or a broker parent (ADR-level) would close it. Re-checked on the current code (t-10831,
  2026-12-19): the W1-W4 and W6 tests pass on WHITE, and W5 is unchanged (10 s: 1,000 of 1,112 std children inherited the log).

- **A confined Windows agent's npm package on a big tree** (agora-86's nit on the bare-program grant, 2026-12-01; option A, agent-113):
  a bare-named program's folder is now read on itself and its direct files only (no walk), and an npm shim's one package as a tree.
  Measured on WHITE (debug build), with 100,000 files in another package of the same `node_modules`: start 0.7 s and stop 0.02 s,
  against 19-41 s each for the inherited entry on the whole folder (`NO_PROPAGATE_INHERIT_ACE` does not avoid that walk: same times).
  The package's own tree (and a path-named program's folder) is kept open to the machine's program readers SID since t-10854
  (ADR-0050 Amendment F, its build note): the walk is paid at the first confined start only (20,000 files: 2.1-2.3 s, then 3-10 ms; end 2-3 ms).
  Left: an npm update that replaces the package by a rename walks it once more at the next start; a tree whose permissions the user may
  not change, or that holds or lies in a write grant, is still the run's own and walked each time; a file or folder *moved* into a kept
  tree (not made there) keeps its own permissions, so confined agents cannot read it until `forget-programs` and the next start grant
  the tree again (fails closed, untested).

- **Node.js agents cannot spawn when confined** (was #895; ADR-0105). Cause in libuv's `src/win/pipe.c` (the server end of the stdio pipe
  is created with NULL security attributes). Filed upstream as libuv/libuv#5464 with a fix proposed in libuv/libuv#5467. Done when a
  Node.js release carrying the fix is verified confined on Windows (ADR-0105 decision 4); until then the docs say Node-based agents do not
  work confined on Windows. Bun 1.4.5 fails the same way (2026-12-01), so Bun-built agents (Claude Code, WrongStack, opencode) wait on a
  Bun release with the fix too. Re-checked 2026-12-19 (t-10841): libuv/libuv#5464 and #5467 are still open (the PR last updated
  2026-11-25) and the newest libuv release (1.53.0, 2026-09-24) predates them; on WHITE, Node 26.13.0 under confinement still fails
  `execSync` with `EPERM` (its piped stdio), while a spawn with inherited stdio works, and both work unconfined.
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
- **Performance budget missed on Windows 11** (ADR-0022, tracked, not relaxed): the node's first start after a boot, 2 760 ms against
  200 ms on 2026-11-25. It needs a reboot to measure again, with the person's yes. Warm, the start is 111–204 ms on 0.3.86 (median 140;
  [the split](../design/performance.md#windows-11-again-on-0386-t-10809-2026-12-18): git about 45 ms, built-in manifests 7–17 ms after
  t-10809). Keystroke → echo is met there since (p95 9.0–9.4 ms; conhost's paint throttle no longer shows). Option, not a task: a
  bundled conhost (OpenConsole.exe) would need its own measurement and an ADR.

## Previews (ADR-0088)

- The hub relay carries `Origin` unchanged and rewrites `Host` to `localhost:<port>` (the maintainer, ADR-0088 Amendment A point 8).
  A TLS-terminating reverse proxy on the loopback in front of a hub is not recognised by the node's probe (it shows its own
  certificate); its owner can deny that port (`preview.denied_ports`), but nothing refuses it by itself.
- If members ever get preview commands (today `command_allowed` refuses every `Preview*` command to a member), the node's
  `PreviewList` and `PreviewClose { all }` must filter by the signing device: their answers name every forward (review of 7f16c518).
- **Hub step 3, left:** `PreviewSuggested` reaches the owner and, since 2026-11-30, the person who started the agent from a window
  (point 7; the hub remembers starters in memory only, the last 4096, so after a hub restart a suggestion goes to the owner alone until
  the agent is started again; an agent started on the node itself or by another agent has no starter but the owner).
- **A machine's link on Windows keeps the kernel's whole send buffer, 64 KiB there** ([ADR-0193](../adr/0193-a-link-keeps-little-unsent-in-the-kernel.md)):
  Windows has no `TCP_NOTSENT_LOWAT`, so over a slow link a keystroke there can still wait behind a preview's bytes in the kernel
  (bounded by the credit windows: 244 ms with one preview connection at 10 Mbit/s on Linux before the cap). The nearest equivalent is
  the ideal-send-backlog notification; measure it on WHITE before building anything.
  Measured on WHITE (t-11029, 2026-12-19, release build of `preview_priority`'s shaped test at 10 Mbit/s and 20 ms each way, with
  `timeBeginPeriod(1)` so that the shaper keeps its rate; two runs each): the hub's socket starts with a 64 KiB send buffer and its
  ideal send backlog stays at 64 KiB on that link, so a command p95 is 199–202 ms with one preview connection and 254–559 ms with six.
  A fixed `SO_SNDBUF` of 16 or 32 KiB gives 182–187 ms for both (one 16 KiB run had a 514 ms outlier), and loopback throughput did
  not change measurably (146–248 MB/s either way). So Windows already holds about what Linux holds after the cap (122 ms), and a fixed
  buffer would save some 15 ms. Nothing is built: unlike `TCP_NOTSENT_LOWAT`, `SO_SNDBUF` also bounds the bytes in flight and turns off
  Windows' own send-buffer growth (its ideal backlog reached 256 KiB on loopback), which caps a long fast link at the buffer per round
  trip. Without the 1 ms timer the test's shaper ran at 0.53 MB/s, not 1.25, on Windows: use it for any further Windows run.
- **macOS: `TCP_NOTSENT_LOWAT` has no effect, and no replacement beat doing nothing (measured 2026-12-19 on a real path, t-10912)**
  ([ADR-0193](../adr/0193-a-link-keeps-little-unsent-in-the-kernel.md)): the option only gates when the socket reports itself writable,
  and a tokio write fills the send buffer (about 280 KiB) anyway. Measured from the Mac to blackview over Tailscale (5.6 ms round
  trip, direct on the LAN) with a stdlib sender and receiver: a preview stream under a 256 KiB credit window, a keystroke every 50 ms
  between its chunks, echoed at once; the far reader unlimited or limited to 10 Mbit/s. Keystroke round trip p50 / p95, preview MB/s:

  | Sender (Mac) | Reader unlimited | Reader 10 Mbit/s |
  | --- | --- | --- |
  | as built (`TCP_NOTSENT_LOWAT` 16 KiB, same as none) | 6.9 / 10.5 ms, 32 MB/s | 144 / 164 ms, 1.27 MB/s |
  | `SO_SNDBUF` 16 KiB | 5.7 / 8.2 ms, **2.8 MB/s** | 26 / 40 ms, 1.26 MB/s |
  | `SO_SNDBUF` 64 KiB | 6.3 / 8.7 ms, 9.7 MB/s | 93 / 106 ms, 1.27 MB/s |
  | `SO_NWRITE` pacing at 16 KiB | 4.9 / 7.6 ms, **2.9 MB/s** | 31 / 43 ms, 1.25 MB/s |
  | `SO_NWRITE` pacing at 64 KiB | 5.8 / 8.9 ms, 9.8 MB/s | 121 / 153 ms, 1.27 MB/s |

  A fixed 16 KiB (either way) fixes the slow link and costs nine tenths of the throughput of a link that is fast with a few ms of
  round trip (a window of 16 KiB per 5.6 ms is 2.9 MB/s): there is no fixed value that is right for both. A pacing limit of 16 KiB
  plus the delivered rate times the round trip seen before the preview started tracked the fast link better (6.5-8.9 MB/s) but was
  unstable on the slow one (p50 22-119 ms between runs). Nothing here is a clear winner over the built state, so nothing was built:
  a keystroke on a Mac sender waits behind a preview only while the far link is slow. The scripts are two small stdlib files kept in
  the author's scratch folder; rerun them before reopening this.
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
- **Docker visual's `pack-{export,import,keys}-desktop-{dark,light}` are not byte-stable, but never fail** (blackview, agent-205,
  2026-12-08, t-4543, on 7bf84fc75 with current baselines). In three back-to-back `--update` runs, these six shots differed byte
  for byte between runs, and the other 20 never did. Each pair differed by 3–31 pixels, max channel Δ 1–4, and pixelmatch at the
  harness's 0.1 threshold (0.02 from 2026-12-17, which still passes a channel off by 4) counted 0 for every pair, so the compare stays green. The earlier 2231 vs 2237 counts were taken against
  stale baselines. The blur is ruled out: with `backdrop-filter: none` the runs still differed (3–6 pixels, Δ 1). The pixels are
  anti-aliased rounded-corner edges while a dialog is open: the top bar's search box and its Ctrl O chip under the overlay, and the
  theme cards' corners and checked box inside the opaque dialog. Watch for two things. An `--update` run rewrites these six PNGs
  even when nothing changed, so commit only the baselines a change really moved. If a compare ever counts pixels here with no change
  behind them, start from the probe below before any wider threshold. Probed 2026-12-19 (agent-1, t-10851's session, Mac Docker on
  arm64, 3 `--update` runs per variant, sha256 of the six PNGs; blackview not run, so the other 20 baselines are unchecked with the
  flag): the same six differ there. A dialog snapped to whole pixels (no half-pixel `translate(-50%)`), no dialog shadow, and
  transitions and animations off all stay unstable. An opaque overlay (the dialog's own pixels unchanged) makes all six byte-identical,
  so the variation is the page under the translucent `.kit-overlay` (70 % `surface-0` with `backdrop-blur-sm`) when composited. Of the
  Chromium flags, `--disable-partial-raster` alone (in `chromium.launch` args of `scripts/visual-regression.mjs`) makes all six
  byte-identical in 3 runs; `--num-raster-threads=1`, `--disable-gpu-rasterization`, lcd text and Skia runtime opts alone do not. Left
  as is (leader, 2026-12-18): the compare counts 0 pixels. If it ever matters: add that one flag, then Docker-visual on blackview and
  check that all 26 stay at 0 px before committing it.
- `scripts/e2e-team-chat-reload.mjs` failed once in agent-113's local-ci at dcf76d723 (blackview, 2026-12-07). The run used a
  clean clone with its own target, with other cargo runs going beside it. The error was "no relay socket for agent-1" after
  `relaySocket`'s 15 s wait: the fake agent's relay never listened. A fresh rerun on dcc3e76a2 passed 8/8, and CI's web job
  passed it on 34827b88c. Four more Linux Chromium runs on two CPUs passed 8/8 each with node logging (t-13417).
  If it shows again, print the fake agent's stderr and the node log for agent-1 before
  widening the wait.
- WebKit sign-in in `scripts/e2e-pane-move.mjs` (t-3078). The harness now retries a lost code (`7be6b55c3`).
  Two local Linux WebKit runs on two CPUs passed without a lost-code retry (t-13417, web build `4d8706f62`).
  Watch for `the code field lost the code` and trace sign-in form renders if it returns. Remove after several clean
  CI WebKit runs. The separate Mac layout-seeding stall was fixed in `5c649d2a1`.
- `crates/agora/tests/helper_signin.rs` `a_sign_in_on_the_agents_terminal_reaches_nothing_agora_keeps` (blackview, 2026-12-02,
  t-805): the first combined Cargo run stopped at `Running tests/helper_signin.rs` / `running 1 test`, with shell exit status
  `143` and no assertion or test result. The isolated retry passed in 21.94 s and the next CLI suite reached a pass for this test
  in 17.01 s. The source of the interruption is unknown. On Linux (t-13417), six of eight concurrent copies failed at
  startup when they picked the same ports. Letting the OS choose the port passed 200/200 on two CPUs. The collision
  caused assertion failures, which do not explain the earlier SIGTERM. Keep the runner's termination log if it recurs.

- WebKit plugin focus failed twice in CI (46261157676, 46306576945). On recurrence record whether the frame
  kept the keyboard and whether the shortcut opened `/?safe#/demo`. The Chromium assertion changed in `c0bc66fe9`.
  WebKit already allowed the frame to stay mounted. In two isolated runs of the focus check on Linux WebKit 27.2
  (t-13417, web build `4d8706f62`), the frame stayed mounted, held the keyboard in 0/20 samples each time and the
  shortcut opened `/?safe#/demo` both times.

- **Two soft-wrap gaps the repaint keeps** (ADR-0100 Amendment A, accepted there with no fix planned; t-5171 fixed the wraps within
  the screen). A wrap at the kind 4/live boundary: the replay in `crates/agora-node/src/history.rs` ends without it (at 10x5,
  `hard line\r\n0123456789abcdefghijABCDEFGHIJklmnopqrstKLMNOPQRSTend` leaves `0123456789` apart when widened to 20, where the node
  joins it to `abcdefghij`). And xterm.js against Alacritty at scroll margins (margins 1-3 on five rows, `0123456789X` from row 5
  column 1: Alacritty wraps row 5 with no next row, Chromium's xterm marks row 5 a continuation of 4).

- t-601 B (deferred): a node that was cut off (`link.unreachable`, macOS Local Network) could say so when it links again (the outage's
  code and length), so the window can explain a past gap. A new hello field or event: ADR and schema first. Low value once the link is
  back; the window's hint (below) covers the time it matters.
- t-601: the window's Local Network hint (a Mac out of reach after `restarting` into an update) needs that stage seen live. A window
  opened or reloaded after the restart shows the plain Offline card: the hub keeps no update progress in its projection or `Snapshot`.
  No protocol for it until it is needed.
- M7.8 (2026-12-02): the first real update of each OS from a published release, through the window, once the release after 0.3.50 is
  cut (the rehearsal used test keys and loopback): on macOS whether an ad hoc program swapped in asks for Local Network again on a LAN
  hub address; a put-back is reported only by programs from that release on.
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
- **The web window does not name the field a layout is refused for** (F518974, t-13879): it says "this is not a layout" for a misspelt
  panel or direction; the terminal client names the first one (`root.children[1].panel`).
