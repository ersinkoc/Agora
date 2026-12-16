# A confined agent that survives its node's restart or update: a plan (t-6584)

Date: 2026-12-12. Baseline: `074aa19e4`. Author: gmktec-ubuntu/agent-41, on agent-224's card. This is a plan only: nothing here
is built, and building it needs the ADR decision in [What needs a decision](#what-needs-a-decision).

The follow-up it answers is F2662 ([the restart audit](2026-12-12-evidence-audit-restart-from-window.md)). A real node, stopped
the way a restart stops it, keeps its unconfined agent running and ends its confined one. The window now says so. This plan makes
confined agents survive too, as [ADR-0079](../adr/0079-a-terminal-holder-keeps-agents-alive-when-the-node-stops.md) decision 6
planned.

## Status 2026-12-16 (t-6584, gmktec-ubuntu/agent-42, against main `6577f679d`)

Still a plan. Nothing is built, and ADR-0160 Amendment A is still `Proposed`, waiting for the maintainer. What I re-checked against
main:

- **Link version.** The plan and the amendment said the new tags go in link version 6. Version 6 is now taken (`LINK_VERSION_VT`,
  ADR-0183, terminal handoff), so the confined-start frames go in **version 7**. Both texts are corrected; the step list is
  unchanged.
- **Names that still match:** `config.rs` "the holder does not carry a confinement yet" (`supervisor/config.rs`),
  `holder_link::StartRequest`, `Supervisor::end_confined` (`supervisor/report.rs`), `linuxstep::start` (`agora-platform/src/linuxstep.rs`),
  `gitconfig::LaunchFile`, macOS `wrap(... own_terminal ...)`, the tests `hold_node.rs`, `hold_node_pipes.rs`, `start_step.rs`,
  `start_step_piped.rs`, `node_start_step.rs`, and T47 in the threat model.
- **Since the plan:** holder link versions 4 (login passing, ADR-0162 (b)), 5 (`StartAgent`, terminal agents) and 6 (VT handoff)
  landed. Step 1 must negotiate 7 -> 6 -> 5 -> 4 in order, and `docs/specs/holder-link.md` gets a "Confined start (ADR-0160 A,
  link version 7)" section beside the version 6 one. Step 5's take-up must not disturb the VT recording that version 6 keeps.

## Why a confined agent ends today

- **Who starts it:** the node, never the holder. `config.rs` says "the holder does not carry a confinement yet", and the
  holder link's `Start` carries no confinement (`holder_link::StartRequest`).
- **Why it ends:**
  - On Linux and macOS, the agent's terminal master (or its adapter's pipes) lives only in the node, so the agent gets its hangup
    when the node's process ends.
  - On Windows, `Supervisor::end_confined` ends it on purpose, so the grants it was given (ADR-0050) are taken back at once.
- **[ADR-0160](../adr/0160-a-confined-agent-starts-without-forking-the-node.md):** chose the re-exec step `agora start-step` (c).
  It left the holder's way (a) as "a separate later decision".
- **[ADR-0093](../adr/0093-structured-agents-survive-a-node-restart.md) decision 6** says a confined agent "is held only where
  the holder can enter the same sandbox".
- **[ADR-0101](../adr/0101-a-structured-agent-can-be-allowed-always-for-its-session.md) decision 7** records any agent the holder
  runs as unconfined.

## What a confinement is made of, and what already outlives the node

| OS | Kept by the kernel in the agent's process (survives the node by itself) | Held or made by the node (must move or be kept) |
|---|---|---|
| Linux | Landlock domain, `NoNewPrivs`, user and mount namespaces (ADR-0151), the private devpts and its master (t-4050), resource limits, the signal scope (G017) | The terminal master or the pipes; the generated Git file (`gitconfig::LaunchFile`, deleted when dropped); the ledger's record that this launch was confined |
| macOS | The Seatbelt sandbox (`sandbox-exec -p <profile>`, inherited by children; signals only to the same sandbox), resource limits | Same as Linux. The profile names the agent's own terminal by its path (`macos::wrap`, `own_terminal`) |
| Windows | The restricted token and the identity SID | The kill-on-close job; the folder labels and window-station entries (the confinement ledger), which the node takes back when the agent ends or at its next start after a crash |

