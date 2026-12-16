# t-6584 step 2: the holder starts the step from the image descriptor (Linux) (design note)

Date: 2026-12-16. Author: gmktec-ubuntu/agent-42, on agent-224's card t-6584. Base: `origin/main` `cd207afb4` (step 1, link version 7).
Approved by agent-224 (2026-12-16) with both questions answered yes, and two tests added: a step that dies before `Keep` leaves no
zombie, and the parent-death signal's `getppid` check. As built, it differs in three places, each noted where it applies: the signal
is `SIGHUP` (agent-224 asked why: below), the start marks every descriptor from 3 close-on-exec, and a full holder is checked first.
This fixes how step 2 of
[the plan](2026-12-12-confined-agents-survive-a-node-restart-plan.md#steps-each-under-an-hour-each-reviewed) is built before any code.
Step 2 is the holder's half on Linux: it answers `StartStep` by running the node's image as `agora start-step` and keeps the agent
"starting" until `Keep`. It is still dormant, because no node sends `StartStep` until step 4. macOS (`StartConfined`) and Windows keep
answering `NotHere`.

## What the holder does with a `StartStep`

1. **The checks of step 1**, unchanged: link version 7, attached, and exactly 3 (terminal) or 5 (pipes) descriptors. A failure is
   `BadRequest`, every descriptor is closed, and nothing runs.
2. **Room.** A starting agent counts against `MAX_HELD_AGENTS` like a held one. A full holder answers `NotHere`, not `Failed`: nothing
   ran, so the node starts the agent itself, as ADR-0160 Amendment A decision 2 says for a full holder. **As built:** this is checked
   before the descriptors' kinds, since nothing would run whatever came. It also lets `hold::tests` check it on every system.
3. **The kind of each descriptor**, checked before anything runs. Any mismatch is `BadRequest`, all are closed, and nothing runs:
   - **The image** is a regular file (`fstat`, `S_ISREG`) with an execute bit.
   - **The step's socket** is a Unix stream socket. `linuxstep::is_unix_stream` already checks this for the step's own standard input.
   - **The master** (terminal mode) is a pseudo-terminal master: `ioctl(TIOCGPTN)` succeeds on it.
   - **The pipes** (pipes mode) are FIFOs in the right direction (`fstat` `S_ISFIFO` and `fcntl(F_GETFL)`): the agent's stdin end is
     open for writing, and its stdout and stderr ends for reading. These are the holder's near ends; the agent's ends go to the step
     in the plan, on the socket, from the node.
4. **The start.** It goes through a new `agora_platform::start_step_from_image(image, socket)` (Linux; `Unsupported` elsewhere). It
   uses `std::process::Command` on the path `/proc/self/fd/<image>`:
   - `arg0("agora")` and the one argument `START_STEP_ARG`, the constant the node's own start uses;
   - `env_clear()`;
   - the socket as stdin, and stdout and stderr on `/dev/null`, as the node's own start does;
   - a `pre_exec` that marks every descriptor from 3 close-on-exec (`cloexec_from(3)`), sets `PR_SET_PDEATHSIG` to `SIGHUP`, and
     exits if the holder already died (`getppid` changed). All three are async-signal-safe. The close-on-exec marking is a second
     guard: the holder already closes what it inherited when it starts.

     **Why `SIGHUP` and not `SIGKILL`** (this note first said `SIGKILL`; agent-224 asked which is meant). The parent-death signal
     outlives `exec`: the step `exec`s the agent, and the agent keeps the setting. So the process that gets the signal when the
     holder ends is the agent, which holds state, not the step, which holds none. `SIGHUP` is the signal every held terminal agent
     gets today when its holder ends (ADR-0079 decision 8, `HeldTerminal::start`): a terminal program reads it as its terminal
     closing and can save what it has. `SIGKILL` would end a kept confined agent harder than an unconfined held one. A step that the
     holder outlives before its `exec` gets `SIGHUP` too, which ends it: it sets no handler.

   This uses `/proc/self/fd/N` and not a raw `execveat`, because std's spawn then returns the `Child`, and reports an `exec` that
   failed, as it does for every other start the holder makes. `HeldTerminal` and `HeldProcess` keep a `Child` already.

   The image stays close-on-exec, and so does every other descriptor of the holder's: the holder marks everything it receives that
   way, and the step marks every descriptor from 3 close-on-exec before its own `exec`. So the step gets only 0, 1 and 2.

   **Measured here,** with the plan's AppArmor probe on gmktec (`/usr/libexec/agora-step/agora`, root-owned, profile `agora`):
   `execve("/proc/self/fd/N")` gets the label `agora (unconfined)` for an `O_RDONLY`, an `O_RDONLY|O_CLOEXEC` and an
   `O_PATH|O_CLOEXEC` descriptor. That is the same label as `execve` by path and `execveat` of the descriptor, so the profile attaches
   this way too. The probe's output and script go in the plan's "Measured" section.
5. **The answer.**
   - `exec` succeeded: `Spawned { agent, pid }`.
   - `spawn` failed (fork, or the `exec` std reports): `Refused(Failed)`, with nothing kept. Nothing of the agent ran, but the node
     treats `Failed` as a failed start, never as a reason to start it again.

## The "starting" agent

- **A new list**, `Holder::starting`. Each entry holds the agent's id, its `Child`, its mode, and its descriptors: the master, or the
  three pipe ends. It is in no `List`, `Attach` or `AttachPipes`, and its id is taken: a `Start*` or `StartStep` with it gets
  `AgentExists`.
- **`Stop` / `Release` for it:** `SIGKILL` to its process group, then a reap. With a terminal the step makes its own session, so the
  group is its pid; with pipes, the group the step leaves it in. It is forgotten, and the answer is `Ok`.
- **The link closes (`detach`):** every starting agent is ended the same way, before anything else. Nothing the node did not check is
  kept.
- **It exits by itself** (the step refused its plan, or failed before the agent's `exec`): it is reaped on the holder's tick and
  forgotten without a word. The node learns why on its own socket from the step (step 3).
- **`Keep { agent }`** on a starting agent:
  - **Terminal mode:** exactly one descriptor beside the frame, a pseudo-terminal master (`TIOCGPTN`), since the step may hand back
    the agent's own devpts master. It becomes a held terminal with a new `HeldTerminal::adopt(master, child, end_session)`, in
    `unixhold`, from what `start_agent` sets today.
  - **Pipes mode:** no descriptor. It becomes a held pipe agent with a new `HeldProcess::adopt(child, stdin, stdout, stderr)`.
  - The answer is `Ok`. A descriptor where none belongs, or none where one does, is `BadRequest` and the agent stays starting. A
    `Keep` for an agent that is not starting is `UnknownAgent`, as in step 1.

## Tests (`crates/agora/tests`, the real binary; Linux, `#[cfg(target_os = "linux")]` on the integration test only)

The node's side is played by the test. The step's conversation and the agent's confinement belong to steps 3 and 4, so these tests
give the step either a real plan or none.

- **The step runs from the descriptor.**
  - `StartStep` (terminal) with an image of the test's own `agora`, a socket pair and a fresh pseudo-terminal master is answered
    `Spawned`.
  - `/proc/<pid>/exe` is that file, and its parent is the holder.
  - `/proc/<pid>/fd` holds 0 (the socket), 1 and 2 (`/dev/null`) and nothing else.
  - The environment is empty (`/proc/<pid>/environ`).
  - The parent-death signal is set: ending the test's holder process ends its starting step.
- **Starting means invisible.** Before `Keep` the agent is in no `List` and no `Attach`, and a second start with its id is
  `AgentExists`.
- **A step that refuses runs nothing.** The test closes its end with no plan, the step exits with its refusal code, and the holder
  reaps and forgets it: it never shows up, and its pid is gone.
- **Ended on `Stop`, on `Release`, and on the link closing,** each before `Keep`.
- **`Keep`:**
  - a terminal agent is listed and attachable afterwards, and its master is the one sent with `Keep`;
  - a pipe agent's output reaches `AttachPipes`;
  - a wrong count is `BadRequest`.

  These need a plan the step accepts. They use a plan made in the test with the platform's own encoder: a test-only constructor in
  `agora_platform`, `#[doc(hidden)]`, which runs `/bin/sleep` with no confinement. That plan is built from the same `Plan` type, so
  its bytes are the real format.
- **Wrong kinds:** an image that is a folder, a socket that is a pipe, a master that is a regular file, and pipes the wrong way round
  are each `BadRequest`, with no process started.
- **A full holder is `NotHere`.**
- **The agent is not admitted on the link.** A program started this way that connects to the holder's socket is refused by
  `admit_by_lock`: it is not the lock holder or that holder's child. This is checked with a step whose plan runs `agora`'s own
  connect probe.
- **Each test is seen failing** with its piece removed.

## Docs

`docs/specs/holder-link.md` "Confined start" gets the holder's checks and the starting state as built. It says that `StartStep` runs
on Linux from this release on, and that macOS and Windows still answer `NotHere`. The plan gets the `/proc/self/fd` measurement. No
changelog fragment: nothing sends `StartStep` yet.

## Risk and review

The holder now runs a program from a descriptor the node sent. The holder link is a privilege boundary (T47). Step 2 goes to agent-224
as an uncommitted diff on leased paths, with an attacker read by agent-246, as step 1 did.

## Open for the reviewer

1. **`/proc/self/fd/N` through std's `Command`,** rather than a raw `fork` and `execveat` in the platform crate. It gives a `Child`
   and std's exec-failure report, and the AppArmor label is measured the same. The cost is that `/proc` must be mounted, which the
   node's own start already assumes (`/proc/self/exe`).
2. **A full holder answers `NotHere`,** so the node starts the agent itself, unheld. The other choice is `Failed`, which would fail
   the start.
