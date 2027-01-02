# Flows in the window (ADR-0169 decision 7)

Status: design for t-6005 (ADR-0169 build step 5), built on demo data first (`?demo-flow` on the vite dev server, and the gallery) and
wired after the node driver (t-6003 S3b). Built on demo data: the steps as sentences (`apps/web/src/flows/`), the Flow row and page,
the board's flow line, the cards' run lines and Flow section, Stop, Set up a flow with the template, Paste and Edit as text, and the
phone's flow line and Flow page. The
frames are [mockups/2026-12-flows/index.html](mockups/2026-12-flows/index.html), in both themes. The format of a flow is
[`docs/specs/flows.md`](../specs/flows.md); the messages are `docs/specs/protocol.md` "Flows".

A **flow** moves a project's tasks by itself: it takes the next task, gives it to the agent that does each part, waits for its report,
runs the check the owner signed, and hands the task on or back with the check's output. The window shows where each task is in it,
lets the project's owner set one up and change it, and stops it. Words on screen: **Flow**, **Step**, **Went back**, **Stop**, **Who does
each part** (a role slot), **Limits** (the budget). Never "runner", "statement", "slot", "budget" or "mesh"; strings in `locales/`.

## Where it lives

The views under a project's title on the Board (beside **Team** and **Workspaces**, t-10507) have **Flow** once the board's writer offers
`flow.v1`. It opens the **Flow page** in the main area, as Team does; **Tasks** or a click on the project's row goes back to the columns,
and the columns' flow line says the flow and its state. A machine's own board (Review on that machine, ADR-0163) is
not in that list: it opens from **All projects** as its own card, and its dialog has a **Flow** tab after **Team** (t-6003 S3b-3c-3),
which the board's flow line's **Open** also selects.

## While a machine is not connected

A machine's own board keeps its Flow tab and the named steps already known to this window, marked **Last known**. The notice says the flow may have moved on: a node runs by itself while its link is away. No current capability is inferred from that information. The page and cards show no running clocks or new expiry/plan warnings from old counts. An online machine that explicitly lacks flow support keeps the existing behavior; while a reconnected link awaits capabilities, the last-known view stays without actions.

Set up, Change, Add flow, Set up again, Stop, Stop for this task, Return to flow and signing are unavailable. An open draft that changes a known flow keeps its words and never sends itself after reconnection; fresh capabilities and a person's own confirmation are required, with notice if the flow changed. An open draft of a first flow, or of a flow beside others, stays too, though no flow is known for a first one: its page stays only while the draft is open, and nothing but the draft is shown as the project's flow. If a flow comes into force meanwhile, the draft keeps its words and says what it would replace. The draft of a flow beside others also stays when the flow it was to run beside ends, when the last place is filled, and when the machine comes back taking one flow only; it then says what Start would do, or why it cannot start. A confirmation that ends every flow in force is refused when those flows changed while it was open. Another machine's absence does not disable a shared board. A forgotten machine is left out.

Only the current, scoped View supplies these facts. A new snapshot can contain the matching in-force flow and its statement; if it does not, the window does not reconstruct the missing steps. Members and scoped windows without a statement retain the existing unknown-step wording. Nothing is stored in browser local storage or carried into another session.

## The board's flow line (frame 1, 3b)

Over the columns, under the filters, while a flow is in force or just ended: **Flow** *name*, its state (**Running**, **Paused**,
**Ended**, **Stopped**), what of its limits is used ("3 of 10 tasks taken · 6 of 20 checks this hour", as the board's writer counts them
(`FlowInForce.use`, `FlowUseChanged`, ADR-0176); from an older writer, the tasks counted from the cards and "up to 20 checks an hour")
and until when, with **Open**
(the Flow page) and **Stop** (the owner). A running flow at a limit says so ("all 10 tasks taken", "all 20 checks of this hour used")
in the needs-you colour, as a plan near its limit does, and its meter on the Flow page says **Limit reached** (t-6579). Paused (its
limits are spent) is in the needs-you tint with **Set up again…** and **Stop**. It remains in force and cannot be hidden; Ended and
Stopped can be closed with ×, and come back with the next change. With no flow there is no line. With several flows in force (ADR-0169
Amendment D) the line says how many ("3 flows") and names each with its state, in the needs-you tint when one is paused, with **Open**;
each is stopped on the Flow page.

