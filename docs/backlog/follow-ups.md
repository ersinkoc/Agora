# Follow-ups (from 2026-11-26)

Small leftovers, suspected bugs and flakes that used to be GitHub issues. From 2026-11-26 the repository keeps no open issues or pull
requests: work lands on `main`, and what is left is listed here or in the [roadmap](roadmap.md). An item is removed in the commit that
fixes it; one that needs a decision says **decision**, one that needs another machine says **win** or **mac**.

Sources: #1150 (the low-priority list from the 2026-11-23 reviews onward), #1125 and #895, all closed with a link here.

## Bugs and design gaps

- **The node's Enter-again trusts a loose idle rule** (t-19547, agent-169, by reading, 2027-01-02). For a prompt left in the box
  (`supervisor/left_prompt.rs`) and a helper's first prompt (`spawn.rs`), a second Enter goes out when the box holds exactly the node's
  text on a screen read as idle. A kind's idle rule may be looser than its box: Antigravity's `prompt_box` needs only a `─{20,}` line and
  any line starting with `>`, so a menu drawn under a box that still holds the text, its cursor on `> 1. …`, reads as idle, and that Enter
  picks the menu's first option. agy's "Quota limit reached" menu (upgrade link, AI credits) is now its own blocked rule (`quota_menu`);
  another kind's menu could meet the same. A `[[typed]]`-shaped screen alone would not help (agy's matches a box with the text anywhere in
  the last 12 lines, so also with a menu under it; agent-305): an Enter-again only while nothing but the kind's known footer stands below
  the box (for agy `? for shortcuts` or its counters). Each kind needs its captures first, so a card with a table per kind.

- **A small leftover of the pages' one width** (t-19487, agent-305, by reading, 2027-01-02). The comment over `.agent-tasks` in
  `apps/web/src/design/parts/panes.css` still says that its lines stay readable in a wide pane, although the column's limit is gone.
- **An ended agent's past output says "no longer available" when its machine is only slow** (t-19522, by reading, 2027-01-02). For an
  ended agent a node answers nothing when the output is gone, so `readHistory` (apps/web/src/terminal/readHistory.ts) takes a read that
  runs out of time as gone (t-13964), and `TerminalHistory` says "This agent's output is no longer available on its machine." A slow but
  connected machine is told the same. Taking that reading away would make the ordinary case say "Could not load history"; only an answer
  from the node that says "gone" (a protocol change) can tell the two apart. A machine that is away is already told apart.

- **A sign-in sent while the window's link is down is told as "too old"** (t-19522, by reading, 2027-01-02). `sendSignIn` in
  apps/web/src/App.tsx returns `protocol.capability_missing` when the window has no live connection, so the card says the machine cannot
  do it. It is met only when the link drops while a sign-in card is open. The window's own offline words (`refused-window-offline`) would
  be true, but `signInErrorWords` does not carry the flag they need.

- **Two losses of the ledger that the start's sweeps do not see** (t-19518, by reading, 2027-01-02). When the ledger, its second copy and
  everything that tells of a loss are gone at once, the keeper's own note of how many agents it keeps (`run/hold.pid`, or a count it could
  not write) too, nothing tells that home from a new one: what an agent keeps that still runs in that keeper is swept, and its number is
  given again. So it is when the node is killed between writing the new, empty ledger and marking it as lost. And in a ledger already
  `partial` from an earlier boot, one more row that cannot be read is not noted as a new loss.

- **Two `agora adapter install` of one adapter at the same moment disturb each other** (t-19517, by reading, 2027-01-02). Each removes every
  other folder below `adapters/<name>/` once its own is in place, the other's half-made one too, and there is no lock. The one that loses
  says so and can be run again. A lock on that folder, as the agent installs have, would do.

- **The service's description says the name twice** (t-19516, agent-69, Linux, 2027-01-02). `systemctl status` reads "Starts the Agora Agora service
  when you log in", in Turkish too (`service-description` with `frontdoor-role-hub`). The words stand in the installed unit, so with a change every
  installed unit would differ from what the new version writes: change them together with the next change of the unit itself.

- **Just after the hub's restart an open window reads "0 of 2 machines online" for about 0.1 s** (t-19514, agent-69, Linux, 2027-01-02).
  The window is connected again before the machines are; nothing stays wrong. Seen once in an update from 0.3.115, read every 0.1 s.

- **A download started while a late part loads stops that part in WebKit** (t-19508, agent-69, Linux, 2027-01-02). The same with a link the
  server answers with 204. The Office's place then says "This part could not be loaded" and its button brings it; it could ask once more itself.

- **A device the machine limits to one project cannot be walked in a browser** (t-19506, agent-169, 2027-01-02). The two-guest walks
  (t-19136) covered a member and a viewer only. A limited device needs a second device of the owner that the machine trusts for some
  projects alone (a grant with directory or project limits, `Grants::directory_action`). No command and no step of the browser harness
  writes such a grant today, so a walk first needs one: `agora node trust` with a project limit, or a fixture grant file.

- **A new agent delays the other structured agents' replies by its ledger writes** (t-19507, measured 2027-01-02 on a Mac: debug build, fake
  agents, one start about every 1.2 s). `set_account_in`, `set_confinement_in` and `set_process_in` each write the whole ledger, synced, on
  the supervision thread between `tick` and `chat_event`; the second copy follows. With no start, no pass writes it.
  Longest delay there while agents start: 39 and 46 ms on an idle disk, 310 and 316 ms with four writers syncing without pause.
  With the writes on a thread of their own (a trial): 2 and 3 ms, 38 and 39 ms.
  Left as it is: nobody sees 40 ms, and that thread changes what is on disk after a kill, for a structured agent without a spawn row.
  The way, if it is needed: the pass only marks the change and asks the ledger's own thread (`agora-ledger-state`) to write soon; a change
  made during a write gets one more round. Take it up when a real slow disk holds a reply for over a second, or when
  `a_pending_first_report_wait_keeps_the_supervisor_and_another_agents_reply_free` is red again on WHITE with the flush's time beside it
  (that this was its cause is not shown).

- **No machine and no agent is told of a restore** (t-19144, same run, two machines). Of 14 cards the 4 made after the backup were gone, and
  of the 10 in it one claim and one report. The reported card stood as being worked on again, by an agent whose report had been taken.
  Nothing said so: `resyncs` stayed empty and no log had a line. A machine that joined after the backup saw only transport errors, and its
  agent `board.unavailable`. `agora hub restore` says it to the person who runs it; the window and the agents need a field of their own.
  A shared flow goes on without a new signature, but waits for a report that was given after the backup, while the window says that nothing
  needs the person (t-19144, by browser, 2027-01-02).

- **CLI exit status after a lost reply** (t-18864, **decision**). A mutation may have succeeded even when the command exits 1.
  Decide whether to document a state check before retrying or reserve a distinct exit status for scripts.
  Some terminal commands (stop, prompt, config, start) keep only the code. Preserve the hub’s relayed flag to distinguish unsent requests.

- **ACP take-up limits** (t-18948, t-18602). An exit not yet in the adapter's cached status when take-up reclaims it is still an
  ordinary end; the check narrows that interval but does not eliminate it. Lines still held when a confirmed exit prevents take-up are not
  shown, as for terminals. A confined launch's Git file stays when its process ended before its identity could be checked for
  adoption: the node has no proof that it may collect that file.

- **A bounded Windows helper can stay suspended if its launcher ends at creation** (t-18507, agent-12, by reading, 2026-12-31).
  `windows::spawn_bounded_child` creates the process suspended and only then puts it into its kill-on-close job. The timed change counter
  no longer has this gap (`wingit::start_in_job`, t-17218); five `git status` left suspended on WHITE began before that mend. A general one
  that keeps any `Command`'s pipes and std's `Child` waits for a stable `CommandExt::spawn_with_attributes`, or for a child type of our own.
  `PROC_THREAD_ATTRIBUTE_JOB_LIST` needs Windows 10 or Server 2016: refuse an older system before the helper is made.
  Left unchanged after t-18962's read-only review (2027-01-01): a custom child across nine production call sites would have to preserve
  `env_clear`, safe `.bat`/`.cmd` quoting and the adapter's concrete `Child`/`ChildStdout` pipes, a greater regression risk than this
  suspended-process resource leak. Revisit when `CommandExt::spawn_with_attributes` is stable, keeping std's command and pipe semantics.

- **decision** **A machine's own board has no box for the reason of a Return** (t-18367, 2026-12-31). The machine takes the words and states
  `board.review_note.v1` since 0.3.112, but the hub does not pass that word on: it is not in `PUBLISHED_CAPABILITIES`
  (`crates/agora-hub/src/projection.rs`), which holds 48 words and may hold no more. The larger bound is the maintainer's word. With it,
  `NOT_OFFERED_YET` in `apps/web/src/net/publishedCapabilities.test.ts` loses its entry. On a shared board the box is there.

- **A request can outlive the turn that asked it** (t-18277, by reading, 2026-12-31; t-18577 looked again). When a prompt is answered the ACP bridge cancels every open permission (`acp/agent.rs`, `cancel_permissions`) without telling the node, so the card stays until someone answers it, which is refused, or for ten minutes. Two prompts at once make it likelier. The answer cannot reach a later turn. The node cannot read the bridge's reply as the end of those requests: `read_loop` in `crates/agora-adapters/src/host.rs` hands a reply straight to the waiting caller and an `approval/request` to the event queue the tick drains, so the order between a reply and the next request is lost before the node can act, and withdrawing on the reply could take a request the agent has just asked. The mend is a word from the adapter that a request is closed, a new message of the adapter protocol (ADR first); taking cards away on `idle` would miss the case with two prompts.

- **A stop can record "cancelled" for an answer the agent got** (t-18277, by reading, 2026-12-31; t-18577 looked again). An answer that ran out of its ten seconds is still followed while its card waits again. A stop then withdraws the card and records it as cancelled at once (`recorded_by_caller` in `crates/agora-node/src/approvals.rs`), and a late success after that is not recorded. It happens when the answer sits in the bridge's writer queue before `session/cancel` and reaches the agent first. The code does this on purpose (the test `a_kept_request_withdrawn_by_the_agents_stop_is_not_recorded_again`, security review S2 of PR #1190), while ADR-0110 decision 6 says a late answer still settles the request; one of them is to be brought in line. Leaving the record to the followed call would leave the hub a card nobody can answer for as long as that call runs (up to the request's expiry or `LATE_ANSWER_MAX`, 30 minutes, when the adapter does not answer), which is worse than the narrow wrong word; recording twice would give the hub two resolutions of one approval. Decide together with the unknown outcome below.

- **An interrupted permission request can have an unknown outcome** (t-17902, 2026-12-30). If the agent got the answer just before the machine stopped, the saved conversation can still say pending. Restoring it as cancelled says too much. Older windows show an unspecified outcome as pending with a link to the request. Plan a capability and a schema addition for an unknown outcome before changing recovery.

- **The rest of a workspace whose branch was deleted after its merge stays for good** (t-19520, by reading, 2027-01-02). `rest_keeps`
  (`crates/agora-node/src/git.rs`) proves the files of a workspace git has forgotten against its branch; without the branch it says
  "Git could not check it" and keeps it. The checkout's `HEAD` could prove the same content.

- **On a network share the clean-up cannot see what is open** (t-19520, tried on a share of the same PC, 2027-01-02). `folder_in_use`
  renames the folder to its own name, which a share always accepts; a workspace with a file open there is still half removed, and only the
  later clean-up of the rest helps.

- **Starting an agent in an existing worktree is described but refused** (t-17846, from reading, 2026-12-30). `AgentStart.worktree_id` in `schema/agora/v1/commands.proto` says a nonempty ID reuses a worktree, but `Cmd::AgentStart` in `crates/agora-node/src/control/execute.rs` refuses it with `agent.start.existing_worktree`. Decide whether to implement reuse or correct the published comment; a schema change needs the maintainer's explicit OK.

- **Opening Machines passes 50 ms from about forty machines on** (t-16340, t-18291, t-18304, 2026-12-31). Twenty warm Home → Machines
  presses, two runs, Chrome on a Mac, production build, 10 agents a machine, seeded machines drawn as connected; p95 in ms, today and
  with `content-visibility: auto` on the rows of the main list, so that rows far from the view wait with their layout:

  | Machines | List laid out | First picture |
  | --- | --- | --- |
  | 50 | 59 to 61, with it 38 to 39 | 76 to 77, with it 62 to 63 |
  | 40 | 52 to 53, with it 34 | 65 to 66, with it 58 to 59 |
  | 30 | 47, with it 31 to 33 | 55 to 58, with it 56 to 58 |
  | 20 | 40 to 41, with it 31 | 47 to 49, with it 50 to 51 |

  Decided: the rule stays out. It gains only from 40 machines on, the first picture still passes 50 ms there, and Chromium then tells a
  screen reader of a far row only that it is there, without its links, agents and figures. The rule, its check (tips, focus rings, search,
  Tab, uneven rows) and the measuring script are kept with agent-36 on the mac (patch 79aaab94d460). What the rest of the first picture's
  time goes on is not known. The agents' way, taking far rows out of the page, was not tried: the browser's search would not find them.

- **A terminal write does not confirm that the program read a prompt** (t-17908, from reading by agent-169, 2026-12-31).
  On Windows, ConPTY can accept even a large prompt while the program has not read it. On macOS and Linux a full input queue can
  leave a started write unconfirmed. On all three, a completed terminal write does not prove the program read the prompt.

- **The glob package used to generate the web's protocol code has open advisories** (t-18316, `npm audit`, 2026-12-31). All moderate, for
  glob 9.2.0 to 15.0.13; `apps/web/package-lock.json` holds 14.0.7, for `protobufjs-cli` alone, a development dependency that is not in the
  window we ship and reads only our own schema. No 14.x is mended (14.0.9 is the last). 15.0.14 would need the override in `package.json`
  moved to a new major version; whether `protobufjs-cli` works with it is not tried.

