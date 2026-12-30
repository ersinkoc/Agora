# 0216. What a person is not told today for want of a field
Status: Proposed
Date: 2026-12-30
Task: t-17738

Written from the code on `707c2a241`; nothing here is built. One step of the schema for the version after 0.3.112.

## Context

In five places Agora knows why something happened and does not say it, because no message has room for the word. Each is a line in
`docs/backlog/follow-ups.md` or was found with t-17734. Each needs only a field or a value beside those that exist: no new command, no
signature, no change of what a person, an agent or a machine may do.

| | What happens | What the person sees today |
|---|---|---|
| 1 | The computer was switched off. Its agents are gone, and the cards they worked on are open again. | Open cards. The history says at most that a card was given back, as if the agent had done it. The same after any end of an agent that held a card. |
| 2 | An agent did not come back by itself after a restart, because its last state could not be saved in time (t-15507). | An interrupted agent, with no reason. |
| 3 | A flow waits to give a card: every agent for that part is busy, none can be reached, all have used up their plan, or the agent's machine takes the flow for over because its clock is ahead or it still has an earlier end (t-15886, t-16103). | "Waiting"; the window adds that a machine is offline only where it can tell which one. In the last case the leader hears after ten minutes that no agent takes the card, which is not the cause. |
| 4 | A flow stands at a check, or at a wait. | The window tells them apart, as it has the flow's drawing. The terminal shows only the step's id (t-15886). |
| 5 | A person wrote to an agent that never read it, and that agent could not be taken up after a restart, so its messages were deleted (t-13886). | Nothing. Agents that wrote to it are told; the person is not. |

The first is the one people will meet most.

## Decision (recommended)

1. **A card says that its agent is no longer running**, in two places.
   - **In its history.** `TaskHistoryKind` gains `TASK_HISTORY_KIND_HOLDER_ENDED = 21`: the entry has the agent in `assignee_agent_id` and
     no text. The board's writer adds it whenever it opens a card because its holder ended: after a restart, a stop or a crash, on a
     shared board and on a machine's own. Where a shared board writes "given back" for that today, this entry takes its place, never a
     second one beside it. An agent kept or paused through a restart keeps its card, as today, and gets no line. Words: "Open again: the
     agent is no longer running", with its name.
   - **On its face in the column**, where a person looks after a power cut. `TaskFields` gains `TaskOpenCause open_cause = 12`, a new enum:
     `HOLDER_ENDED = 1`, and `NOT_DELIVERED = 2` for a card whose give a restart undid (t-17734 says that in the history). Words:
     "Its agent is no longer running" and "Agora restarted before the agent was told", in the quiet style of the give-back reason. It is
     nothing the person must answer, so it is not amber. Only the board's writer sets it, as it does `waits`; what an agent or a
     machine sends for a shared board there is ignored. Flows, automatic pickup and `task_claim` do not read it: the card is as open as
     it is today.
   - **When it goes.** With the next change of the card's state: claimed, given, reported, finished, reopened. Moving an open card
     between Backlog and To do, its order, its title, the archive and back leave it, as it is still true. More than twenty places in the
     two boards change a card, and none of them is passed by all, so clearing it there would be forgotten somewhere. But the state itself
     is private to `Task` in `agora-core`, and only its seven methods can change it. The cause stands beside the state there: each of the
     seven clears it when it succeeds, and an eighth, which gives a claimed card back to open with one of the two causes, is the only one
     that sets it. Only the board's writer calls it, with a cause it has proof of, and never where a card goes back to the agent that gave
     it on. A test there tries them all. What the board sends and stores is read from there, never from a value that came with a card.
   - **What the face costs.** On a shared board, one more value kept with the card. On a machine's own board, a small file of its own
     beside the store: an older version refuses the whole store when it finds a field it does not know, so the value may not go in
     there. That file is advisory, as the history is: lost or damaged, the card shows no cause and is otherwise the same. A board that is
     loaded, joined with others or handed to the hub takes a cause only from its own file and only for a card that is still open.
2. **An agent says that its last state came too late.** `AgentInterrupted.not_brought_back` gains the word `state_late` (ADR-0205). No
   new field. Words: "Agora could not save its last state in time, so it waits for you."
3. **A waiting flow says why.** `TaskFlowRun` gains `string waiting_why = 10`, only while `WAITING`, a stable word as `paused_why` is. The
   words say what the writer saw, never a cause it guesses:
   - `busy`: every agent the flow could give it to now has a card of the flow already;
   - `agent`: no agent for this part can be reached now. It does not say "offline", as the writer does not know that;
   - `plan_limit`: every one of those agents has used up its plan for now. If one refused and another is spent, there is no word;
   - `over_there`: the agent's machine gave the card back with the reason `EXPIRED`, as for it the flow is over. An answer that says less
     than that gives no word. Whether its clock is ahead or it still has an earlier
     end is not known, so the words name neither: "The agent's machine takes this flow for over. Check its clock, or start the flow
     again."
   These are the reasons the hub's log has today; a machine's own board says those it has the same evidence for. Empty: not known, or it
   waits for what its step says. The word is worked out for the run as it stands and goes with the next step, the next answer to a give
   and every change of the run's state. It is never read from the log's own notes, which are kept for each card and not for each run.
