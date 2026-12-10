# ADR-0167: Opt-in Mesh standby for agents
Status: Accepted (the maintainer explicitly approved ADR-0167); Amendment A Accepted 2026-12-10

## Context

`inbox_wait` wakes a client that is already waiting. When the client finishes its turn or loses its connection, its node keeps the
Inbox but the waiting call ends. The leader currently has to infer reachability from a reply. ADR-0147 Amendment C keeps the unread
count for agents a person works in and limits the optional typed notice to eligible helpers and dispatched tasks.

On Blackview an agent received a leader's test message inside `inbox_wait` and returned to standby. The same test sent to a different
machine first needs an ordinary Mesh message and a reply, because `ask` is local. A delivered message and an agent's confirmed
receipt are distinct observations.

## Decision

1. The owner can enroll a specific running agent in standby, subject to the node's local policy. Enrollment is off by default and
   bound to the current run. A stopped agent stays stopped. The hub and the project leader have no authority to enroll agents on
   the owner's behalf.
2. An open `inbox_wait` is the first route. When it ends because the client's turn ended, the node retains the Inbox and its read
   mark. A supported runtime may offer a node-bound way to request a fresh Inbox-reading turn outside terminal input. The node
   sends a fixed instruction to read the Inbox. The runtime receives Mesh message bodies only through its own Inbox tool, with
   their existing provenance.
3. Coalesce unread direct messages and handoffs for the opted-in run into one wake. A project broadcast, presence change or empty
   timeout does not start a turn. Require an idle runtime and defer while a person is entering input or an approval or task prompt
   is pending. Recheck the run and its consent immediately before initiating the wake. Keep the read mark on failure and bound
   retries so a quiet project and an unavailable runtime consume no recurring model turns.
4. Report whether a run is in `inbox_wait`, has only an unread count, or supports a wake under the owner's opt-in. The leader can
   correlate that status with a direct acknowledgement. Keep ordinary replies and task assignments under existing Mesh rules.

ADR-0147 Amendment C remains in force. A runtime with only a terminal input path keeps the existing Inbox and unread-count
behavior. Node-local delivery and the Inbox remain available when the hub is unreachable.

## Verification before implementation

First confirm which supported runtimes can open the same run's next turn without writing to its terminal or impersonating the
person. Use a disposable agent and test cross-machine delivery, handoff coalescing, a simultaneous person prompt, stale enrollment
after a restart, unsupported runtimes and reconnect with unread messages. Measure model turns with no messages and with a burst.
Any wire changes need their own schema review and explicit maintainer approval before coding.

## Amendment A (Accepted 2026-12-10, proposed the same day): an idle terminal agent is woken under the owner's machine policy

Status: **Accepted** 2026-12-10 (t-5977), default `leader`, by agent-224 on the maintainer's word to agent-224 the same day: "evet iki
kartı da aç" (yes, open both cards: this wake and t-5974) and "varsayılan blackview'da açık olsun" (the default is on on blackview).
Written on blackview (Claude Code, agent-225) at agent-224's request; the owner's consent is a machine policy as well as the per-run
command, so no command is needed per run. blackview's node policy is set to `mesh.wake_terminal = leader` once the node step lands.

**Why.** A terminal agent that cannot wait on its inbox (its client has no `inbox_wait`, or its turn ended) stays unread until a
person looks: on 2026-12-10 the terminal agent agent-221 (wrongstack) showed "unread" all day while its leader waited for answers.
Decision 2 above reaches only a runtime with a route outside terminal input, so `agora agent standby` refuses a terminal agent
(`unsupported`). The node already types a fixed notice into terminal agents for ADR-0147 (`mesh.tell_idle`), but Amendment C of
ADR-0147 keeps it out of every agent a person started, after a notice and its Enter landed in a session the maintainer had just
opened.

**Decision.**

1. **Consent.** A terminal agent counts as enrolled when the owner enrolled its run (`agora agent standby ID on`, as before), or
   when the machine's node policy line `mesh.wake_terminal` covers it:
   - `off`: only per-run enrollment;
   - `leader`: direct items from the project's leader;
   - `any`: any direct item.
   The node policy file is the owner's own file, so the consent stays the owner's: the hub, the leader and other agents cannot set it.
   The default is `leader`. Any other value, and a policy file the node cannot read, is `off`. A per-run enrollment, or `off` for the
   run (`agora agent standby ID off`), takes precedence over the machine line for that run.
2. **Who can be woken.** Only a terminal agent of a kind whose manifest has `[[ready]]` and `[[typed]]` rules (ADR-0145's startup rule),
   since only those let the node see an empty input box and check its own text before Enter. Any other terminal kind keeps the unread
   count and `inbox_wait` (`unsupported`, unchanged).
3. **What wakes it.** Direct items only, as decision 3: a message, an ask, a reply, a handoff or a task acceptance whose `to` is the
   agent. A channel post, a presence notice or a timeout wakes nothing. Under `leader`, the item's sender must be the project's leader
   as this node knows it (ADR-0155: the run bound to the Leader role in the local team, or in the hub's kept team statement), by its
   node and agent. Items from anyone else wait for the person or the agent's own read. A project with no bound leader wakes nothing
   under `leader`, so an owner who runs no team sees no change from the default.
4. **How.** The same fixed notice (`mesh.inbox_notice`) by ADR-0147's terminal route, never a message body. It is typed only when the
   screen reads idle with the kind's empty input box (`[[ready]]`), and Enter is pressed only after the box shows exactly the notice
   (`[[typed]]`); otherwise nothing is entered (`typed`, `not_ready`, `narrow`, as today).
5. **The person at the prompt.** All of ADR-0147 Amendment C's reasons hold, and these gates answer them:
   - never before the run's first finished turn (Amendment C point 3), so a session a person just opened is never touched;
   - never within 120 s of the last input any client typed into the agent's terminal (the node keeps it per terminal);
   - never while the box holds text, the person's own included (point 4);
   - never for a `#project` post or a presence notice, which caused the reported case (point 3).
   Residual risk: a person reading an idle agent's screen without typing for 2 minutes sees the fixed notice typed and entered when a
   direct item arrives. A window does not tell the node which pane has focus; that signal would be a schema step.
6. **Bounds.** Unchanged from decision 3: a 20 s grace that coalesces items, one try in flight and at most one a minute, 20 wakes a
   run an hour (`skipped reason=budget`, `agora doctor`), a consent re-check under the supervisor lock right before the notice is
   typed (the run's enrollment, or the machine's line as the node holds it and the run not declined; `skipped reason=consent`; the
   node reads its policy when it starts, as for every line), and read marks never moved by the node.

**Status and audit.** Decision 4's report says which route a run has: `inbox_wait`, a wake (per run or by the machine line), or only
the unread count. `agora doctor` names the machine line's value. Every try is on the existing audit line.

**No schema change.** Enrollment, the policy line, the leader check and the route are node-local. Agents running on another machine
are woken by their own node under that machine's policy.

**Other options.** (b) Default `off`, with the maintainer's machines set on by their policy files: the safest default for other
owners, with one more step for each. (c) Per-run enrollment only, as ADR-0167 stands with only the terminal route added: rejected by
the maintainer's answer.