- **Show all on a large diff can still pass 100 ms under load** (t-15908, t-16092, 2026-12-28; AERO, 20,000 rows, 12 CPU workers, five runs
  each). The longest task fell from 113 to 77 ms (median), but one run of five took 102 ms ([earlier measurement](../reviews/2026-12-27-changes-layout.md)).
- **A card cannot show that the agent has yet to confirm receipt** (t-15886). The board needs a delivery acknowledgement in the snapshot to distinguish a pending handoff from work in progress.
- **A waiting check does not say why it waits** (t-15886). The window says that its machine is offline where it knows which machine it is (t-17233). The reason itself, and the machine after a review by another part, need a field in the snapshot.
- **A flow that ended with no card in hand is not shown to a window opened later** (t-15686, from reading, 2026-12-27). An ended flow leaves
  the snapshot, and only a card paused as `expired` still says it. A window that was open at the end does show it. Keeping the last ended
  flow in the snapshot needs a field in `schema/`.

- **A paused agent that went on while its machine was away can lose its card after seven days** (t-15779, t-18578, **decision**).
  Reproduced on a shared board. The agent paused on day zero and went on on day six. Its start reached the hub on day eight.
  If the hub read the start first, the agent kept the card. If another agent read the board first, the card went back and stayed
  open after the start arrived. A flow can also read the board 30 seconds after the link came up (`LINK_SETTLED_MS`).
  At that first read the hub cannot tell a start still on its way from an agent still paused. Either the machine tells the hub
  when it has sent all the missed events (a schema change), or the seven-day rule for a paused agent's claim changes (ADR-0210 §7).
- **A card says only "Waiting" while its machine refuses the give because its own clock is past the flow's end** (t-16103, **decision**,
  2026-12-28). The machine's clock is ahead of the hub's, or it still keeps an earlier end. The hub asks it again less and less often, up to each
  minute, and after ten minutes the leader hears that no agent takes the card, which is not the cause. The reason on the card needs a word in
  the schema, so an ADR first.
- **A withdrawal just as a cancel holds a queued prompt can leave an old claim on disk** (t-18578, from reading, not reproduced).
  After the supervisor confirms the prompt still waits, the node writes its record outside the supervisor lock. A withdrawal in
  between can give the task back before that write. A restart can then ask to return the old claim again. The board refuses the
  old revision, so no later claim is lost.
- **Two machines the window cannot tell refuse a flow's signature** (t-17060, from reading, 2026-12-29). Neither is named in Set up, on the
  board, on a card or on the Flow page, and the task waits as if its agent were busy. (1) A machine that trusts no device at all, after the
  window is loaded again: the machine says its empty list and the hub keeps it, but `NodeSnapshot.trusted_device_ids` is a list, and an
  empty one reads like none said. (2) A machine that limits the signing device to other projects (`device.<id>.projects`):
  `NodeTrustedDevices` carries ids only, so the window sees the device as trusted. That one needs a schema change.
- **A shared flow that was stopped, or reached its end date, while an agent works on a card pauses at that card's check when it is started
  again** (t-15822, **decision**, 2026-12-27). The hub keeps the run, but the machine drops the record of whom it gave the card to, and refuses the
  check. Only cards reported before the new start, checks after the review and pinned flows (Amendment K covers
  the rest). ADR-0169 Amendment L (Proposed) keeps the record aside; it waits for the maintainer's word.
- **A shared board cannot call one give back except on one-card Stop** (t-15781, **decision**, updated 2026-12-30). The owner's Stop
  of one task now reaches machines agreeing `flow.stop_task.v1` and withdraws its untyped prompt (ADR-0169 Amendment H, t-17356,
  `adb118423`). Other decisions on the work (and older nodes without `flow.stop_task.v1`) still do not reach an untyped prompt waiting
  on another machine; a new message of `flow.proto` would need the maintainer's yes. A machine's own board takes it back.
- **rusqlite 0.44 with SQLite 3.55.0 is ready and waits** (t-15583, decided 2026-12-26): a first .0 release of 2026-12-07 under the store
  that holds everything, and its notes name nothing we miss in 3.54.1. The first of these opens it again: SQLite 3.55.1, a security notice
  on 3.54.1, or 1 March 2027. The patch is on the card and on the Mac (`~/.cache/agt36/t15583/36-rusqlite.patch`, sha256
  `28e4afa17d88…`): two places compare `extended_code.get()`. Measured on macOS: the released 0.3.103 and the new program open, write, back up
  and restore each other's store; a standby's copy follows between old and new both ways; with 7,000,000 events (720 MB) a start takes 1.97 s
  in both, a backup 1.17 s before and 1.22 s after. Not run: Linux, Windows, a hub under steady load.
- **`ring` is on its way out of rustls** (t-15579, **decision**). From 0.23.48 rustls marks `ring::default_provider()` as deprecated, because
  `ring` has no post-quantum key exchange, and ureq 3.6 asks for such a rustls. We name `ring` in about 40 places, so rustls stays at
  0.23.47 and ureq at 3.5.2 until an ADR says whether we move to aws-lc (a C build on every system, a larger program) or stay.
- **A first message is refused while a tall panel stands under WrongStack's box** (t-15451, looked at 2026-12-26). Only the AGENT SWARM panel
  does that, up to 14 rows, while helpers run; every other tall panel takes the box's place or the keys, where refusing is right. More rows
  in `[[ready]]` alone change nothing: the node reads the box itself from the last 12 rows for every kind (`Detector::input_box_text`), and
  reading more could take an old box in a conversation for the real one. No fresh start shows it, so it stays refused (fixture
  `swarm_tall_1824@80x40`).
