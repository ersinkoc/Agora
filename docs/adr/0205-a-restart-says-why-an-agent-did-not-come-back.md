# 0205. A machine's restart says why an agent did not come back
Status: Accepted
Date: 2026-12-22
Accepted: 2026-12-24, the maintainer, in agent-305's window (relayed by agent-305), the schema fields included; the reason is shown on
every row.

Proposed by agent-169 for card t-13506 (F518740; agent-305 read the case and asked for it, and read this text). It adds four optional
fields to the schema: two to the published event `AgentInterrupted` and the same two to `AgentSnapshot`, which a window gets when it
opens or reconnects. It needed the maintainer's OK (AGENTS.md, the protocol rule).

## Context

On 2026-12-22 at 21:29 WHITE restarted (the person's own restart, then a Windows update). Its node found 13 agents that were running
when it stopped and brought 10 back. The node knew why it did not bring back each of the other three: two had no conversation to
continue, and one was refused because its folder had changed (`agent.folder_changed`). It wrote that only to its own log, as counts and
an error code.

What a person sees comes from `AgentInterrupted` (ADR-0060): the agent is listed under "Stopped when the machine shut down", with
Resume when `resumable` is set, else Start again. `resumable` says the node has the agent's session and its kind can resume one. It
does not say whether the node tried to bring it back by itself, or why it did not. So:

- An agent refused for its folder looked the same as one that simply waits to be resumed. Its person learned the reason only by pressing
  Resume, and Start again meets the same refusal (the node checks the folder for both).
- An agent the node left alone because the owner's `resume` policy does not cover its kind or folder, because it was brought back less
  than `AUTO_RESUME_COOLDOWN_MS` ago (a crash loop), or because more than `AUTO_RESUME_TOTAL` waited, looks the same too.

t-13506 fixes what goes without this ADR: a refused Resume or Start again keeps its reason on that agent's row until the agent runs
again, a changed folder offers a new agent of the same kind on that machine first and keeps Try again, and the section's words claim
nothing about the node's own bring-back. What is left is the reason the node already knew before anyone pressed anything.

## Decision

1. `AgentInterrupted` (events.proto) gains `string not_brought_back = 13;`, empty by default. When set, it is one word of a closed
   list:
   - `not_covered`: the machine's `resume` policy does not cover the agent's kind or folder (ADR-0060, ADR-0062 item 4);
   - `no_session`: the node has no session id for it, so only a new conversation can be offered;
   - `cooldown`: it was brought back by itself less than `AUTO_RESUME_COOLDOWN_MS` ago, so it is left to the person;
   - `over_limit`: more than `AUTO_RESUME_TOTAL` agents waited at this start;
   - `refused`: the node tried and the resume was refused; the refusal's code goes in `string not_brought_back_code = 14;`, a code from
     `docs/specs/error-codes.md` (for example `agent.folder_changed`, `agent.parent_not_running`), never its parameters (a folder or a
     session id stays on the node, as in its log).
   An agent brought back sends nothing new: its `AgentStarted` ends the interruption as today.
   `AgentSnapshot` (client.proto) gains the same two, `string not_brought_back = 72;` and `string not_brought_back_code = 73;`, beside
   `interrupted` (40) to `interrupted_at_ms` (42), set from the latest `AgentInterrupted` and cleared with them by the next
   `AgentStarted`. Without them a window that opens or reconnects later would lose the reason. (72 and 73 are the next free numbers on
   2026-12-22; if another change takes them first, the next free ones.)
2. Who sends it and when: the node, once, at the end of its start's resume pass (`daemon/node.rs`, `resume_round`), as a new
   `AgentInterrupted` for each agent it did not bring back, with the same fields as the first one and the reason added. A later round
   (`AUTO_RESUME_GAP`) that brings one back clears it by its `AgentStarted`; one that is refused then sends the reason again.
   - It is sent only while the agent is still interrupted, checked under the same lock as a start of that agent (the supervisor's and
     the ledger's), so it can never follow an `AgentStarted` of a person's Resume, Start again or a later round. A `AgentInterrupted`
     sets an agent to not running in the hub and the window (`projection.rs`, `view.ts`), so a late one would show a running agent as
     stopped. A node test races a Resume against the reason and checks the order.
   - The repeated event changes nothing else: the same `started_at_ms` and `interrupted_at_ms` as the first, no second attention notice,
     no new line in the activity list, and the agent's "New" marks unmoved. The hub reads it as an update of the interruption it holds.
   - Build note (t-15218, agreed with agent-305): the node already says an `AgentInterrupted` for each interrupted agent at its start, and
     every reason but `refused` is known from the ledger and the policy alone. So the choice of who comes back is made before that first
     event and those four go out in it; only `refused` needs the repeated event. The same agents are brought back as before.
     A resync announcement repeats the reason, or a hub that lost its record would clear it.
   - A hub that has forgotten the agent (ADR-0108) keeps it forgotten: the reason does not bring a forgotten agent back to the list.
3. What each side shows:
   - A new window shows the reason under the agent's row and in its pane, in words (the list below), with what helps.
   - An old window ignores the field (proto3 unknown fields): it shows the agent as today.
   - An old node never sets it: a new window shows the agent as today and no reason (it never guesses one).
   - An old hub passes the event through unchanged; it does not read the new fields.
4. The words (en; tr beside them in `locales/tr/web.ftl`), each with the offers that already exist:
   - `not_covered`: "This machine does not bring this kind of agent, or agents in this folder, back by itself." Resume, Start again.
     (The place where that is changed, the machine's `resume` line, is a file on that machine; the words do not send a person there.)
   - `no_session`: the existing "Its conversation cannot be continued; Start again opens a new one in the same folder."
   - `cooldown`: "It was already brought back shortly before, so this time it waits for you." Resume, Start again.
   - `over_limit`: "More agents waited than the machine brings back at once; this one waits for you." Resume, Start again.
   - `refused` with a code: the code's existing `resume-failed-*` text, with the same offers as after a refused Resume (t-13506).

## Not decided here

- A notice for the whole restart ("3 of 13 did not come back"). The rows say it once each; a notice on top would be the flood t-13506
  warns of.
- Changing what `resumable` means. It stays as published.

## Consequences

- One event per agent not brought back, once per node start: at most `AUTO_RESUME_TOTAL` plus the agents left out, none on a quiet start.
- The node's log line stays as it is (counts only).
- Tests: a node test per reason with `agora-fake-agent` (the field set, and none for an agent brought back); the race of decision 2; a
  hub test that the repeated event moves no notice, activity line or "New" mark, keeps a forgotten agent forgotten, and fills the
  snapshot's two fields; golden fixtures for the new fields (new fixtures, the published ones unchanged); a window test per reason in en
  and tr, also after a reload; the restart e2e of t-13506 extended.