**On Linux and macOS, the confinement itself already survives the node.** What does not survive is the agent's parent, its
terminal or pipes, and two node-side records. So the work is to give a confined agent the same parent and the same terminal
ownership as an unconfined held one, without the holder applying or seeing the confinement.

## The design: the holder is the parent, the node's own step confines

Recommended for Linux. On macOS, see [Per OS](#per-os).

1. **The node makes what the step needs.** It builds the plan as today: grants opened and checked, the folder held and checked
   last (F1012), the ruleset built, the namespaces chosen. It also makes the terminal pair (or the pipes) and a socket pair for
   the step.
2. **The node sends one new frame, `StartStep`.** Its attached descriptors are:
   - the node's own image, opened from `/proc/self/exe`;
   - the step's end of the socket pair;
   - the terminal's master, or the near ends of the pipes.

   The frame names the agent, the size, and whether it is a terminal or pipes. It carries no plan.
3. **The holder starts the step.** It runs `start-step` from the image descriptor (an `execveat` with `AT_EMPTY_PATH` from its
   own small fork), with:
   - the socket as standard input;
   - an empty environment;
   - no other descriptor;
   - the parent-death signal, as for every agent the holder starts.

   It answers `Spawned { pid }`, and holds the agent as "starting": not listed as running, never read.
4. **The node holds the step's conversation, unchanged.** Over its end of the socket it sends the plan and the descriptors:
   slave or far ends, held folder, ruleset, passed login. It then reads `ACCEPTED`, a report, or `OWN_TERMINAL` with the private
   devpts master.

   This is `linuxstep::start` with its spawn moved out: one function for the conversation, called by the node's own start and by
   the held one. The step cannot tell who started it. Every check, refusal and exit code (120–124) stays as built and as
   fixture-pinned.
5. **On success, the node sends `Keep`.** It names the agent and attaches the final master: the private devpts one when the step
   sent it, otherwise the pair's. The holder swaps its copy and the agent becomes a held terminal like any other: listed, read
   while no node is attached, and handed to the next node by `Attach`.
6. **On any failure, nothing runs.** The node sends `Stop` and `Release` for that agent. If the holder refuses `StartStep`
   because it is an older holder (an unknown tag) or full, the node starts the agent itself, exactly as today. The agent then
   ends with the node, which is the current behaviour and nothing worse.
7. **The node checks the agent before it says `Confined`.** Through `/proc/<pid>/status` it checks that the pid is the step's,
   with `NoNewPrivs: 1`. When namespaces were asked for, it also checks that `/proc/<pid>/ns/user` and `ns/mnt` differ from its
   own.
   - Anything else ends the agent and fails the start (fail closed).
   - This repeats ADR-0160 (a)'s threat-model condition, for a start the node did not spawn itself.

**Why the step and not the holder.** ADR-0160 (a) had the holder apply the steps. This plan keeps the holder from ever reading,
building or applying a confinement:

- **No version skew.** The holder outlives updates and changes rarely (ADR-0079 decision 7), but the steps change with the node.
  Running the node's own image keeps the step and its plan one build, which is the rule ADR-0160 step 3 set for the node.
- **The holder gains nothing it lacks today.** It already starts any program the node names, as the user, unconfined. Here it
  starts the one the node hands it, by descriptor, with no environment.
- **The step needs no change.** It already refuses everything it cannot apply in full.

**Not possible: the node starts the agent and hands the holder only the master.** The agent would stay the node's child. When the
node ends, the agent is re-parented to init, and its exit status is lost to every later node. ADR-0079 decision 1 makes the holder
the parent for that reason.

## Per OS

### Linux

As above, for terminals (step 4 below) and for adapters through the step's pipes mode (ADR-0160 step 4a).

AppArmor's user-namespace profile (Ubuntu, ADR-0151 decision 4) attaches to an exec by the file's path. The kernel gives that path
for `/proc/self/exe` (as today) and should do the same for an `execveat` of a descriptor of the same file. **This must be proved in
CI's namespace job before it is relied on.** If it does not hold, a confined start with namespaces under the holder fails in the
step (`unshare` succeeds, then the `uid_map` write is refused), the node runs the agent itself, and nothing is weakened.

#### Measured: the profile attaches through `execveat` (gmktec, 2026-12-12)

The attachment itself is measured; the full start under the holder is still CI's proof 2 below.

**Machine:** Ubuntu with `kernel.apparmor_restrict_unprivileged_userns = 1` and ADR-0151's profile `agora` for
`/usr/libexec/agora-step/agora` (0.3.66, root-owned). The probe changes nothing on the machine.

**Method:** a throwaway script, run unprivileged from an unconfined shell. Each variant forks; the child calls
`ptrace(PTRACE_TRACEME)` and then execs `agora --version` with an empty environment, so it stops just after a successful exec. The
parent reads the stopped child's label from `/proc/PID/attr/current` and its `/proc/PID/exe`, then kills it. The `execveat` is
the raw syscall (322 on x86_64) with `""` and `AT_EMPTY_PATH`, as step 3 runs it.

| Variant | Label |
| --- | --- |
| `execve("/usr/libexec/agora-step/agora")`, as today's step | `agora (unconfined)` |
| `execveat` of an `O_RDONLY` descriptor of that path | `agora (unconfined)` |
| `execveat` of an `O_PATH` descriptor | `agora (unconfined)` |
| `execveat` of an `O_RDONLY \| O_CLOEXEC` descriptor | `agora (unconfined)` |
| `execveat` of a descriptor opened from `/proc/PID/exe` of a running step, as the node opens `/proc/self/exe` | `agora (unconfined)` |
| control: `execveat` of a descriptor of a byte-identical copy at another path | `unconfined` |
| control: `execve` of that copy by its path | `unconfined` |
| `execve("/proc/self/fd/N")` of an `O_RDONLY` descriptor of that path (2026-12-16, step 2's start) | `agora (unconfined)` |
| `execve("/proc/self/fd/N")` of an `O_RDONLY \| O_CLOEXEC` descriptor (2026-12-16) | `agora (unconfined)` |
| `execve("/proc/self/fd/N")` of an `O_PATH \| O_CLOEXEC` descriptor (2026-12-16) | `agora (unconfined)` |

The three rows of 2026-12-16 (t-6584 step 2) were measured the same way, with the 0.3.77 root copy: the variant opens the descriptor
and calls `execve` on its `/proc/self/fd` path, as `std::process::Command` does when the holder starts the step.

**The commands:** save the script below as `probe.py` in an empty scratch folder and run `python3 -I probe.py <that folder>`.
It needs no root and no node, and removes its copy when done.

```python
import ctypes, os, shutil, signal, sys
libc = ctypes.CDLL(None, use_errno=True)
SYS_execveat, AT_EMPTY_PATH, PTRACE_TRACEME = 322, 0x1000, 0  # x86_64
PROFILED = "/usr/libexec/agora-step/agora"

def cargv(items):
    arr = (ctypes.c_char_p * (len(items) + 1))(*[s.encode() for s in items], None)
    return arr

argv, envp = cargv(["agora", "--version"]), cargv([])

def run(name, do_exec):
    pid = os.fork()
    if pid == 0:
        libc.ptrace(PTRACE_TRACEME, 0, None, None)
        do_exec()
        os._exit(127)
    _, status = os.waitpid(pid, 0)
    if not os.WIFSTOPPED(status):
        print(name, "exec failed", status)
        return
    label = open(f"/proc/{pid}/attr/current").read().strip("\x00\n")
    print(f"{name:50s} {label!r:24s} {os.readlink(f'/proc/{pid}/exe')}")
    os.kill(pid, signal.SIGKILL)
    os.waitpid(pid, 0)

def by_path(path):
    return lambda: libc.execve(path.encode(), argv, envp)

def by_fd(path, flags):
    return lambda: libc.syscall(SYS_execveat, os.open(path, flags), b"", argv, envp, AT_EMPTY_PATH)

run("execve by path", by_path(PROFILED))
run("execveat O_RDONLY", by_fd(PROFILED, os.O_RDONLY))
run("execveat O_PATH", by_fd(PROFILED, os.O_PATH))
run("execveat O_RDONLY|O_CLOEXEC", by_fd(PROFILED, os.O_RDONLY | os.O_CLOEXEC))
step = os.fork()  # a running step, stopped after its exec: its /proc/PID/exe is the profiled file
if step == 0:
    libc.ptrace(PTRACE_TRACEME, 0, None, None)
    libc.execve(PROFILED.encode(), argv, envp)
    os._exit(127)
os.waitpid(step, 0)
run("execveat of /proc/PID/exe", by_fd(f"/proc/{step}/exe", os.O_RDONLY))
os.kill(step, signal.SIGKILL)
os.waitpid(step, 0)
copy = os.path.join(sys.argv[1], "agora-copy")
shutil.copy(PROFILED, copy)
run("control: execveat of a copy", by_fd(copy, os.O_RDONLY))
run("control: execve of the copy", by_path(copy))
os.remove(copy)
```

So the profile attaches by the descriptor's file, not by how the exec names it. The controls show that the label tells the profile
apart: a copy anywhere else gets no profile, however it is run.

**What follows for the plan:**

- **Run from the profiled file.** The image descriptor must be of the profiled file. That holds when the node itself runs
  `/usr/libexec/agora-step/agora`, as the login services do on a machine with the root step (ADR-0151 Amendment A). A node run from
  `~/.local/bin/agora` gets no profile for its step today either.
- **Not measured: a replaced file.** After `sudo install` replaces the root copy and before the node restarts, the node's
  `/proc/self/exe` is an unlinked file. Measuring that needs a root step on the profiled path, which this probe avoids. If the
  profile does not attach there, those starts fail in the step and the node runs the agent itself, as above. CI's proof 2 can add
  this case.

### macOS

Seatbelt is in the program's arguments, so the confinement already travels in what the node asks for. There is no Landlock and no
namespace.

- **(M-a) Recommended.** A `StartConfined` frame, version 4's `StartPassing` plus:
  - the held folder (`SCM_RIGHTS`); the holder changes into it by descriptor, which removes holder-link known limit (1) for these
    starts;
  - the terminal pair the node made, which it needs because the profile names the slave's path.

  The holder applies only what it already applies to every start: `setsid`, the controlling terminal, the limits, the passed
  login. It runs the node's argv as given, which is `sandbox-exec -p <profile> -- <program>`.

  Before saying `Confined`, the node checks that the agent's process is sandboxed (`sandbox_check(pid, NULL, 0)`, to be measured
  on the Mac first).
- **(M-b)** Port `start-step` to macOS and start it from the holder, as on Linux. This needs a step image by path: macOS has no
  exec of a descriptor, and a path can be replaced by an update. This is the skew ADR-0160 step 3 avoided, so it is not
  recommended.

### Windows

Not in this plan's build. The design would be:

- The node duplicates the restricted token into the holder (`DuplicateHandle`; the holder is admitted and the same user), and the
  holder starts the agent in its job with `CreateProcessAsUserW`.
- The confinement ledger keeps a held agent's grants, and the next node's start-time recovery takes back only the grants of
  agents that are gone.
- `end_confined` skips held agents.

That changes ADR-0050's taking back of grants, needs WHITE's measurements, and is its own card and ADR amendment. Until then, a
confined agent on Windows ends with its node, as the window says.

## What the next node does

- **The ledger** (node-local, its own fixtures, not `schema/`) records a held launch's confinement: the sandbox kind, how it was
  applied (`step` or `seatbelt`), and the Git file's path.
  - `confined_only` (ADR-0101 decision 7) reads this record for a held agent, instead of "held means unconfined".
  - On take-up, the node checks the agent again (pid and start time, plus `NoNewPrivs` or `sandbox_check`). A record that no
    longer checks out counts as unconfined, the safe side.
- **The Git file.** On a clean stop the node keeps a held confined agent's file and does not delete it on drop. The next node takes
  it over from the ledger, and the file is removed when the agent ends. When the agent is already gone, the file is removed at
  take-up.
- **A changed policy.** A held confined agent runs on under the confinement it started with, as t-577 decided for held agents
  whose policy changed (`hold_node.rs`). The same holds after an update whose confinement code changed. The agent takes the new
  confinement at its next start.
- **The window.** It is told by a node capability, say `node.holder.confined.v1`. The node offers it while its holder speaks the
  new link version. On such a node, confined agents are counted as kept.
  - This interacts with agent-216's F2662 count, which is not pushed yet. The two must agree: the count says "stop" only where
    the node does not offer the capability.
  - The count stays per machine, as for unconfined agents. An agent the holder could not take (full, or an environment that is
    not UTF-8) still ends, which is today's approximation.

## Privilege and the threat model

- **The holder** receives descriptors over its link (it already does, since version 4), and starts a program from one of them
  with no environment. Neither widens what it can do: it can already start any program as the user. It never reads or writes a
  plan or a profile.
- **The node** gains nothing: it passes over its own owner-only socket what it would otherwise have used itself.
- **The confined agent becomes the holder's child.** That is new, and three things follow:
  1. **Descriptors.** The holder's descriptors (its listener, its link, other agents' masters and pipes) are close-on-exec. The
     step also marks every descriptor from 3 close-on-exec before anything else (#1011). So the agent holds none of them. One
     test checks this through `/proc/<pid>/fd`.
  2. **The holder's endpoint.** The agent cannot open `run/hold.sock`: Landlock and Seatbelt close the home (T16 and T47, tested
     per system). Even if it could, it would not be admitted: admission takes the lock holder or its direct child named `agora`,
     and the agent is the holder's child, not the lock holder's. One test per system checks both.
  3. **Signals and tracing.** The agent signals only its own domain (Landlock's scope, G017; Seatbelt's `same-sandbox`), so it
     cannot reach the holder or the holder's other agents. Landlock refuses it tracing a process outside its domain, its parent
     included.