- **Start screens nobody has captured** (t-15451, from reading the programs' files). Claude Code 2.1.357: its input box and footers
  (the newest box we hold is from 2.1.346) and the offer "Try the new fullscreen renderer?" at the start. Codex 0.179:
  the `*_0179@*` fixtures are written from the drawing code (WrongStack 1.8.24's start was captured on 2026-12-26). Codex in a pane too narrow for
  `? for shortcuts`, or with that key unbound, is never seen as ready.

- **Commands sent to another machine still say `agora node`** (0.3.99). The browser and hub CLI may address an older machine that does not know `agora wing`. Keep those copyable commands and the mixed local/remote takeover instruction on the old spelling until the oldest supported machine version understands `wing`; then switch the output, tests and guides together.

- **confined_job_scope once showed `loaded active running` units on blackview** (2026-12-26; checked 2026-12-28, t-16201). On 2026-12-26
  the four `a_confined_job_*` tests failed together with `No such file or directory`, `Resource temporarily unavailable (os error 11)` or
  `timed out`, then saw scope units `loaded active running`. On 2026-12-28, 20 of 20 runs on a quiet blackview were green (14.7–16.9 s).
  A 1 ms `SCOPE_MADE_WITHIN` probe produced `loaded failed failed` records with no cgroup or process (not cleared by
  `collect_empty_scopes`, `end_orphan_job_scopes`, or `job_scope_ended_by_memory`); `put_in_job_scope` now notes timed-out
  (`TimedOut`/`WouldBlock`) units for `collect_empty_scopes` to clear with `reset-failed` only (never `stop`) after 60 s.
  What caused `loaded active running` on 2026-12-26 is not shown.
- **Check the Settings keyboard filter on a real iPhone in landscape** (t-14532, **human**). Open Settings, Keyboard,
  focus Find a command or a key, type, then dismiss the keyboard. In a WebKit component test with a simulated
  visual viewport, the field was below the visible area at 844 × 390 and 667 × 375. The test did not simulate
  Safari panning to the field. Check visibility and scroll position on a device before changing the layout.

- **One plan account on two machines splits into two Usage cards at each reset** (t-13705, run in `usageKnownDay.test.ts`, not
  built). A fold by readings (ADR-0156 Amendment A) lasts only while both machines hold a fresh reading of a shared window, so right
  after the window resets the card separates until both report again. Read in t-13705's follow-up (agent-169, not built): the window keeps
  one reading per machine, tool and window, the latest (`view.ts` quota table, and the hub's snapshot likewise). While neither machine
  has reported since the reset, both old readings are still there and show purely that the pair agreed. But once one reports first, its
  old reading is gone, and nothing in the data tells one account from two that reset at the same instant. So keeping the fold through
  that needs memory (lost on a reload), and keeping it only in the first case would show one card, then two, then one again. The clean
  way is a mark of the account from the machine (an opaque per-account value next to the reading): schema, for the maintainer.
- **A spawn-record row whose process cannot be read stays until a Restart on Windows Fast Startup** (t-14062, t-15640). `spawn_record`
  now stores `machine_boot` (`agora_platform::boot_id`) and drops an unreadable row when `restarted_since` is sure. Windows' boot number
  does not count a shutdown with Fast Startup, so such a row still waits there for a real Restart. A row an older version
  wrote has no such mark and never gets one, so an unreadable one of those stays.
- **A future cold hub replay may outgrow startup waits** (t-13904). The [synthetic year review](../reviews/2026-12-23-a-year-of-data.md#the-first-restart-after-an-update) measured 8,000,012 events in a release build: 5.59–5.65 s with cached pages and 6.764 s after verified cache eviction, below the 20 s front-door and 60 s supervisor waits. Again on 2026-12-23 with the published 0.3.98 on blackview (t-14062, 8,000,000 events, 759 MB): 5.2–5.4 s, of which 4.9 s are one thread's user time; dropping the file from the cache added 0.2 s, builds at nice 19 next to nothing. It is slow when no processor is free: 17.1 s sharing one core with two busy programs of normal priority, and 16.8 s in one [update rehearsal](../fordevs/update-rehearsal.md) whose hub ran at nice 10. Look again when a release cold start exceeds 15 s. A local progress marker cannot prove that a standby will not take over.
  - Profiled on 2026-12-24 (t-14091, [figures](../design/performance.md#where-a-whole-replay-spends-its-time-t-14091-2026-12-24)): the
    copies the read made are gone, 19% less processor time. Tried or read and left out, so not again without something new: read,
    decode and fold on three threads (25–40% slower, 2026-12-15); moving a message into its ring instead of copying it (no gain);
    skipping kinds before the decode (nearly every common kind changes the view, and each event counts for the forged check and its
    machine's last-event time). The fold is the largest part and is spread over all kinds.
  - The first start after an update still replays the whole log by design (t-14091, [decision 30](decisions.md#decided-waiting-on-the-build),
    2026-12-25). A checkpoint from another version may reflect different rules for reading the same events.
- **A task's place that a slow Git left empty stays empty until the task's next claim** (t-15605, **decision about the hub**). The
  node captures a task's branch and commit only on a board call with a candidate (`task_claim`, a `take_next` with its number,
  `handoff` with a task), and the hub keeps that `owner_context` with the task (`boards.rs` `board_owner_context`). When both Git
  looks run out of time (`GIT_LOOK_DEADLINE`, 4 s on Windows) the place is empty: the card shows no branch and no History button
  until the next claim, give or `take_next` of it. Asking again on that agent's next board call of any kind would need the hub to
  take an `owner_context` there too: a rule of the hub, perhaps of the protocol. The node's log names the look and the agent.
- **A person's message to an agent whose mail a restart deletes is lost without a word** (t-13886, read, not built). A start that
  removes the inbox file of a run nobody takes up now tells each sending agent (`reason=deleted_at_restart`), but a message the person
  wrote to that agent from a window (provenance `person:<id>`) is in the same file and nobody is told: the person is no mesh address.
  A way: say it in the window on the agent's row after the start, from the same plan.
  It needs a field: the smallest is a count of the person's deleted messages in `AgentUnreadChanged`, for a day when a schema step is
  open anyway. Since ADR-0211 it happens only to an agent that cannot be resumed.
- **Handle interrupted installer and release scratch files** (t-13756, t-18579). The shell installer uses an exit trap and
  the PowerShell installer uses `finally`. A hard kill can leave their staging directories, as it can for an update
  that had to use the system temporary directory. Give those files a private owner before considering recovery.
  Do not scan shared temporary storage. `crates/agora/src/update.rs` already clears ended `.new-<32 hex>` copies
  beside the program after an hour (plain files with our exact name, round 79, t-18525). Left for the installers:
  - `install.ps1` (Windows): move `$probeDir` and `$tmp` into a per-user `install-work` dir under an exclusive
    `FileStream` lock and sweep only under it; guard the `$Dir` `.new-*`/`.old-*` sweeps with a lock so concurrent
    runs cannot delete each other's live files.
  - `install.sh` (Linux/macOS): stage under a per-user `0700` dir (`install-work`) with a lock. The app's own copies beside it
    on macOS are done (t-19486), but only such a lock keeps two runs at once apart: when one puts its app in place while the other has the
    older one aside, the other's rename moves its new app into the first one's and says "installed".
- **Who may read an ended chat agent's conversation after its node restarted** (t-13973). A limited device and a grant for one project
  are refused (the node finds an agent's project among the agents it runs, and an ended one is not there), and
  `chat.earlier_history`, the conversation before a "Start again", still answers `agent.not_found` for it. Widening either needs a
  security read of its own: the ledger names the agent's project.
- **A person cannot change the board of a project on one machine in the window** (t-13725, **decision**). Without Review and without a
  team, `apps/web/src/components/BoardBody.tsx` (`editable`) offers no new card, move, edit or finish, so a card lost before
  [ADR-0125 Amendment D](../adr/0125-review-a-task-before-accepting-it.md) can stay "Doing" there with no way to remove it. A saved ordinary board now survives a restart;
  editing its cards in the window remains a separate step. The edits would go to
  `crates/agora-node/src/mesh_server/server.rs` `edit_own_board`, which serves only a board on the board store today.
- **An ordinary handover above 500 unfinished cards needs batches.** The node now refuses the whole join and keeps its local cards; `agora doctor` names the project and count. A future protocol decision can give batches their own durable acknowledgments.
- **The ordinary join repeat map needs cleanup across project spelling changes.** If the hub merges two spellings after a folding update, a repeat under the new key cannot find an old spelling's map. The map also has no global pruning for nodes that never reconnect. A full or unreadable map leaves the node repeating while the hub logs the refusal; `agora doctor` should surface that hub state.
- **An idle Agora still wakes a laptop more often than it has to** (t-13731, t-13895, t-13912, t-19067, t-19229). The table
  [which threads wake it](../design/performance.md#which-threads-wake-an-idle-agora-t-13895-2026-12-23) names each one, what it looks at and the
  risk. On Linux hub and node together wake 43 times a second with no agent (80 before t-19500); on one Mac they went from 121 to 50 before that, and the keeper from 43 to 11 with eight quiet ones. Left is the inbox writer (about 18), which needs
  the crash part of the benchmark described under that table first.
- **The node asks once per agent whether the keeper still runs, not once for all of them** (t-19500, 2027-01-02). In each pass of
  `agora-supervise`, some seven a second, `Current::live` in `crates/agora-node/src/holder.rs` asks `HolderSession::gone` for every agent,
  though the agents of one keeper ask about the same process. Since t-19500 such a question wakes nothing, so only its small processor time is
  left. Once per pass and keeper would do, as long as an end between two agents of one pass is not missed.
- **Each terminal asks once a second whether its agent has ended** (t-19404, t-19500, macOS): with 8 quiet agents most of the 12 wake-ups a
  second the node has more than with none. One question a second for all of them together was built and measured, and left out: node 112 to 115
  and then 100 to 111 wake-ups a second, CPU about 0.66 and 0.59 % of one core; keeper 10.4 and 9.0. An agent's end was seen no sooner (27 and
  26 ms), for some 100 lines at the end of a terminal's output, on three systems.
- **State, Git and file events still cost a commit each: measured, not worth code today** (t-13731, t-15557). `crates/agora-hub/src/event_run.rs`
  `quiet` lets seven kinds share one. With an agent's state, Git status and changed files let in too (2026-12-26, Linux, debug build, one real
  link, every agent changing its state and a file every few seconds, 45 s, one run each): 8 agents sent 4.6 events a second, commits 206 to 188,
  the hub's time 123 to 120 ms; 24 agents 13.6 a second, 610 to 373, 317 to 254 ms, about 0.14 % of one core saved. No Git or file event came
  without a window open. Look again if a hub with hundreds of busy agents, or a slow disk, shows the commits. The changes of a board, the
  busiest stream measured, need a read of their own.
- **A drive that takes more than three seconds to answer can still miss a check** (t-13863, t-16080, t-19194).
  The changed-file count and the reminder about uncommitted work each give known slow folders up to three seconds
  in total per round. Folders take turns. A drive that always takes longer for one question gets neither check.
- **A configured project on a silent drive can still delay startup** (t-13820, t-18818). The complete project identity lookup, including
  `.agent-project.json`, retains its shared 40 s opportunity. The first automatic resume round runs on the final worker after startup;
  it no longer adds a serial 10 s wait before the control socket. The 2026-12-26 held-system-call measurement was 50 s (40 s for the
  project, 10 s for the first agents), or 10 to 13 s with only an agent's folder there: those are historical results, not a new measurement.
  Up to 40 s for a project remains. Registering a project that answers after startup needs an ADR decision: ADR-0157 Amendment A fixes
  the configured projects for the run. A separate idea to measure, not implemented, is a grace period after the last folder that answers
  while retaining the outer 40 s and waiting it all when none answered. Ten seconds is only a proposed grace; check cold Windows starts
  before choosing one. This idea changes no late-registration rule and is not part of t-18818's patch.
- **A drive can still hold a workspace clean-up inside a system call** (t-15568, t-19077). After the folder probe, each Git check
  has 120 s. A timeout or a read warning even on a successful status keeps the workspace. On macOS a stalled status with a shorter
  test limit left the first workspace in place and the pass removed the second. The limit cannot interrupt a direct file read such
  as checking a worktree's links, or a removal already in progress. Neither was seen to hang.
  Even a harmless warning that persists, such as an unreadable global excludes file, can keep every workspace on every pass.
- **What the check of a folder made again does not see** (t-13863, `folder_place.rs`). A folder made again within the first moments of a run,
  before its numbers are kept; a file system that keeps no time of making and gives the old file number again; an ended agent whose row
  stands on the same path as a running one of the new project (both rows name the folder by its path, so its files are shown for both);
  a link in the place of a folder with neither Git nor a project file, that leads to another such folder (t-15664).
- **Two spellings an agent package's `.tar.gz` is still refused for** (by reading, no listed package known to need them). A `cmd` with
  backslashes (`.\pkg\tool.exe`, as the converter writes Windows entries) finds nothing in a `.tar.gz`
  (`archive_program_missing`). And an archive made with `tar -C dir .` holds an entry named only `./` for the folder itself, which the
  spec refuses as `archive_unsafe_path`: harmless, but then the whole package cannot be installed.
- **A WrongStack conversation held by a run outside Agora can still be picked** (ADR-0154 Amendment A, t-15493). The node
  refuses a conversation its own agents hold or are loading, but looks for no sign of a `wstack` started by hand on the same
  conversation (whether WrongStack leaves one, such as a lock beside `acp-sessions/<id>.json`, was not checked). Such a session
  is listed, and its load is WrongStack's to answer.

- **The window does not name a changed older agent description in a machine's manifests folder** (t-15503 B, **decision**). An unchanged shipped
  copy is passed over by itself; a changed one older than the built-in kind is named only by `agora update`, `agora doctor` and the
  node's log, with `agora manifests set-aside KIND`. Showing it in the window needs a schema step, proposed in
  [ADR-0215](../adr/0215-the-window-names-an-older-agent-description.md) (t-15526); it waits for the maintainer.

- **Decide how to explain a refused replacement on a volume with fixed permissions** (t-13631).
  Before enabling `files.write`, decide what the window should say if a volume reports every file as
  writable by everyone and cannot store the narrower mode required by T53. The writer refuses the
  replacement before rename. The mode decision has unit coverage, with no run on a real FAT volume.
- **Some missing activity log rows are not in the hub's status count** (t-13611 follow-up). The CLI has its own store connection, so its warning about a missing row is local to that command and does not enter the running hub's status count. `plugin_catalog.rs` writes its rows only for that CLI; the running hub reads the catalog and writes none.

- **Some window work still waits on the hub store on a runtime worker** (t-15856). What a command the hub answers itself reads or changes
  in the store (settings, clipboard, notices, boards), and GitHub answer verification (`crates/agora-hub/src/server/github_prepare.rs`)
  for the owner's own GitHub steps. The routine yes/no takeover check of an open window now reads an atomic verdict initialized at hub
  open and published only after a successful read or durable step-down. Full-record callers remain: a window's initial check
  (`crates/agora-hub/src/server/client.rs`) can still wait on the cache mutex while step-down writes. If the startup takeover read fails,
  its verdict remains unknown: the window retries the synchronous read and still treats a read error as no record, as before.
  The activity log rows of commands no longer wait on the worker while the store is in use; a free store on a slow disk still holds
  the worker for as long as the disk takes. See the [window access wait report](../reviews/2026-12-23-window-access-wait.md).
- **Window access queue under 64 competing windows** (t-13504 follow-up). The fair queue kept a second window's heartbeat live during a 500 ms store hold, but raised route p95 by roughly 50–75 ms under a repeated 20/25 ms hold on Linux; remeasure and tune if this load becomes typical.
- **An audit first write can be lost when the hub crashes before a routed command answers** (t-13600 follow-up, T108). The same holds for a row still in the queue behind a store in use (t-15856): the command has gone out, the row is written when the store is free. Answer-time retry and the local `agora status` loss count cover completed replies; they cannot recover a command whose process died before its answer. Counts reset at hub restart; a full disk can also refuse the count file, leaving stale counts for that run until a later write succeeds and the hub log as the remaining signal. The hub writers covered in t-13612 count and log a failed row without retry; whether any of those rows should get a retry remains open. CLI catalog commands log a failed row or show a local warning, and do not enter the running hub's count.
- **Check a slow send and draft recovery on real phones** (t-13424, **human**). On an iPhone and an Android phone, hold back the
  answer to a text send. Check that the composer explains the wait after 1.5 seconds and keeps the words until the answer.
  Try the [draft recovery limits](../ux/image-paste.md) too. See the [phone report](../reviews/2026-12-22-phone-daily-use.md).
- **The window does not say why an agent with an unsaved last state was not brought back** (t-15507, ADR-0060 Amendment D, schema).
  The node's log names it, and the window shows it like any interrupted agent. A word `state_late` beside those of ADR-0205
  (`AgentInterrupted.not_brought_back`) would say it. Take it with the next schema step.
- **The hub is not told that events were dropped on a full disk** (t-13332). A node keeps up to 4 MiB of events in memory while its
  disk refuses them. Past that it drops the oldest and says its agents' state afresh, but nothing tells the hub or the person that
  something is missing in between. See the [full disk report](../reviews/2026-12-22-full-disk.md).
- **The hub keeps freed memory in many allocator pools: measured, no cap** (t-14134, Linux). After an hour of fast everyday use the hub
  had gone from 24 to about 60 MB; nothing it holds grows. With one pool its worst keystrokes took about twice as long under heavy output,
  and two pools were not shown to cost nothing, so it keeps the default
  ([figures](../reviews/2026-12-24-does-anything-grow.md#fewer-pools-measured-no-cap)). Not measured: an hour with two pools.
- **A start can wait behind a keeper that does not answer** (t-15499; as before it). When a keeper's link failed, it is silent, and no keeper of
  the newest version runs, the start of another agent waits up to 10 s for it, once in 30 s.
- **A start larger than the link's buffer still costs the link of a late keeper** (ADR-0202 decision 1). The node gives a frame 5 s to go out. On
  Unix it asks for 1 MiB of room, which a system may cut (Linux by `net.core.wmem_max`: about 200 KiB of the link's small pieces where
  that is the default 208 KiB); on Windows the pipe has 64 KiB. Keeping a half-sent frame and sending the rest once the keeper reads
  again would close it.
- **Agents of a keeper that was silent for 30 s at the node's start wait for the next start** (t-13472; the start waits that long while a
  living agent of its own runs in it, else 10 s). They run on and are shown as interrupted, still running; the window says that they are
  taken up at the next start (ADR-0202 decision 3). New agents run in the node itself meanwhile and end with it. The start's sweeps spare
  what their runs need later (t-18809): mail, hooks file, pictures, terminal modes, job recipe, a chat agent's modes and always answers.
  Not spared, on purpose: messages that waited for their turn (the person is told they were not sent); the grants of shared servers, so
  such an agent is without them until it is started anew; its cards, which others can take while it may still work on the same files.
  Taking them up in the same run is not built, as no real case is known. Should one show up, the cheap way is a node that starts itself
  again once the keeper answers and nothing runs in the node itself; that is the maintainer's to decide.
- **A few Mesh waits still look ten times a second** (t-13368, t-19198, t-19509). Left: a connection with a job or helper wait, a version 3
  host's held prompt, a host-mode run's connection, and on Windows a quiet connection. Each costs about 10 wake-ups a second on a Mac; a
  helper wait also lists the node's agents each time (0.05% of a core with 8 agents, 0.11% with 40, release build). All but the host-mode
  connection last only while a helper, a job or a question does, so they stay. A host-mode run's lasts as long as its agent (WrongStack
  only). Once the look a second behind the wakes has found nothing for some weeks, it can be rarer. See
  [the measurements](../design/performance.md#structured-agents-and-the-waits-that-are-left-t-19509).
- **Start and remove on a login service that macOS loaded itself at login: not tried** (t-13285, agent-36). Agora now knows such a job
  as its own (`path = (submitted by smd.<pid>)`), so `agora service remove` reaches `launchctl bootout` and a start `kickstart`. Only a
  real login makes such a job; try both on a test account's own entry after logging out and in.
- **Which id Claude Code's hooks report after it moves a running conversation in place is not measured** (t-12337, agent-249).
  The node keeps the held (launch) id for the live run, so if the hooks name the new file's id instead, decision 6 refuses them.
  A person would see the agent's card stuck on a stale state (hook states stop, only the screen speaks) and its stand mail stop,
  until its next resume (which runs under a new id and heals it). On blackview no Claude agent's hook states have reached the hub
  since 12-17/18 (agent-279's count, m-…875); whether that is this or another cause is open. Measure at the next login-change fork:
  the session ledger's `session_mismatch` flag for that run says the hooks named another id.
- **A real Claude Code question can still read as not waiting from the screen when quoted text sits in its last rows** (t-12312,
  agent-249's read). The six blocked rules give way to "· esc to interrupt" or a whole prompt box (a rule, the `❯` row, a rule) in
  the bottom 12 non-empty rows, and a real question draws neither, but a dialog short enough to leave quoted text of either above it
  in those rows (the shortest captured one, `menu.screen`, has 6) reads as not blocked from the screen. The hooks' `PermissionRequest`
  still says blocked for a permission question or AskUserQuestion. The same quoted words also keep the `[[ready]]` rules (which
  exclude "Esc to cancel" and "Enter to confirm") from typing into an idle agent until its screen changes. Unverified on 2.1.353:
  the exclusions rest on the 2.1.319–2.1.351 captures.
- **Two models in one WrongStack session file** (left from t-12073, 2026-12-20): one recent WrongStack session file on blackview names two models in its `llm_response` lines. Whether that is a switch or a helper
  writing into the same file was not checked (content was not read). If it is a helper, the chip would show its model while it works.
- **The refocus check of ADR-0200's card is owed** (t-12689, **human**, from the ADR's "Owed after the push"). With a real Claude Code on Linux and
  a card open in Needs you, give the window the focus again and see that the card stays and still answers. It needs a person with a login
  there; no code waits for it.

- **Check terminal scrolling on an iPhone and an Android phone** (t-12031, **human**). In WrongStack, drag down for earlier messages and up
  for newer ones. Check that a tap or sideways drag does not scroll and that a long press still selects text. The desktop browser
  tests simulate touch events and cannot check native selection on a phone.
- **Which real ACP agents take a prompt of images alone** (ADR-0199 Amendment B, "Measurement the build owes"; agent-272, 2026-12-20).
  The node sends the image blocks with no text block, proved with `agora-fake-agent` only. A person's run per chat kind (claude-code,
  codex, gemini, opencode, ...) records whether each answers it or refuses it (`adapter.turn_failed`); the record goes into the ADR.
- **Measure whether large uploads slow typing** (ADR-0199, t-11788; no limit until then, the maintainer, 2026-12-25). A frame carries up to
  1 MiB. The hub limits outstanding commands to 256 per window and queued commands to 1,024 per node. These counts do not bound
  the byte rate of uploads. The node checks each image chunk against 512 KiB after relay. Measure first; a
  byte budget is a new question.
- **A long conversation can still fill the image room of a terminal agent** (ADR-0199, t-15494, 2026-12-25). An agent may hold 32 MiB and
  64 images. A chat agent that was given an image's bytes frees it when it answered; an agent that opens images by their path (every
  terminal agent, and a chat agent whose adapter takes no image bytes or does not report its turns) keeps them until it ends, because
  Agora cannot know when it has read one, or reads it again. Files are not aged out for that reason.
- **An image from the menu's Paste in the Linux desktop app** (ADR-0204, t-15490; a choice for later). Only Alt+V brings an image. For the
  menu a left click would have to count as a press too, and a hub that was taken over could then take a copied image at any click.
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
- **After a laptop woke, the hub link took 40 s that the log could not explain** (t-15572, AERO, Windows 11, 0.3.102, 2026-12-26). It
  slept 6 h 46 min and woke at 11:16:53. The first dial at 11:16:54 got "unreachable host" (10065), Windows had its Wi-Fi again at
  11:16:57, and the link stood at 11:17:37, though by reading the node waits at most 1.5 s between two dials then. Seen once. Since
  t-15573 `node.log` says `hub link: up again after N s, dials: M`: few dials mean one that hung, many mean a network that was not there.
- **An agent is not told what it missed on a channel while its machine was offline** (t-15572). A `#channel` post is not kept for a
  machine that is offline (`docs/specs/mesh-tools.md`), so after a sleep its inbox goes on as if nothing had been said. Direct messages
  are refused to their sender with `node.offline`. Left as it is until it hurts somebody.
- **The real-turn check of an image path is owed for Claude Code, Codex and WrongStack** (ADR-0199, t-11671, **human**, 2026-12-20; WrongStack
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
  namespace mode (ADR-0151), with a unix socket kept for a local model. Not built: no decision yet. The window says
  "Confined to its folder, no internet" on such a machine since 2026-12-25 (t-10728).
- **The linker's identical-code folding for the Linux binary** (t-10993, **decision**, 2026-12-19; a build setting, so a decision of its own, not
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
- **Count the sign-in screen's imports with its entry?** (2026-12-24, **waits for the maintainer**). On tree
  `0279fdd0f4d6`, `scripts/check-web-size.mjs` counts 203,334 gzip bytes for the entry and 766,353 for the window.
  Run its `imported` walk from the entry too. All seven imports (17,102 bytes) already count toward the window.
  Counting them once on the sign-in side gives 220,436 and 749,251 bytes. The proposed 220,000 and 767,000 split
  would miss by 436 bytes at sign-in. The session still fits at 969,687 of 987,000 bytes. Keep the current check
  until the maintainer decides how to count shared files and divide the same total. These sums are to be measured again before that:
  on 3b64dba97 (2026-12-28) the entry is 200,638 and the window 699,539.
- **Project specialists in running flows and board handover** (t-7148, ADR-0185, 2026-12-14).
  The owner can assign a specialty to a run and reuse its brief at launch. The wire fields are defined.
  `flow.specialists.v1` is advertised since ADR-0185 step 14 (t-9230), after the owner UI, both writers, restarts, relay, the pin and
  live-run checks and the stale-pin pause were built. Left: the real-machine checks of
  `docs/reviews/2026-12-16-specialist-acceptance.md` (real agents on two machines), and lossless board handover before permitting
  joins with definitions. ProjectTeam carries only base roles.
- **Additional conversation sources** (t-7148, ADR-0186, 2026-12-14). Add documented adapter event sources
  and readers with fixtures for ordering, run identity, rotation and redaction. Other terminal agents currently
  show their retained scrollback in Conversation.

- **A late flow review of work reported more than once still asks the person** (t-6675). A flow's review card does not store which
  report of the work it was made for, so only the review of a first report takes the person's decision by itself. Storing it needs a new
  version of the board's file on a machine, as an older Agora refuses a field it does not know.

- **A confined adapter still ends at a node's restart or update on macOS; on Windows a confined terminal agent is kept behind the off
  switch** (t-6439 F2662, 2026-12-12). The proof is in [the review](../reviews/2026-12-12-evidence-audit-restart-from-window.md), and the window says which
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
  - **Who it concerns on Windows today: nobody by default.** The default policy is `sandbox = off`, and Windows confinement is off
    (`winconfine.rs` `ENABLED = false`): a node set to `worktree` is refused before start, so no confined agent exists there unless
    `AGORA_WINDOWS_CONFINEMENT=1` is set for a check. On by default waits for ADR-0050's token change (the maintainer, 2026-12-19: a
    confined Claude Code needs a shell tool), not for more kept-start work; the items below are what is left before then.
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
- **The real-turn check of Claude Code's task plan is owed** (ADR-0168 Amendment B, t-12009, **human**, 2026-12-20): the fold that makes Claude
  Code's `TaskCreate`/`TaskUpdate`/`TaskGet`/`TaskList` calls its plan takes their keys from Anthropic's published Agent SDK
  reference, not from a session (t-11616: no real session files), so nobody has seen a real turn's task list become the plan in the
  Chat view. One person with a login, once: start Claude Code in Agora on a model that offers its Task tools (the default where any
  are offered), ask for a task of three or more steps, and look for the plan card in the agent's Chat view and its steps' ticks as the
  work goes on. If the calls show only as steps, a record's keys differ from `task_update`/`task_result` in
  `crates/agora-adapters/src/transcript.rs`. Known limit, not a bug: a task made before the node began reading shows only once
  something names it.
- **The real-turn check of Claude Code's todo plan is owed** (ADR-0168, t-12000, **human**, 2026-12-20): the reader takes a `TodoWrite` call's
  keys (`todos`, `content`, `status`) from Anthropic's published Agent SDK reference (`TodoWriteInput`), not from a session (t-11616:
  no real session files), so nobody has seen a real Claude Code turn's todo list become the plan in the Chat view. One person with a
  login, once: start Claude Code in Agora on a model that offers its todo tools, with `CLAUDE_CODE_ENABLE_TASKS=0`, ask for a task of
  three or more steps, and look for the plan card in the agent's Chat view. If the call shows only as a step, the record's keys differ
  from `todo_plan` in `crates/agora-adapters/src/transcript.rs`.
- **A shared skill's header lines that only a lenient reader takes as keys** (t-5148, 2026-12-09). `skill_header_ok` gives a header
  that holds, after a key, an indented line shaped like `allowed-tools: Bash` (`description:b` is refused since c78c34857). PyYAML cannot parse such a header, so
  a strict reader sees no key. Claude Code retries a header that fails to parse ("changed its line endings and quoted values"), and
  what that retry reads from these lines was not shown: it needs the real agent, which audit probes do not run. Close it with a red
  proof against the agent's own reader (a person's run, or a reader the agent's makers publish). Not a stricter node rule without that
  proof (agent-204, 2026-12-09): one could refuse legitimate nested values. Record: `docs/reviews/2026-12-09-evidence-audit-shared-items.md`.

- **The desktop app twice changed `hub.json` without a click on Connect** (t-4246, WHITE). A scratch hub replaced the
  unreachable saved hub. Ten starts did not repeat it. If it recurs, check the `connected` line in
  [connect.log](../../apps/desktop/README.md) for the process and cause.

- **A candidate reaches a member on another network only at the one address the hub saw it at** (ADR-0086 Amendment E, t-3558). The hub tells
  each standby where the others replicate from (`ReplicaMembers`), so a VPS or a machine behind one Tailscale address is asked directly. Not
  reached: a member behind a router (the hub sees the router's address), one that came through the owner's proxy, and one whose firewall lets
  nothing in on UDP 7446. Not tried on real machines of different networks.
- **Remove `agora hub takeover --accept-unknown-lag`**, its audit row and its words, once the oldest supported hub offers
  `hub.replica.head.v1` (ADR-0086 Amendment D item 5). Until then a copy kept against an older hub needs it.
  Check: the oldest release the update path still accepts.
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
  - **Group commit of a node's events**: seven quiet kinds share a commit since c616d650f (`event_run.rs`). The wider form, for every kind,
    is designed and parked: build it when ingest misses the offered rate or real groups reach 8 events
    ([design](../reviews/2026-12-09-hub-group-commit-design.md)).

- **The direct terminal path** (M3.8, ADR-0023, t-6740): measure a key's echo with window and node on one machine and the hub across a WAN
  (`browser-harness.mjs`'s remote mode) once such a machine is free. Built only if the echo passes 16 ms, expected beyond about 7 ms of
  round trip.
- **Desktop links need real clicks** (t-2886, **human**). Linux needs [L1–L4](../reviews/2026-12-04-desktop-links-checklist.md)
  and [B1/B2](../reviews/2026-12-05-desktop-linux.md). Windows needs B1 in the dark theme and B2 on the fixed page.
  B1 opens the saved hub in the browser. A second press within a second (B2) should neither open it again nor show an error.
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

- **A restart can go on without knowing whether its forked conversation was written** (ADR-0118 Amendment D). It waits while the looks (50 ms per
  tick) run out, but after five of its own, or 5 s behind others, it resumes the agent's own session. Only a sessions folder that stays that
  slow gets there. An agent never spoken to then goes on from an empty session; the conversation it came from stays on the disk.
- **Agents whose own state reports are missing** (ADR-0118). Without them the state is read from the screen.
  - **A confined agent on Windows**: its hooks run in Git Bash or PowerShell 7, and neither starts confined (Amendment E found no way).
  - **Claude Code on Windows without Git Bash**: the node has the PowerShell form (`windows_powershell_min_version`), and the shipped
    manifest leaves it off until a report is seen to reach a node there. The Windows Sandbox refuses the unsigned `agora.exe`, so
    this waits for code signing or a machine without Git Bash.
  - **Codex signed in** on macOS and Windows: [the signed-in runs](../reviews/2026-12-12-hook-mail-real-runs.md) verified that
    `Stop` waited for mail and woke on both. [All six hooks ran on macOS](../reviews/2026-12-06-codex-hooks-macos.md) with a
    fake model. Check that the node gets all six state reports with a real login on each system. Codex silently ignores unknown names.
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

- **An Antigravity agent with a dev server left running may stay Working** (2026-12-26, not seen). Its manifest's `background_work` takes a
  running command or helper from the footer's count; whether that count leaves servers out is not known. While it says Working, a task
  handed out waits (`task_dispatch.rs`), a pause waits for its rest (`daemon/pausing.rs`), and no notice is typed, which matters only where
  a person added the mesh server to it by hand. Look at `background_work` again the day this kind gets the mesh tools.
- **Nothing says that an idle agent has something running in the background.** Claude Code counts shells, monitors and helpers under its
  box, Antigravity its tasks; a small mark beside Idle, for every kind, would be the honest state. A feature: it needs a field.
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
- **Check the first frame of the desktop window on Linux and Windows** (t-12496, **human**). On a dark system, look for a white
  flash before the page appears. The colour set in `ground.rs` fixed it on macOS (16/16 starts). The other two systems
  still need a measurement.
- **Restart after a manual Linux install** (t-6046). [The commands manual](../manual/commands.md) covers the restart.
  Letting the supervisor restart itself and the node when the program changes needs an ADR on the services' lifecycle.
- **Show the Linux administrator step sooner** (t-6046). The machine reports it at start and resync. Reporting it while
  running needs an amendment to ADR-0151 and a new message because `NodeOnline` resets the hub's view of the machine.
- **Codex's added context reached the rollout, but the reply didn't use it** (t-6330, ADR-0175 decision 1, 2026-12-12). On codex-cli
  0.175.0 the `PostToolUse` `additionalContext` became a `developer` message, but the model didn't name it in its reply. A blocked stop
  did keep the turn going ([the note](../reviews/2026-12-12-hook-mail-real-runs.md)). Re-check on the next Codex release. The same note
  has real runs of the stand in `Stop` on macOS and Windows too; the added context of `PostToolUse` was seen on Linux only (**win**, **mac**).
- **3D Office on Windows** (t-16095, 2026-12-28, six agents, five fresh Chrome runs each). Median click to first frame: WHITE 1,168 ms, AERO 947 ms. The environment map took 21% and 28% respectively.
  On WHITE, trying three.js `compileAsync` before the first draw increased the median time from Plan to the first 3D frame from 766 to 960 ms (t-15859).
  WHITE again (t-16859, RTX 5080, same six agents and five fresh Chrome runs per case, web sources as in 245b80394): deferring
  the environment map to the next frame and fading in reflections cut the first frame from 1,084 to 668 ms, but map generation then
  blocked the next frame for 463 ms and full lighting took 1,517 ms from the click (medians). Omitting the initial blur alone
  took 1,015 ms to the first frame. Neither change shipped.
  One untested option for a second opening is to reuse the map. Measure retained memory and check pixel equality before considering it. This would not speed up the first opening.
- **A phone's frame time in the 3D Office** (t-6313, **human**, 2026-12-12; **mac**). The review's "Pending numbers" still asks for a real
  phone's frame time at 5 and 12 machines (the mac GPU numbers are in). `scripts/perf-office-matrix.mjs` with `AGORA_PERF_PHONE=1`
  only emulates a phone's size on the desktop's GPU; a real device needs Safari's Web Inspector or Chrome's remote debugging.
- **A node attests a pinned specialist revision once instruction delivery exists** (t-7148 step 09a, **decision**, 2026-12-16; a decision for the maintainer). The node checks a pinned give's agent identity and run id; the revision is the hub's check (`check_pins`), because the node keeps no specialist table and nothing delivers specialist text to an agent yet. Option A: the owner-signed team statement carries each member's assigned revision (a team statement field, so schema) and the node compares it with the pin.
- **After a killed node, a job's double fork can run on** (t-12903, t-15627, ADR-0197; macOS, and on Linux a job with no scope). A child that
  made a session of its own is kept by a look every 2 s and ended by the next node; one whose parent was gone before a look is not. No
  scope holds it there; nothing known would find it surely.
- **One gap stays in a running job's figures** (ADR-0197 §3, t-12005). The jobs' share of the machine's load is not shown, so "the rest
  of the machine" still counts them (the breakdown's jobs line says so).
- **WrongStack's chat version counts no tokens in Usage (t-13188, 2026-12-22).** `wstack acp serve` 1.8.20 sends ACP `usage_update` with
  `used` and `size` only (the context's level), never input or output tokens or a cost, and writes no `sessions/*/*.jsonl` that
  `[usage.file]` could read, as the terminal version does. Seen with a stand-in model in a sandbox: four turns, four `usage_update`,
  and the released 0.3.93 node passed the level on. It needs WrongStack to report them; the bridge already takes a `cost`.
  Looked up on 2026-12-22 (t-13262): ACP's published schema (`schema/v1/schema.json`) has no token counts, and its draft takes `usage`
  out of the `session/prompt` answer, because agents filled it with different things. The draft's way is a `token_usage` update per
  model call, asked for with `clientCapabilities.session.tokenUsage`, and `cumulativeUsage` on `usage_update`
  (`docs/rfds/token-usage.mdx` there). Read those once they are in the published schema; not the prompt answer's field.

- **A chat agent that is not in standby never hears of its mail while idle** (t-14604, read on e75ba1941). `mesh.wake_terminal` covers
  terminals only (`mesh_notice.rs`), and `mesh.tell_idle`, for agents another agent started, is off by default. The sender is told; the
  chat agent is not. Covering chats under the same line is a change of ADR-0167's rule, so an amendment first.

- **A first standby wake does not look at the plan** (t-15534, **decision**, a question for the maintainer). Since ADR-0167 Amendment E a telling
  again waits while the agent's kind has a plan window at `critical` or `exhausted`; the first wake for a new item does not, as before
  (`Notices::plan_limit` is read only by the resume for mail and the tellings again). Holding the first wake too would change what an
  enrolled agent does today; decide before building it.
- **Who may wake an idle agent is set only in a file** (2026-12-25). `mesh.wake_terminal = off | leader | any` is a line of the node policy,
  read when the node starts; the window neither shows it nor offers to change it, so a person whose agents stay asleep cannot see why.
  Showing it needs a field in the node's snapshot, and changing it from the window is a policy change the node must check itself (ADR-0020).
- **A request's words are three or four letters wide on a small phone with large text** (t-18037, 2026-12-31). At 320 px with 200% text
  the card on Home keeps its two icons beside the words. Nothing is cut. Below the icons the words would have the whole width; the card's
  words, order and buttons would stay. Where a request's parts stand is the maintainer's to decide.
- **The desktop window's least width does not know Windows' text size** (t-18441, 2026-12-31). WebView2 multiplies the monitor's scale by
  Accessibility > Text size (`RasterizationScale`, learn.microsoft.com/en-us/microsoft-edge/webview2/reference/win32/icorewebview2controller3),
  so the page gets fewer CSS px. `minWidth` 480 in `tauri.conf.json` is then 320 at 150 % and 213 at 225 %, narrower than any width that is
  tested. Computed from the document, not measured.
- **The threat model lacks a row its Turkish page cannot have yet** (2026-12-30). The website's build holds both pages to the same rows and
  code words, and `website/` is changed only with the maintainer's word. So T174 (the pictures kept on the agent's machine) stands in
  `docs/ux/image-paste.md` 5b, and a test in `chat/tests.rs` keeps the name `a_seed_keeps_at_most_six_well_formed_images_on_a_persons_text_entry`
  although it covers an agent's words and tool calls too. With that word: T174 goes back to the table, the test gets its true name, and the
  Turkish T164, which still says that no command reads an image by its id, is corrected.
- **A change still pays for all agents once** (measured 2026-12-31, `scripts/perf-board.mjs`, AERO). With 500 agents and about five changes
  a second the window works 47 to 50 ms of each second with Home open (76 agents: 21 to 24 ms), after its list of agents is made once a
  change and no longer seven times (t-17994). What is left is that one list, the boards and the drawing. A change should cost what it changes.
  Measured again 2027-01-01 (t-18968, about four changes a second, not minified): the drawing is most of it, 40 of 68 ms on Home and 82 of
  142 ms on a board; making the list takes 11 to 12. Two mends are in, and a board went from about 140 to 116 ms a second, Home stayed
  (`docs/design/performance.md`). Two more were tried and gained nothing beyond the spread of three rounds, so do not build them again
  without a new profile: reading a lane's edge outside the drawing (board 113 after 116), and keeping the object of every agent that did
  not change (board 120 before and after, Home 61 and 59). Why the last one saves nothing was not looked into.
- **The website's build belongs before a round is frozen** (2026-12-30). It ran last in round 64 and found two pages that differ from their
  Turkish ones when the tree was already under test on five machines. It takes a quarter of a minute.
- **Hub address preference limits** (t-18971, t-17817, t-18252). Slow rounds after five minutes without the hub deliberately keep the
  original address order. The disk hint is written only after an accepted connection settles; a pair skipped while another write
  runs is not marked saved and is tried again at the next settled connection. A refused connection clears this process's memory,
  not the disk hint: a later process can try that address first again, still only for the same signed record and a current candidate.
  No hint changes a trust decision. An unreadable one falls back to the original order; a failed write may leave the previous hint for a
  later start, still bound to the exact record and the current candidates.
- **A stopped flow does not tell its owner that the board was behind the log** (t-18371, by inspection, 2026-12-31; narrowed by t-18379).
  After a hub takeover the leader gets the reason, and a press refused on a card held behind says why and what to do. The task's
  history still has no line for it, so the flow's page and the TUI cannot show it. Add a `BoardBehind` line to the history of each task in
  hand, shown in both, in English and Turkish.
  Read-only review through 85 (t-18980, 2027-01-01) found no distinct cause in the published events: `stopped`, `inconsistent` and
  `refused` also describe other cases, and only the leader's notice names this one. The proposed `board_behind` word for the existing
  pause reason and flow-history text awaits the maintainer's protocol decision (t-18777); older readers would keep their generic line.
- **Letters still being put together can be lost when the page is drawn in that moment, seldom** (t-18239, t-18744, 2027-01-01). Every other
  typed text is kept by `apps/web/src/keys/keepTyped.ts`. It leaves out a composition (an input method, a dead key, a phone's suggestions):
  a value written back there ends the word and doubles its letters (seen in Chromium). So React can still write the old value back between
  the browser's `input` event and its own listener there, as before. Nobody has told of it. Look here first if a person who writes with
  an input method or a phone's suggestions tells of lost letters.
- **"Finished and idle" can be missed or said twice in rare moments** (t-17930, read in the code, 2026-12-30). An agent that stops within three
  seconds after a lost link came back is not told, since the window cannot tell it from one that stopped during the gap. With two windows in
  the background, the one that tells (`net/tellOnce.ts`) may have been opened after the agent stopped and never saw it, and then nobody tells;
  or it tells and is closed just before the other window's time comes, and that one tells again. Mend: keep what was told, per agent and
  stop, where all windows of a person read it, as the read marks are.
- **More places type the product's name than in December** (2027-01-01). `scripts/check-brand.mjs` counts 1,923, its baseline says 1,498: 26
  are in code, the rest in the locale files. Nothing runs its `--ratchet` mode. The flip (t-10324, [shelved](shelved-cards.md)) changes the
  locale files by a tool; turn the mode on with it, and take the names in code from the shared constant.

## Windows (**win**)

- **Git Bash's interactive shell loses the first key typed after a window resize** (t-15545, measured on WHITE 2026-12-26, Windows
  10.0.26300, GNU bash 5.3.15 of Git for Windows). Seen once as the red of `cli`'s `start_attach_stop_from_the_command_line` (the shell
  got `tty size`). The raw-reader controls lost none: straight into an `agora-platform` pseudo-console 19,800 keys over 3,382 resizes, and through
  `agora terminal attach` 6,600 keys over 900 resizes, each read raw and written to a file, every key once and in order. Interactive
  `sh -i` with nothing of Agora's in between: the first key after a resize lost in 17 to 33 lines of 100, at 0 to 200 ms after the
  resize; none without resizes; `cmd.exe` none. Not run: the window's own input path on its own (it ends in the same pseudo-console as
  the attach), and 0.3.102's program (nothing of ours is in the loss). Nothing to mend here; the manual says it (`scripting.md`), and
  `keys_through_attach_while_it_is_resized` watches our own path. Look again with a newer Git for Windows.
  2026-12-30, on another Windows PC with bash 5.3.20, through the phone-sized window (`cat -v` typed after 390 > 360 > 390 px, 20 tries a
  program, in turns): 0.3.111 lost the `c` 6 times, round 64 twice. The window sent it and the machine took it each time. Half of the tries
  waited until the size had stood still for 500 ms, and lost as many (3 and 1): 500 ms of stable size did not prevent the loss, beyond
  the 0 to 200 ms interval measured above. `e2e-phone.mjs`'s row "Esc and Left from the key bar" can go
  red by it on Windows: 2 of 2 with the web served from a folder, then 0 of 3 with each program's own web.
  2026-12-30, Windows: alternating eight round 65 and eight round 66 runs of that Esc/Left check gave 6/8 and 8/8 passes at
  49 × 43 with one accepted size request each; the failing round 65 screens showed Windows `AT` help, consistent with `cat -v`
  losing its initial `c` (t-17693).
  2026-12-30, AERO, Windows 10.0.26300, GNU bash 5.3.20: a direct native ConPTY host, with no Agora client, hub, node or holder,
  sent each test byte once. A test-only shell function wrote a marker to a private file; a command with its first `c` missing was
  recorded separately. Each row has 20 completed trials (columns × rows, not pixels):

  | Native interactive-shell condition | First `c` missing |
  | --- | ---: |
  | No resize, 49 × 43 | 0/20 |
  | Same size, 49 × 43 → 49 × 43 | 0/20 |
  | Height, 49 × 43 → 49 × 36, immediate input | 5/20 |
  | Same height change, input after 50 ms | 4/20 |
  | Same height change, input after 200 ms | 12/20 |
  | Same height change, input after 500 ms | 3/20 |
  | Burst, 45 × 43 → 49 × 36 → 49 × 43, immediate input | 6/20 |

  Thus 0/40 without a changed size and 30/100 with one; the waits are experiment conditions, not a typing delay to add to the product.
  With the same host, `read -e` wrote the entire returned line to a file: no loss in 20 unresized trials, and six lines missing only `c`
  in 20 height changes with 50 ms before input (all six reads returned success). The resized `read -n1` control was invalid: its reader
  ended before input in all 20 trials; its empty files do not mean 20 lost keys. Setup errors and intentional negative calibrations
  are separate from these counts. This reproduces the symptom without the Agora path; it does not by itself identify the internal
  Windows, MSYS, Bash or Readline cause. Related external reports are [MSYS2 #414](https://github.com/msys2/msys2-runtime/issues/414)
  and the [Git for Windows runtime candidate #158](https://github.com/git-for-windows/msys2-runtime/pull/158), open and unmerged when
  read on 2026-12-30. The candidate was not installed or validated locally. No product input delay, dummy key or replay is proposed.

- **An agent that restarts gets none of its shared servers when another program holds its servers' file for a moment on Windows**
  (t-15487, t-15488, t-15520 rest). `shared_items.rs` `prune_for_restart` removes the file on purpose when it cannot be written again (a
  revoked server must not stay), and it runs inside the supervisor's lock (the restart hook, `supervisor/lifecycle.rs` and the kept launch
  in `supervisor/config.rs`), so it may not wait there for `agora_platform::write_private_patient`. The standby answer, the update's
  put-back, its record and a withdrawn item are mended. Planned and not built (agent-305, 2026-12-26: too rare for its machinery): the
  prune rides the folder look's road (`restart_when_its_folder_answers`, a thread whose answer a later tick takes; silent past
  `LOOK_WAIT` is a failed attempt); at the restart, under the lock, given is checked against the scope again without waiting (more
  revoked since: one try, else the file goes, as now); every writer of the file takes a per-agent sequence, and the prune renames only
  while it is unchanged, one try at a time inside a small mutex, so a stop or a new launch is never overwritten.
  Read-only review at 84 (t-18967, 2027-01-01) found no smaller safe repair: `write_private_patient` sleeps, while this restart
  hook still holds the supervisor lock. The folder lookup supplies no sequence for the servers-file writers or late scope check,
  so moving the prune still needs the machinery already set aside above.

- **Windows test for `agora-node/tests/git_config_cleanup.rs`** (a launch's own Git configuration goes with its launch): on Windows that file exists only
  under confinement, which is off unless `AGORA_WINDOWS_CONFINEMENT=1`; its Windows form belongs on a CI runner or a VM, not a
  person's machine, and matters the day confinement is on by default.
- **Tests that skip Windows although what they test runs there** (read 2026-12-24 on e75ba1941; the job limit/cancel, the two
  Close refusals and the quota command's limits have Windows tests of their own since). Both Git time bounds (the window's diff
  and the change counts) now run on Windows too. The tests mark the file sparse before growing it to 2 GiB (t-16971).
  The terminal's end and stop now have Windows actor tests with a real ConPTY process and a busy-output stand-in
  (`tests/terminal/busy_output.rs`, t-15608). They do not prove a real descendant outside the job: ConPTY's job forbids breakaway.
  The supervisor's "a hung write or folder holds up no other agent" and three tests beside it run on Windows since t-15522; two there stay Unix (`std::os::unix::fs::symlink`). Not to be twinned: a process that ends its output before it exits (`git.rs`),
  since no stand-in shipped with Windows does that (a PowerShell script and a C# program both keep the pipe open until they exit;
  only Python's `os.close(1)` ends it early); the busy-program limit (`doctor.rs`), a Unix `ETXTBSY`. The whole `#![cfg(unix)]`
  files, read 2026-12-24: `stop_request_wait.rs` (a signal pipe, and a child asked to stop between fork and exec; on Windows the
  wait looks every 100 ms for the session's end, which no test can bring) and `stop_restore.rs` (`restore_terminal_on_stop` does
  nothing on Windows) are Unix by nature; `private_worktrees.rs` and `local_stream_wait.rs` have their Windows cases since;
  `git_config_cleanup.rs` is in the row above. Ten integration test files check for `sh` on PATH and report its absence
  (seven in `agora-node`, two in `agora` and one in `agora-tui`). Check the Windows cases with Git's `usr\bin` on PATH.
  Having `sh` alone does not enable tests that require POSIX hooks.
- **Does Modern Standby count toward a job or check's time limit?** (t-14364, **human**). Windows uses `QueryUnbiasedInterruptTime`.
  On a laptop where `powercfg /a` lists S0 low-power idle as available (WHITE lacks it), start a long job with a one-hour
  limit and close the lid for two hours. Does it time out on wake? Ordinary sleep and hibernation do not count.

- **What agents exit with at a real Windows sign-out** ([F518467](../reviews/2026-12-22-windows-machine-restart.md), t-13371, **human**, t-15523).
  An end by itself in the 10 s before the session's end is offered since t-15523 (ADR-0060's note of 2026-12-26), shown with a posted
  `WM_ENDSESSION`. Not seen: Windows' real order, and what Claude Code and Codex exit with when their console closes. With the person's
  permission, one real sign-out on AERO (see #1231).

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
  - an ended confined agent says only "Finished", with no reason; Codex's sign-in menu was read as Idle
    (unconfined, the fixture `codex/sign_in.screen` expects Blocked since fed4dfaae; not looked at again confined).
- **Shutdown-safe state:** a real log-off / `shutdown /r` run of #1231's session-end window (on hold until the maintainer says go).
- **Windows 11 cold start exceeds the ADR-0022 budget.** After a boot the node took 2,760 ms against 200 ms (2026-11-25).
  [Warm starts](../design/performance.md#windows-11-again-on-0386-t-10809-2026-12-18) took 111–204 ms on 0.3.86.
  Measure the first start after a boot again with the person's permission.
  Measured on 0.3.102 (2026-12-26, i9-11980HK, Defender on, the node alone in a scratch home, 10 starts each, from the launch to
  "The local service is running"): warm, median 209 ms with a project and 159 ms without. The first start of a newly copied program
  took 706 and 617 ms: about 480 ms pass before its first log line. The same program in another new home is fast (123 to 142 ms).
  The second start of a home took about 500 ms more, because the check of `<home>/bin/agora-browser.exe` read the new copy whole.
  Mended the same day: with the note beside it (ADR-0196) the second start's median went from 610 to 146 ms (eight homes each).
  Left: the first start of a new program file, and the first start after a boot.
  Seen beside it on 0.3.107 (2026-12-28, t-16200): a browser harness's scratch node on WHITE, a debug build, logged "start: 6.1 s
  until the control socket", and its first `agent start` of a fake ACP agent took 6.8 s.

## Previews (ADR-0088)

- **Before members get preview commands:** `PreviewList` and `PreviewClose { all }` on the node answer for every forward, so they must
  filter by the signing device first. Today `command_allowed` refuses every preview command to a member (review of 7f16c518).
- **Windows' sockets and ADR-0193's cap:** the hub caps only a machine's link. Capping every socket dropped no window in fanout rows 2
  and 4 (2026-12-19, see ADR-0193's build note) but cost the hub about 13 MiB more at 4,095 cards, and t-5252 saw full-speed windows
  dropped beside slow windows and phones. Decide with t-6736's slow-window row, measured with the cap on.
- [Remote Vite measurement](../specs/preview.md#remote-preview-measurement-2026-12-19-t-6735) (t-6735): keep the per-connection
  rate and lifetime total unlimited. Six busy tabs took command p95 from 7.6 to 13.2 ms. Staggering requests brought it to
  6.9 ms. In the [loopback measurements](../design/performance.md#terminal-echo-during-a-preview-load-t-12641-2026-12-22)
  (t-12641), a page load increased median key-to-display time from 50.4 to 317 ms at a simulated 5 Mbit/s and 40 ms RTT.
  [Preview pacing](../design/performance.md#pacing-previews-while-typing-t-12953-2026-12-22) shipped in 747b2ca98.
  On the same simulated link it cut the median from 317.2 to 67.6 ms and added 5.7% to page load time.
  Repeat on a link between two machines with a measured RTT baseline. The script's direct run uses loopback.

## Flaky tests (fix with a proof)

- **A press on "Retry now" that brought no "Reload"** (t-19463, AERO, Chromium, 320 px, text at 100 %): once in the picture runs the note of a
  part that could not be loaded stayed on "Retry now" for 15 s after the press. 24 traced tries after it were all right at the first press.
  A guess, not a finding: the press fell on the moment an automatic try had the button off.
- **A third agent missed its resume deadline once on macOS** (2026-12-31, round 79).
  `agents_whose_node_ended_right_after_their_start_are_taken_up_confined` in `crates/agora/tests/node_start_step.rs` timed out
  at line 74 in the full workspace run. After the service restarted, `demo/runs.log` still had only the three starts when the
  15 s wait for the third agent's resume ended. The unchanged test passed alone 10 times on 79 (`fffc8d2e5cbb`) and 10 on
  78 (`643f329ef83f`).
  The 15 s wait starts after the node answers, when the first resume round may still be running past its 10 s wait.
  The three starts alone do not distinguish a late resume from a missed one. The node now keeps an exit it sees before
  reclaim interrupted (t-18602). The test used to restart before checking that the third process had ended, so the holder
  could still report it running and the terminal could collect the exit after reclaim, when no resume is due. It now waits
  for exit before restarting. If it recurs, check the log tails in the test output for a late or refused resume.
- **win**: On WHITE (2026-12-30, `2300ab85c173`), the first full walk stopped at `scripts/e2e-reachable.mjs:609`
  after 401 checks. After the other node restarted, `task_create` on the original node timed out at 15 s. The next
  `task_claim` had no task id. The exact error was
  `claimed task: [{"rpcError":{"message":"timeout"}},{"error":{"error":{"code":"protocol.invalid_message","params":{"field":"arguments_json"}}}}]`.
  The next full walk passed 541/541. All 15 later `REACH_ONLY=phone.project.task-holder` runs passed with unchanged limits.
  Across 30 claim sessions, initialization took 50–84 ms, creation 2–5 ms and claiming 106–247 ms. The cause is unknown.
  `scripts/mesh-relay.mjs` does not check the answer to `initialize`, so a relay that never came up can look like a timeout
  of the first tool. Keep the failed run’s node and hub logs and relay timings on recurrence.
- **win**: On WHITE (2026-12-30, tree `90c4f63e2f14`), `apps/web/src/net/clearReloadDrafts.test.ts`
  exceeded 5 s in the full web run while checking that sign-in forgets drafts without loading the draft store.
  The first isolated run also timed out (5,011 ms, 1 of 2 passed). The second passed both at the original timeout.
  Check which file reads or imports wait under load before changing the timeout.
- **win**: `a_windows_diff_stops_git_at_its_time_bound_and_says_it_was_cut` took up to 8.88 s on WHITE under load before
  t-18718 and t-18734. An expired deadline now stops the next Git call. All six Git runs on WHITE passed, three under load.
  The old delay is unexplained. If it returns, time the diff and the path list separately under the same load before changing the 5 s limit.
- **win**: Two `split_start_tests` failed under load on WHITE before 723744da7. Both passed in round 83's whole library run and three runs under load.
  If `an_adapter_agents_start_holds_no_lock_through_its_handshake` misses the pid file again, check whether the start ended early.
  If `more_than_eight_changes_at_once_are_saved_on_the_next_ticks` loses a run id again, check the named process against its 120 s
  lifetime. Since 723744da7 the test starts all agents before the held programs.
- **win, mac** (t-19359, t-19394): Three tests of `crates/agora-node/tests/startup_prompt.rs` (`a_folded_prompt_sent_as_a_turn_ends_goes_too`,
  `a_prompt_into_an_empty_box_after_startup_goes_through`, and `a_submitted_before_x_still_refuses_b_with_x_in_the_box`) returned
  `agent.blocked` (`typed`) under load on Windows (WHITE) and macOS CI. Since round 94, `ask_the_box` waits past 3 s (up to 6 s) while
  the watch is still acting on the text (`left_prompt.rs`, `ANSWER_WITHIN_RETRY`), and `turn_ended` fixes the hidden 1 s lost when
  `ready_box` matched `WORKING:`. These tests still accept `typed` after at least 2.9 s and check submission once; left is verifying
  under load whether `sent_or_late` can be removed again.
- **win**: Seven `agora-node` lib tests went red once each on WHITE only under heavy load, and none came back alone. In the third
  loaded pass of the git series (2027-01-01, tree `2bc28a1ae09b` with T18718-18734-V2; the rest of the lib at 16 threads beside the
  `git::` tests at 4, a foreign `cargo build --release` beside it too; 539 s against 211-222 s for the two passes before), five:
  `flow_checks::tests::a_check_past_its_limit_is_ended_with_what_it_started` (`started.elapsed() < 8 s`) and four in
  `supervisor::tests::split_start_tests` (`a_shutdown_during_an_adapters_handshake_ends_it_and_gives_its_worktree_back` and
  `an_adapter_agents_start_holds_no_lock_through_its_handshake`, "the adapter never started";
  `a_start_refused_at_its_put_back_ends_its_process_and_gives_its_worktree_back`, "the process runs on";
  `more_than_eight_changes_at_once_are_saved_on_the_next_ticks`, an unwrap on `None`). All five were green six of six on round 83's
  tree, three alone and three beside the same load without the foreign build. In one loaded pass on round 83 (716 s) one more:
  `daemon::tests::rest_tests::folders_on_a_slow_drive_are_counted_too` (`assert_eq`). Read since (t-19097): none of these presses a key
  or looks after a fixed time. `more_than_eight_changes_at_once_are_saved_on_the_next_ticks` ran on a tree from before round 82, whose
  test started each held program before the next agent, so the fake agent's 120 s life could run out (round 82 starts every agent first);
  the others wait with a deadline (20 s, 60 s) or bound the product's own time (`< 8 s` around a 3 s limit), which heavy load can still
  pass. Nothing is mended for them.
- **The phone's Machines tabs were measured 11 px apart once** (`phone.machine-fleet.tabs-stay`, 390 light, AERO,
  2026-12-29): All at 47, Map at 36. In 100 later page states, 12,438 drawn frames, the row stood at 72 in every one, so both values came
  from another layout. The check waits now for theme and fonts on every page and prints the geometry when it is red. Cause not found.
- **`scripts/e2e-agent-use.mjs` was red once** (blackview, 2026-12-29), beside three other browser scripts: "the agent's pane head says what
  it uses" did not come within its 60 s, while the list's card and the machine's page had their figures. 10 of 10 green after it, five
  alone and four at the same time among them. Cause not found.
- **`job_node_end`'s `a_killed_nodes_jobs_leave_nothing_running_once_a_node_starts` was red once** (`job_node_end.rs:382`, blackview,
  2026-12-29), at load about 2: 2 s after the kill the job's plain child still ran. One path to exactly that was found and mended (t-17318:
  the watcher left before a slowly ending node was gone), but not shown to be the cause of that run. A second sighting reopens it.
- **`jobs::left::tests::a_member_of_a_gone_jobs_session_is_ended_only_when_proven` was red once** (`agora-node/src/jobs/left.rs:746`,
  2026-12-28), in a whole run of the node's tests on the Mac at load about 20; 3 of 3 green alone after it.
  The cause of that failure is unknown. A separate Mac probe (t-18831) held the child before `exec` after bash gave out
  `$!`. In all three runs the pid and start time stayed the same, but the name changed from `bash` to `sleep`, so the
  old identity failed the running check while the child was alive. The test now waits for `sleep`. If the check fails
  again, compare the saved and current identities and the elapsed time against the 60 s sleep.
- **A late start can still outlast the first board call’s retry window** (t-15731). The node retries `agent.not_found` for the
  calling agent while the same run is alive, with a three-second retry budget. If the hub still has not heard of the start, the
  refusal reaches the agent. On a recurrence in `e2e-live-controls` or `e2e-task-handoff-status`, check when the hub heard of it.
- **Two time limits red once under load on 2026-12-27**, each green when run again alone. `scripts/e2e-changes-large.mjs` on blackview,
  beside two other browser scripts: "side by side" took 107 ms of its 100, alone 60 and 63 ms (red once in the round before as well).
  `flow_checks::tests::a_noisy_check_keeps_only_its_last_output_and_never_blocks` on WHITE, 61 % busy with other programs: over its 30 s.
- **Three reds of the flow tests with no cause found** (2026-12-27). At a recurrence the first two now print or log why.
  - `control::flow::tests::a_review_nobody_finishes_is_told_to_the_leader_and_the_work_stays_in_review` on gmktec, in a whole run of the
    node's lib: its set-up got `board.unavailable` for the first leader of a new board. 30 of 30 green alone after it. The node's log says
    now why a project could not be put on the board.
  - `flow_acceptance`, row `back`, on WHITE: the reviewer's second prompt was not in its record, once in 10 runs; then 20 of 20 green
    alone and 20 of 20 whole. The row prints now where a prompt stays.
  - `flow_acceptance` on gmktec ended once with exit 101; its log was overwritten by the next run.
- **A reload of Machines, Jobs can hang in WebKit on a Mac** (agent-38, 2026-12-29, round 60's whole walk; **mac**). One of the twelve reloads in
  the row `phone.machine-fleet.narrow-reload` (390 px, dark) had no `load` event within 30 s. Afterwards, 20 turns each with the same program:
  round 60's window 240 of 240 reloads, the longest 52 ms; round 59's 240 of 240, but two reloads of the same page (320 px, light) took 10,065 and
  10,050 ms, with no request left open and nothing in the hub's log but a replay checkpoint. The cause is not known, and the whole walk had
  written down no requests. On 2026-12-30 the round 63 window with t-17357 and round 62a's hub passed all 526 rows. Eleven reloads took
  22–54 ms. Jobs at 390 px in light mode took 10,029 ms. WebKit reported the document request for `GET /` at 2 ms, the response at 10,006 ms,
  the document complete at 10,012 ms and `load` at 10,029 ms. In 50 more reloads of Jobs at that size and theme, one took 10,029 ms
  (median 53 ms). On that reload WebKit reported the request at 5 ms. The hub's matching TCP accept returned at 9,987 ms.
  The hub read the request and wrote the response at 9,992 ms. WebKit saw the response at 9,995 ms. During the wait all 24 parallel
  curl probes of the same local hub returned HTTP 200 in at most 4.2 ms. The delay preceded the matching accept. The measurements
  do not distinguish WebKit, macOS and the loopback connection.
- **Check the reachable walk under high disk load** (t-14579, blackview, 2026-12-24). Since e01f2d368 the walk waits for
  the cleanup dialog before checking the folders, polls the restart peer's agent list after start and restart, counts
  tool lists and checks that the first job finished. The [readiness checks](../reviews/2026-12-24-reachable-readiness.md)
  did not reproduce the original disk load. On a recurrence, record which step failed before changing any timeout.

- **A phone's window that did not come within 60 s** (t-15604, gmktec, 2026-12-26). Once, in Chromium at 390 px with 500 ms added to each
  request, at a load of about 20; which build and which request were not recorded. Not seen again in 240 loads under a load of 21 to 41.
  If it recurs, record the page's open requests and its text.
- **`hub_dial`'s `a_message_between_agents_on_one_machine_reaches_the_hub_and_a_window_on_its_own`** (Windows, AERO, 2026-12-25). Red once
  beside the file's other tests on all 16 cores ("did not reach the hub within 2 s"); green 19/19 alone and 5/5 whole runs. Now reports
  line, elapsed, the 2 s limit (against the 1 s window slack) and load on timeout.
- **Windows waits under load** (t-13262, t-15337). Why the terminal echo exceeded 2 s and four fork launches exceeded 10 s is unknown.

- **`a_short_notice_left_in_the_box_gets_its_enter_once_it_is_seen_whole` in `mesh_notice.rs`** waited 30 s for two tries that leave
  the notice, once, while a second build ran beside it (blackview, 2026-12-24). Not reproduced: 8 runs alone, and six copies on two CPUs
  with and without the change under test, all green. If it recurs, print the audit lines: the tries may have had another reason than
  `not_ready`.

- **`pair_cli` on macOS, 2026-12-23.** Once in the full suite beside two Vitest workers,
  `a_terminal_that_falls_behind_never_closes_a_round_opened_again_in_a_window` saw no terminal output in 60 s waiting for
  "Waiting for a machine" from `pair open`, before either machine joined. With diagnostics on timeout the test passed 20 times alone
  and all 16 tests passed in 20 runs alone and 10 beside two Vitest workers. Cause unknown. On recurrence check the terminal process
  status and capture a sample if it is still running.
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
- The shared 20 s wait in `crates/agora/tests/hub_dial.rs` failed once on gmktec under heavy load (`e4ce46439`) without a recorded caller.
  Now reports caller line, elapsed, 20 s limit and load if it recurs.
  The adapter flood and cancellation tests were fixed in `3ddf8b051` and `6623e6311`. The separate restore drill
  measured 0.5 s unloaded and 2.4–2.8 s with eight busy processes. A starved core can miss the approved 5 s target.
  Keep that target (the maintainer, 2026-12-16).
- WebKit plugin focus failed twice in CI (46261157676, 46306576945). On recurrence record whether the frame
  kept the keyboard and whether the shortcut opened `/?safe#/demo`. The Chromium assertion changed in `c0bc66fe9`.
  WebKit already allowed the frame to stay mounted. In two isolated runs of the focus check on Linux WebKit 27.2
  (t-13417, web build `4d8706f62`), the frame stayed mounted, held the keyboard in 0/20 samples each time and the
  shortcut opened `/?safe#/demo` both times.

- **A Mac can lose its hub after an update when the hub has a LAN address** (M7.8, t-601, **decision**, **mac**). On this fleet's Mac 0.3.14, 0.3.38,
  0.3.39 and 0.3.41 lost macOS's Local Network permission (`No route to host`, once unnoticed for nine hours) until the person allowed it
  again; 0.3.40 and 0.3.44 did not. Not met since, only because that Mac reaches the hub over Tailscale. Those updates were made by hand;
  one from the window, and its hint for this, have not been seen on a Mac. A window opened after the restart shows only the plain Offline
  card. Two amendments are proposed and wait for the maintainer (**decision**): one snapshot field for every window
  ([ADR-0019 F](../adr/0019-updates-and-version-skew.md)), and the desktop app saying it of its own Mac
  ([ADR-0048 K](../adr/0048-desktop-app-is-a-thin-tauri-shell.md)).
- **A shell can inherit reports from a program killed inside it** (t-18065, t-19063). The node resets modes when the terminal's own
  process ends. In three Mac PTY trials a child of interactive Bash enabled focus (1004) and colour scheme (2031) reports and died
  by SIGKILL. At the next prompt Bash took both simulated reports as command-line text.
  A foreground check cannot tell who set the modes. In paired trials the child enabled both twice, or once and the next program
  enabled them again. The same command gave identical PTY bytes and the same foreground state at the next read, even with a shell
  builtin as the next reader. A reset would cancel the new request in one case. A safe reset needs a marker in the output stream
  between the last write of the old program and the first write of the next one.
- **Keep typing responsive beside many busy terminals** (t-13459). In [headless Linux runs](../design/performance.md#typing-beside-16-active-terminals-t-13459)
  the echo appeared at p95 85–116.4 ms with 16 staggered redraws and 429.5–648 ms with 16 continuous writers.
  The old 16 MB command used five writers. Repeat the one gmktec sample per mode without other projects running.
  Measure send to return first (median 185.6 ms on gmktec and 218–249 ms on blackview under continuous output)
  by testing reserved credit for the pane that just received a key, with an ADR first if this changes ADR-0139.
  Keep stream order, the credit limit and the final output of every pane. WHITE's heavy runs show CPU governor stalls.
- **A repository literally named `repo.git` folds into `repo`** (ADR-0115, 2026-12-15; suspected, no reported case). `fold_project_id` strips a lowercase `.git` as the transport suffix, so `owner/repo.git.git` and `owner/repo` become one project id. A fix that kept the literal name was pushed (366764f5c) and taken back: the web's fold, the TUI's board test and ADR-0115 all say a `.git` spelling names the same project, so the fix has to change the Rust and TypeScript folds and their tests together, with the ADR's wording.
- **What still goes by one look at the hub's clock** (F518959 round, 2026-12-23; read, not run). Sign-ins and removed devices no longer
  do. A window that is open, or opens, while the clock is wrong still forgets its own sign-in when the hub refuses it (`onRejected`,
  `apps/web/src/App.tsx`), so that browser asks for a sign-in although the hub kept the old one. A device's endorsement that looks ended
  is deleted at once. The node's webhook receipts read one clock too, but only one slot is reused, and only when all are full.
  t-16287 (read only): A clock hold, an ended sign-in and a removed device all close the connection silently (`signin.rs:379`, `server/accept.rs:210`). Two such opens and closes clear the matching local sign-in (`net/live.ts:382`, `App.tsx:1232`, `net/session.ts:128`). Only an explicit hold from the hub would let the window retry without forgetting it and keep every other refusal unchanged. That protocol addition needs an ADR and the maintainer’s decision.
- **A laptop that changes its Wi-Fi with a window and an agent open was tried only with a stand-in** (t-13271, t-19177, 2027-01-01; a
  person's check is left). Both links went through a proxy that fell silent without a close (Chrome, macOS). After a cut of 3 or 15 s the
  window was connected again at 11.5 to 21 s and the machine at 24.5 s, without a reload, and output written meanwhile was there; after 40 or 60 s the
  machine came 10 to 18 s after the network, since a dial into a dead network is given up only after 25 s. What is typed meanwhile is
  lost; the terminal says so 3 s after the first such key. Look for on a real laptop: whether macOS ends the old connections itself (then
  all this is quicker), the machine Online again, the terminal current.
- **A paused or wedged hub is never taken over automatically** (t-6793 A5, 2026-12-14; proven; it stays so, the maintainer, 2026-12-25). The standbys' probe of the old hub's addresses (`takeovercmd::probe`) is a TCP connect, which a SIGSTOPped (or deadlocked) process's kernel still completes, so both standbys log `old_hub_answers`, never ask for a vote, and no one takes over; the woken hub stays the hub (one hub, no split brain). The plan's A5 expected a takeover while it is paused. `a5_a_paused_hub_is_not_taken_over_because_its_kernel_still_answers` in `takeover_auto_drill.rs` pins what happens (A1, a killed hub, is the control: laptop takes over in 11.6 s). A wedged hub is the person's to restart: taking over could also unseat one that is only slow. A2's lease-stop and healing order is proved on real clocks by `a2_a_hub_cut_off_stops_serving_before_a_standby_may_ask_and_serves_again_when_healed` (`a19288658`, t-13881). Left: a takeover while the old hub is alive but isolated; one host still reaches its advertised addresses and cannot bind its occupied port, so the complete check needs two hosts or two network namespaces.
- **Going past a lost hub from an older export costs the machines their certificates** (t-12881, F517603, measured on 2026-12-22 on Linux).
  It takes two takeovers (`docs/design/hub-takeover.md` section 1), and the hub of the second trusts only the CA the first one made: it
  refused a machine's certificate of the first hub (`unknown ca`), and the machine had to enroll again. After one takeover the same machine
  stayed connected. If a takeover the person confirmed took the epoch after the newest one the machine knows, one step would do, and the
  first hub's certificates might stay valid. That changes what an epoch says, so it needs an ADR-0086 amendment.
- **A takeover does not see a newer hub record that this machine's node takes right after it** (t-12881, F517602; narrowed by t-15663).
  The takeover looks at the kept record a last time under the record's lock, right before it makes its own. A lock cannot close what is
  left: the takeover writes nothing the node looks at before the new hub runs, so a newer record a moment after its commit is as bad as
  one a moment before, and two hubs would claim to follow the same one.
- **`hub_record::offer` writes no log line when the pin is refused or a write fails** (F519189). The older refusal notes are removed
  before the write on purpose; only a log line for a refused pin or failed write is left.
- **A takeover stops on `ENOLCK` where a file system lacks a lock service** (t-15663). Linux `flock` errors that map to
  `ErrorKind::Unsupported` (`EOPNOTSUPP`, `ENOSYS`) now let takeover proceed, matching the node (`hub_record.rs`: `offer`,
  `leave_strange`, `reconcile` all take no record without the lock). `ENOLCK` (NFS without a lock service) has no stable `ErrorKind`
  and still stops; macOS answers `ENOTSUP` (not `EOPNOTSUPP`), so a Mac very likely still stops (not tried).
- **An L3 adapter's request can draw a choice of its own** (F518956, t-13509, agent-305's review): the window reads `choices` and
  `allow_takes` at the top of a request's detail as the ACP bridge's word. The bridge moves an agent's own such keys under `request`, and so does
  the node for a hook's request; an L3 adapter's detail passes as it is, as the node cannot tell it from the bridge's. Such an adapter can only
  lie about its own question, its command stays beside it, and Allow means what it always did.
- **One `allow_once` and one `reject_once` can be a choice too** (ADR-0200 option D, t-13509): "The production one" and "The test one", where Deny
  sends the second. The card names neither. Option D carries every option by its name; for ACP it needs the options on the adapter's
  `approval/request` and the chosen one on `approval/resolve`, which ADR-0200's schema section does not list yet.
- **A service can lose its last log lines on exit** (t-13529, t-19093). A hub or node gives one writer up to 256 lines
  to write in order. When that queue fills, links keep going and the writer reports how many lines it lost when it can write again.
  A normal return, including an error return, waits up to 2 s for the writer. A panic or direct error gives earlier lines up
  to 200 ms and then writes directly to stderr, which can itself be slow. The end of that 2 s wait, a second signal, a hard
  stop deadline or a sudden exit can lose lines still waiting or being written, including the stop watch's warning. If the
  writer thread cannot start, logging is synchronous.
- **A backup without a readable hub record can still belong to another certificate authority** (t-13672).
  `hub restore` warns when the last published record names a different authority. Without a readable record
  it cannot tell whose backup this is. Keep the original authority files with the backup or use `hub import`
  and rejoin. Binding the database to an authority would need a separate identity design and review.
- **The web files inside the program stand close to their line** (t-15541): 1,879,990 of 1,920,000 bytes when the message table below
  landed (2026-12-29), as `check-web-size.mjs` counts them (deflated); measure again before relying on it. The line rose by 30,000 for the
  new look on 2026-12-28. Giving a part its own words costs a little here, so no further part gets them until there is
  room. What filled it on 2026-12-26, in deflated KB, each part's share estimated from the source maps: the window's own code about 1,020 (components 362,
  `net` 169, the Office 81, message types 72, themes 45, the rest about 290), libraries about 395 (three 132, xterm with its parts 128,
  react 69, highlight.js 44), words 184 (English 102, Turkish 82), fonts 123, styles 69, the Office's floor picture 57, icons 31. One thing
  decided on 2026-12-28: the component gallery and the demo's data, about 36 of it, stay, because the browser scripts test the files we ship.
  Landed on 2026-12-29 (t-16954, 750cca492): the message classes come from a table, 38,034 bytes less
  ([numbers](../design/performance.md#the-protocols-messages-as-a-table-t-16954-2026-12-29)). Next, if room is needed: a lighter Office
  floor picture (about 7 KB).
  On the shelf since 2026-12-31 (t-17982): the agent icons' points on a grid of at least 1,200 steps across saves 5,575 bytes, but some edge
  pixels change (more than 8 of 255: 61 of 9,268 at 24 px, 329 of 31,358 at 48 px, all icons together; one more decimal: 8 and 7, saving
  about 2,900). The patch is T17982-ICONS (sha256 3ebe8ae6fdb2, tree c916c3398f9e), 111 lines that rewrite the icons' paths in the build.
  Looked at on 2026-12-31 and left: three's VR support (3,110 bytes; the renderer asks it in every frame), methods of three that nothing
  names (3,440) and xterm's (870).
  In reserve since 2027-01-01 (t-19007): terser over the finished files takes about 7,400 bytes more, for one more build package and about
  40 s of build time. Measured then and left: `build.target` esnext (752), the styles' `color-mix` fallbacks (296), the icon PNGs (0).
  Tried and dropped then: each message id of the built words without the beginning it shares with the one before, 7,185 bytes. Reading
  the list takes about 3 ms more at every start; in Chromium on gmktec, slowed 6 times, all eight medians to the first picture came 4 to
  28 ms later (15 loads each, each within its spread), slowed 4 times they went both ways.
  Tried and dropped on 2026-12-29: writing what all encoders and decoders share only once saves 2,478 bytes, about 1.2 KB of it by calls that
  make an almost empty message about 10 ns slower to read. Fields the window never names stay too (about 4 KB, estimated): a message that
  the window reads and sends on would lose them without a word. Release builds are packed about 4 % smaller than the check counts.
- **Report a stalled Linux updater to the window** (F519250). On gmktec on 2026-12-23 the watcher stopped with
  "Too many open files" while installing 0.3.97. After 90 seconds online on an older version following a restart report,
  the window now suggests checking `agora status`. Only the machine can confirm that an administrator must act.
  Reporting that state to the window needs a field and an ADR. A systemd timer could take up a waiting release even
  if the path unit stopped, at the cost of a larger setup.
- **The first release that raises the hub database's version has to come after one with the new supervisor** (t-15539, ADR-0019). A
  machine that jumps from 0.3.102 or before straight to it, and whose new hub hangs between the swap and being up, gets only the program
  back, which refuses the newer file. The kept `hub.db.before-raise` is beside it then. Before `SCHEMA_VERSION` rises: say which release
  carried the supervisor, and whether the manifest should ask for that one first.
- **Before `[host] answers` is switched on, four things around it are owed** (ADR-0190 Amendment C): the card's wording "Allow for this
  session" for an answer the host keeps; the words for `agent.ask_refused` with `host` and `host_unconfirmed` in the window and the locales;
  the host's ask counts in `agora doctor`; and a Deny card for an approval that came cut short.
- **A one-machine board's card can still be lost when the node does not stop by itself** (t-15228, **decision**). The answer to the agent comes before
  the write: the file is written every half second and at each stop. A crash, a kill or a power cut loses the changes since the last
  pass. Closing it means a write before each answer.
  Measured on gmktec with a trial that writes before it answers (debug build, 2026-12-26), ms from the call to "made", middle / 95 %:

  | agents and board | today | written first |
  |---|---|---|
  | one agent, small board | 0.5 / 0.8 | 18 / 34 |
  | one agent, 500 cards | 0.4 / 0.6 | 35 / 50 |
  | one agent, 3,500 cards | 0.9 / 1.1 | 147 / 164 |
  | 40 agents at once, small board | 0.5 / 1.0 | 210 / 956 |
  | 40 agents at once, 500 cards | 0.7 / 2.0 | 729 / 1,556 |

  Writing first changes point 3 of the amendment, so it waits for the maintainer's word.
- **A spawn record's row proves only an entry of the second copy that names no process** (ADR-0079 Amendment C, t-15661). Since
  t-15661 a row stays until a written copy names the process, so a full disk no longer ends a new agent. What stays: an agent the copy
  does not list at all, or lists with an older process (a damaged list and a copy older than the agent's last restart), still ends:
  an entry that names a process is judged by it alone. Widening that would be a decision of its own.
- **Marked handover cards count toward the 500-card join limit** (ADR-0125 Amendment D, t-15228): if a project becomes shared, local again,
  then shared again, the old marked cards and new unfinished cards can exceed 500 even when the visible local board has few open cards.
  Check `agora doctor` for marked cards before trying to share it again; settling the old handover needs a later design.
- **On Windows a test can reach the person's permission ledgers** (from reading, t-17000, 2026-12-29). A test that starts `agora node run`
  undoes the ledgers a crashed node left in `%LOCALAPPDATA%\agora\acl-ledger` (`recover_sandbox_leftovers`), the person's too, and every
  confined test agent writes its own there. The variable is not simply moved: the nodes of one user look in that folder whether another
  still uses a shared folder's entry (`line_in_use_elsewhere`), so a test that cannot see the person's agents could take back one they
  need. Read-only review at 84 (t-18967, 2027-01-01) found that distinct agent SIDs do not separate the path-only `#label` and
  `#socketlabel` lines or a shared logon SID's `#wo` line. Moving `LOCALAPPDATA` would split the sibling-ledger check, so
  `scratch_home` stays unchanged; no enforced separation of those shared resources was found.
- **A press that the short wait swallows says nothing** (measured 2026-12-28, Chrome and WebKit). Allow and Deny do nothing for a moment after
  a card moved or the person came back to the window (`useAnswerGuard`), so the first click into a window that was not in front only brings
  it back. The buttons are drawn as off meanwhile, but nothing says "press again". A few quiet words would change what an approval says, so
  they wait for the maintainer.
- **The phone notice browser helper has an unexplained full-walk timeout** (t-17078, Windows Chromium 159, 2026-12-29).
  `phone.short-notices` timed out at a locator twice in a complete reachable walk, although its narrow run passed and a later full
  walk reached all 506 checks. The production section-row collapse was measured and fixed separately; it does not explain the remaining
  timeout. The helper now keeps width, theme, stage and child-page state in one error line. Keep that evidence on the next occurrence;
  the cause is not established, and no retry or skipped assertion was added.
- **The ignored takeover drills still pick a free port without retrying if it is taken first** (t-18330, t-19018).
  The ordinary starts in `front_door.rs` and `hub_takeover_keep.rs` now retry through `support/ports.rs::start_on_free_port` only before
  this home has served the address; later starts still expose a hub left running by mistake. The ignored drills `takeover_drill.rs`
  and `takeover_auto_drill.rs` still use `ports::free_port()` without retry. Changing their signed bootstrap and relay needs a separate
  run of those drills; they were not changed with the ordinary tests. Since round 94, `agora hub` itself retries `AddrInUse` three times
  with uneven waits (`hubcli.rs`, `bind_listener`, exit code `74`) and `first_up` moves on to another port (`frontdoor.rs`, `lost_its_address`).
- **A card paused on an older machine does not say that the machine is older** (update rehearsal, 2026-12-30). A machine of 0.3.111 refuses the
  check of a flow with several cards at once, since it does not know `at_once`. The card pauses with the general words ("A step was refused
  or could not finish …") and the leader is told, but neither says that updating the machine is the way on.
  In 0.3.111, both a flow the machine cannot parse and a missing check step yield `flow.check_refused` with reason `step`
  (`flow_checks.rs`, `start_since`). The hub logs the reason but sends only `refused` on the card. `TaskFlowRun` carries neither
  the original error nor the machine that refused. Its current version cannot prove why a check failed. The word `earlier` is
  reserved for work returned from Review. A distinct refusal for an unsupported flow and the machine it came from need a schema
  change (t-18295).
- **A pause stops an agent in the middle of a test run it left in the background** (found with t-19501, by reading). The pause waits for the
  end of a turn. An agent that started a build or a test in the background and ended its turn counts as resting (`seen` in
  `daemon/pausing.rs`), so it is stopped at once and its run is lost. The preview names only Agora's own jobs (`pause-who-jobs`). Since
  the pause comes before a restart of the machine, the run would be lost anyway; what is missing is that the person is told. Once the
  figure is right (t-19502) and the window says "busy in the background", the preview can say it beside that agent with the same words. To
  wait for it is not meant: a dev server under load would hold the pause up for ever.
- **Two small gaps in which a card can stay claimed for an agent that never got it when its node ends** (t-19468, the rest of t-18337,
  2027-01-02). A node now writes the claim down before it asks, and gives it back at its next start. Left are: no row was written, as the
  disk took none or 256 rows stood already (the prompt is not held back for that, or a full disk would stop every give), and a prompt that
  leaves at once, between the write that takes the row off and the send (by reading, about as long as a write; not measured). A person's
  **Take back** opens such a card. A claim that replaces another agent's (a hand-over, a reassignment) is not watched and writes nothing
  down, as before.
- **A leader's give without a reference is not given back when its claim gets no answer** (t-18337, narrowed by t-18528, 2026-12-31).
  A person's give and a leader's give with a reference are given back by the digest of their reference since t-18528. A leader's give
  can still omit the reference when the target does not offer `task.dispatch_ref.v1`, the grant's owner is unknown, or issuing it fails
  (`hub/task_give.rs`). Such a claim with `claim_revision_wanted` has no reference, so a node that never got its answer has nothing to name it by;
  the card can stand in Doing with that agent until somebody takes it back. Naming it needs a reference for every leader's give, which is a
  protocol change.
- **A question drawn right after the node's last look can get its repeated Enter** (t-17908, agent-335, by reading). The node enters a prompt
  again only after one read of the screen shows it alone in the box and the agent idle, with the terminal's writer held. That keeps a
  person's keys out, not the program: what it draws between the read and the key is not seen (`tick` in
  `crates/agora-node/src/supervisor/left_prompt.rs`). It can only be closed by a program that says itself what it takes.
- **A letter typed while the program is not reading yet is not seen by the draft check** (t-18075, known limit of looking at the screen).
  While the program has not drawn the key yet and the old empty box is still on screen, `check_box_for_prompt` reads the old box as empty
  and lets B go behind it; a screen cleared in the few milliseconds between the pre-lock unreadable wait and the lock in `images.rs` is
  taken as an empty box too. Mend: wait for output after the key's write.
- **A key typed between the look and the paste of a dispatched task can still go with the task** (t-18075, small form). Held and direct
  gives check the box and wait while a draft stands (`box_holds_task` in `crates/agora-node/src/supervisor/left_prompt.rs`), and
  `deliver_held` rechecks `is_running` and `given_claim_is_current` before pasting; closing the last millisecond gap between look and paste
  needs a different give lifecycle. For a give held by a draft the window still says "It waits until the agent's current turn ends".
- **A text left in a box the node cannot read has two small ways out** (t-18749, by reading). A turn the program begins by itself ends the
  watch, so the next give is joined to the text left there; and a window prompt typed in the 150 ms before the Enter takes the task's text
  along.
- **A first message in the start command looks at no box** (t-18238, agent-335, by reading). In `control/execute.rs:1071-1079` and
  `task_dispatch.rs:127-130`, a person who types into an agent that is just starting can have both joined; rare.
- **Shift-F3 pressed while the node types a prompt does not keep its Enter back** (t-17908, agent-335). In a terminal that key and the
  answer to "where is the cursor" have the same bytes (`ESC [ 1 ; 2 R`), and the node takes them for the answer. No letter of the person's is
  sent by it. Telling them apart needs the window to say which it was.
- **A fast glide up a long list on a real iPhone is not measured** (2026-12-31, t-18060). Parts not drawn yet come into sight then, and the
  list holds its place by a margin until the glide is over (`sightKeeper.ts`). Look at the moment it comes to rest too.
- **If a flow's give ever starts an agent, it must wait on `node.resource_limit` with `open_files`** (by reading, round 95). Today a give
  goes only to an agent that runs, so this is not reached. `GiveAnswer::of` ends the run on that code, though a machine whose file table
  is full has room again soon.
- **A node data folder still held after `ORPHAN_WAIT` (10 s) beside a dead supervisor's lock reports "not ready" only after the whole 20 s
  wait** (`frontdoor.rs`, `ends_after_its_supervisor`). After removing the dead lock nothing is started, so the person waits 30 s in total
  without a message saying the folder is still in use.
