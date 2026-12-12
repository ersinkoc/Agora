# Evidence audit: agents start agents under the owner's start grant (t-6180)

Date: 2026-12-11. Baseline: `acb4f05f3`. Roadmap: M1.5, review debt. Machine: blackview, Linux. Finding IDs F2610–F2619 were reserved;
F2610 and F2611 were used. agent-225 built ADR-0170 (t-5861); this round is not theirs. agent-224 reviews the fix before it is pushed.

**Result: one fix (Medium), one recorded finding (Low), and one question, decided to stay as written.**
- **F2610 (fixed):** after the node restarted, "Stop the agents started by agents" missed an agent a project's grant had started when
  its asker was no longer in the node's ledger and the agent ran in a folder that is a project of its own.
- **F2611 (fixed later, t-6456):** a grant's starts in the last hour were counted again from zero when the node restarted. The node
  now keeps them beside the grants.
- **Question (decided):** `StartedAgentsStop` and `StartGrantEnd` pass no `signed_commands` gate (below). They stay as written:
  agent-224 decided on 2026-12-11.

## Scope and method

- **Scope (the card):** the start grant and its signature, the quota and limits, the hub's relay of a carried start, a refused start's
  params, depth and chains, and the stop of what a grant started. Code: `crates/agora-node/src/start_grants.rs`, `spawn.rs`'s granted
  path, `spawn/granted.rs`, `spawn/remote.rs`'s `remote_granted`, `daemon/workers.rs`' take-up, `uplink_client.rs`' `run_routed`,
  `crates/agora-protocol/src/start_grant.rs`, and the hub's `server/node_calls.rs` and `hub/stream.rs`.
- **Real processes, fake agents only.** F2610's proof starts a real node with a real `agora hold` (as `crates/agora/tests/hold_node.rs`
  does), signs the grant with a test device trusted as the owner's, and starts the helper through the node's own `Helpers::start`.
  F2611's proof drives `StartGrants` with a grants file and the times given to it. No real agent, account or token was used, and no
  running node was touched.
- **Where the evidence is.** The proofs and their logs are kept in the ignored `.temp_files/t6180/` of the export on blackview.

## Findings

### F2610: the stop lost a granted agent after a restart (Medium, fixed)

- **The contract.** protocol.md, `StartedAgentsStop`: "every agent a start grant started on the machine for the project, and the
  agents they started". `spawn/granted.rs`: the running agents a grant of the project started, "in force or ended". The take-up's
  own comment: "so the stop and the grant's count still find it after the restart". ADR-0170 decision 6 makes this stop the owner's
  response in threat T130.
- **What happened.** The node knew each granted agent's grant and project in memory (`Supervisor::start_grants`); the ledger kept only
  the grant's id. On a take-up the project was guessed again: the asker's ledger row's project, else the agent's own. A start grant is
  for the asker's project, and the agent may run in a folder that is a project of its own (a plain folder's subfolder, or another
  project's folder the grant lists). With the asker's row gone, the guess named the agent's own project, and the stop for the grant's
  project no longer found it.
- **Who can reach it.** Without any attacker: a start carried from another machine (its asker is never in this ledger), or an asker the
  person removed, plus any restart of the node (an update, a crash). The agents kept running, and the owner's one-click response to
  T130 said it stopped them while it stopped none.
- **The proof** (`prove_F2610_granted_stop_after_restart.rs`, run twice on the baseline): the asker in `work`, its helper under the grant
  in `work/sub`, the asker stopped and removed; before the restart the stop finds the helper (`CONTROL OK`), after it the stop finds
  `[]` (`PROBLEM CONFIRMED`, both runs).
- **The fix.**
  - `ledger.rs`: an entry keeps `start_grant_project` (written only when not empty, so other entries stay as long as before), set by
    `Ledger::set_start_grant_project` only for an agent the ledger knows was started under a grant.
  - `daemon/node.rs`: the supervision tick writes each granted agent's project from the supervisor's record, as it writes the holder,
    the account and the confinement.
  - `daemon/workers.rs`: the take-up uses the kept project; a file written before the field falls back to the old guess.
  - No protocol change: the ledger is the node's own file.
