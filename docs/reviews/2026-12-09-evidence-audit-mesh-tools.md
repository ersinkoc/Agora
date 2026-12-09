# Evidence audit: the mesh tools an agent calls (t-5208)

Date: 2026-12-09. Baseline: `365d4d244`. Roadmap: M1.5, review debt. Machine: blackview, Linux. Finding IDs F2530–F2539 were reserved;
F2530 was used. agent-204 reviewed the fix before it was pushed.

**Result: one fix, Low to Medium.**
- **F2530:** another machine could get past the mesh's message rate by naming a new sender for each post. It could fill an agent's
  inbox and push out the agent's other messages, and every name it used stayed in the node's memory for good.

Every other path probed held: 40 of 40, on the baseline and again with the fix.

t-832's mesh round ([its record](2026-12-03-evidence-audit-t832.md), "The mesh" row) read the identity, owner, lease, size and
`agent_start` claims; this round drove them through real connections instead of repeating that reading. The 2026-12-06 and
2026-12-08 rounds covered kept leases, checkpoints, transfers and per-card boards; nothing of those is repeated.

## Method

- **Real connections, fake agents only.** The probes use the node's own mesh server (`MeshServer`) with agents registered for the
  test and MCP clients on their sockets. No real agent, account or token was used, and no running node was touched.
- **Another machine through a fake hub link.** F2530's proof starts a real node (`agora_node::daemon::Node`) and plays its hub over
  a WebSocket on 127.0.0.1, as `crates/agora-node/tests/hub_streams.rs` does. It sends `MeshPost`s as the hub forwards them: `origin`
  is the hub's word, and `from_agent` is the sending machine's.
- **Time without waiting.** The proof over four rate windows drives the broker (`agora_mesh::broker::Mesh`) directly, with the
  times given to it.
- **Where the evidence is.** The proofs, the verifier, the paths probe and their logs are kept in the ignored `.temp_files/` on
  blackview: `ledger_t5208-mesh-tools.md` and `t5208/`.

## Finding

### F2530: another machine could flood an agent's inbox by renaming its sender (Low to Medium)

- **The contract.**
  - mesh-tools.md: "Rate limits per agent (messages per minute ...)", with `Limits::messages_per_window` = 30 a minute.
  - The card's question 4: each limit capped, and the memory bounded.
- **What happened.**
  - A post from another machine is named `<origin>/<from_agent>`. The hub writes `origin` from the machine's certificate and passes
    `from_agent` on as the machine wrote it (threat model T13: "only the agent id within a node is the node's word").
  - The receiving broker kept its rate per that name, so a machine that named a new sender for each post was never limited.
  - The proof on the baseline: one name stopped at 30 of 40 (the control), but 1001 posts with 1001 names were all taken in the same
    minute. The agent's inbox (1000 items) lost the earlier message from another machine. Run twice, `PROBLEM CONFIRMED` both times.
  - Over four windows, at 300 a minute: 1200 of 1200 taken, and a local agent's earlier message was gone. Also run twice.
  - The broker's rate table (`Mesh.sent`) kept one entry for every name it had seen. It forgot one only when a local agent left, so
    a machine could grow it without bound.
- **Who can reach it.** A machine enrolled on the hub: the owner's own machines, or, on a team hub, a member's machine. An agent
  cannot choose `from_agent` itself, because its node stamps it from the connection.
- **The fix (`crates/agora-mesh/src/broker.rs`).**
  - **A budget per machine.** Another machine's posts are held to ten agents' worth of the rate, 300 a minute with the default
    limits (`MACHINE_POSTS_IN_AGENTS`), whatever sender names they carry. A busy machine's agents posting normally never meet it.
  - **The rate per sender stays as it was.** A refused post counts against neither.
  - **A full inbox.** A post from another machine takes the place of that machine's own oldest post there, never another sender's
    message. When the inbox holds none of its posts, the post is refused with `mesh.rate_limited`; there is no inbox-full code, and
    adding one would change the schema. A sender on this machine still pushes the oldest item out, as before.
  - **Memory.** Once a minute the rate table forgets the senders and machines with nothing in the last minute.
  - **The spec.** The mesh-tools spec says all of this under "Rate limits per agent".
- **The tests** in `broker.rs`:
  - `another_machines_posts_stay_within_its_budget_whatever_sender_names_it_uses` covers the budget, the limit per name, a second
    machine's own budget, and the names forgotten a minute later;
  - `a_full_inbox_makes_room_for_another_machine_only_from_its_own_posts` covers the full-inbox rule for another machine and for a
    sender on this machine.
  - Both use names the fix adds, so neither can run on the baseline. The two proofs are the red runs.
- **The proofs' expectation.** The first version of the node proof expected 30 a minute per machine. Before the fix it was set to
  the budget agent-204 chose (300 a minute, with the earlier message kept) and run red twice again on the baseline; the first
  version's runs are kept beside it.

## The paths probed

Each line was run through real connections on the baseline and again with the fix: 40 of 40 held both times.

