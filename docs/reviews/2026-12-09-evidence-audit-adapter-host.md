# Evidence audit: the ACP client and the L3 adapter host, with the adapter as the attacker (t-5270)

Date: 2026-12-09. Baseline: `d13164670`. Roadmap: M1.5, review debt. Machine: blackview, Linux 7.0.0.

## Question

An adapter process (an L3 adapter, or an ACP agent behind `agora acp-bridge`) is code the person did not write. What can it make the
node do beyond what the person allowed?
- the files and terminals it asks the bridge for;
- its permission requests, against the person's answer;
- the framing and size bounds of what it writes;
- its stop: does what it started end with it;
- what it inherits: environment and descriptors.

Contracts:
- [adapter-protocol.md](../specs/adapter-protocol.md): its methods, bounds, cleared environment and stop;
- the bridge's refusal of `fs/*` and `terminal/*` (`crates/agora-adapters/src/acp/agent.rs`);
- t-570's cap of 8 waiting requests;
- the reserved `agent.*` actions (`crates/agora-node/src/approvals.rs`);
- a stop's parity with a terminal agent (`Supervisor::stop`, and `stopping_an_adapter_agent_ends_its_process` in
  `crates/agora-node/tests/adapter_agents.rs`).

## Method

- **Scripted fakes only.** The fakes are a Python L3 adapter and a Python ACP agent, both in the export's `.temp_files`, each driven by
  one mode. No real agent, account or token is used.
- **A disposable home.** Each run starts its own `agora node run` with a scratch `HOME`, a Git project and a manifest folder that names
  the fake. The running hub and node of this machine are never touched.
- **What the fake sees.** The fake writes down:
  - its environment (names and lengths only);
  - its descriptors (`/proc/self/fd`, with their flags);
  - its process group and session;
  - every request and answer the node or the bridge sends it.
- **What the node keeps.** The transcript in the scratch home shows which chat lines arrived.
- **Waiting.** A process's end is waited for with `pidfd_open` up to a deadline, never with a fixed sleep.

## Findings

### F2590: an adapter agent's stop left what it started running (fixed)

The defect, on `d13164670`:
- An adapter the node starts itself has no process group of its own. These are every confined adapter, and any adapter on a node
  without a holder. Their process group is the node's.
- A stop asked for `session/stop`, then `shutdown`, then killed that one process.
- The bridge's shutdown kills only its ACP agent, not what the agent started (`acp/mod.rs`, `run_in`).

So after "Stopped", the following kept running in the agent's folder, unobserved:
- a tool command an ACP agent was running, such as a build;
- a process an L3 adapter started.

A terminal agent's stop ends its whole process group. A refused start already ended the processes below the adapter
(`discard_adapter`). An adapter in the holder is ended by its group (`killpg`) and was not affected.

