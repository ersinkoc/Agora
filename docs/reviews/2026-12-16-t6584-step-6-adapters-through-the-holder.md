# t-6584 step 6: confined adapters start through the holder (design note)

Date: 2026-12-16. Author: gmktec-ubuntu/agent-42, on agent-224's card t-6584. Base: step 5 (573702a32) and its mesh follow-up
(f66db9d26). Approved by agent-224 (v3), after agent-246's two design reads. This is step 6 of [the plan](2026-12-12-confined-agents-survive-a-node-restart-plan.md#steps-each-under-an-hour-each-reviewed):
"Adapters through the held step (Linux, pipes mode)". The note came before any code.

## Where things stand

- **The holder half is built (step 2).** `StartStep` with `mode = 1` (pipes) carries five descriptors: the image, the step's
  socket, and the holder's ends of the three pipes (stdin's write end, stdout's and stderr's read ends). After `Keep` with no
  descriptor the agent is a held pipe agent, as one from `StartPipe`. `hold_step.rs` proves this with a real holder: the agent is
  kept, its output reaches the node, and it is not admitted on the link.
- **A confined adapter is the node's own child today**, through the node's start step in pipes mode
  (`agora_platform::start_piped` → `unix::start_piped_through`, then `Adapter::spawn`). It ends with the node.
- **An unconfined adapter is held** (ADR-0093, `launch_held_adapter`, `StartPipe`), and a later node takes it up
  (`adopt_held_pipe`). `launch_held_adapter` refuses any start with a sandbox.

## What step 6 does

### 1. The platform: a piped confined start the holder runs
In `agora-platform`, the twin of step 4's `spawn_confined_through_holder` for pipes:
- `start_piped_through_holder(s: &PipedStart, ask) -> io::Result<PipedConfinedStart>`, where `PipedConfinedStart` is
  `Held { pid }` or `Here(Child, ChildTree)`.
- It is Linux only: it needs `own_step()` and a sandbox; anything else is `Unsupported` and the holder is never asked.
- **The Linux branch, inside `unix::start_piped_through`:**
  1. It builds the same plan and ruleset as today: the Git file's variables in the plan's environment, `namespaces: None`,
     `pipes: true`, and the login's pipe taken once at the top, as now.
  2. It makes the step's socket pair and the three pipes, then opens `OWN_IMAGE`.
  3. It calls `ask(&[image, the step's end of the socket, stdin write end, stdout read end, stderr read end])`, then closes its
     copies of those five.
  4. **`Spawned(pid)`:** the node converses with the step on its own end (`linuxstep::converse`, the step 3 split). It passes the
     plan, the agent's three ends (`Streams::Pipes`) and the login's pipe, then closes the agent's ends.
  5. **`NotHere`:** the same call runs `start_piped_through` itself with the same plan and the same login's pipe (taken once, so
     this is never a second start). The pipes and socket made for the ask are dropped unused.
- `#[doc(hidden)] start_piped_through_holder_with_step` gives tests a step program, as step 4 did.
- **`Here` keeps today's owned path (agent-246).** `Here` returns `(Child, ChildTree)`, as `start_piped_tree` does, so it goes to
  the same owned-child attach and process-group cleanup as today. It is never started a second time.
- **One builder (agent-246).** `Adapter::spawn` stays the only place that builds an adapter's `PipedStart`: the allow-listed
  environment, the program resolver and the sandbox. A new `Adapter::spawn_through_holder(cfg, ask)` in `agora-adapters` builds it
  the same way (the shared code moves into one private function) and calls `start_piped_through_holder`.
  - On `Here(child, tree)` it attaches through `attach_child`, exactly as `spawn`.
  - On `Held { pid }` it returns the pid to the node, which keeps it and attaches it held.

### 2. The link: `StartStep` in pipes mode and `Keep` without descriptors
- `Client::start_step` takes the mode: `StepMode::Terminal` with three descriptors, `StepMode::Pipes` with five. The count is
  checked before sending, so a wrong count never reaches the holder.
- `Client::keep_pipes(agent)` sends `Keep` with no descriptor.
- The `HolderSession` wrappers are `start_step_pipes` and `keep_pipes`. The debug-only seam `AGORA_TEST_LOSE_KEEP_REPLY` covers
  `keep_pipes` too.

