# Task board

Per project. Backed by the mesh task model (`docs/specs/mesh-tools.md`).

- Columns: Open, Claimed, Done (and Blocked as a filter). The web window also opens a read-only board view (ADR-0095 step 1) from a project card in the Board panel, with the columns Backlog, Doing and Done, 200 cards per column plus "Show more"; task text is shown as plain text, cut short. Its look (redesign PR 12): the dialog is an overlay (raised surface, one shadow) with the kit's header (an icon chip, the title, an icon close); each column is a quiet frame headed by a mark in its hue (Backlog neutral, Doing working blue, Done finished green), its name and its count as a grey tag; the tasks are kit cards on surface-1 over the board's surface-0; the owner's state is the kit status pill; an empty column says so in a dashed frame, and a board with no tasks is the kit's empty state. "Give to an agent" is a small ghost button in the accent. Screens: `docs/ux/screens/polish-redesign-board-{dark,light}.png` (and `-phone-`).
- A task card shows the workspace path and branch of the owner it can resolve in this project. For a running owner on a connected
  machine, **Conversation** opens the agent's conversation when one is available, **Files** opens that workspace, and **History**
  opens the workspace's Git history. On a phone the card offers Conversation and keeps the workspace and branch as text.
  Offline machines and ended agents keep the recorded text. The card follows ownership changes and drops the context when the task
  is released or the matching workspace disappears.
- **Give to an agent** (ADR-0095 step 2): a Backlog card has the action (keyboard reachable; on a touch screen it is a 44 px target), and every
  Backlog task is also found in the command palette as "Give to an agent: <title>". The picker lists only the running agents of the task's
  project on a connected machine, helpers right under the agent that started them; plain terminals and other projects' agents are never
  offered. Each row shows the agent's name, kind, machine, state, and the acts-without-asking sign (a red bolt with its meaning as tooltip and name) for an agent that acts without asking (started so, or now in a mode or setting that skips
  approvals). A running agent whose last turn is Finished is between turns and is offered; a closed or interrupted one is not. The
  confirmation names task, agent, kind, machine and project in full and, for an agent that acts without asking, says so; nothing is sent
  before "Give the task". The confirmation shows the agent as it is now (a switch to or from acting freely appears while it is open) and
  checks it again when sending: an agent that stopped, was closed or interrupted, or left the project is not sent to, and the dialog says so. The answer is "Sent to <agent>", "Sent ... it waits until the agent's current turn ends" (queued), or the refusal
  in plain words (taken or done, waits for another task, gone, not of this project, the agent's queue is full, the terminal program cannot
  take a pasted task, the board cannot be reached, too many tasks given in a minute). The hub publishes which machines support
  `task.dispatch` (ADR-0132). When support is unknown, the window remembers a refusal until the machine goes offline or the window
  reconnects. Nothing is focused on "Give the task" and a held key
  never activates anything in the dialog; while the task is on its way the dialog stays open. A limited device is asked for a one-hour grant on that agent, and the dialog shows the answer once it is allowed (dismissed: nothing was sent, try again; while Allow is being
  signed and sent the question cannot be dismissed, and the task is sent again only for the question still being answered).