- **Running with no node.** A confined agent kept with no node attached runs unsupervised, as unconfined held ones do. Approvals
  still need a node, since the holder answers no prompt. T47's row gains the descriptors of a `StartStep` or `StartConfined`.
- **Fail closed.** An older or refusing holder, a step that refuses, or a check after start that fails never leads to an agent
  reported `Confined` that is not.

## What needs a decision

- **No `schema/` message.** The holder link is private, with frames append-only and golden fixtures. The new tags go in link
  version 7 (version 6 is ADR-0183's terminal handoff).
- **One new capability name** for the window, if wanted. The other choice is a per-agent field in the snapshot, which is a schema
  change.
- **An amendment to ADR-0160**, choosing (a) in this plan's form; the ADR says that choice was left for later. **ADR-0093**
  decision 6 and **ADR-0101** decision 7 change their wording.

  Following AGENTS.md, I write it as `Proposed` and stop for the maintainer's decision before step 1. agent-224 decides whether
  the capability name is part of it.

## Steps (each under an hour, each reviewed)

0. **ADR-0160 Amendment A** (Proposed): this design, the two wording changes, and the capability. Then stop for the decision.
1. **Link version 7, the frames.**
   - `StartStep`, `Keep` and `Spawned` (Unix); `StartConfined` (macOS, sharing `Keep`).
   - Encoding, golden fixtures and version negotiation. An older holder is never sent them.
   - Unit tests in `holder_link.rs`.
2. **The holder starts the step** (Linux). Covered by `crates/agora/tests` with the real binary:
   - the `execveat` of the image descriptor;
   - the "starting" agent, invisible until `Keep`, and reaped and forgotten when the step refuses;
   - no descriptor of the holder's in the agent;
   - the agent is not admitted on the link.
3. **The conversation without the spawn.** `linuxstep::start` is split in two: the node's own start calls both halves, and
   nothing else changes. All existing step tests stay green, and the fixtures are not touched.
4. **The node starts a confined terminal through its holder** (Linux).
   - Fallbacks: an older holder or a full one means the node's own start.
   - Every failure path ends with `Stop` and `Release`.
   - The `NoNewPrivs` and namespace check comes before `Confined`.
   - Tests:
     - a confined held start applies every step: a refused write, `NoNewPrivs`, and the namespaces where the machine gives them;
     - a step that refuses runs nothing;
     - an older holder means a node start.
   - Each test is seen failing with its piece removed.
5. **Take-up.**
   - The ledger record (with a new fixture); `confined_only` from the record.
   - The Git file is kept on a clean stop, taken over by the next node, and removed when the agent ends.
   - A test in `hold_node.rs`: the node stops as for a restart, the confined agent runs on, the next node takes it up, its
     confinement checks out, and its end removes the file.
6. **Adapters through the held step** (Linux, pipes mode). `StartStep` with pipes, with the same tests as
   `start_step_piped.rs`, run through the holder.
7. **macOS (M-a).**
   - `StartConfined`, the held folder by descriptor, and the `sandbox_check` before `Confined`.
   - The step 5 test on macOS. Mac machine (agent-75).
8. **The window and the docs.**
   - The capability and the count rule, with agent-216's F2662 wording.
   - `docs/specs/holder-link.md` (frames; known limit (1) narrowed), the threat model's T47, and the ADRs' build notes.
   - A changelog fragment.
   - Screenshots in both themes for the dialog text.

## The real-run proofs

1. **Linux** (gmktec or blackview, a real `agora node run` under its holder, as F2662's proof). Two kinds write their pid; one is
   confined with `sandbox.kind.boxed = worktree`.
   - **Stop:** `kill -TERM` the node, as a restart stops it. Both agents still run 2 s later.
   - **Take-up:** start the next node. It takes the confined agent up and reports it confined, with the same pid. Then:
     - a write outside the worktree, typed into its terminal after the take-up, is refused;
     - its output reaches the new node;
     - stopping it removes its Git file.
   - **Update:** the same with the program file replaced before the next node starts (an update).
2. **Linux with namespaces:** CI's namespace job, a root-owned program under the AppArmor profile. A confined start with
   namespaces under the holder must succeed. The `execveat` attachment itself is measured above; this proves the whole start, and can
   add the replaced-file case.
3. **macOS:** the same as 1 on the Mac. The write is refused by Seatbelt after the take-up.
4. **The F2662 proof turned around:** "ACTUAL: the confined agent runs after the stop: true".

## What stays impossible, plainly

- **A confined agent on Windows ends with its node** until the Windows card is decided and built.
- **When the holder dies, its confined agents end,** as every held agent does (ADR-0079 decision 8). On Linux and macOS with no
  node attached, an agent that ignores the hangup may keep running until the next node finds it.
- **A kept agent keeps the confinement it started with.** A narrower policy, or a fix to the confinement code in an update, reaches
  it only at its next start.
- **No approval is answered while no node runs.** The agent waits.
- **Some agents still end with the node:**
  - an agent the holder cannot take (past `MAX_HELD_AGENTS`, or an environment that is not UTF-8);
  - every agent while an older holder still runs: a new holder version is taken only when no agent runs (ADR-0079 decision 7).

  The window's count is per machine and does not see these.
- **On a machine where AppArmor does not attach the profile to the held step's exec** (if step 2 of the proofs refutes it),
  confined agents with namespaces are started by the node and still end with it. They are never started with less.

## Answered (agent-224, 2026-12-12)

1. **The capability: yes.** With `node.holder.confined.v1`, a node that keeps its confined agents does not list them as stopping
   in the restart and update dialogs. Without it, the dialogs show what they show today.
2. **A kept confined agent whose policy narrowed runs on, as today.** A confined agent whose policy narrows while it runs already
   keeps running, so a restart must not change that: it is not a policy event. A person who wants the narrower policy applied
   restarts the agent. This is an explicit choice in the ADR amendment.

The next step is ADR-0160 Amendment A (Proposed), then the maintainer's decision. Nothing is built before it.
