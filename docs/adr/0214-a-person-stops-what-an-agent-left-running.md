# 0214. A person stops the programs an agent left running
Status: Proposed
Date: 2026-12-26
Task: t-12751

Completes one sentence of [ADR-0197](0197-agora-runs-agents-heavy-jobs-and-shows-what-each-agent-uses.md) section 3 (Accepted): what an
agent left running is shown with "the owner's Stop for that process tree". The figure is built, the Stop is not. This record says what
it may touch and what it needs in the schema. Written from the code on `cb2ce4f4c`; nothing here is built.

## Context

An agent starts a dev server, a browser or a watcher in the background and goes on. Its use then says **Left running: 2** (in its own
figures and in the machine's table), and that is all: neither which programs, nor a way to end them. What a person can do today:

- **Ask the agent** to end them, while it runs and still knows them.
- **Stop the agent.** On Linux this also ends what is left in its scope after two seconds, on Windows its whole job (ADR-0079). It costs
  the running turn, and WrongStack is left out on Linux (`end_own_scope = false`), because its helpers may serve other agents.
- **Nothing**, when the agent ended by itself on Linux: ADR-0079 leaves its scope alone then, and an ended agent has no figures.

What each system can say:

| | Whose process is it | What is counted today |
|---|---|---|
| Linux with a user manager | The agent's own scope, `agora-<agent>-….scope`, holds all it started, whatever left its tree | yes |
| Windows | The agent's own job, also for what left its tree; a Microsoft Store program runs outside it (t-6743) | yes |
| macOS, Linux without a user manager | Nothing holds a process that left the tree | always 0, which means "not known" |

"Left the tree" does not say "forgotten". A server the agent will use in its next step looks the same. So does a program of the
person's that the agent opened: an editor or a browser started from the agent's terminal lives in its scope too. No rule tells them
apart; the person can.

## Decision (recommended)

### What the person sees and presses

1. **Left running: 2** becomes a button in the agent's figures. It opens a list, read at that moment: each program's name, how long it
   has run, its memory, the port that very process listens on where the node knows it (never a port of somebody else's), and "and 3 more
   below it".
2. Nothing is ticked. The person ticks what should end and presses **Stop selected**. The list says once: "Something here may still be in
   use, by the agent or by you." There is no "Stop all" and no timer that ends anything.
3. The answer is said per program: ended, had already ended, or could not be ended. The list is read again.
4. On a system that cannot know, the list is not offered and nothing says "0".

Only the owner sees the list and may stop, from a window or with `agora agent leftovers AGENT_ID` on the machine. Agents get no tool for
it: an agent ends its own programs itself, and never another's.

### How a process is known to be that agent's

The node decides, never the window. The list gives each row a key: the process id, its start time and the machine's boot. For a stop the
node looks again, and ends a process only when all of these hold at that moment:

- it is the same process (id, start time, boot);
- it is in the scope or job that Agora itself made and named for **that** agent, read by today's rules (`agent_scope_named`, the job's
  name with `IsProcessInJob`);
- it is not in the agent's own tree, at two readings in a row, as the count already asks.

With a ticked process end those below it, each checked in the same way. One that comes under the agent again is left alone. Linux asks
first (SIGTERM), and after two seconds ends what is still there, through a pidfd, so a number given to another process is never
signalled. Windows has no such request for a program without a window: it is ended at once through a handle that was checked first. The
scope or job as a whole is never ended here, since the agent lives in it.

### What is never offered

- The agent itself and everything still below it.
- Anything outside its scope or job: the person's own programs, another agent's, Agora's, a job Agora runs. A server that is **meant to
  stay** belongs in a unit or container of its own (`systemd-run --user`, Docker), which Agora neither counts nor touches. The manual says so.
- On Linux, anything of a kind with `end_own_scope = false`: its helpers may serve other agents.
- A command line, a folder or an environment: they can hold secrets. A program's name is untrusted text, shown as text.

### Schema

No published message changes and no snapshot field is needed: the list is asked for, never streamed.

- Capability `agent.leftovers.v1`, offered by a node that can know (Linux with a user manager, Windows).
- `CommandRequest`: `AgentLeftoversRead { agent_id }` and `AgentLeftoversStop { agent_id, keys }` (at most 64 keys).
- `CommandOk`: `AgentLeftovers { items, more }`, where an item is `{ key, name, age_s, memory_bytes, ports, below }`, at most 64; and
  `AgentLeftoversStopped { results }`, one outcome for each key.
- Owner only, not signed: it only narrows, as `AgentStop` and `JobCancel`. Audited with the count, never with names.

The tags are given out when the step starts, together with a threat-model row (a hub that asks for a process of its choice: the node's
own look above is the answer).

### Order

1. The node, the command line and the schema, with tests on Linux and Windows: a detached child ends, while the agent, a neighbour's
   child, a reused id and a process in a unit of its own stay.
2. The window. It had 1,695 bytes left in the bundle on 26 December, so this waits for t-15599.
3. Later, if missed: the same list for an agent that ended by itself on Linux, found by its scope's name.

## Alternatives

- **Do nothing.** Asking the agent or stopping it covers most cases. What stays is a figure nobody can act on, and what an ended agent
  leaves on Linux.
- **One button that ends everything left.** Smaller, and what ADR-0197's sentence suggests. Rejected: it also closes the editor the
  person opened from that terminal, and says so only afterwards.
- **End them by itself** after a time or at the turn's end. Rejected: a server the agent needs next looks the same.
- **macOS by reading each process's environment** for the agent's variables. Rejected: that reads secrets of programs Agora did not
  start.

## Question for the maintainer

May the window show which programs an agent left running, and stop the ones you tick yourself? (Linux and Windows; a Mac cannot tell.)
We recommend yes. It adds two requests and two answers to the schema.
