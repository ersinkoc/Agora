# 0124. Preserve a task claim when its receiver reattaches
Status: Accepted
Date: 2026-11-27

## Context

ADR-0109 binds a durable handoff to an opaque receiver run ID. The terminal holder can keep that exact process alive through
a node restart. The node takes up kept processes before recording `NodeOnline`, then publishes their `AgentStarted` events
with the same run IDs. The board currently releases the old claims as soon as it reads `NodeOnline`. That leaves an open
task even when the live holder process keeps its inbox and subsequently receives the handoff.

The hub's test entry points reproduce this with a pending handoff to `receiver/a`, a `NodeOnline` from the receiver and an
`AgentStarted` for the same agent and run ID with `same_process = true`. The reannounced agent is running with the expected
run ID and the task's owner is empty.

## Decision

1. Add a bounded, optional list to `NodeOnline` through the append-only schema. Each entry names a node-local agent ID and its
   16-byte run ID. Populate it with holder processes the node actually took up before it records that event. An announcement
   that restates a missed start can list the live runs it is about to reannounce. A restarted or resumed process gets a new
   run ID under ADR-0109.
2. Keep a claim across this restart only when the task still has the revision and owner produced by the pending durable
   handoff. Its recipient's node, agent ID and run ID must match one of the entries and the hub's previous agent and project
   record. Empty evidence, a replaced run, or an ended run follows existing cleanup. This exception applies to the matching
   handoff claim. Ordinary task and lease cleanup keeps its existing contract.
3. Register the reattached agent for board commands only after its ordinary `AgentStarted`. Hold the claim during that gap
   so another agent cannot take the task. Release the claim if subsequent authenticated agent events establish that the
   retained run ended or that a different run took its local ID. Use the task revision to avoid changing later board work.
4. Apply the same rules to a live board and one loaded after a hub restart. Keep the restart evidence recoverable from the
   stored node event. Persist any changed claims together with their board events so replay and the live view agree.
5. Limit the list to 1,024 entries with node-local IDs of at most 256 bytes. Validate the agent and run before retaining a
   claim and ignore duplicate or invalid entries. Do not send the list to windows. Machines can contain several projects
   with different viewers. A node that predates the field supplies no retention evidence and gets existing cleanup.

Waiting for a later `AgentStarted` alone requires deciding when a restart has finished even if the previous run no longer
exists. The startup event can carry the evidence the node already has from the holder, so the hub can reconcile immediately
and use the same evidence on replay.

## Verification

Cover a pending handoff whose receiver is taken up with the same run ID, a replacement process with the same local ID, and
a restart without retention evidence. Verify the matching claim survives a hub restart before a lazy board load. Check that
board calls between `NodeOnline` and `AgentStarted` cannot give the claim to another run and that a later board edit wins.
Run the holder integration with a hub and a disposable node, verifying the receiver's single inbox entry and the task owner
after reconnect. Add new golden fixtures for the startup field.

## Amendment A (2026-11-29, the maintainer's decision in chat): every claim of the kept run

Decision 2's exception is widened from the pending handoff's claim to every task claim the kept run holds, a manual claim and an idle
agent's `task_take_next` pickup (ADR-0131) alike. A claim is kept while its owner's run is the one that made it: the hub's previous
record of the agent in that project is running, or awaits its start after its node listed that exact run in
`NodeOnline.retained_agent_runs`, since before the task's last board change. Missing or ambiguous evidence, another run, a replacement
process with the same local ID and a run that ends give the claim back as before; a kept claim whose run ends before it is announced
again is given back at once, and one whose agent is on the board again goes back with that agent when it leaves, as any claim does.
Leases keep their existing contract. No message changes.

Why: the holder keeps the very process that works on the task; giving its claim back at the node's start left the task open (and, for
a pickup, still marked), so another idle agent could take it while the first went on with it, the duplicate work the board is there to
prevent. ADR-0131 already says a temporary disconnect releases nothing.

Built (2026-11-29): `BoardRuns::for_project` (`crates/agora-hub/src/hub.rs`) adds the project's other claims of such runs to the kept
ones; `Mesh::retain_claims` returns the claims it stops keeping and the board gives back those whose owner is not on it; an agent's
start, end or interruption reconciles the board of its project where it holds a claim. Review of 0cd481d2: a forgotten agent (or one of a forgotten machine) keeps no claim, the handoff's included, so it goes back at the board's next look; and a reconcile that may give a kept claim back keeps the board aside first, so a store that refuses it leaves the board and the view as they were. Tests: `hub.rs`
`an_ordinary_claim_of_a_kept_run_survives_its_nodes_restart_until_that_run_ends`,
`a_kept_claim_goes_back_for_a_forgotten_agent_and_never_half_way_when_the_store_refuses` and
`handoff_claim_survives_holder_restart_and_lazy_board_restore` (its ordinary claim is now kept), and end to end
`crates/agora/tests/hub_dial.rs` `a_run_taken_up_again_by_a_restarted_node_recovers_its_sequence` (a real supervisor and holder: the
pickup claim is never released, the run gets it back as `existing`, one `TaskPickedUp`).

## Amendment B (Accepted 2026-12-06, the maintainer: "1 kabul"; t-3451): the leases of the kept run too

