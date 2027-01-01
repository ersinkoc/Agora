# Task board

Per project. Backed by the mesh task model (`docs/specs/mesh-tools.md`).

A task's saved flow history shows a sentence in the window's language, with a separate small, wrapping step id only where it helps.
It uses the recorded word and back count, never a description guessed from the current flow graph. Positive back counts are shown;
zero is quiet. Unknown or malformed flow records keep a neutral sentence. A person's ordinary notes remain literal text, including
on a reopened task. Two adjacent identical blocked records from the same flow, step and back count appear once.

- The web board opens from a project card. Its columns (ADR-0163) are **Backlog**, **To do** (where the hub keeps it:
  `board.stage.v1`), **Doing**, **Review** when available, **Blocked** and **Done**; each has an icon, a task count and an empty state.
  To do holds the open tasks a person marked as next, and agents are told to take them first; where this window may add tasks, its head
  has a **+** ("Add a task to To do", at the top of its tab on a phone) that adds the new task there, while **Add task** adds to the
  Backlog. When no answer came, pressing **Add task** again with the same text gives the task already made, not a second one (ADR-0208;
  a hub or machine from before it makes a second). On a shared board the owner's window puts **Archive all Done…** at the head of Done (t-7127): one confirmation with the count,
  then each Done task is archived in turn with progress and Cancel, stopping at the first refusal and saying why; the board's 1000-card cap
  no longer needs one click per card. Blocked holds the open tasks that wait on a
  task that is not done, the same rule `task_claim` keeps; its cards say so, and keep the column a person put them in for when the wait
  ends. A machine's own board shows To do where that machine takes the owner's edits (`board.stage.v1`, t-6186): the owner moves cards
  to To do, reopens them, adds inside To do and moves them up or down there. Where that machine takes a person's finish
  (`board.finish.v1`, t-6360, t-6432), Move to and a drop offer Mark done there too, and Send to review where the board has Review,
  each asked in the card's details; Archive stays the hub board's. Where that machine reads its cards for the window (`task.read.local.v1`, t-6381), a card there opens its details, read
  from that machine and read-only, for the owner and for a member with the project on it. The columns follow the board's own width, not the window's (t-4304): they are one row,
  each 15rem wide (at least 240 px; 20rem and 280 px before t-16326), growing to 28rem to share a wide board. The row has a themed horizontal scrollbar when the columns
  do not fit, snaps to a column's start, and fades the edge that has more (t-11729: before, the columns squeezed to 280 px and a cut-off
  column gave no sign). Where 20rem and the 1.5rem of the row's padding do not fit, they are tabs with their counts, one column at a time,
  as on a phone (t-5499; before t-11729, below two columns, which made 1280 px beside the sidebar one column at a time). The person widens or
  narrows a column by its edge (a drag, or the arrow keys on the focused edge: Home and End for 240 px and 40rem, Enter or a double-click for
  the usual width) and folds it from the chevron in its head; a folded column is a 2.75rem strip with its mark, count and name written
  downwards, which unfolds it on a press and still takes a dropped card. A column the whole board has nothing in starts folded (never To do,
  whose head adds a task, and never because the filter hides its cards). Blocked and Done start folded too (t-16326), and open by themselves
  while a filter is in force or when a task in them is asked for; a choice the person made before stays. Both are kept on this device for each board (`agora.board.lanes.v1`,
  the last 40 boards); a phone-narrow window has neither. So a holder chip names its agent whole (`scripts/e2e-board-fit.mjs` measures it from 1000 to 1920 px, with
  the sidebar open and closed; its check 3 fails on any holder name that is cut). The holder is two lines: the name, then the state's word and
  the machine (t-16326). Each column scrolls its own cards (t-5499). On a short phone the project controls and filter can scroll away to make room for a card. Other windows keep them in view
  (lanes by agent or machine are one row as tall as the board, which scrolls sideways when they do not fit). A column shows 50 cards at a
  time with **Show more** at the end of its scroll, which adds 50 (`scripts/e2e-board-scroll.mjs` measures it at 1440, 1024 and a phone). Each card shows its whole plain-text title, cut
  at 120 characters (t-4357), and gives the full title on hover. A press on the title or the card opens the task's details and outlines the card; on a
  board without details it selects the card, and Enter or Space on the title moves focus into its actions.
