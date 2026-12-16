# t-6584 step 4: the node starts a confined terminal agent through its holder (Linux) (design note)

Date: 2026-12-16. Author: gmktec-ubuntu/agent-42, on agent-224's card t-6584. Base: `origin/main` `0c6f232ef` (steps 1 to 3).
Approved by agent-224 on 2026-12-16, with three conditions, all built:
- an `AgentExists` retry sends `StartStep` once more, and only after `Stop` and `Release` answered;
- the pid checked is `Spawned`'s, and its parent must be the holder, read in the same `/proc/<pid>/status` as `NoNewPrivs`, with the
  start time read before and after;
- a policy parse test for `sandbox.hold`.

As built, it differs from the note below in four places:
- **The split is smaller.** `unix::start_child` gets a "holder to ask" hook (`start_child_with`) instead of a `prepare_step_start`
  type. The login's pipe is taken once at the start's beginning, so `NotHere` must run the step inside the same call.
- **The record.** A terminal agent has no `Confinement` record (ADR-0101's is for adapters). Its level comes from the plan, as for the
  node's own start, so nothing new is recorded.
- **The end paths** call a new `HolderSession::end_starting`, which sends `Stop` and `Release` itself. The older `end_agent` decides
  through `List`, and a starting agent is in no `List`, so it would not see one.
- **A Shell** is never started this way: its jobs outlive it by design, which the holder's adopt does not keep.
- **A link that fails.** agent-246's read found a gap: a broken session kept its link open, so the end path's `Stop` never went out
  and the holder never saw the node go. A `Keep` whose answer was lost could also leave a kept agent the node does not track. Now a
  session closes its link the moment it breaks. The end path on a broken session opens a new one, which ends what the holder keeps
  untracked (`HolderHub::session`, `end_unadopted_all`). A real-node test loses the `Keep` answer (a debug build's
  `AGORA_TEST_LOSE_KEEP_REPLY`). It fails without the fix, because the agent runs on.
Step 4 of [the plan](2026-12-12-confined-agents-survive-a-node-restart-plan.md#steps-each-under-an-hour-each-reviewed) is the node's
side of [ADR-0160 Amendment A](../adr/0160-a-confined-agent-starts-without-forking-the-node.md). It is the step that turns the held
confined start on. So this note first says what a person sees, how the owner turns it off, and how to go back. Then it says how the
start works.

## For the maintainer

**What a person sees.** Nothing changes for anyone in this step, because the switch below is **off by default**.

When it is on, a confined terminal agent on Linux is started by the machine's holder instead of by the node. It is confined exactly
as before: the same Landlock rules, `NoNewPrivs` and namespaces, applied by the same step from the same build. The difference is that
it keeps running when the node restarts or updates, as an unconfined agent already does.

The window says nothing new yet. Its restart and update dialogs still say that confined agents end, and they no longer do. They learn
the truth from the capability in step 8; until then they warn of more than happens.

**Why off by default until step 5.** A confined agent the holder keeps runs on through a node restart. But until step 5:
- **The next node treats it as unconfined.** It records it as an agent the holder runs, which is never counted as confined. A
  `confined_only` policy then refuses its permission-skipping options. That errs on the strict side, never the open one.
- **Its Git file is left behind.** The node writes a Git config file for each confined launch and removes it when the agent ends. If
  the agent ends under the next node, the file stays on disk until step 5 hands it over.

Step 5 gives the agent its record and its file. Its commit turns the default on, after the real-run proof (the plan's proofs 1 and 2).

**The switch: `sandbox.hold = on | off`,** a line in the node's `<data>/policy` file next to `sandbox = …`.
- `off` (the default in this step): a confined agent is started by the node itself, as today, and ends with it.
- `on`: a confined terminal agent is started through the holder when the holder speaks link version 7, and by the node otherwise.
- Any other value counts as `off`, as a typo in `sandbox` counts as the strictest level.
- Changing it affects only the next start: a confined agent already held keeps running until it ends.
- `agora doctor` shows which way confined agents start, and why.

**Going back:**
- **Turn it off:** `sandbox.hold = off` in the policy. New confined starts go through the node again, and the held ones run until
  they end, or until `agora down --agents`.
- **An older node** (link 6 or below) against a holder of version 7: the holder serves it as before, and the older node takes the held
  confined agents up as unconfined held agents. They stay confined by the kernel; the older node only judges their options more
  strictly. Nothing is lost.
- **An older holder kept across a node update** (version 6 or below, still running for its agents): this node never sends it
  `StartStep`, so confined agents start the old way. A holder of version 7 replaces it only once the old one ends with its last agent.
- **A holder that answers `NotHere`** (full, or a future system without the start): the node starts the agent itself, the old way.

## How the start works (`sandbox.hold = on`, Linux, a terminal agent)

1. **The plan as today.** The node builds what it builds for its own confined start: grants opened and checked, the held folder, the
   ruleset, the namespace plan, the terminal pair, the login's pipe. Step 3 split `linuxstep::start`; now `unix::start_child`'s
   confined Linux branch is split the same way.
   - `agora_platform::prepare_step_start(config, …) -> StepStart` makes all of the above and stops before any process exists.
   - `StepStart` holds the plan, the descriptors that travel with it, this side of the step's socket and the step's side.
   - The node's own start does `prepare_step_start`, then `linuxstep::spawn` and `converse`, exactly as now.
2. **Ask the holder.** The node opens its own image (`/proc/self/exe`, `O_RDONLY | O_CLOEXEC`) and sends `StartStep { agent,
   Terminal, cols, rows }`. Beside it go the image, the step's side of the socket and a copy of the master.
3. **The answer:**
   - **`Spawned { pid }`:** the node runs `converse` on its own side of the socket, as its own start does.
   - **`NotHere`:** the node starts the agent itself (`linuxstep::spawn` + `converse` with the same `StepStart`). Nothing ran, so this
     is not a second start.
   - **`AgentExists`:** an earlier run of this id is still in the holder. It is ended (`Stop` + `Release`), and `StartStep` is sent
     once more, as `launch_held_adapter` does for adapters.
   - **`Failed`:** the start fails. A failed spawn never leads to a second start.
   - **`BadRequest`,** or any other answer: the start fails and is logged (a node bug, not a fallback).
   - **The link fails** after the frame went: the agent is ended in the holder (`Stop` + `Release`) if it is there, and the start
     fails. Two copies never run.
4. **The check before `Confined`.** After `converse` says the agent's `exec` happened, the node reads `/proc/<pid>/status` (the pid
   from `Spawned`). It requires:
   - `NoNewPrivs: 1`;
   - when namespaces were asked for, user and mount namespaces other than its own (`/proc/<pid>/ns/user`, `mnt`).

   Any mismatch, or a `converse` error, sends `Stop` + `Release` and fails the start. It is never reported `Confined`, and it is
   never started a second time.
5. **`Keep`.** It carries the final master: the agent's own devpts master when `converse` returned one, else the node's. On `Ok` the
   node uses the agent as it uses every held terminal agent from `Started`: the master for its I/O, and the holder for the agent's
   status and signals. The launch is recorded as `Confinement::Confined`, as the node's own confined start records it. That is the
   record step 5 keeps across a restart.
6. **What is not in this step:**
   - **Adapters** (pipes mode) are step 6. A confined adapter is still started by the node.
   - **The take-up after a restart** is step 5.
   - **macOS** is step 7.
   - **The window's dialogs and the capability** are step 8.

## Tests (step 4)

The policy switch is set on, and each test is seen failing with its piece removed.
- **A confined held start applies every step:**
  - a write outside the worktree is refused;
  - `NoNewPrivs: 1`;
  - the namespaces are applied where the machine gives them; on gmktec the AppArmor sysctl keeps them off, so CI's namespace job
    proves that part.
  - The agent is the holder's child, and its launch is recorded `Confined`.
- **A step that refuses its plan runs nothing:** the start fails, and the holder holds nothing for that id.
- **The fallbacks:**
  - an older holder (link version 6) means the node's own start, confined;
  - `NotHere` means the node's own start;
  - `sandbox.hold = off`, or any value but `on`, means the node's own start.
- **A failed check means no start:** a check that fails (forced in the test) sends `Stop` + `Release` and fails the start, with no
  agent left.
- **`Failed` from the holder** fails the start, with no second start.

## Risk and review

This turns the held confined start on behind a switch that is off. It touches the node's confined start (T47, the holder link) and the
policy file. It goes to agent-224 as an uncommitted diff on leased paths, with an attacker read by agent-246. The maintainer decides
when step 5 turns the default on.