## A card's run line (frame 1)

A card in a run has a line under its chips: the step as a short phrase with its kind's icon, wrapping to two lines at most, and,
after it went back, a small "↶ n" tag. Phrases: **Next for the flow** (in To do, the one its Take picks next), **Waiting for the developer** (a Give the flow has not made yet: no agent of that part is free;
the slot's name), **Plan limit, resets in 1 h 20 min** (the same Give when every agent of the part is at a plan limit), **With the developer** (given, and the Wait after it), **Checking: cargo test** (a check running, in the working colour), **Waiting for your review** / **Waiting for you**
(an Ask, and a Wait for the review's decision once the report is handed in, in the needs-you colour), and **Went back 3 times; the flow stopped for it** (a loop's limit spent). A paused run says
**The flow is paused** unless its reason is an explicit stop. Then the card and Flow page say **The flow was stopped**, and
the details show **Stopped**. When the machine or the hub gives a known reason, the tooltip and the card’s Flow section explain why and
what the owner can do. On a phone, the Flow page also shows that explanation below the task’s run line.
Missing or unknown reasons keep the short wording. On a machine’s board without Details, the card shows the
explanation below the run line even when there is no note, with **Last note** and the check’s output folded below it when available.
Such a card also says its step in words under the run line (**Step** n and the sentence of the details), as the run line's whole
sentence is only a tooltip. While a check runs it does not: the run line then names the command itself. Its owner has **Stop for this
task** among the card's buttons. Both appear only while the run goes on and this window knows the flow version the run is of.

The plan limit (t-15884) is the window's own reading of the numbers it already has, by the rule the node and the hub give by
(`agora_mesh::plan_limit::spent`; one table tests all of them, `crates/agora-mesh/tests/fixtures/plan-spent.json`). An agent is free when
the last of its spent windows has reset, a part when the first of its agents is; that window is the one named, in the tooltip and the
card's Flow section. Only when every agent of the part is at a limit, and never where a machine's agents of that tool run on several
accounts (a reading names none): then the card says only whom it waits for. It is no needs-you colour, since the flow goes on by itself.
The board's flow line and the Flow page name the part and the time too, and so does the terminal client. The times move once a minute.

## A card's Flow section (frame 2)

In the card's details, under **Held by**: **Flow** *name* with the run's state, **Step** n as a sentence and who holds it, **Went back**
n times across all back edges and **Last note**. This total is not an individual edge's budget. A check can add up to 4 KiB of output. Both the details and the
folded note put it in a monospace box headed **Check output**, apart from the note. An older board writer sends both as one text; there
everything after the first blank line stands in the box, headed **Note continued or check output**. Both blocks show untrusted plain text. **Stop for
this task** (the owner) asks once. The task's history shows each step as "**Flow** *name*, for *the person who set it up*: what and why"
(ADR-0169 decision 7, audit). History names each check beside its result. Other steps keep their recorded name in the action's
tooltip. It has no graph version from which to recover the old step's
sentence. A card the flow set aside says **Set aside by the flow**: it stays in Backlog or To do, as the Blocked column holds only cards
that wait on another task (ADR-0163), and its details name its current column when known. A release entry alone does not say where it went.
A waiting check whose machine is not connected says so beside the wait ("Waiting · *machine* is offline"). It is a fact the window knows,
not the reason, which the run does not carry. It is said only where every path of the flow leaves the task with one part and the card's own
agent does that part, because a check runs with the agent the flow gave the work to last.

## The Flow page (frames 3, 3b)

- **None:** **No flow yet** explains what a flow does. The owner with a signing device keeps **Set up a flow…**.
  The next step depends on the project's machines. Add a folder, reconnect a machine, update an older one or open
  **Manage** beside an online machine to give it permission. When ready, choose a template. Other members are directed to the owner.
- **In force:** the name and state, "Set up by *you* on *this Mac* at *time* · until *time*", **Change…** (Set up, starting from this
  flow) and **Stop flow**; the limits (tasks taken and checks this hour as meters, from the writer's count when it says one; steps a task as its maximum;
  once the flow stopped or ended, no checks this hour, t-6579);
  **The steps** (the same list as Set up, read-only, with "n here" on the steps tasks are at); **Tasks in the flow** (title, step, holder,
  run line); **Who does each part** (each slot and whom it is bound to); **Machines** (each machine's own choice). **Manage** opens that
  machine's **Flow permission** section inline. The machine name opens its page. Owners see the local commands. For the machine this desktop app runs on,
  **Change** opens a separate local confirmation. The policy file path is also shown.
- **Paused, ended, stopped:** the line of the board over the same page, with **Set up again…**.
  A flow paused at its budget also keeps **Stop flow**, on narrow screens and in a list of flows too.
  An enabled flow with no eligible card in To do says how many matching eligible cards remain in Backlog and offers **Open board**.
  No Backlog count is invented for a board whose To do stage this window does not know.
- **Several in force** (ADR-0169 Amendment D): a list over the page, "3 flows in force", each row the flow's name, its state, what of
  its limits is used and its own **Stop flow**. Choosing a row shows that flow's page under the list; the one enabled last is shown
  first. A narrow row shows the hourly check limit above task usage. With one flow in force there is no list.
  A row paused at its task budget also says why it paused and that setting it up again is how to continue.

## Set up a flow (frames 4, 4b)

If the flow text or its parts, specialist pins, limits, duration, skip-permissions choice or add/replace choice differs from the version you opened,
Escape, Cancel and clicking outside ask whether to discard the changes.
Browsing unedited built-in templates from another built-in template closes without asking.
**Keep editing** has focus. Escape in that question returns to the editor with the text intact.
Starting the flow closes the editor on success.

A pending report can appear before its flow has finished checks or review. The board card and its details, Home's report and the batch confirmation
say the current step beside the report and the decision. A flow actually waiting at its review question says so; a paused flow keeps
its explanation, and an unknown step is said as unknown. The person may still accept the current report before the flow finishes.
For a Wait's holder, the window follows the graph: it names a part only when every possible path agrees, otherwise it says **Waiting**.

The editor reads the text with `flowRead.ts`. The writer and the node read the signed bytes again with `agora_core::flow::parse`.
Both refuse invalid inputs such as a format of `1e400`, an impossible date or a leap second. The TOML readers can give
different reasons. Matching the messages would add about 110 lines to the window without changing which flows it accepts.
For shared boards the window applies enable events in hub log order. It relies on that order when two flows are enabled.

On a board with project specialists, the owner can pick a running agent by its specialty badge and inspect the brief under
the selected agent. Where the writer offers specialist flows (ADR-0185), the badge selects the exact role and the agent's
current run. The confirmation shows the role and its instructions. A changed assignment or restarted agent calls for a new
choice and confirmation, with **Set up again…** on the board. The board names the affected part and, when the same agent is still on the team, shows
whether the agent is unavailable, the session changed, the role was revised or the assignment no longer matches.
This describes the current team. A task's pause event does not record its cause.
The ordinary agent list selects just the agent.
Without specialist flow support the badge only labels a named agent. Its binding uses the agent's identity and first run.
A replacement under the same name requires a new selection. If the team version changes while confirmation is open,
the owner must review the new team before signing. The window loads the editor when the owner opens setup.

Owner only, with this device's key; a wide dialog.

- **Start from:** **A template**, **A file in the project** (`.agora/flows/*.toml`, read through a machine
  that holds the project's folder), or **Paste**. **Edit as text** shows the TOML; the steps are read again as it changes.
  A template is one of six cards (t-11010; `docs/specs/flows.md`, "The templates Set up a flow offers"), a radio group: the template's
  name, one line on what it does and a row of its steps' kind icons, with the went-back icon when it starts again. Develop, test,
  review is chosen when the dialog opens. Choosing a card while the text holds the person's own edits asks first (Replace / Keep edits).
- **The steps:** each step as one sentence with its kind's icon, numbered in the file's order: Take the next task from *column*; Give it
  to the *slot*; Wait until it is reported (and what happens if it is given back, or after a time); Check: `argv` in *dir*, at most
  *n* min, on the machine of the agent that holds it; If the check passed: **Passed** → *step*, **Failed** → back to *step* with *note*
  and the check's output, at most *max* times, then *exhausted*; Move it to *column*; Tell *whom* "*text*"; Wait for your Review
  decision / Ask you "*text*"; Then the next task. The steps can be changed in place: see [Editing a flow](#editing-a-flow).
- **A refusal** (frame 4b) names the step and what is wrong in words ("Step 4: The command is missing or incomplete. Enter the program name first, then each option separately."), from the reader's stable
  code, step and key; **Start flow** stays off.
- **Who does each part:** for each slot, in plain words (Developer, Reviewer; the slot's file name shows only in Edit as text), a role
  (the slot's own name preselects the role of that name) or one agent of the team, with who has it now. When nobody runs it, "not
  running" in the needs-you colour with **Start** (the role start of the Team page) and **Choose another**. Start opens the Team page's
  start of that role's agent over Set up, which keeps its choices, and is offered where the Team page offers it. The part then follows the
  start (New Reviewer · Starting, then the agent's name with **Give it the role**); giving the role stays the person's click.
  With eligible running agents, the owner can instead select one from the project and confirm **Give the role**.
  The team keeps that change even if the owner leaves setup. This part is then bound to the chosen agent alone.
  An agent that runs again after its machine restarted has a new run, and its role stays with the earlier one until the owner gives it
  (ADR-0155 point 1): the part then says "running again, but its role is still with its earlier run", with **Give the role to its current
  run** beside the other two (t-17060).
  In Team and Set up, **Specialization** offers editable first-message instructions for the chosen role. On a supported
  board the owner can load **Project specialists** to see saved briefs for that base role. Select one to copy its name
  and instructions into the draft. A long brief needs confirmation before shortening to the first-message limit.
  Review the draft before starting an agent. The instructions apply where the agent accepts a first message.
  Named agents show the current specialty beside their name. A specialist choice also requires that exact assignment at execution time.
- **Machines:** each machine of the project with its own choice (**Receive tasks and run checks**, **Receive tasks**, or **Off**)
  and a line naming where checks would run. An offline machine shows **Status unavailable**. **Manage** opens the selected
  machine's Flow permission panel inside Set up a flow. On the local desktop, **Change permission** opens native confirmation
  and **Terminal commands** expands the command list. For remote machines and in the browser, the panel shows the commands
  directly and names the machine where they run. Warnings use the permission names from **Flow permission**, and a warning that
  identifies a machine offers its **Manage** shortcut in setup. The setup and signing confirmation show the warnings for each affected
  part together. Check permission warnings follow the possible assignments on each path through the flow and name the affected check
  steps. When a role can receive work on several machines, the warning names the ones that can receive the work and still need check
  permission. Warnings use the reported permissions of online machines. When a machine is offline, its row shows **Status unavailable**
  and project-wide warnings wait until every machine's permission is known. Opening or closing the controls keeps the draft intact.
  ADR-0169 decision 6 and ADR-0178 apply to how the permission is set.
- **Limits:** **Tasks** (10), **Steps a task** (50), **Checks an hour** (20), **For** (4 hours, 1 to 24). **Also give tasks to agents
  that act without asking** is off unless ticked.
- **When a flow is in force**, a needs-you line says this replaces it and that tasks it gave stay with their agents.
- **With the flows in force** (ADR-0169 Amendment D), where the board takes several (the writer, and on a shared board the hub and every
  machine online that runs one of the project's agents, offer `flow.many.v1`): a choice, **Add it beside the flow in force** or **Replace** *name* for each
  flow in force. **Change…** starts on replacing that flow, **Add a flow…** (on the Flow page, while fewer than 8 are in force) on
  adding. Before signing, Set up says when the new flow could take the same tasks as one it would run beside (a take step on the same
  column where either has no label or both have the same one, as the writer's `flow.overlap`), and that a project runs at most 8
  flows (`flow.too_many`); **Start flow** stays off with that reason, and replacing one stays open. The confirmation says "Runs beside
  *names*." for an addition. Where the board takes one flow and several are in force, the line and the confirmation name every flow
  the statement ends. A flow with specialist parts is set up as before: it replaces every flow.
- The footer: "Only these steps run. If the flow's file changes, it is set up again." **Cancel**, **Start flow**. **Start flow** stays
  off while a part has no running agent or the text is refused, with the reason beside it. **Start flow** signs
  the exact text that the steps were drawn from (`agora-flow-enable-v1`; with the choice above, `agora-flow-enable-v2` and the hash of
  the flow replaced, empty for an addition) and sends `FlowEnable` at the team version the window holds; a
  writer's refusal is shown in the dialog, by its code.
  On a touch window up to 36rem high, as with the phone's keyboard open, the footer scrolls with the steps instead of staying at the
  bottom, so it does not cover the field one types in (t-17060).
  On a screen up to 21rem wide (320 px) only its sign that more follows and, while the machine or the link is away, the sentence that says
  so stay at the bottom; its note and buttons come after the steps.

A wait or check that is not a whole number of minutes shows its exact seconds. The loop line names the Take the edge leads to.
When several flows will run, the confirmation points to the Flow page to stop one. After the report opens, a Return that can
give or move the card before the next Take names its next action beside the decision. A report the person sent to Review does
not suggest a check is still due.

## Stop (frame 5)

**Stop flow** asks once: "No new step starts. Tasks already given stay with their agents, and a check that is running is ended."
**Stop for this task** says the task stays with its holder and the flow goes on with the others. The card of a stopped flow
says **The flow was stopped** until the run resumes. Only the owner's windows show Stop (the writer refuses it from anyone else).

When the owner takes back a task, the window follows Give, Message and Move to the first Wait, even just after a give.
A wait for a give-back follows its next step. A wait for a report follows its explicit return edge, if any. In either case
the confirmation names the next action and step number. It warns of possible reassignment when the route can give or move
this card before the next take. A message alone leaves the task in its destination column, so the question names both the
column and the message. Without a return route the usual destination question stays.

On a shared board, when a person takes a claimed card back, marks it done or sends it to Review while the agent’s machine is
offline, the hub saves a notice with the change. It keeps the latest 64 notices per machine, dropping the oldest first. On
reconnection it checks ownership again before each attempt, including for archived cards. A card the agent holds again gets
no notice. If the machine refuses a notice, the hub retries for ten minutes on that connection. It keeps an undelivered
notice for the next connection. The hub retires a
delivered notice when the machine confirms receipt. If the connection or hub fails between delivery and recording that
confirmation, the same notice can arrive again. Forgetting the machine clears its pending notices.

While the hub is unreachable the side panel says so and keeps the last known review count without a decision link.
Once connected it uses the current reports again.

## When its time runs out (t-15686)

The owner is told twice, in Needs you: two hours before the signed end (at half its time for a flow of less than four hours), and at the
end. Both times come from the signed statement, so no message is sent for it, and a machine that is away at the end changes nothing. The
card is in Home's list under the requests (in the main area while that list is folded), on the page of every request, in the side panel
and on the phone's Home. It says how many tasks the flow has in hand and has **Open flow** (the Flow page, that flow chosen, with
the focus on **Change…**, which gives it more time, or on **Set up again…** after the end) and **Later**, which holds in this browser until the
next of the two. For a wait or a pause (below), Later holds for that one: once the window sees it end, the next one is told, and a reload
changes nothing. **Open flow** leads to the board the flow is on: a machine's own board opens in its dialog on its Flow page, or, on the
phone, as the project's chosen board. The card goes when the flow is set up again, stopped or replaced; nothing is prolonged by itself. It is a hint, not a request: a quiet card with the amber icon, and full
amber only once tasks wait in a flow that has ended.

It counts in Home's number, the tab title and the app badge. The needs-you sound plays when the moment comes, not in a window opened later. A
background notification says "A flow ends soon" or "A flow has ended", with no name. Reminders about waiting requests leave it out, and
no card opens over the window for it. A window opened after the end, for a flow with no task in hand, does not know of it (follow-ups).

## When it stands still at a task (t-17060)

With **Tasks at once** above one, the board and Flow page count the work cards of this version, including paused ones.
Review cards that mirror the work and ended runs add nothing. The page shows places in use, then tasks waiting for the person
and paused tasks, separately from the total budget. On a phone the tasks precede the steps. Each has its own Stop after the
reason and a pending report opens in place. The owner sees one notice when every card has paused and no further task fits,
and a notice per task waiting ten minutes for an agent at a give step, counted from when the flow came to that step: an edit of the card
changes nothing. A window opened later reads that time from the card's history. A wait for a report or the person does not qualify.

By default a flow works on one task at a time. While that task's run is paused (a refused step, a check whose result was lost), its writer still says
the flow is enabled, but it takes nothing else. So the line of the board, the list of several flows and the Flow page say **Paused**, not
**Running**. The board's line has the task's name and what happened, one sentence, never cut: "“*task*”: A step was refused or could not finish.", with
**Set up again…** as the main button. The Flow page says "It stopped at “*task*” and takes no other task.", the whole reason, and
"To go on, set the flow up again." for the owner. Needs you lists it as well, in full amber, "The flow *name* is paused", with **Open flow**
and **Later**. The window does not know when it paused, so no sound plays for it.

## When a machine does not trust the device that signed it (t-17060)

A machine acts on a flow only when it trusts the device that signed it (ADR-0169, ADR-0020). The board's writer takes the owner's signature from
any of their devices, so a flow signed on a new phone or browser is in force and does nothing on such a machine. Set up says it before the
signature, under that machine in the list, with the way to this device's page (unsaved changes are asked about first). Afterwards the
board's line and the Flow page name the machines where a part of the flow runs. With several flows in force the line says which of them do
nothing where, one sentence for flows signed on one device and refused by the same machines. A flow with every running agent of its parts on
such a machine says **Standing still** instead of **Running**, on the line and on the Flow page; with one agent elsewhere it stays Running.
Flows of one name are told apart by the label they take, or the column where they take any card (t-17129). A card that waits to be given to a part names
the machines instead of "Waiting for", when every running agent of the part is on one of them; its details add how to go on. A plan limit
is not named then: the machine still refuses after it resets. The window says it only of a machine that reported whom it
trusts, and only the owner's window knows the signing device. Start flow is not held back: the machine decides.

## Editing a flow

ADR-0169 phase (b), t-6175: Set up's steps are the editor, with no canvas beside them. A step's place in the order is all its layout is,
and nothing else is stored. The window writes the flow back as text in one form (`docs/specs/flows.md` "How the window writes a flow")
and reads it again, as the machine will.

- **The edges** are drawn beside the list:
  - an edge to the next step, or to a Take (the next task), is the list itself and is not drawn;
  - a way forward that skips steps is a line in the right margin;
  - a way back (a loop) is a line in the left margin, with its cap ("×3");
  - lines that overlap take lanes further out, the shorter inside.
  - A branch's two ways keep their colour and a line of their own: Passed is solid, Failed is dashed. The words **Passed** and **Failed**
    stay in the row, so colour is never the only sign.
- **Choosing a step** (a click or a tap on its row) opens its details under the row, and its lines come forward:
  - its own fields: the column and label of a Take, who a Give goes to, what a Wait waits for, a check's command (one line, a quoted
    word kept whole, using JSON escapes for newlines, tabs, quotes and backslashes inside double quotes), folder and time limit, the destination of a Move or **Set it aside** (stored as `blocked`), a message's reader and text;
    an incomplete or invalid quoted word is refused without changing the saved command;
  - for each of its ways, a **Goes to** choice of every step by number and sentence;
  - a way back adds **At most** *n* **times** (1 to 10), its **Note**, and **When the times are used up** (by default, set it
    aside and tell the leader). A branch's way adds **Add the check's output**;
  - a Wait's time limit comes with its **If the time runs out** way, and goes with it;
  - **Move up**, **Move down**, **Add a step after** (a check comes with its branch), and **Remove** (what led to the step goes where
    it went).
- **Dragging:** a row's grip (at its start) drags the step to another place: the row fades and a line shows where it would land. Each
  way's dot, before its **Goes to** choice, drags onto the step it should go to, which is outlined. A drop is the same change as the
  buttons and choices, refused the same way.
- **The keyboard:** Alt+↑ / Alt+↓ on a chosen step's row moves it, and every way has its choice, so nothing needs a pointer (the grip
  and the dots are for a pointer only).
- **A change the reading refuses** snaps back: the text stays as it was, and one line under the list says why, in the words Edit as
  text uses ("Not changed: Step `tests`: …"). A move that would turn a way between forward and back is refused: the order never
  changes what a flow does.
- **Comments:** if the text has comments (`#`), the first change waits behind one line ("Changing the steps here writes the text
  again, without its comments") and **Change anyway**. Edit as text keeps them.
- **Long compact text:** if rewriting the flow from the visual editor would exceed the format's size limit, the steps remain readable
  and a warning points to **Edit as text** before any visual change. Opening that view keeps the original text.
- Each branch arm shows its own repeat limit and exhausted way, including a loop on **Passed** or different loops on both arms.
  Machine warnings include checks after every Take, which begins a fresh card without an inherited holder.
- **Not offered:** a "Go on?" question for a new Ask (a machine does not take one yet), and a check's settings and the number it reads
  (they change in Edit as text).

## Phone (frame 6)

The board's flow line (name, state, tasks, **Stop**) over the column tabs, the cards' run lines, and the Flow page with its meters, its
steps and a wide **Stop flow**. With several flows, select one in the list to see its **Stop flow** button below.
If no matching task is in To do, **Open board** returns to the same project’s tasks. Long flow names wrap on the phone.
The Flow page has **Set up a flow…**, **Change…** and **Set up again…** on the phone too, and the board's line has the last one: the whole of Set up,
with its roles, limits and signature, works at 390 and 320 (t-17060).

## Reading a flow in the window

The steps must be drawn from the exact bytes that are signed. The window reads the TOML itself; the writer and every node still read it
with `agora_core::flow::parse` and refuse it whole. So the two cannot drift silently, the window's reader is checked against the same
flows as the Rust reader: a set of fixture flows (accepted ones with their parsed steps as JSON, refused ones with their code, step and
key), written by the Rust tests and read by the web tests. The window's reader (`apps/web/src/flows/flowRead.ts`, on `smol-toml`) is a
line-by-line port of the Rust one: the same checks in the same order, keys visited in byte order, integers kept apart from floats. When
it takes a text the node refuses, the node's code is what the window shows at enable.

## What the window knows

A window knows a board's flow from two sources, best first (`flowOf`, `apps/web/src/net/flowLive.ts`):

1. The last `FlowChanged` it saw since it opened, else the flow in force its snapshot carried (`Snapshot.flows`). Every window that
   sees the board gets it. In the owner's full window an enable carries the signed statement, and a later stop or end of the same flow
   keeps it, so the window shows the parts, the limits and the end. Every other window gets the flow's name, version and state.
2. The cards' `TaskSnapshot.flow_run`. A card running or waiting on a flow says that the flow runs, by its name and version, and nothing
   more.

A board may keep up to eight flows in force (ADR-0169 Amendment D). The window asks the hub for each of them
(`Subscribe.many_flows`; an older hub sends the one enabled last) and keeps them in the order enabled, the one enabled last at the end,
as the hub keeps them (`flowsOf`). A card's run line and its Flow section find the run's flow by its hash among them.

With only the second source, or a change without its statement, the window says what it does not know. The board's line reads "set up
before this window opened", with no limits and no "until". The Flow page has no meters and does not say who does each part. Set up's
"This replaces …" names the flow only. Stop works, because it needs only the version.

The terminal board names a paused flow and its known reason before the counts. It says “Standing still” and names the machines
when every online machine with a running agent bound to a part reports that it does not trust the signing device. A missing
trust list does not count as a refusal. A paused card takes precedence when all unfinished runs of this version are paused.

The terminal's task details explain a waiting step when the flow version and step ID match a flow the client can read.
A timed wait shows its configured limit. If the definition is missing or does not match, the step ID stays on its own.

In the terminal client (`agora tui`), a board with two or more active flows shows their count and names (cut at the end when long so the
count stays visible), and `X` opens a picker showing every active flow's full name to choose which one to stop. `x` stops the selected
card's own flow run (even if the board's flow is already stopped; the hub or node refuses if the run is over). Hourly checks are shown
only while a flow is running or out of budget, and unset budgets display the engine defaults (`10` tasks, `20` checks an hour).

## Build order

1. **S5a, on demo data** (`?demo-flow` on the vite dev server): the Flow row and page, the board's flow line, the cards' run lines and
   Flow section, Stop's confirmations, Set up with the template and Edit as text; the phone. Screenshots in both themes; the gallery.
2. **S5b, wired** once the writer and the node offer `flow.v1`, `flow.give.v1` and `flow.check.v1`: `FlowEnable` and `FlowStop`,
   `FlowChanged`, `TaskSnapshot.flow_run`, the machines' choices from their capabilities, A file in the project.
3. **t-6175, phase (b):** the window writes a flow back (S1), the editor's operations (S2), the steps editable in Set up (S3a), then
   dragging a row or a way's end onto a row, the browser walk and the screenshots (S3b).