4. **A card says what kind of step it stands at.** `TaskFlowRun` gains `string step_kind = 11`: the kind as the flow's format names it
   (`give`, `check`, `wait`, `ask` and the others). The terminal then says "Check" or "Wait" before the step's id.
5. **An agent says that messages from people were never read.** `AgentInterrupted` gains `uint32 unread_from_people = 16`, and
   `AgentSnapshot` the same as `81`, so that a window opened later shows it too. It counts the messages persons wrote straight to that
   agent, not those to everybody, that this start really deleted with the inbox of that very run, each once. Mail that is kept or goes to
   the resumed agent is not counted. Words: "2 unread messages from people were deleted." It does not say "you", as somebody else may
   have written them or be looking.
   - **Whom it does not reach.** Only an agent that still stands as interrupted has a row to say it on. The inbox of one that was
     stopped, forgotten, or whose offer ran out is deleted too, without a word, as today. Such an agent was ended by a person, or nobody
     took it up for 14 days; a message for it would need a place of its own, which this step does not make.
   - **Who sees it.** Whoever may see the agent today, in its project; no other window. They learn a number, never a writer or a word.

The numbers are the next free ones on `707c2a241`. If ADR-0214 or another change takes one first, the next free one is used.

### Older versions

- An older window or terminal shows an unknown kind of history as "Task updated" and ignores the new fields.
- An older machine or hub never sets them; a newer window then says what it says today and never guesses.
- A word a reader does not know is read as empty.
- No capability: nothing is asked of the other side, and nothing depends on an answer.
- An older hub in between drops the fields on the way to the window, and a machine's word is then not shown. Nothing relies on a relay.
- A machine's own board keeps its history in a file beside its store, whose reader accepts only the shape it knows, with both texts
  filled. The new line keeps that shape, as t-17734 does: a sign no flow can have for a name, and a text with the agent and the word. An
  older version reads the file and shows the line as a step of a flow. The file of the causes it does not know and leaves alone. That
  file names the exact store it belongs to, as the file of the names in the history does, so causes are dropped once an older version
  wrote the store.

### For everybody who reads it

Each word stands as text where the thing itself stands, in both languages, not only in a tip on hover, and is part of the description a
screen reader has of the card or the agent. What the window says today about a waiting flow (which part, which machine, a plan used up)
stays; the new word goes beside it. The words come quietly: no notice and no badge, also when a machine links again and says many at once.

### Order

Schema with its fixtures; then 1 on both boards, the history before the face; then 2; then 3 with 4, which touch the same code; then 5. Each
lands by itself, with its words in both languages, in the window and the terminal. For 3 the build first plays each cause on the hub: a word
is sent only where the writer has seen the cause.

## Alternatives

- **1 only in the history**, without the face. No second file and nothing to clear, and a person with five open cards after a power cut
  would have to open one to learn why. Rejected for that reason; it can still land first, as a step of its own.
- **Write 1 into the reason of a give-back** (`release_reason`), which the card's face shows already. Rejected: flows read it as "the
  agent said no" and would treat the card differently, and the words would be fixed in one language.
- **Only 1.** The smallest step. The other four then wait for the next time the schema is opened.

## Left out on purpose

These need a field too, but also a decision or a design of their own:

- A flow that ended with no card in hand, for a window opened later (t-15686): asked by itself already.
- An older agent description on a machine: ADR-0215. Which board can read a task: ADR-0206. Programs an agent left running: ADR-0214.
- A machine that refuses a flow's signature because it trusts no device, or limits it to other projects (t-17060): it would show more of
  a machine's trust settings to windows, so it needs a look at the threat model first.
- Who may wake an idle agent, shown in the window: useful only together with a way to change it, which is a machine's policy.
- An update that stopped on Linux and waits for an administrator (F519250), and events lost on a full disk (t-13332): rare, and the
  machine must first be able to say it reliably.
- Something running in the background of an idle agent: a feature.

## Question for the maintainer

May the next version tell people these five things: that a card is open again because its agent is no longer running, that an agent's last
state came too late, why a flow waits, what kind of step a card stands at, and that messages from people to an agent were deleted unread? We
recommend yes to all five, the first one also on the card itself in its column. It adds five fields, one small list of causes and two words
to the schema, and changes nothing about who may do what.
