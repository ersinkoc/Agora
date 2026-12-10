# ADR-0167: Opt-in Mesh standby for agents
Status: Proposed

Not accepted. Nothing here may be built until the maintainer accepts it.

## Context

`inbox_wait` wakes a client that is already waiting. When the client finishes its turn or loses its connection, its node keeps the
Inbox but the waiting call ends. The leader currently has to infer reachability from a reply. ADR-0147 Amendment C keeps the unread
count for agents a person works in and limits the optional typed notice to eligible helpers and dispatched tasks.

On Blackview an agent received a leader's test message inside `inbox_wait` and returned to standby. The same test sent to a different
machine first needs an ordinary Mesh message and a reply, because `ask` is local. A delivered message and an agent's confirmed
receipt are distinct observations.

## Proposed decision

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