- **Start a new agent for this task** (ADR-0095 step 3, decision 3 "or start a new one"): in a window that can start agents the picker has
  this entry under the list of agents (under Helper, the picker's first entry since ADR-0096; without a usable Helper preset it is the
  main action when no agent of the project can take the task), so the card and the palette offer "Give to an agent" for such a task too. It is offered only when the task's project has a folder on a connected machine
  that is not known to lack `task.dispatch`, and the start window offers only such machines, so an agent started from here can be given
  the task; if its machine still turns out unable, the dialog says so (not that the agent stopped). It opens the ordinary "Start an agent" window, naming the task as plain
  text, with only the task's project folders under "Known folders"; the machine and folder are prefilled as an ordinary start prefills
  them and the person still chooses the folder, the agent, its settings and how it acts (the skip-permissions confirmation included). It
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
  "it waits until the agent is ready and its current turn ends"). Starting a helper under a parent is not offered: the window has no way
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
- **The board's own chores** (ADR-0096 decision 6, step 3): a row under the board's tabs filters the tasks (every word, in the title, the
  parent task's title or the name of the agent that holds it, any case and accent; a hidden character inside a word does not hide it; "N of
  M tasks" while a filter is set, and an empty state with **Clear the filter**), sorts them (**Added**, the board's order; **Newest**;
  **A–Z**) and groups them (**Column**: Backlog, Doing, Review where the board reviews tasks or one is in review, Done, the columns kept
  while a filter empties them; **Agent**: "Nobody yet" first, then each agent's tasks by name, a task in review with the agent that holds
  it, each card naming its column). Plain code in the window over the board it already has (`boardChores.ts`): nothing is sent, nothing
  is stored, no task changes, and no agent or model is involved. The board's data carries no times and no dependencies, so "Newest" is the
  order the window learnt of the tasks, and stale or blocked-by-another tasks are not marked. The choice lasts while the board is open, and
  another project's board starts unfiltered. Screens: `docs/ux/screens/helper-board-tools-{dark,light}.png` (from `scripts/e2e-helper.mjs`
  with `AGORA_SCREENSHOTS`).
- **The terminal client** (`agora tui`, ADR-0095 step 2): `b` (also in Ctrl-K) opens the board of the selected agent's project
  whole-screen: Backlog, Doing and Done with their counts, 200 cards per column and the rest counted, titles as plain text on one line,
  cut short (control, escape and direction characters dropped), Doing with the agent that holds the task and its state. Enter or `g` on a
  Backlog task is "Give to an agent": the same agents as the web window's picker (running agents of the project on a connected machine,
  no plain shells, not closed or interrupted, helpers under their parent), each with kind, machine, state and "does not ask" when it acts
  without asking (a launch option, a current mode that skips approvals, or a config option on a value that skips them: the hub replays
  each running agent's last config options right after its snapshot, and the terminal keeps them and every later mode change; a change redraws
  the picker, and redraws an open confirmation, where only a `g` pressed after the redrawn one gives the task). Enter on an agent opens the confirmation, which names task, agent, kind, machine and project and says
  when the agent acts without asking (the question, the task, that warning and the keys always come first; the other rows are
  left out when the window is small, and a window too small even for those says so and does not give the task); only a `g` pressed after it is on the screen gives the task (Enter, the key that chose the agent,
  never does, keys typed before it are set aside, and a paste or several keys at once never answer it). The footer then says "Sent to
  ...", "... it waits until the agent's current turn ends", or the refusal in words; the agent is checked again when sending. The picker
  leaves out machines whose snapshot capabilities omit `task.dispatch` (ADR-0132). When support is unknown, the terminal client
  remembers a capability refusal until the hub reports support, the machine goes offline or changes build or program, or the client
  loses its hub connection. A limited device is asked the console's one-hour grant question for that agent
  (`task.dispatch` only) and the task is sent again once it is allowed. The board shows the snapshot the console had when it opened: a
  task given from it moves to Doing at once (the keyboard stays on it), other changes show when the board is opened again. Starting a new agent for the task is not
  offered in the terminal (start one with `s` or `f`, then give the task).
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
given again. Dependencies stay blocked until the prerequisite is accepted. The terminal client's board has the same Review
column on a Review-enabled board (without it a pending report stays in Doing): `r` (or Enter) on a Review card reads the report in a
box (the agent's summary as plain lines, at most 40, and up to 20 references), where the owner presses `a` to accept it into Done or
`x` to return it to Backlog, each a key pressed after the report is on screen. Its cards also show a child's parent task and a
parent's accepted subtasks, and under the columns the files the project's agents hold (M8.9). The owner's settings are there too:
`m` on a Backlog card offers it to idle agents or stops offering it (ADR-0131), and `S` opens the board's settings in a box (where
accepted tasks are posted, whether whoever gave a task hears it was accepted, whether idle agents take marked tasks and from which
machines and kinds, with why either is paused), each change saved and read back from the hub as the web card does.


On a Review-enabled shared board, agents can create subtasks (ADR-0126). A child card shows the parent task
and stays in the column for its own status. The parent card counts accepted direct children out of all
its direct children. An agent can take an open child whenever its task dependencies are done.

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
