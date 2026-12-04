# 0039. A shared board for tasks, channels and leases across nodes
Status: Accepted
Date: 2026-11-09
Accepted: 2026-11-09 (maintainer's explicit approval in chat: "0039'u onaylıyorum")

## Context
Phase 5's exit criterion: two agents on different machines complete a task with a handoff and no file collisions. Today every node
has its own broker: tasks, `#channels` and file leases are node-local, and only direct messages cross nodes (ADR-0031, ADR-0035).
So two agents working on the same project from two machines cannot see each other's tasks, cannot hand a task over, and can both
edit the same path in their own checkouts. Nodes stay autonomous (an agent never depends on a live hub), the hub only routes and
stores references, and mesh content is untrusted.

## Decision
**The unit is the project, and its board lives in the hub.** A project is identified machine-independently (`project_id`, already
in `CheckoutDiscovered`). The hub keeps, per project, a *board*: the task list (with dependencies, owner, status), the `#channels`
named inside that project, and the path leases. A node's mesh tools keep working exactly as today for an agent whose project is
only on that node; the board is used when the project has checkouts on two or more online nodes (the hub tells each node, in the
answer to its first board call, whether the project is shared; until then calls stay local).

**Authority and ordering.** The hub is the single writer of a board, so claims and leases are decided in one place and in one
order: `task_claim` and `lease_acquire` are atomic there (all-or-nothing for several paths, as now). Leases carry a TTL and are
renewed by the holder's node while the agent runs; a node that goes offline loses its leases when the TTL ends (the hub never holds
a lease for a dead machine longer than that). The board is stored in the hub's SQLite file with the rest of its state and is part of
its backup.

**Failing closed.** When the hub is unreachable, a shared project's board calls fail with a clear error (`board.unavailable`) and
the agent keeps working in its own worktree with its local tools; nothing about running an agent depends on the board. Edits are
not blocked by the board: a lease is advice agents follow through the mesh (as with local leases today), and the final guard
against two agents' work colliding is still git (each agent has its own worktree and branch).

**Protocol** (new messages and numbers only, ADR-0006): node → hub commands on the existing node-to-hub command path (the one
`MeshPost` uses, ADR-0031) `BoardCall { project_id, tool, arguments_json }` answered with `BoardResult { ok_json | error }`, where
`tool` is one of the mesh tools that touch shared state (`task_*`, `lease_*`, channel send/read, `handoff`). The hub stamps the
caller's `origin` node and agent as for `MeshPost`, so a node cannot act for another node's agent. Board changes are announced to
the owner's clients as events (`TaskChanged`, `LeaseGranted`, `LeaseReleased`, `HandoffCreated` already exist) so the console can
show the board. A handoff is a task owner change plus a message to the receiving agent, both in one hub transaction.

**What does not change.** The hub still cannot widen node policy or answer approvals; board content is untrusted text like any mesh
content (clients render it as plain text); `mesh.remote = false` on a node (ADR-0031) also stops it from using shared boards.

## Amendment A (accepted by the maintainer 2026-11-11: "0039 Ek A kabul"): the board stays in use while it holds unfinished work

Found by the shared-board test on real nodes (macos machine, `comms`, findings B1 to B3 in `docs/backlog/lan-test-findings.md`). The decision above uses the board "when the project
has checkouts on two or more online nodes". When one of the two nodes drops, the project stops being shared: the remaining node falls back to its local broker, the hub's tasks vanish
from its view, a task it creates meanwhile stays local and is never merged, can take an id (`t-1`) that a different task on the hub board already has, and a handoff to the offline node
answers `mesh.recipient_unknown` instead of `node.offline`.

**Amended rule.** For a node that has a checkout of the project, the hub answers that the project is shared when the project has checkouts on two or more online nodes **or** its board
holds a task that is open or claimed, or a lease that has not ended. While the hub is reachable such a node keeps using the hub's board; when it is not, the board calls fail with
`board.unavailable` (as for any shared project). A board with no unfinished work (every task done, no live lease) and one online node goes back to the local broker. A node still cannot
use a project it has no checkout of.

