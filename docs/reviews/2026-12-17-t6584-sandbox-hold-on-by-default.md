# `sandbox.hold` on by default: what changes, and how to go back (ADR-0160 Amendment A)

gmktec-ubuntu/agent-42, 2026-12-17, on agent-224's card. This note goes with the commit that turns the switch on. The commit is
the maintainer's decision, after the plan's real-run proofs
([plan](2026-12-12-confined-agents-survive-a-node-restart-plan.md#the-real-run-proofs)).

## The change

- **No `sandbox.hold` line: on.** Until this commit it was off, and only `sandbox.hold = on` turned it on.
- **`sandbox.hold = off`: off**, as before. Any value but `on` or `off` (`ON`, `true`, a typo) is off too, and the doctor lists it
  as a line it did not understand. A typo therefore never keeps more than the person wrote.
- **The policy is read when the local service starts,** as every line is.
- `agora doctor`:
  - `confined-held` says this is the default and how to turn it off.
  - `confined-not-held` says the policy turned it off, and how to undo that.
  - The new `confined-held-old-keeper` names a keeper still running from before link version 7, which cannot start confined
    agents.

## Where it holds what

| System | A confined terminal agent | A confined chat agent (adapter) |
|---|---|---|
| Linux | kept through a restart or update | kept |
| macOS | kept (step 7, `StartConfined`) | still stops, then comes back as Resume says |
| Windows | still stops, then comes back as Resume says (not decided) | the same |

On Linux, a confined agent with namespaces goes through the root-owned profiled program. If AppArmor does not attach the profile
to the held start (CI's proof 2 decides), the node starts that agent itself and it ends with the node: never with less confinement.

## What changes for a person on update day

- **Nothing, on a machine that confines no agent.** That is the default (`sandbox = off`, no `sandbox.kind`, `sandbox.project` or
  `sandbox.root` line). The switch only acts on confined starts.
- **No question, no prompt, no forced restart of any agent.** The policy file is not rewritten.
- **The update itself restarts the local service, as every update does.** Confined agents running at that moment were started by the
  old local service, so they end at this update, as before, and come back as the machine's Resume setting says. The kept behaviour
  starts with the next confined start.
- **An older keeper delays it.** If the keeper running at the update is older than link version 7, it stays until no agent it keeps
  runs (ADR-0079 decision 7). Until then, confined agents start in the local service and end with it, and `agora doctor` says so.
  blackview's keeper was link version 3 on 2026-12-17. To replace it, run `agora down --agents`, then `agora`, when its agents can
  stop.
- **The window.** Until the `node.holder.confined.v1` commit (t-6584 step 8) is in, the restart and update dialogs still say confined
  agents stop: they say less than is true, never more. With that commit, a Linux machine whose keeper speaks version 7 says they are
  kept.
- **A kept agent keeps the confinement it started with** through an update (decision 6). A narrower policy reaches it at its next
  start.

## How to go back

1. Add `sandbox.hold = off` to the machine's policy (`<data>/policy`).
2. Restart the local service: `agora down`, then `agora`, or restart its login service.

Agents the keeper already holds keep running, and the next local service takes them up still confined: take-up does not depend on the
switch (`confined_take_up`). New confined starts are the local service's own again. To end the held ones, stop them, or run
`agora down --agents`.

## Before it is pushed

- The real-run proofs: 1 (Linux), 2 (CI's namespace job, under the profiled program), 3 (macOS, agent-1) and 4 (F2662 turned
  around).
- The maintainer's yes.

## Tests

- `confined_agents_are_held_unless_the_policy_says_otherwise` (`daemon/policy.rs`): the default is on. It was
  `confined_agents_are_held_only_when_the_policy_says_exactly_on`, whose first assertion was the old default. `off` is off, other
  values are off and a problem, and the last line wins.
- `the_doctor_names_a_keeper_too_old_to_hold_confined_agents` (`doctor.rs`).
- The rest of the agora-node and agora suites run with the new default, unchanged.