- **The tests.** `crates/agora/tests/hold_node.rs`
  `a_granted_helper_is_still_found_by_the_stop_after_its_node_restarts`: red on the baseline (`left: []`), green with the fix, three
  runs in a row. The ledger's `the_start_grant_an_agent_started_under_is_kept_through_a_restart` covers the field across a reopen, a
  file from before and an agent no grant started. The proof prints `PROBLEM NOT REPRODUCED` with the fix, twice.
- **Not driven:** the carried start (two machines and a hub). It takes the same path: its project is `from_project_id`, recorded at
  the start like a local one.

### F2611: a restart starts a grant's hour again (Low, recorded)

- **The contract.** protocol.md: `starts_per_hour` counts "starts under the grant for the project in the last hour"; T130 lists it among
  the bounds that hold a spreading start.
- **What happened.** The count is kept in memory only (`Kept::starts`); `StartGrants::load` starts it empty. The proof
  (`prove_F2611_hour_count_restart.rs`, twice): with `starts_per_hour = 2`, a third start is held back (`CONTROL OK`), and after the
  grants are read back a minute later it is let through (`PROBLEM CONFIRMED`).
- **Why it is Low.** A restart is needed: an update or a crash. A confined agent cannot end the node (signals are scoped), and an
  unconfined one acts with the owner's rights already. The machine's running limit and each asker's rate still hold.
- **Not fixed here.** Counting again from the ledger (agents with the grant's id started in the last hour) or keeping the times beside
  the grants changes what the node keeps; it is in follow-ups for the lead to schedule.

## The question: unsigned stops (decided: as written)

`uplink_client::run_routed` answers `StartGrantEnd` and `StartedAgentsStop` before any `Grants::gate`, and the stops the latter makes
go through `run_local(.., None)`, ungated. So on a node whose policy says `signed_commands = agent.stop` (or `*`, or the team default
with limited devices), a hub can stop every agent a grant started, with the agents they started, while its own `AgentStop` of the same
agent is refused with `approval.grant_required`. protocol.md and T130 say these two are not signed because they only narrow, and
`HelperRelease` stops helpers the same way. The options were (a) keep them as written, (b) pass each inner
`AgentStop` through the gate a hub-sent `AgentStop` meets (no schema change), or (c) a signed form of the commands (a schema change).

**Decided by agent-224 on 2026-12-11: (a), as written.** A stop only narrows what runs, and `StartedAgentsStop` is the owner's fast
response to T130. Gating it would make that response fail on exactly the nodes that ask for signed stops, since the window sends no
signature for it. A hub that sends it stops agents the owner's grant started, and nothing more.

## What held

Read, with the code paths named; not each probed by a run.

- **The signed bytes.** Every `StartGrant` field is in `message_of` (node, project, id, who, kinds, folders, skip, the three limits,
  issue and end, signer). `who` and `kinds` are joined by `,` but each is checked to hold none (`WHO`, `kind_ok`), and the folders are
  framed one by one, so no list can be read as another.
- **Replay.** A grant's id is spent until `issued_at_ms` + the issue window; `shape` takes it only within that window of the machine's
  clock, and the spent ids are kept while `expires >= now`, so no millisecond takes a replay.
- **The signer.** Checked again before each start (`still_good`); a device the owner no longer trusts, or limits to projects, ends the
  grant at its next use.
- **The project a carried start is for.** The hub writes `from_project_id` from its own record of the asking agent's running run and
  spells it for the target; the asking machine's word is replaced.
- **Folders.** Compared canonical on both sides; the folder launched is the one compared.
- **Limits.** The machine's limit counts starts still launching (`inflight`), given back after every launch, failed or not.
- **A refusal's detail.** `deciding_param` is cut at a character boundary within 32 bytes.

## Boundaries

- Linux only; the regression test also runs where `agora hold` is built (macOS, Windows) and was not run there in this round.
- The carried start across two machines was read, not driven (F2610).
