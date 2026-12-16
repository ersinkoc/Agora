# t-9709: a held adapter started just before its node went is taken up, not ended (design note, v4)

Date: 2026-12-17. Author: gmktec-ubuntu/agent-42, on agent-224's request after t-6584 step 6 (522fe1f5f). This is the inherited
limit agent-246 named in the step 6 read, now stated in `docs/specs/holder-link.md` (Adapters, item 6). Approved: agent-246 GO on v4
(with the no-tick proof), agent-224 OK on v4 (`confined_by` in the same record; no node-run reconcile, no spawn-record widening).

## The gap
- **The ledger names an agent's holder only from a supervision tick** (ADR-0079 decision 9, `set_holder` in the tick). A node lost
  between an agent's start and that tick leaves an entry with `holder_pid = 0`.
- **Terminals have a fallback** (t-6465, t-6472 follow-up):
  - every terminal spawn is noted in the spawn record (`spawned-processes.json`) before it returns, through the supervisor's
    `ProcessHook`;
  - `take_up_held` adopts a held terminal whose entry names no holder when `spawn_record::spawned_as` finds the very process the
    holder reports: the record's row, or the process a tick wrote;
  - the holder is then written.
- **Pipe agents (held adapters) have neither half:**
  - `AdapterPlanned` carries no hook, so no adapter start is ever noted;
  - the pipes loop of `take_up_held` asks `theirs` only (`holder_pid, holder_started` equal to the session's).
- **What follows:** an adapter whose node went in that window is ended by the next node as "not this holder's". Since step 6 this
  includes a confined adapter that was kept to survive the restart.

## What changes (v2 and v3, after agent-246's design reads)
agent-246 found that the holder is not the only thing the tick writes that a pipe take-up needs:
- `adopt_held_pipe` refuses an empty session, and the adapter's session id and capabilities (`set_adapter_state`) are written by the
  same tick, after `set_holder`. So a spawn-record fallback alone (v1) would still end a fresh launch.
- A restart can leave the previous process's session in the entry. Today that is taken up with a session the new process never had.

v1's spawn-record fallback for pipes is dropped. In its place:

### 1. One snapshot, one write, right after `AgentStarted` (v3: agent-246's rule 1)
- `say_session_after_start` runs right after a start's `AgentStarted` is in the ledger, without the supervisor's lock, on every start
  path: the control start, the first launch in a folder, a resume, and a helper's start through the mesh.
- For an agent the holder runs an adapter for, it takes **one snapshot under one supervisor lock**:
  - the agent's view: its run (`run_id`), its level, how the holder confined it (step 6's derived mark) and its Git file;
  - the adapter's session and capabilities;
  - its pid;
  - the holder's identity.
  The process identity is read under that same lock. The pid cannot be reused there: a held adapter is the holder's child, and
  until the holder collects it the pid stays its own.
- **The write.** `Ledger::record_held_adapter(id, run, …)` writes it all in one write, under the ledger's lock:
  - the holder;
  - the process and its time;
  - the session and capabilities, bounded as now, bound to the run (`adapter_run`);
  - the level and `confined_by`/`namespaced`/`git_config`, as the tick writes them.
  It writes nothing unless the entry's current run (`Entry::run`, set by that `AgentStarted`) **is** the captured run.
- **The tick obeys the same rule.** Its `set_adapter_state` (and, for a held adapter, its holder and confinement writes) takes the
  run from the same supervisor snapshot (`AgentView::run_id`). It writes only while that run is still the entry's run, so a late
  tick of an older run never overwrites a newer launch.
- **A failed durable write** is logged, and the tick writes it again. A start's answer promises nothing about surviving a restart,
  and it does not wait for this write: an agent that could not be recorded is ended at a restart, as today.

### 2. A new run drops the previous run's adapter state (v3: agent-246's rule 2)
- `adapter_run` is a new key in the entry: the run whose session `adapter_session` is. The ledger is private to the node, and
  VERSION stays 1. An older reader ignores the key and drops it when it writes the entry again.