**Consequences.** Tasks made while a node is offline go to the one board, so ids never collide and nothing needs merging; a handoff to an offline node fails with `node.offline` and moves
nothing; the hub's `shared` answer changes, the protocol does not. Local-only projects (one node, no board work) are untouched.

## Amendment B (accepted by the maintainer 2026-11-11, "0039 Ek B kabul"): local work moves to the board when a project becomes shared

Found by the macos machine (`comms`, finding B6 in `docs/backlog/lan-test-findings.md`), measured on a local hub with two nodes `na`, `nb` and clones of
this repository. The decision above says the board is used once a project has checkouts on two online nodes, and the mesh spec adds that tasks and leases
made locally before stay local. So when `nb` comes online while `na` holds a local lease on `README.md`, the board does not know that lease: `nb` was
**granted `README.md` too (two holders)**; `na`'s agent no longer sees its own claimed task (its calls now go to the board), and the board's first task is
`t-1` again, the id of a different local task.

**The trigger has to come from the hub.** A node learns that a project is shared only in the answer to a board call; an idle agent on `na` makes none, so
`nb` can lease the file before `na` ever hears that the project became shared.

**Rule.**
1. When a project gains its second online node with a checkout, the hub sends each of those nodes a `BoardJoin { project_id }` command (hub → node, on the
   path `MeshPost` delivery uses; a new message, ADR-0006). Until every one of them has answered, or 5 seconds have passed, the hub answers lease and claim
   calls for that project with `board.unavailable` (retryable), so nothing is granted against work it has not seen.
2. A node answers `BoardJoin` with its unfinished local work for that project (`BoardJoinResult`: live leases with their end, open and claimed tasks
   with their owner) and stops keeping it; done tasks stay in the local history. The hub, as the board's single writer, puts it on the board: every lease
   for its holder with its remaining time, every task created anew and claimed again by its owner. The hub tells each owner agent the new id in one mesh
   message from `hub/board` (`{"board":"task_moved","from":"t-1","to":"t-4"}`), and the node uses the board for the project from then on (Amendment A
   keeps it there while work is unfinished). Carrying the work in the answer, rather than as board calls made for the agents, means nothing the node
   sends during the wait can be mistaken for a new grant.