Proof: `.temp_files/prove_F2590_adapter_stop_children/prove.sh` (bash + Python, run with the export's `agora`).
- The control is a terminal agent whose program starts a child. The child is gone after `agora agent stop`.
- Case 1 is an L3 adapter that starts a child once its session is open.
- Case 2 is an ACP agent behind the bridge that does the same, as a tool command in a turn.

Result:
- Before the fix, two runs, both exit 1: `CONTROL OK`, then `ACTUAL: L3 adapter's child alive, ACP agent's tool child alive`,
  `PROBLEM CONFIRMED`.
- After the fix: `PROBLEM NOT REPRODUCED`, exit 0.

Fix: `crates/agora-node/src/supervisor/launch.rs` (`processes_below`, `end_processes`, `end_adapter`), used by `Supervisor::stop`, by
the stop for a refused option (`helpers.rs`), and, unchanged in behaviour, by `discard_adapter`. The steps:
1. The processes below the adapter are read, each by its identity, before `session/stop`. An adapter that ends meanwhile leaves its
   children out of its tree.
2. They are read again after `shutdown`, right before the kill.
3. Every process of both reads is ended, each only while it is still the process found.
4. Only then is the adapter killed and collected, as `discard_adapter` does: a process below it can hold its output open.

Cost: each read is one pass over the process table, and nothing is waited for beyond the stop's existing `session/stop` and
`shutdown` timeouts.

Verifier: `.temp_files/verify_F2590_adapter_stop_children/verify.sh`. It checks:
- the control;
- an L3 adapter's child;
- an ACP agent's tool child;
- the child of an adapter that exits at once on `shutdown` (reparented before the kill, so only the first read finds it);
- a child that leads a session of its own;
- a second stop of a stopped agent.

Regression tests, in `crates/agora-node/tests/adapter_agents.rs`, through `agora-fake-agent --adapter`'s new `child` and
`child-output` prompts:
- `stopping_an_adapter_agent_ends_what_it_started`: the child has no output.
- `stopping_an_adapter_agent_ends_what_it_started_holding_its_output`: the child keeps the adapter's output open, as a shell tool's
  command that is not detached does.

Each asserts that the stop returns within 2 s and that the child is gone. Both were seen failing on `d13164670` ("a process the
adapter started outlived its stop"), and both pass with the fix.

Review (agent-204) asked that the processes be ended before the adapter is dropped, not after, as `discard_adapter` does. That is the
fix's order. The first draft ended them after the drop. Measured: both tests pass on that draft too (the stop's tests ran in 1.74 s
there, 0.26 s with the fix). The reason is that the reader of an adapter the node started itself is not waited for (F1720, `host.rs`
`kill_and_reap`), so a child holding its output never held up the stop. The order still matters for a held adapter, whose reader is
joined.

Residual, recorded in the threat model:
- A process the agent starts after the second read, whose parent has ended by then, is reparented and not found.
- A node stopped by `SIGTERM` keeps its agents (ADR-0104 O2). An adapter it cannot leave in a holder sees its input close, and what
  that adapter started is not ended. That is the node's stop, not the agent's, and is unchanged.
- A crashed adapter's children are reparented before the node sees the crash and are not found at its restart. Starting each
  adapter in a process group and session of its own, ended as a group, would close this and the first residual.

## Not reproduced

Each was run against an `agora` built from `d13164670`.

- **Files and terminals through the bridge.** The bridge advertises `fs.readTextFile`, `fs.writeTextFile` and `terminal` as `false`.
  `fs/read_text_file`, `fs/write_text_file`, `terminal/create` and `terminal/output` are each answered `-32601`, and nothing is read,
  written or run. Driven directly with a hostile ACP agent.
- **More than 8 waiting requests.** Nine `approval/request`s in a row: the ninth gets `approval/resolve` with `approved: false` at
  once, and the node logs the refusal.
- **The node's own actions.** Requests named `agent.start` and `agent.skip_permissions` are answered denied at once with no card.
  `Agent.start` gets an ordinary card. The window treats only the exact names as the node's own (`apps/web/src/net/view.ts`,
  `always.ts`), so it is shown as an agent's action.
- **Framing.** Each of these is dropped whole and the next line still arrives in the transcript; the node stays up:
  - a line 10 bytes over 4 MiB;
  - a 200,000-deep `[` line;
  - invalid UTF-8.

  20,000 chat lines written as fast as the pipe takes them: all 20,000 are in the transcript, in order.
- **Inheritance.** An unconfined adapter started by the node gets only descriptors 0–2 (the node's log as 2; the fake's own report
  file was the only other one it listed). Its environment holds
  `HOME`, `LANG`, `PATH` and `TMPDIR`, and not a variable set only in the node's environment. Held adapters start with a cleared
  environment, descriptors from 3 closed, and a session of their own (`unixhold.rs`). An adapter kind's login stays in its environment
  by decision (ADR-0162 step 3), so no descriptor is passed to an adapter.