- **A project on one machine** (t-16645): its agents' board is that machine's alone, and the hub lists its cards without their words. The
  details show the card, its holder and its state, and say that the description is kept there and cannot be shown here yet, with nothing to
  try again; Move to › Backlog is not offered. Giving a task works as on any board ([ADR-0206](../adr/0206-which-board-can-read-a-task.md)).
- A board with no tasks says so ("No tasks yet") and how a task gets onto it (t-5393). A machine's own board (the project is on that
  machine only, ADR-0039) is written there, so this window cannot add to it: it says that the agents on that machine add the
  project's tasks and to ask one of them for a task. A shared board says that agents' tasks appear there, beside **Add task** where this window may add.
- The compact metadata row shows the owner's avatar and name, the machine name and colour, the branch, and the workspace's
  last folder segment. Claimed cards also show the owner's live state. The full workspace path and branch are available on hover. **Conversation**, **Files**, and **History** are
  in the card's **⋯** when the corresponding context is available (t-16326: a row of icons before). The live context follows ownership changes. Ended agents and
  offline machines keep their recorded context.
- A card in Doing or Review whose holder is shown and on an online machine has a small button beside its holder that opens that agent in one click (t-16326: an icon; an amber **Review** while that agent
  waits for the person, and the card then has an amber frame, the only frame a card gets: urgent is a red mark in the card's first line; **Review**
  shows the agent's conversation or terminal, whatever view its pane was left on, and the icon keeps that view);
  the card's details name the holder (avatar, name and live state) under **Held by**, with the same **Open**. Opening it, or the card
  menu's **Open its agent**, closes the board so the agent is in view (t-4142). A holder on a machine this person does not hold the
  project on is named as such, with no button.

  ![A card's details naming its holder with Open, light](screens/board-open-holder-light.png)
  ![A card's details naming its holder with Open, dark](screens/board-open-holder-dark.png)

- A parent card shows progress and the accepted/total count. A child's parent link scrolls to and focuses the parent, clearing a
  filter if needed to show it. **Files held** expands to show the paths. **Picked up** and **Does not ask** appear as small tags.

  | View | Before | Redesigned |
  | --- | --- | --- |
  | Light | [Light board](screens/kanban-before-light.png) | [Light board](screens/kanban-after-light.png) |
  | Dark | [Dark board](screens/kanban-before-dark.png) | [Dark board](screens/kanban-after-dark.png) |
  | Narrow | [Narrow board](screens/kanban-before-narrow-light.png) | [Narrow board](screens/kanban-after-narrow-light.png) |

  Captured with `scripts/e2e-board-view.mjs` and `AGORA_SCREENSHOTS`.
- **Give to an agent** (ADR-0095 step 2): a Backlog card has the action (keyboard reachable; on a touch screen it is a 44 px target), and every
  Backlog task is also found in the command palette as "Give to an agent: <title>". The picker lists only the running agents of the task's
  project on a connected machine, helpers right under the agent that started them; plain terminals and other projects' agents are never
  offered. Each row shows the agent's name, kind, machine, state, and the acts-without-asking sign (a red bolt with its meaning as tooltip and name) for an agent that acts without asking (started so, or now in a mode or setting that skips
  approvals). A running agent whose last turn is Finished is between turns and is offered; a closed or interrupted one is not. The
  confirmation names task, agent, kind, machine and project in full and, for an agent that acts without asking, says so; nothing is sent
  before "Give the task". The confirmation shows the agent as it is now (a switch to or from acting freely appears while it is open) and
  checks it again when sending: an agent that stopped, was closed or interrupted, or left the project is not sent to, and the dialog says so. The answer is "Sent to <agent>", "Sent ... it waits until the agent is free, with no unsent words in its terminal" (queued), or the refusal
  in plain words (taken or done, waits for another task, gone, not of this project, the agent's queue is full, the terminal program cannot
  take a pasted task, the board cannot be reached, too many tasks given in a minute). The hub publishes which machines support
  `task.dispatch` (ADR-0132). When support is unknown, the window remembers a refusal until the machine goes offline or the window
  reconnects. Nothing is focused on "Give the task" and a held key
  never activates anything in the dialog; while the task is on its way the dialog stays open. A limited device is asked for a one-hour grant on that agent, and the dialog shows the answer once it is allowed (dismissed: nothing was sent, try again; while Allow is being
  signed and sent the question cannot be dismissed, and the task is sent again only for the question still being answered).
  A card of a board one machine keeps (local Review, ADR-0095 Amendment A) has the action, in the card and the palette, only while the
  hub published that machine's link with `task.dispatch.local_writer.v1`; the picker lists only that machine's agents and the dispatch
  names the machine as the board's writer, so only that board claims the task. When that board is frozen, moved to the shared board or
  gone, the task is not assigned. Reopen the board; if it is still unavailable, check the machine that stores it.
- **Start a new agent for this task** (ADR-0095 step 3, decision 3 "or start a new one"): in a window that can start agents the picker has
  this entry under the list of agents (under Helper, the picker's first entry since ADR-0096; without a usable Helper preset it is the
  main action when no agent of the project can take the task), so the card and the palette offer "Give to an agent" for such a task too. It is offered only when the task's project has a folder on a connected machine
  that is not known to lack `task.dispatch`, and the start window offers only such machines, so an agent started from here can be given
  the task; if its machine still turns out unable, the dialog says so (not that the agent stopped). It opens the ordinary "Start an agent" window, naming the task as plain
  text, with only the task's project folders under "Known folders"; the machine is prefilled as an ordinary start prefills
  it, and when the project has exactly one folder on that machine that folder is chosen by itself (inspected at once; "Change folder"
  undoes it); with several the person chooses one. The person still chooses the agent, its settings and how it acts (the skip-permissions confirmation included). It
  offers agents only (a plain terminal cannot take a task), does not offer "Create a shared project identity" (a new identity would make
  the folder another project; the folder is inspected without one), and does not start in a folder of another project. Escape closes
  only the topmost dialog: the board never closes under the picker or the start window. Starting is the ordinary
  signed launch under the machine's policy: this device signs each launch (folder, kind, launch options and settings), exactly as "Start
  an agent" does, and there is no shortcut. The start needs no separate one-hour grant; only giving the task can (a `signed_commands`
  line naming `task.dispatch`, ADR-0041), and then the Give confirmation asks for it as above. A refusal stays in the start window (with
  the trust command and the rest, as always); going back shows it in the picker, and nothing is given. Once it started,
  the window stays on the board (it does not open the new agent) and, as soon as the new agent (that machine and id) shows up, the same
  confirmation follows for it; only "Give the task" sends it. After 60 seconds without it the dialog says it has not appeared yet and
  offers Back (it still follows the agent). An agent that is still starting gets it when it is ready (the machine holds it; the answer then says
  "it waits until the agent is ready and free, with no unsent words in its terminal"). Starting a helper under a parent is not offered: the window has no way
  for a person to start a helper (helpers are agent-made, ADR-0057), so decision 8's "start a new one under a parent" stays the agent's path.
- **Helper first** (ADR-0096 step 2): in a window that can start agents, the picker's first entry is **Start Helper for this task** (the
  person's default ready agent, Settings → Helper; its own name when the person chose one of theirs), a 44 px accent card above the running
  agents; "Start a new agent for this task" stays the quieter entry under the list. It opens the same start window for the task (the same
  checks, the same signed start), with Helper's kinds, settings and folder rule chosen; the person can change each. Once started, Helper's
  first message goes first (for an agent with a chat view, when it is between turns), and then the same confirmation follows; nothing is
  given before "Give the task". Meanwhile the dialog says Helper gets its first message as soon as it is ready, or that Helper needs the
  person first (a sign-in or a question on its machine); the message is kept until its command reached the machine, and the wait ends
  after 5 minutes. A running agent this browser started as a Helper says "Helper" in its row. An agent another agent started
  is listed under it as "Started by <agent> · <kind> on <machine>" (no longer "Helper ·", which now names the ready agent, ADR-0096
  decision 5). When no connected machine with the task's project has any agent installed, the picker says in plain words that Helper needs
  an agent signed in on a machine and offers **Add an agent** (Settings → Agents, Helper's suggested agents first); nothing is installed
  or started by it (decision 7). Screens: `docs/ux/screens/helper-picker-{dark,light}.png` and `helper-phone-picker-{dark,light}.png` (from
  `scripts/e2e-helper.mjs` with `AGORA_SCREENSHOTS`).
- **Task numbers** (t-10886): every card shows its task's number (`t-6641`, the id agents, reports and messages name it by) in
  its first line, with the priority's mark, the claim's age and **⋯**, so it never takes width from the title (t-10943, t-16326). The details show it under their title: small, muted, in mono; a click copies it ("Copied t-6641" for a moment), never
  selecting or choosing the card. A card the board has not recorded yet (`local:`) shows none. The details still open with the keyboard
  on Close, not on the number. In the command palette a query that is a
  task's number ("t-6641", "6641", "#6641") lists "Open t-6641: <title>" first, the exact number before the numbers it begins (at most
  eight), from the board each project's Board shows; choosing it opens Board on that project and the task's details over its columns
  (another page of the project gives way to them), and the keyboard goes back to the card when they close. Only a number brings tasks
  up, so the palette never ranks every card on each key. Only the window's shell has the Board place to open, so a phone's window or a
  window too narrow for the shell offers no such entry. A task number written in text opens the task the same way: in Team chat's
  message reader (which closes first; a message's row is itself a button, so its preview stays text), the shell's Team chat mailbox
  (t-10952: its task chip opens the task when the window knows it, in the room's project for a room's mailbox, and the Board
  otherwise), the Everyone room, an agent's
  reply (not inside code or a link) and a task's details and history. A number links only where it stands as a word of its own (never
  in `t-12.md`, `src/t-12` or an address) and only when the window knows exactly one task by it (in the details' own project); any
  other stays text. The Board place shows a quiet project in its main area as its side list marks it, and lets go of an ask for a
  board it cannot show, so it never opens on a later visit.
- **Dependencies in the details** (t-10932): each task the shown one waits for is a chip with its title and number; a click shows that
  task's details in place of these (their Close goes back where the first details would), and a task the board does not show stays a
  plain tag with its number.
- **The board's own chores** (ADR-0096 decision 6, step 3): search by words in the task's number ("t-6641" or "6641"), the title, parent title, agent or machine name,
  regardless of case and accents. Quick agent and machine chips can be combined with text search, and the board shows the matching
  task count. **Clear the filter** restores the whole board from the no-matches state. Sort by **Added**, **Newest** or **A–Z**.
  Group by **Column**, **Agent**, or **Machine** on a project with more than one machine. Cards in agent and machine lanes also
  show their status. By agent, cards nobody holds are under **Unassigned**, and cards held by an agent this person is not shown
  (ADR-0049 Amendment B) are under **An agent you cannot see**, by machine under **A machine you cannot see** unless the machine is shown, never with a name. These choices apply to the current project in this window. **Newest** uses the order the window learnt of the tasks.
  In the window shell (t-4304, t-4357) the order, the grouping and the agent, machine, role, label and priority filters are the Board's
  second area's **Show** group (folded at first, its head counting the filters in force; open or folded is kept in this browser),
  **Add task** is the second area's head, and the main bar keeps only the search. They hold for the shown board while it stays shown,
  also across its other pages (the views under its title, t-10507).
- **Moving a card** (ADR-0163, t-5512): drag its body with a mouse or pen. Hover over another column's tab to open that column, and
  near the side of the row (of columns, or of tabs where they are more than the board shows, t-12166) it scrolls: hold there until
  the tab is in view, then move onto it. The outline shows where a drop is available, and Escape cancels the drag. Moving to Doing opens
  Give. Backlog ↔ To do moves the task between them, and so does moving a Blocked task to the one it is not in (it stays in Blocked
  until its wait ends). A claimed task moved to Backlog or To do opens Take back, and after it the task goes there. A Review task moved
  to Backlog or To do opens its report and focuses Return (after it, the task goes there); to Done, Accept. A Done task moved to
  Backlog or To do is **reopened** there: open again with no holder, its report and history kept, for an agent to claim again (the
  hub owner only). On a hub that takes them (ADR-0163 Amendment A), the hub owner may also move an open or claimed task (Backlog, To
  do, Blocked or Doing) to **Done**, which opens **Mark done**, or to **Review** on a board with Review, which opens **Send to
  review**: each asks first, with an optional reason or note, and names the agent that stops holding a claimed task. The card then
  says **Marked done by a person** or **Sent to review by a person**, and its history keeps the move; it is never shown as an
  agent's accepted work. Nothing moves to Blocked, a Blocked task is not given, and from Review only Accept makes a task done; a
  member, or an older hub, keeps the earlier rule (nothing moves to Review, only Accept makes a task done). Those drops say that the
  card can't move there and send nothing. The existing permissions and confirmations still apply. In the unfiltered board
  ordered by **Added**, a card can be placed before or after another card of its own Backlog or To do. The card menu offers **Move up**
  and **Move down** in that same order, and **Move to** for the available moves. Touch input scrolls the Board. Use the card menu to
  move a task on a phone.
- **The terminal client** (`agora tui`, ADR-0095 step 2): `b` (also in Ctrl-K) opens the selected agent's project board. Its
  one-line cards show the title, owner, live state while claimed, machine, branch, and last folder segment. Recorded assignments
  supply their original machine, branch, and folder. A parent card shows accepted/total subtasks. Held files show a count and
  expand under the selected card, with up to three paths and a count for the rest. Empty columns explain what belongs there.
  Each lane draws up to 200 cards and counts the rest. Press `a` or `M` to cycle the agent or machine filter, including **All**.
  Press `G` to cycle **Column**, **Agent**, and **Machine** where the project spans at least two machines. Grouped cards keep
  their task status and existing keyboard actions. Each card ends with its number (`t-6641`), and the details show it first; a card
  the board has not recorded yet has none. `/` opens a filter line: each word typed must be part of a card's number, title, labels,
  parent's title, agent or machine, so `6641`, `T-6641` and `6641 parser` find `t-6641`. The cards follow as it is typed, Enter
  keeps the filter and Esc clears it (t-10886). The snapshot carries no task description, so the terminal's filter leaves it out.
  Enter or `g` on a Backlog task is "Give to an agent": the same agents as the web window's picker (running agents of the project on a connected machine,
  no plain shells, not closed or interrupted, helpers under their parent), each with kind, machine, state and "does not ask" when it acts
  without asking (a launch option, a current mode that skips approvals, or a config option on a value that skips them: the hub replays
  each running agent's last config options right after its snapshot, and the terminal keeps them and every later mode change; a change redraws
  the picker, and redraws an open confirmation, where only a `g` pressed after the redrawn one gives the task). Enter on an agent opens the confirmation, which names task, agent, kind, machine and project and says
  when the agent acts without asking (the question, the task, that warning and the keys always come first; the other rows are
  left out when the window is small, and a window too small even for those says so and does not give the task); only a `g` pressed after it is on the screen gives the task (Enter, the key that chose the agent,
  never does, keys typed before it are set aside, and a paste or several keys at once never answer it). The footer then says "Sent to
  ...", "... it waits while the agent is busy or has unsent words", or the refusal in words; the agent is checked again when sending. The picker
  leaves out machines whose snapshot capabilities omit `task.dispatch` (ADR-0132). When support is unknown, the terminal client
  remembers a capability refusal until the hub reports support, the machine goes offline or changes build or program, or the client
  loses its hub connection. A limited device is asked the console's one-hour grant question for that agent
  (`task.dispatch` only) and the task is sent again once it is allowed. The board shows the snapshot the console had when it opened: a
  task given from it moves to Doing at once (the keyboard stays on it), other changes show when the board is opened again. Starting a new agent for the task is not
  offered in the terminal (start one with `s` or `f`, then give the task). On a machine's local board Enter or `g` gives a Backlog task
  under the same rule as the window (that machine's link carries `task.dispatch.local_writer.v1`, its agents only, the board's writer
  named in the dispatch); otherwise the footer says that machine cannot give its tasks yet.
  ![Terminal board with the selected card's held files expanded](screens/tui-task-board.png)

- Card: title, owner agent or human, dependencies, linked branch/worktree, messages count.
- Humans can create tasks, assign them to an agent kind or a specific agent, and reorder priority.
- Assigning to an agent kind can start a new agent automatically on a chosen node (policy permitting).
- **Task handoff delivery** (ADR-0121). The owner sees waiting and unconfirmed deliveries on the task card. The latest
  finished delivery appears when there is no active one. Earlier results appear under **Handoff history**. A refused delivery
  includes its stable error code. Acknowledging an unconfirmed delivery frees its place in the queue and keeps its outcome in
  history. The task stays with its current owner. The terminal client's board shows the same lines under a card (the deliveries still
  going on, newest first, or else the latest finished one, and how many earlier ones there are; a refusal with its code), and `u` on a
  card acknowledges its unconfirmed delivery (M8.9).

The Home sidebar groups a board by its logical project identity. Its folder name is a display label;
two different projects with the same name stay separate. Each card shows its full selectable **Project identity**
and an expandable **Machines and folders** list with enrollment IDs and paths. Copies of one project share a card,
even when machine host names match. Git subdirectories describe the same checkout root; non-Git folders retain
their own paths. A selected-directory agent's held paths appear under its workspace's project as well.


**Review** (ADR-0125). A shared board with Review enabled has a Review column. Select **Read report** to see the agent's
summary and references. The hub owner can **Accept** the report into Done or **Return to Backlog** so the task can be
given again. A task that depends on one in Review can start (its card says "Waits for a review"), but is accepted only after it:
its Accept stays readable and says "Accept t-N first" (ADR-0195). The terminal client's board has the same Review
column on a Review-enabled board (without it a pending report stays in Doing): `r` (or Enter) on a Review card reads the report in a
box (the agent's summary as plain lines, at most 40, and up to 20 references), where the owner presses `a` to accept it into Done or
`x` to return it for changes, each a key pressed after the report is on screen. Where the board keeps a Return's words (ADR-0125 Amendment E), `X` returns with them: it opens a field where every key is a word, Enter sends (with nothing typed it returns as `x` does), Esc goes back to the report, and a pasted tab, other control character or too long a text is refused as it came, not cleaned. For work in a flow the key line says **return for changes**;
otherwise it says **return to Backlog**. A flow may follow its own return rule. Its cards also show a child's parent task and a
parent's accepted subtasks, and under the columns the files the project's agents hold (M8.9). The owner's settings are there too:
`m` on a Backlog card offers it to idle agents or stops offering it (ADR-0131), and `S` opens the board's settings in a box (where
accepted tasks are posted, whether whoever gave a task hears it was accepted, whether idle agents take marked tasks and from which
machines and kinds, with why either is paused), each change saved and read back from the hub as the web card does.

**Accept several** (t-10701, t-11729). For the person who decides there, each report waiting in Review has a box beside its title, and
the Review column's head has **Select all**, a box that is checked, mixed or empty. A click on a report's box selects it (Shift selects the run
from the last one in the column's order, Space toggles the focused box); the card itself still opens, moves and drags as any card. Select
all, or Ctrl+A (Cmd+A) inside the column, selects every report the column shows: with a filter, only those it shows, and a selected report
the filter then hides is no longer selected, so a decision never takes a report the person cannot see. Reports that come later are never
added. Once one is selected, a bar under the columns says how many, with **Accept N…**, **Return N…** and **Clear**. (Before t-11729 the
head's **Choose several** turned the boxes on, a click on the card chose it, **Choose all** took every waiting report whatever the filter,
and Return was one card at a time.) Accept lists the selected reports, each readable in
place, and says what follows (they move to Done, tasks that build on them can be accepted after them, agents get no prompt) before
**Accept N tasks**. **Return N…** asks the same way and sends each card's own Return decision. Returned work normally waits in Backlog,
but a flow's return rule may give it to an agent again. Read the flow notes on each report before confirming. The window sends each
decision one card at a time, each at the report the card had
when it was chosen:
a report that changed since then is not accepted unread (it is skipped, or its board refuses it as stale). The dialog counts the run,
and **Stop** keeps what is already accepted; closing it leaves the run going, with its count in the bar. The result says how many were
accepted and why each other one was not, and those stay selected; Return's run and result read the same, with returned for accepted. The terminal
client does the same from its board (t-10875): Space on a Review card chooses it at the report it shows (the keys line offers it with two
or more waiting, to the owner of a board that is not frozen), `*` chooses every card shown or none, `A` asks the same question (`r` reads
the chosen reports one by one, `y` sends), the run shows each card's state and `s` stops it between cards, and the result says why each
other one was not accepted; Esc stops choosing. A machine's own board signs each
decision right before its own send, as its card's Accept does.

Members see accepted-task notices in **Team chat** for the shared projects they can access. The owner chooses each project's channel
in **Board settings**. Reading the report still uses the shared board's report action.
[Light theme](../screenshots/member-notices-2026-12-09/member-notices-light.png) ·
[Dark theme](../screenshots/member-notices-2026-12-09/member-notices-dark.png)


On a Review-enabled shared board, agents can create subtasks (ADR-0126). A child card shows the parent task
and stays in the column for its own status. The parent card counts accepted direct children out of all
its direct children. An agent can take an open child whenever its task dependencies are done or wait in Review.

The owner can open **Recently accepted** under **Projects** to see up to 50 accepted reports across
Review-enabled shared boards, newest decision first (ADR-0127). Each entry shows the task, project and acceptance time.
Select an entry to open its board. Open windows update when an acceptance arrives, and the list is restored on reload.

### Context at assignment

Shared-board cards with a recorded assignment show the machine, workspace and branch from that assignment. **Conversation**
opens the matching saved conversation read-only. **Files** opens the recorded workspace, and **History** starts at the commit
recorded on assignment. These actions require a reachable machine and a target it can still resolve. In the terminal client,
select a card and press **c**, **f**, or **h**. Returning a card to Backlog keeps its last recorded assignment until another agent
takes it.

![Task assignment details in the light theme](screens/board-task-anchor-card-light.png)
![Task assignment details in the dark theme](screens/board-task-anchor-card-dark.png)
![The saved task conversation in the light theme](screens/board-task-anchor-chat-light.png)
![The saved task conversation in the dark theme](screens/board-task-anchor-chat-dark.png)

### Team

A project's dialog has a **Team** tab next to **Tasks** once the board's writer keeps a team (ADR-0155; the hub for a shared board,
the machine of a local board). The leader is on top; below it, every agent with a role (Developer, Reviewer, Communications, Board
keeper) with its machine. An agent whose role's run is live shows its own state; otherwise the row says **Not running** (**Leader
not running** for the leader), **Offline** when its machine is not connected, or names the agent and machine when this window does
not show it. A live run also says how mail from other agents reaches it, as its machine says (ADR-0175 decision 6, t-6332 slice C):
**Waiting for mail** (only while it is idle or finished, never beside Working or Needs you), **Woken by mail**, **Reads mail when it
looks**, or **Can't receive mail** with why in its tooltip; nothing when its machine does not say. A member that is **Not running**
because its run ended by itself says **Wakes on mail** while its machine keeps it for mail, since a message starts it again (t-6402). Screens: `screens/no-mail-team-{dark,light}.png` (`scripts/screenshots-no-mail.mjs`). A role is matched on
the agent's first run, never on its name alone. **What this role does** lists each role's
description. A role grants nothing. If the window misses a change to the team, the tab says so and asks for a reload rather than
showing a guess.

Only the owner changes the team, from the same tab. **Choose leader** (or **Change leader**) lists eligible running agents of the project first, then other running/ended agents dimmed with a one-line reason (another project, offline machine, ended, started before roles, or plain terminal) and a **Start one here** action for other-project agents that opens the role start flow on that agent's machine and kind; nothing is sent until an eligible agent is chosen and **Make leader** is pressed, and the confirmation says that the old leader keeps no role. **Give a role** does the same for the other four roles, for an agent without one. A member's **⋯** opens its changes in
place: another role, **Remove role** (**Remove as leader**), and, when its agent runs again, **Give the role to its current run**; such a
member says **Restarted** (**Leader restarted**), here and on its role chip, not **Not running** (t-9208), also after its machine
restarted, when the ended run took its hold on the role with it (t-17060). Each
change goes to the board's writer at the team version the window holds; if someone changed the team first, the writer refuses and the
tab says to look again.

**What the leader may do** (t-2128, ADR-0155 slice 2), under the leader, for the owner with a device key where the board's writer keeps
it (`team.leader_give.v1`): a role alone allows nothing, so the leader creates or gives tasks only with the owner's permission. **Allow
the leader…** (while the leader runs) opens a dialog: **Create tasks** and **Give open tasks to agents** are ticked, **Take back tasks
nobody works on any more** is not, **For** is 4 hours (1 to 24), and **Also give tasks to agents that act without asking** stays off
unless ticked. **Allow** signs it with this device's key for the leader's current run and sends it to the writer at the team version
the window holds. Once allowed, the section lists what the leader may do and **Until** when, with **Renew** (the same dialog, starting
from what is allowed now) and **Remove**. When the time has passed it says so and offers **Renew**; when the permission names an
earlier run of the leader it asks for a new one. Choosing another leader ends it, and the confirmation says so. Moving a task when an
agent's plan runs out is shown when a permission carries it, never offered yet. When a machine with a folder of the project does not
trust the device that signed the permission, the section names it ("Not in force on desk: it does not trust the device that gave it"):
that machine keeps the permission out, and its own check decides. Only the owner's windows see the permission.

**Start an agent with a role** (t-2126, ADR-0155 point 10 "Start from preset") is there in a window that can start agents, when a
connected machine has a folder of the project (for a machine's local board, that machine). The owner picks one of the five roles, and
the ordinary start window opens with that role's preset: the Helper's agent kinds and folder rule, and a first message, in the window's
language, that names the role and tells the agent to read it with `team_role`. A folder of another project is refused there. The start
gives no role: the new agent is listed under **Roles** with its role as **Starting**, then **Waiting to connect** while it is not
running with a known run on a connected machine, and then **Give it the role** (**Make leader** for the leader), which sends the same
change as **Give a role**, tied to its current run. **×** forgets the start. A pending start disappears after ten minutes, when its
agent closes, or as soon as the agent has a role.

Check the guide in **Team** before starting from a role preset. The bundled preset in `teamStart.ts` names the role in
the first message without checking the shared guide's version. Pinning that version goes with owner-made role presets,
deferred in ADR-0155.

**Agora guide** (ADR-0155 point 11), for the owner with a device key: whether this project's agents get the guide
(`docs/skills/agora-mesh/SKILL.md`, shared with agents as `agora-mesh`) at their next start. When it is not shared, shared for another
project only, or shared with another release's text, **Share the Agora guide** (**Update the Agora guide**) shares this release's text
through Settings → Shared with agents' signed publish: for every project, or for the projects an older text was shared for.

**Flow** (ADR-0169 decision 7, t-6005; [flows.md](flows.md)): where the board's writer runs a flow, the views under the project's title
have **Flow** beside Team and Workspaces, which opens the flow's page; the columns have the flow's line over them (its state, what of its limits is used,
**Open** and **Stop**), and a card in a run says where it is in a short line under its chips, with its **Flow** section in the details.

On the project's **Board** (ADR-0155 point 10), a card held by an agent with a role shows the role next to its holder, and the filters
gain **Roles**: only the roles held by agents on the cards the other filters keep, in the team's order. A machine's local board shows that
machine's team, never the shared board's.

![The Team tab in the dark theme](screens/team-dark.png)
![The Team tab in the light theme](screens/team-light.png)
![The Team tab on a narrow screen, dark](screens/team-dark-narrow.png)
![The Team tab on a narrow screen, light](screens/team-light-narrow.png)
![Change leader in the dark theme](screens/team-leader-dark.png)
![Agents started for a role, waiting for it, in the dark theme](screens/team-start-dark.png)
![Agents started for a role, waiting for it, in the light theme](screens/team-start-light.png)
![Agents started for a role on a narrow screen, light](screens/team-start-light-narrow.png)
![Start an agent with a role in the light theme](screens/team-start-dialog-light.png)
![Start an agent with a role in the dark theme](screens/team-start-dialog-dark.png)
![Change leader in the light theme](screens/team-leader-light.png)
![Change leader on a narrow screen, dark](screens/team-leader-dark-narrow.png)
![Change leader on a narrow screen, light](screens/team-leader-light-narrow.png)
![The Board with each card's role, dark](screens/team-board-dark.png)
![The Board with each card's role, light](screens/team-board-light.png)
![The Board with each card's role on a narrow screen, dark](screens/team-board-dark-narrow.png)
![The Board with each card's role on a narrow screen, light](screens/team-board-light-narrow.png)
![The Board filtered to Developer, dark](screens/team-board-filter-dark.png)
![The Board filtered to Developer, light](screens/team-board-filter-light.png)

Captured from the gallery with `scripts/screenshots-team.mjs`.
