# 0202. A keeper that answers late does not cost a machine its agents
Status: Accepted 2026-12-25 (the maintainer, in agent-305's window), all three decisions as recommended. Decisions 1 and 2 are
built (t-15489), and so is decision 3 (`AgentStarted.kept`, `AgentInterrupted.kept`, `AgentSnapshot.kept`).
Date: 2026-12-22

Proposed by agent-304 for card t-13472 (agent-305 read the design). It amends ADR-0160 Amendment A (a failed call closes the link at once) and
adds to ADR-0079 decisions 1 and 8. The three decisions stand alone: the maintainer can say yes to any of them without the others.
Nothing of them is built before that.

"Keeper" is the terminal holder of ADR-0079: the small process that keeps a machine's agents running while its node restarts.

## Context

The node waits 10 s for an answer of the keeper. When none comes it gives the link up for good, counts every agent in the keeper as
ended, and starts them again; the next session with the keeper ends the old processes. The keeper and its agents were alive all the time.
A machine deep in swap, or a disk that stands still, is enough for 10 s. No real case is known: until now the log said nothing of it.

Measured on 2026-12-22 on Linux with three small agents in a home of their own, 0.3.93 and main (7260c47bb), the keeper stopped by a
signal, one run each:

| What | 0.3.93 | main |
|---|---|---|
| Keeper silent for 8 s | nothing lost | nothing lost |
| Keeper silent for 11, 12, 13 or 15 s | all three agents ended and started again | the same |
| Keeper and node both stopped for 15 s (as in sleep) | nothing lost | nothing lost |
| Node started while the keeper was silent (15 s), then a new agent | not run | the three run on unseen, then the new agent's start ends them |
| `agora down --agents`, keeper silent for good (2 runs) | not run | after 10 s "Could not stop the agents' keeper"; keeper and agents all live |

macOS and Windows were not run. The fourth row is repaired without this ADR (t-13472 step F): it carries out ADR-0079 decision 9.

## Decision 1: late is not an end

1. If no byte of an answer came within 10 s, the link stays open and remembers which answer it is owed. A failure inside an answer, a
   request that did not go out whole, or a closed link gives the link up as today.
2. One thread waits for the owed answer, never under the supervisor's lock. Every other request fails at once meanwhile. No second link
   is opened.
3. If the owed answer is to a start, and says that the agent started, that one agent is ended when the answer comes. Its start was
   already reported as failed. No other agent is touched. (Today the whole link is given up for this, ADR-0160 Amendment A.)
4. An agent counts as lost only when the keeper's process has ended (process number and start time), when the link closed, or when the
   keeper answers that it does not know the agent.

**What the person gets.** Their agents go on. Typing and the screen work all the time, since neither passes through the keeper. After
10 s, stop, resize and start are refused with a reason: the machine is slow to answer, the agent goes on. After two minutes the words
also name the way out (decision 2). This needs one new error code, `agent.keeper_late`, in `docs/specs`, with words in both languages.

It is in the node alone and changes no frame of the link, so it also helps on machines whose keeper is older.

## Decision 2: a way out when the keeper never answers again

`agora down --agents` asks the keeper to end, as today. When the keeper is still there after 10 s, the command itself:

1. ends each agent that the node's ledger names in this keeper, if its process is still the recorded one (process number and start
   time), with its process group listed first and each member checked again, as ADR-0079 decision 8 does when a keeper died;
2. then ends the keeper by force, checked the same way;
3. names each agent it ended, and each it could not prove, which it leaves alone.

Only the person's own `agora down --agents` does this. No node, update or other agent does.

**What the person gets.** Today there is no way out inside Agora: they have to find and kill the processes by hand. This is worth having
without decision 1; with decision 1 it is needed, since a stuck keeper then no longer costs the agents and so stays.

## Decision 3: the window says truly which agents live through a restart

The dialogs for restarting and updating a machine say that its agents keep running, and count them all. An agent that runs in the node
itself, because no keeper could be had when it started, ends there. The window cannot tell the two apart.

The node says one word more for each agent: whether it is kept through a restart (yes, no, or not known). It is a new optional field, so
an older node simply says "not known". The dialogs then count the two groups apart: "3 agents keep running. 1 stops, and comes back as
the machine's Resume setting says." For "not known" they say what they say today. An interrupted agent that a living keeper still holds
can then say "still running; Agora takes it up when it next starts on that machine".

**What the person gets.** No promise that is not kept. It changes `schema/` (append only), so it needs the maintainer's yes.

## Note 2026-12-26: a node's start (t-13472)

A start still waits 10 s for a keeper's first answer. While the keeper lives and the node's ledger names a living agent in it, it now
waits on, up to 30 s in all and never past 40 s after the node began. It is the same link all the time, and the start asks Git about its
projects meanwhile: the two waits overlap, so a keeper and a drive that both say nothing do not bring an update near the 60 s after which
it is put back. Where a supervisor is gone and its node hangs at its very end, the agents' output waits until the new node takes them up,
up to these 40 s; nothing is lost. A keeper that dies and a stop end the wait at once. After it, all is as before: the agents run on, and the next start
takes them up.

## Alternatives considered

- **Wait longer than 10 s.** The number moves, the loss stays, and every caller that waits under the supervisor's lock waits longer.
- **Give the link up, attach again and take the agents up.** That is a second path for taking agents up in the middle of a run, and it
  meets a keeper that is still busy with the first link. Keeping the one link needs neither.
- **Nothing.** The case is rare, but it costs every agent on the machine its turn at once, and most likely while the machine is busy.

## Consequences

- Tests: a keeper stopped for 15 s loses no agent (red today); a start whose answer comes late leaves no second process; `down --agents`
  beside a stopped keeper ends the proved processes and names the others. On Linux and macOS with a signal, on Windows with a suspended
  process.
- No wait under the supervisor's lock gets longer. Nothing on the path of terminal bytes changes.
- ADR-0160 Amendment A gets a note at the sentence that decision 1 changes.