- **At a new run's `AgentStarted`** (not `same_process`, a run other than the entry's), the ledger clears `adapter_session`,
  `adapter_capabilities` and `adapter_run` in the same write that takes the new run. This includes an entry from before, on the first
  restart under this version. A crash between that `AgentStarted` and the new record therefore leaves an empty session: the take-up
  refuses it (`adopt_held_pipe`) and the adapter is ended, never given the earlier run's session.
- **The take-up.** In `take_up_held`'s pipes loop, an entry is adoptable only when one of these holds:
  - `adapter_run` names the entry's run;
  - the key is absent (an entry that only a node from before wrote, untouched since; today's behaviour, so an update does not end
    every held adapter).

  A key that is present but does not read as a run is refused, as is one that names another run.
- **Confinement** is written in the same record from the same snapshot, and the take-up still checks the live process (step 5's
  `confined_take_up`: the recorded process before and after `confined_as_planned`). The Git file is the snapshot's run's. So a
  confined adapter taken up before any tick keeps its level when it checks out.

### v4: agent-246's third read
- **The binding is checked against the live process, not only between two ledger values.** A held run's id *is* a digest of its
  process's identity (`process_run_id`: pid, start time, boot; ADR-0109). So:
  - At capture, the record is written only when `process_run_id` of the exact identity it persists equals the captured run.
  - At the take-up, a bound entry is adopted only when `process_run_id` of the process the holder reports, read now, equals
    `adapter_run`, and that equals the entry's run. This holds for every held adapter, unconfined ones included: they get no
    `confined_take_up`.
- **The tick uses each adapter's own snapshot.** `held_adapter_states()` returns the run with the session and capabilities, taken
  in the same supervisor pass. The tick writes with that run, not with the views refreshed after `put_back_restart`, and the
  run-gated write drops it when the entry has moved on.
- **The answer waits for one best-effort attempt.** `say_session_after_start` runs before the start replies, on every control and
  mesh start path, so the record is attempted synchronously before the answer. A failure is logged, and the tick writes it again.
  The test waits for the persisted record (the entry bound to the run) before it stops the node, as a barrier. It also proves no tick ran (agent-246's GO condition): the entry's holder and session came from the record alone, for
  example because the tick's own writes are held off in that test (`begin_stop` before the start, as the t-6472 test stops the
  supervision loop), and the test checks that the loop took nothing.
- **Automatic restarts are covered too.** A restart is emitted by the tick (`SupervisorEvent::Started`), not by
  `say_session_after_start`. Right after the tick writes a restarted held adapter's `AgentStarted`, it runs the same record from
  that restart's snapshot. Until then, the new run's clear means a crash ends the adapter; it never gets the earlier session.

### 3. Not changed
- **Terminals:** they keep the t-6465 spawn record and the t-6472 fallback.
- **Node-run adapters:** they are not noted in the spawn record. agent-246 advised keeping node-run reconciliation out, and it is out.
- **The confinement check (step 6), the Git file, the kept session and the grant** stay as they are.

## What stays, plainly
- **A node lost between the holder's start and that one write** still has its held adapter ended. The start had not answered.
- **An entry written only by an older node** is taken up as today: unbound, because nothing else can be told of it.

## Tests
- **Unit (`ledger.rs`):**
  - `record_held_adapter` writes its parts in one write, and nothing for a run that is not the entry's;
  - a lagging write (the tick's or the record's) of an older run never overwrites a newer launch;
  - a new run's `AgentStarted` clears the adapter state, also in an entry from before without the key;
  - a re-statement (`same_process`) keeps it;
  - an older reader still reads the entry, and the bounds are kept.
- **Unit (`workers.rs`, pipes take-up):**
  - bound to the entry's run: taken up;
  - bound to another run, or a key that does not read: ended;
  - no key (legacy): taken up as before;
  - an upgraded legacy entry that a new run interrupted between its `AgentStarted` and its record: ended (empty session).