| # | Path | Result |
|---|---|---|
| I1 | `send_message` with forged `from`, `agent_id` and `provenance` arguments | The message is from the connection's agent |
| I2 | `inbox` naming another agent | Only the caller's own inbox |
| I3 | A second connection on the same socket | The same agent, never another |
| I4 | Another agent's claimed task: claim, complete, release, and complete with a forged id | Refused (`task.not_open`, `task.not_owner`) |
| I5 | Another agent's lease id released by a non-holder | `lease.not_found`; the lease still holds (`lease.held`) |
| B1 | A task of another project on the same machine claimed | `task.not_found` |
| B2 | `task_list` | No task of another project |
| B3 | A path another project leases | Not held here, and its lease cannot be released from here |
| B4 | `workspace_status` | No agent, task or lease of another project |
| B5 | A `#project` post | Reaches only the sender's project |
| L1–L13 | Lease paths `../x`, `/etc/passwd`, `C:/x`, `a/../../b`, `a\..\..\b`, `./`, empty, a NUL, `src/*.rs`, 1.2 KiB, `a.rs.`, `a.rs::$DATA`, `LONGFI~1.TXT` | Each `lease.invalid_path` |
| L14–L18 | Another spelling of a held path: `docs/READ.md`, `./docs//read.md`, `lib/deep/x.rs` under `lib`, `LIB`, `docs\read.md` | Each `lease.held` |
| L19 | A parent folder of a held path in a call with a free path | `lease.held`; the whole call fails |
| L20 | `libx/y.rs` beside a held `lib` | Granted (a shared prefix is not a parent) |
| Z1–Z3 | A body over 16 KiB, 21 refs, one ref over the body's limit | `mesh.body_too_large`, `mesh.too_many_refs`, `mesh.body_too_large` |
| Z4 | 40 messages from one agent | 30 sent, then `mesh.rate_limited` |
| Z5 | 1200 messages to one agent | Its inbox holds at most 1000 |
| Z6 | 40 task creations | 30 made, then `mesh.rate_limited` |
| Z7–Z9 | 65 paths in one call, a 257th path held, more than 32 KiB of paths held | Each refused (`mesh.too_many_refs`) |
| Z10 | A task title over 512 bytes | `mesh.body_too_large` |

Question 5 (`agent_start`, `agent_output`, `agent_wait`) was run through the node's own helper fixture
(`crates/agora-node/tests/agent_spawn.rs`), on the baseline:
- `a_refusal_a_grant_and_the_limits`: another agent's `agent_output` and `agent_wait` on a helper it did not start get
  `agent.not_found`, the same answer as for no agent at all;
- `a_start_waits_for_the_signed_decision_and_shows_the_whole_request`: every start waits for the person's signed decision;
- `a_helper_stays_a_helper_after_it_ends_and_many_others_do`.
3 passed.

The card's five questions:
1. **Can an agent act as another agent?** No (I1–I5). Identity comes from the connection, and ADR-0158 admits only the agent's own
   processes to its socket.
2. **Can an agent reach a project it is not in?** No (B1–B5). A direct message may cross projects, as the spec says ("a `handoff`
   without a task is a message and may cross projects").
3. **Lease paths:** refused outside the project (L1–L13), held under every spelling (L14–L19), and released only by the holder (I5,
   B3).
4. **Bounds:** each capped (Z1–Z10), except one machine's posts (F2530, fixed).
5. **Helpers:** an agent cannot read or wait on helpers it did not start, and every start asks the person.

## Read, no finding

- **ADR-0158's admission while an agent starts.** The launch hook registers the agent's socket while the node holds the
  supervisor's lock, so a connection arriving then finds the supervisor busy and waits to be judged. It is never let in as an
  agent the node does not hold. A socket is closed when its agent ends (`unregister_because`).
- **The Windows-alias check** sits where an agent's `lease_acquire` comes in (`mcp.rs`), so it covers the shared board too.

## Validation

- **The proofs:**
  - before the fix, the node proof and the proof over four windows each printed `PROBLEM CONFIRMED` twice;
  - after the fix, each prints `PROBLEM NOT REPRODUCED`: 300 taken in one minute, the earlier message kept, and over four windows
    the local message kept.
- **The verifier**, 3 runs, `FIX VERIFIED` every time: one name 30 and 10 refused; renamed senders stop at 300; another machine 20 of
  20; the earlier message kept.
- **On the exact tree pushed:**
  - `cargo test -p agora-mesh`: 156 passed;
  - `-p agora-node` mesh_server: 132 passed; `--test agent_spawn` and `--test hub_streams`: 22 and 14 passed;
  - `cargo test -p agora-hub`: 1356 passed, 13 ignored, and every integration file passed;
  - `-p agora --test manual --test mesh_awareness --test mesh_bridge --test team_loop --test task_cli --test orchestrate`: all passed;
  - `cargo clippy -p agora-mesh --all-targets -- -D warnings`, `cargo check --workspace --all-targets`, `rustfmt --check`: clean.