### 3. The node: `launch_adapter` asks the holder first
- **When.** `launch_adapter` gets the hold decision the terminal path uses: sandboxed, `sandbox.hold = on`, not a sign-in, and a
  session with `confined()` (link 7, Linux).
  - The same policy line covers both kinds. **Decided (agent-224):** one switch, `sandbox.hold`, for terminals and adapters; no second
    line. The docs say it covers both.
- **`launch_held_confined_adapter`** follows step 4's `launch_held_confined`, the same shape:
  - **The ask.** `start_step_pipes` answers `NotHere` (→ `Here`) or `AgentExists`. On `AgentExists`, `end_starting` must succeed,
    then exactly one more ask. `Failed` or any other refusal fails the start; a link failure marks the session broken.
  - **The check.** On `Held { pid }`: `spawned == Some(pid)` and `confined_as_planned(pid, holder, false)`. The parent must be
    the holder, `NoNewPrivs` must be 1, and the start time is read before and after. Adapters get no namespaces today, so
    `false`.
  - **Keep and attach.** Then `keep_pipes`, then `session.pipe_io(agent, Vec::new(), 0, pid)` and `Adapter::attach_held`, as
    `launch_held_adapter` does after `StartPipe`.
  - **Failures.** Every failure after the ask ends what the holder started with the step 4 `end` closure: the live session first,
    a new session when it broke.
- **How it was launched.** It is `Confinement::Confined`: confined, and checked. This changes ADR-0101's comment "one the holder
  runs never is" (an internal comment, no protocol), and the sign-in plan and the skip-permissions policy now see it as confined.
  That is right.
- **Its session.** `open_session` and the rest run unchanged on the held adapter. On failure, `discard_adapter` ends it through the
  holder: a held adapter's drop signals `Kill` on its held control and waits up to 3 s for the holder to collect it
  (`Adapter::kill_and_reap`), as for any held adapter today.
- **Its stderr.** It goes to the holder's stderr, as every held pipe agent's does, and no longer to the node's. This matches
  ADR-0093 for held adapters, and holder-link.md will say so for this start.

### 4. The record and the take-up (step 5, for adapters)
- **The mark.** `AdapterEntry` gets the same mark as a terminal: `held_confined: Option<bool>`, set when launched through
  `launch_held_confined_adapter` and cleared by any other launch. `AgentView.held_confined` for an adapter comes from it, with the
  path of `AdapterEntry.git_config`. The tick writes the ledger record for adapters too, unchanged.
- **The take-up, classified before it is published (agent-246).** Today `adopt_held_pipe` judges the skip policy with
  `Confinement::Unconfined` and stores that verdict (`skip_in_use_refused`). So for a held adapter the check moves before the adopt:
  - In `take_up_held`'s pipes section, the step 5 check runs first, on the held pid: the record says `step`, the same process
    (compared before and after) and `confined_as_planned`.
  - Its result goes into `adopt_held_pipe` as the confinement: `Confined` when it checks out, else `Unconfined`. That one value is
    what `skip_in_use_refused`, `e.confinement` and the mark use, in the same supervisor turn. Nothing judges it as unconfined first
    and corrects it later.
  - When it does not check out, the level is written `off`, as in step 5.
  - **The Git file is kept apart from the classification (agent-246):** it is taken over only after `adopt_held_pipe` succeeded, with
    the recorded process identity checked once more then, and onto `AdapterEntry.git_config`. An adoption that fails, while the
    holder is still stopping the child, never takes or drops the file.
  - Terminals are not affected: a terminal agent has no skip verdict at adoption. Step 5's order stands for them.
- **Restarts.** A held adapter that restarts after its take-up goes through `launch_adapter` again. If the policy still says hold,
  it is held and confined again.

### 5. What does not change
- An unconfined adapter: `launch_held_adapter`, as before.
- A confined adapter with `sandbox.hold` off, an older holder, a full holder, macOS, or Windows: the node's own start, as before.
- The mesh: an adapter's MCP server runs below the adapter, inside its confinement, and reaches the socket its profile names. The
  endpoint is made again at the same path at the take-up, as for every held adapter.
- The default stays off.