Amendment A's last line ("Leases keep their existing contract") is lifted: a shared-board lease is kept across its holder's node
restart by the same evidence and the same rules as a claim. When the board reconciles a node's `NodeOnline`, an agent whose exact run
the node listed in `NodeOnline.retained_agent_runs`, and whose previous record in that project was running, keeps its leases with
their board ids, paths and ends while it waits to be announced again; another agent asking for such a path is refused `lease.held`
as before. The lease goes back as any lease does: when the kept run ends or is interrupted, when another run takes its local ID, when
the run is not announced again before the take-up is over, when its agent or machine is forgotten, and at its TTL if no renewal
comes. Missing or ambiguous evidence, and a node that predates the field, end the leases at `NodeOnline` as now. A board loaded after
a hub restart applies the same rule from the stored node event (ADR-0040 decision 3 unchanged). No message changes.

The node side needs nothing new: the renewal table (`mesh-tools.md`, "Lease renewal") already brings the run's grants back with the
board id it had, so its next renewal and the agent's `lease_release` reach the lease the board kept.

Why: the terminal holder keeps the very process that holds the lease and is still editing those paths. Today the hub reads every
`NodeOnline` as the end of all that node's agents and gives their leases back, and the node renews them only at half their TTL, so for
up to half the TTL another machine's agent can take a path the kept agent is editing (it is then refused at the renewal and loses
the lease for good), and the agent's own release answers `lease.not_found`. Every node update (`agora down` and start again, or the
supervisor's update restart) did this to every running agent's leases (0.3.57). The spec already promises the taken-up agent its
leases back; this makes the hub keep that promise without a gap.

Evidence: `scripts/e2e-lease-restart.mjs` (a hub, a supervised node with a held fake agent holding a 60 s lease on a shared
project, another node's agent probing the path): before any restart and after a hub restart the probe is refused `lease.held`;
after the holder's `agora down` and start again (the agent still `running` in the holder) the probe is granted and the holder's
release answers `lease.not_found`. Cause: `crates/agora-hub/src/hub/ingest.rs` takes every `NodeOnline` as a restart, and
`Boards::reconcile_runs` (`crates/agora-hub/src/board/mod.rs`) unregisters each agent of that node, which releases its leases
(`Mesh::unregister`).

To build after acceptance: `Mesh` keeps a kept run's leases on unregister (as `retain_claims` keeps claims) and releases them when
the run is no longer kept; hub tests for a kept run's lease across `NodeOnline` (live and lazily loaded board), a replaced run, an
ended run, no evidence and a forgotten agent; the e2e above as the end-to-end check; `mesh-tools.md` says it.

Built (2026-12-06, t-3451): `Mesh` keeps the leases of the runs it is told to keep (`retain_lease_runs`, agent and `run_since`) when
their agent leaves the board, and `release_agent_leases` ends them; the hub computes the kept runs from its view
(`board::kept_lease_runs`: running, or awaiting the restart start, not forgotten) at every board sync, at a node's start
(`reconcile_runs`) and on a lazy load (only runs no later than the stored position), and reconciles a board that keeps an agent's
leases on that agent's start, end or interruption. A run no longer kept gives its leases back when its agent is off the board, and at
once when another run took the id. The same change stores every shared board's lease ids (before only a promoted board's), so a lease
keeps its id across a hub restart too (ADR-0040 decision 3): the holder's release by its own id answered `lease.not_found` after a hub
restart; a merge of a project's boards stored under several spellings (ADR-0115), which each counted their own ids, gives a later
board's lease whose id an earlier one uses a new id above all of them (agora-ac's F1); the holder of a renamed lease still knows it by
its old id, so its release by that id answers `lease.not_found` (it cannot free the other board's lease, which has another holder),
and the lease ends with its run or its expiry. Tests: `broker.rs` `unregister_keeps_the_leases_of_a_kept_run`; `hub/tests.rs`
`a_lease_of_a_kept_run_survives_its_nodes_restart_until_that_run_ends`, `a_lease_of_a_kept_run_survives_a_lazy_board_restore`,
`a_lease_keeps_its_id_across_a_hub_restart`; `board/tests.rs` `merging_boards_that_each_hold_a_live_l1_gives_the_later_one_a_new_id`;
end to end `scripts/e2e-lease-restart.mjs` (a supervised node with a held fake agent, across a hub restart and the node's `agora down`
and start, then past the lease's 30 s TTL, which only the node's renewal outlasts).

Seen on the first 0.3.58 rollout (2026-12-07, t-3895's extra item; agent-25 on gmktec): a lease granted under the 0.3.57 hub (`l-3893`,
08:45:19 UTC) survived the hub's restart into 0.3.58 (08:47:21) and its holder's node restart (08:52, `agora down` and
`agora --ui none`, the run kept) with its first end, but the holder's `lease_release` by `l-3893` answered `lease.not_found` (08:57).
The 0.3.57 store kept no lease ids for that board, so the first 0.3.58 hub start gave the restored lease a new id: once per board
written by a hub before this amendment, never after. That lease was not renewed either: the hub's log has no renewal for it between its
grant and its release at 09:12:50, so it kept its first end. Why is not known: a renewal names the paths, not the id, so the new id
alone does not explain it. The next version-changing restart renewed as built: on gmktec's 0.3.58 → 0.3.59 update (2026-12-07,
`systemctl --user restart agora-node.service agora-standby.service`, the agents kept), a lease taken 3 s before the restart (`l-3957`,
ttl 2400 s) was renewed at half its TTL with a new end 1200 s later, and its release by `l-3957` answered ok.