- **`hold_node_pipes.rs`, agent-246's regression:**
  - a fresh held adapter with a durable `AgentStarted` and **no tick** is taken up with the same pid, and a prompt is answered
    after the adoption. The node is stopped right after the start answers, before any tick; the record is part of the start, so
    this is reached every time.
  - The node stopped before the start answered: ended.
- **Red proofs:** without the record after `AgentStarted`, the regression fails; without the run check at the take-up, the stale
  case is taken up; without the clear at a new run, the interrupted legacy case is taken up.

## Docs
- holder-link.md: in the Adapters section, item 6 becomes the narrower limit above; the ledger keys gain `adapter_run`.
- No changelog: a fix of a narrow window, user-visible only as an agent that is not ended.

## Risk
This is the holder take-up (ADR-0079), so agent-246 gets the attacker read. It only narrows what is trusted: a held adapter is
adopted when the ledger names this holder, which is unchanged, and, from now on, when its session is bound to the very process the
holder reports.

## As built
- **Ledger** (`ledger.rs`): `Entry::adapter_run` (`AdapterRun::Absent | Bound(run) | Malformed`), written as the `adapter_run` key only
  when not absent; a key that does not read stays one that does not read. `record_held_adapter` takes a `HeldAdapterRecord` and writes
  it in one write while its run is the entry's. `set_adapter_state` takes the run and binds it. `set_holder_in`,
  `set_confinement_in` and `set_held_confinement_in` gate on a run (`None`: any run; the old names call them with `None`). A new
  run's `AgentStarted` clears the session, capabilities and `adapter_run`. `VERSION` stays 1.
- **Snapshot** (`Supervisor::held_adapter_snapshot`): run, process identity (read under the same lock, and `None` unless its run is
  the snapshot's), holder, session, capabilities, level and the held mark. `held_adapter_states()` returns the run as well.
- **Record** (`workers::record_held_adapter`): from `say_session_after_start` on every start path, and from the tick right after
  `supervisor_events` for each `SupervisorEvent::Started` (an automatic restart). A failed write is logged.
- **Tick** (`node.rs`): holder and confinement writes for an adapter, and its `set_adapter_state`, carry the snapshot's run.
- **Take-up** (`workers::session_of_this_run`): a non-empty session, then the run match (or no key).
- **Deviation from the plan, for the test only:** a node that is stopping refuses a launch (`node.offline`), so `begin_stop` before
  the start cannot hold off the tick. A hidden test hook, `Node::hold_supervision(on)`, makes the supervision loop skip its turns
  while set. It is read under the supervisor's lock, which its setter takes, and it returns how many turns it held off (the test
  checks more than 0). It is never set outside a test.
- **Red proofs (all red):**
  - R1: no record → the regression's record check fails.
  - R1b: no record and no check → "the agent was not taken up again", so the node's clean stop does not cover it.
  - R2: no run check at the take-up → `a_kept_adapter_session_is_taken_up_only_for_its_own_run` fails.
  - R3: no clear at a new run → `a_new_run_drops_…` and `a_legacy_session_is_not_taken_up_…` fail.
- **agent-246's code read (v2):**
  - After a restart, the tick takes the holder's agents in the same pass as its refreshed list, so an agent started while the lock
    was let go is never written as the node's own. An adapter whose run cannot be told gets none of the run-gated writes.
  - A start keeps the adapter session only for the same process or a start that names the entry's own run. A start with no run, or
    one that does not read, clears it (red proof R5: without it, `a_new_run_drops_…` fails).
  - While held adapters run, the tick writes the ledger file again when a write is waiting. A start's record whose write failed is
    then not left in memory only. The regression reads the binding from the file before the node goes.
  - `since_ms` is 0 in the record, as the tick writes it for an adapter: #925's spawn times are only for terminal agents, and a
    pipe take-up compares no such time.
