# The mesh bridge waits a moment for its first connection (design, built)

gmktec-ubuntu/agent-42, 2026-12-17, on agent-224's card. Found while chasing CI's mesh flake after a take-up (`782abae02`): the
flake itself was a test race, but the question it raised is real. Built as described below, after agent-224's review and
agent-246's attacker read (their two findings are in the text), with a Windows clippy and test run by agent-134.

## The gap

`agora mesh stdio --socket PATH` is the MCP server an agent's client starts. Once it has had a connection, it outlives the node
(ADR-0075 decision 6): it answers `mesh.unavailable`, reconnects with a wait that doubles from 50 ms to 2 s, and gives up only after
15 minutes. Its **first** connection has no such patience. If nothing listens at `PATH` when it starts, `mesh_stdio` returns the
error, the command prints "No local service is listening at …" and ends with exit 1.

For the agent this means its client sees its `agora-mesh` server fail at start, and the agent has no mesh tools until the client
starts that server again. Clients do not do that by themselves; some offer a command for it. It happens when a client starts
the server while the node is away:

- **A restart or an update:** a kept agent, or a kept confined agent since ADR-0160 Amendment A, whose client starts its MCP servers
  again during it. Examples are a new conversation in the same process, or a server the client restarts after the old bridge ended.
- **A crash:** the same, while the supervisor brings the node back.

The node is back within seconds in these cases: the restart drill (`scripts/e2e-node-restart.mjs`) checks it is back well inside the
supervisor's 30 s crash wait.

## Proposal

- **Retry the first connection when nothing listens.** If the first try fails because nothing listens at the path, the bridge tries
  again with the same doubling wait for at most **20 s**. "Nothing listens" means the file is not there (`NotFound`) or nobody serves
  it (`ConnectionRefused`, a socket left over). On Windows, a named pipe that is not there is `NotFound` too (`local_connect` maps
  `ERROR_FILE_NOT_FOUND` to it), under the same bound.
- **Read nothing from the client meanwhile.** The client's `initialize` waits in the pipe and is sent as the first line of the
  connection once it is made, as today. MCP clients send nothing else before `initialize` is answered, so no request is left without
  an answer.
  - Answering `initialize` with `mesh.unavailable` instead (as during a later outage) would make the client mark the server failed,
    which is the very thing to avoid.
- **Any other failure ends at once, as today:** a socket that another user serves, or whose server cannot be read
  (`mesh.socket_not_this_users`), is never waited on. A path that is not a socket at all reads as "nobody serves it" on Linux
  (`connect` says `ECONNREFUSED`), so it is waited on like a socket left over, within the same bound. Nothing is sent to it.
- **The bound is a budget for starting tries,** on the monotonic clock. A try starts only before the bound ends, never at or after
  it, and each sleep takes only what is left of it. A try itself is not cut short. The tries it repeats are quick ones, for a missing
  socket or Windows pipe. A busy Windows pipe waits up to 5 s inside its own try and then fails with another error, which ends the
  bridge at once as today (agent-246's read).
- **After 20 s:** the same message and exit 1 as today. A configuration whose agent is gone still fails visibly, only later.
- **Unchanged:**
  - The bridge sends nothing before it has a connection.
  - Each try goes through the same server check (`connect_to_node`).
  - The node judges the connection as it judges any (ADR-0158: the agent's own process or one below it). `mesh.outside_agent`
    still stops the bridge for good.
  - Mesh content stays untrusted data, approvals are untouched, and the 15-minute bound and the reconnect after a first connection
    stay as they are.

### Why 20 s

It covers a restart and an update's restart, which take seconds, with room for a slow machine. It is shorter than the supervisor's
30 s crash wait, so a node that crashed and is held off fails the server rather than leaving the client waiting. It also stays short
enough that a stale configuration does not hold a client's start for long.

Clients give a server a limited time to start (Claude Code's is set by `MCP_TIMEOUT`). A wait longer than the client's would just fail
on the client's side. The reviewers may want a different number. The bound is one constant.

### Not doing

- **Ending the wait when the client closes its input.** That would need a look at the pipe without reading it, which is
  platform-specific; the 20 s bound is the limit instead.
- **Retrying forever.**

## Tests and docs

- **Red unit tests** in `meshbridge.rs`:
  - a bridge started on a path with no listener, which then appears, answers the client's `initialize` through it (today: an
    error at once);
  - a socket another user serves, and an unreadable peer, still end at once (the existing `trust_server` test, plus a first try
    that is refused);
  - a listener that never comes: the error after the bound (an injectable bound, so the test takes milliseconds).
- **The flake's test:** `node_start_step`'s "alone" ask, with no node, would wait the bound. A debug build's seam
  (`AGORA_TEST_BRIDGE_FIRST_WAIT_MS`, at most the bound; a release build has neither its name nor the code) makes it 1 s there.
  The probe sets it for its bridge. A unit test holds the real constant at 20 s (agent-224's decision).
- **Docs and changelog:**
  - `docs/specs/mesh-tools.md` (the bridge paragraph) and the module header say the first connection is waited for;
  - one changelog fragment: an agent's mesh tools no longer go missing when its client starts them while Agora restarts.