## Tests
- **The platform** (`start_step_piped.rs`, through the holder seam, as step 4's `start_step.rs`):
  - `NotHere` runs the adapter here confined, the same plan and its pipes working;
  - a failing ask runs nothing;
  - an unconfined start is never asked.
- **The real node** (`node_start_step.rs`), with the fake adapter as `a_node_starts_its_confined_adapters_through_the_step` uses
  it, and `sandbox.hold = on`:
  - **(a)** the adapter is the holder's child, with `NoNewPrivs` 1 and its session open. It keeps running through `agora down`. The
    next node takes it up (listed running, the same pid, the ledger record `worktree step`), a prompt after the take-up is
    answered, and `agent stop` ends it and removes its Git file.
  - **(b)** a lost `Keep` answer (the seam) fails the start and ends the adapter.
  - **(c)** with the line off, the next node starts it itself, as before.
  - **(d)** agent-246's case: a `confined_only` policy (`skip_permissions = confined_only`) and the fake adapter started with a
    skipping option. A take-up that checks out keeps it running with no refusal; the same recorded state with the check failed (the
    seam) is refused, as an unconfined one is today.
- **The pipes' direction and closing (agent-246):**
  - a prompt in and its answer out through the held pipes, after the take-up too, so both directions are pinned;
  - in the platform test, the node's descriptor count is the same before and after a refused ask and after `NotHere`, so every copy
    of the five is closed;
  - `NotHere` makes exactly one start, and ending it ends what the adapter started below it (its process group).
- **Red proofs**, each test seen failing with its piece removed: the holder not asked, the `NoNewPrivs` check gone, the take-up's
  `off` write gone for adapters.

## Risk
This is the same trust step as steps 4 and 5 (T47): a process the holder started is accepted as confined after the node's
`/proc` check, and an adapter's taken-up level drives `confined_only`. It goes as an uncommitted diff on leased paths to agent-224,
with an attacker read by agent-246. It is dormant behind `sandbox.hold`.

## As built
Built as above, with these differences:
- **The mark is derived, not stored.** The holder runs an adapter unconfined only without a sandbox, which is never `Confined`. So a
  held adapter that is `Confined` is exactly one the holder started through the step and the node checked. `AgentView.held_confined`
  is filled from that, with its Git file, and the ledger tick writes the record from it unchanged. No new field on `AdapterEntry`
  can be left set by another launch.
- **The link:** `Client::start_step` stays as it was for terminals. `Client::start_step_pipes` and `keep_pipes` are new, and both modes
  check the descriptor count (3 or 5) before anything is sent.
- **The take-up helpers:** step 5's `take_up_confinement` is split into `recorded_process`, `confined_take_up`, `taken_launch_file`
  and `counted_unconfined`. Terminals use them in step 5's order. Adapters use `confined_take_up` before `adopt_held_pipe`, which
  takes its result, and the other two after it.
- **Tests:**
  - (a) and (d) are one test: the adapter runs in `bypassPermissions` under `confined_only` throughout.
  - (c), the line off, is the existing `a_node_starts_its_confined_adapters_through_the_step`, which has no `sandbox.hold` line and
    finds the adapter as the node's child.
  - The platform test is a binary of its own (`start_step_piped_held.rs`), because it reads the process's descriptors. It reads the
    kind and direction of each descriptor through a test-only `TerminalHandle::raw_fd`.
- **Red proofs:**
  - The `NoNewPrivs` check could not be shown red: a real holder's child started through the step is always confined, so no test
    can make it fail without a seam.
  - Two other proofs stand in its place: the take-up classified as unconfined at the adoption (the order before agent-246's read),
    and the end after a lost `Keep` answer.
  - All four planned proofs were seen failing: the holder never asked, that classification order, the `off` write, and that end.

## agent-246's code read
- **Finding:** in the `AgentExists` arm, an `end_starting` that failed at the transport returned without marking the link failed, so
  the end-and-reconnect block was skipped while the session could be broken. **Fixed:** the failure is now marked as a failed link
  and the start fails with no second ask. The fix is in both the adapter start and step 4's terminal start, which had the same code.
- **The pipe take-up limit:** a pipe take-up needs the holder record that a tick writes. This limit is inherited, and it is now
  stated in holder-link.md (step 6, item 6).
- **The hash:** agent-246's hash was ded5d71f and mine 76944936. Mine was sorted in the machine's locale; under `LC_ALL=C` it is
  also ded5d71f.