3. A lease the board refuses (another node's agent holds an overlapping path) ends on the node, and both holders get a message naming the path and the
   other holder (`lease_refused` / `lease_conflict`); there is no silent second holder. `BoardJoin` goes only to nodes that offer the capability
   `board.join`; an older node is not asked and not waited for. A node that answers after the 5 seconds still moves its work; its conflicting leases end the same way.

**Alternatives.** (a) Separate id spaces only (board ids prefixed): removes the id mix-up but not the double lease. (b) Every project of a connected node
uses the hub's board, one node or many, and the local broker only while the hub is unreachable: no transition while connected, but a single-node project's
board calls then depend on the hub, and the same move is still needed after a reconnect. (c) Leave it, and document that leases are advice and git is the
final guard (as the decision says): cheapest, but the console would show one holder while two agents edit.

**Consequences.** One new hub → node message and one new `board.unavailable` cause; tasks get new ids once, announced to their owners. Nodes that never
share a project are untouched. Tests: the `na`/`nb` sequence above (local lease, second node joins, the other node's lease is refused until the move, then
one holder) and the idle-agent case (no board call on `na`).

## Amendment C (Accepted, 2026-12-04) — Retire imported cards from the legacy board

Accepted by the maintainer on 2026-12-04, schema included: "t-962 için Event 121'i onaylıyorum, devam et".

When `BoardJoin` imports a task under a new ID, the shared board lists the new task and the window keeps the old local card.
In t-962, three local cards became six in the window while `task_list` still returned three. Completing a shared task left its
local copy open. The extra cards also survived replay of the hub's event log.

The hub records `LegacyTaskRetired` only for an accepted import, atomically with the shared task and its events. The record carries
`project_id`, `source_node_id`, `source_task_id` and `shared_task_id`. The source node is the authenticated responder to
`BoardJoin`. The projection retires the source card for that writer, project and task ID. Done tasks that stayed local, tasks
from other writers and existing shared cards remain visible, including when their IDs match the retired source ID. A late node
event for that task stays retired for that source run. A new node run can use the same local ID for a new task.

Use the existing coalesced window snapshot refresh for windows that showed a retired card. Rebuilding the projection from the log
applies the same retirement. The hub's import transaction and scoped retirement serve the same purpose as the accepted outcome
and writer-scoped projection in [ADR-0125 Amendment A](0125-review-a-task-before-accepting-it.md). `BoardJoinV2` retains its durable
commit handshake and retires the node's Review projection when the writer records promotion. The legacy event works with nodes
that already support `BoardJoin`.

The append-only proposal adds `legacy_task_retired` as field 121 of `Event`, with `LegacyTaskRetired` fields 1–4 in the order
listed above. Only the hub may produce it. The maintainer approved the schema on 2026-12-04.

Test the two-node join with three remapped tasks, completion of one shared task, and replay. Cover a colliding ID on a different
writer or on the shared board, a local Done card and an event from the source arriving late.

## Amendment D (Proposed, 2026-12-04) — Keep legacy retirements through same-process resync

A full resync can repeat `NodeOnline` for the process that is already running ([ADR-0055](0055-resync-keeps-running-agents-board-work.md)).
The hub currently clears the writer's legacy retirements on every `NodeOnline`. On the next local update from that process the
already imported card can reappear beside its shared copy (t-962).

Add `string process_run_id = 11` to `NodeOnline`. Generate 128 random bits once at node process startup and encode them as 32
lowercase hexadecimal characters. Send the same value at startup and in every resync announcement that repeats `NodeOnline`.
A new daemon process generates a new value. The ID carries no host, process ID, time or agent information. It is evidence only for
the authenticated event producer in its ordered stream. Keep it in the hub's event history for rebuild and standby replay.
Strip it from window events alongside `retained_agent_runs` and omit it from snapshots.

In the projection, remember the last observed run ID per writer. Repeating that ID keeps the writer's retirements. A different
valid ID after a known one lets the new run use the same local task IDs. A missing or malformed ID leaves the run unknown and keeps
the retirements. The first valid ID after an unknown run establishes a baseline without clearing them. Use the same rule during
log replay. Other effects of `NodeOnline` keep their existing meaning.

Legacy `BoardJoin` can be asked as soon as the link opens, before the hub has applied the startup event. An identified node must
wait until the hub acknowledges its current run's `NodeOnline` before making that run's import available. Event delivery and
acknowledgements must continue while the join waits. Verify this ordering before using an ID transition to release a fence.

**Trade-off.** An older node can keep a fence when it reuses an imported task's ID after a real restart. An identified restart
after a known baseline frees it. Keeping the old reset rule for nodes without an ID preserves their immediate reuse but also
keeps the resync bug on those nodes. The proposal keeps the fences when the evidence is unknown.

**Acceptance.** The same-process announcement followed by another local update leaves the original retired, both live and on
replay. A proven new process can reuse the local ID. An absent, invalid or first-seen ID keeps the retirement. A join that races
startup keeps its new retirement when that startup is applied. Test a mixed-version node and confirm the field stays out
of window events.

## Consequences
- Hub: a board per project in the store, atomic task and lease operations, TTL expiry, a command handler on the node connection.
- Node: the mesh server routes shared-project tool calls through the uplink (as `MeshPost` does) and renews leases; local-only
  projects are untouched.
- Web: a board view (tasks, who holds which paths) per project in the console.
- Tests: two nodes and a hub in one process, claim races, lease expiry when a node dies, handoff atomicity, hub-down behaviour.

## Alternatives considered
- Leader node per project: no hub dependency for the board, but needs election, a leader that can sleep or leave, and a second
  routing path between nodes (the hub already carries node-to-node traffic).
- CRDTs on every node: converges without a single writer, but task claims and path leases are exclusive by nature; a CRDT cannot
  say "only one of you got it".
- Keep everything node-local and sync through git (a `TASKS.md` in the repository): zero new infrastructure, but no atomic claims, no
  leases and no handoff notice; it is what people do today and is the failure this phase exists to fix.
