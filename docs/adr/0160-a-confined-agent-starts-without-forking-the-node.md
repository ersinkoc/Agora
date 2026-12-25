# 0160. A confined agent starts without forking the node
Status: Accepted (option (c), the re-exec step `agora start-step`; the maintainer, 2026-12-06, to agent-191: "ADR-0160 da senin dediğin gibi olsun"). Option (a), the holder, stays a separate later decision.
Date: 2026-12-06

Proposed 2026-12-06 by agent-188 for card t-3314 (agent-191: "write the ADR-sized design you identified as a Proposed ADR: confined
starts without forking the node, via a small helper that forks for it"), the design left open by t-2936 (889ceeb4c). It changes how a
confined agent is started on Linux, so it waits for the maintainer's decision. Nothing here may be built before then.

Builds on ADR-0047 (confinement: Landlock on Linux), ADR-0151 (a confined agent's own user and mount namespace), ADR-0079 (the terminal
holder; decision 6 says it starts a confined agent "with exactly what the node passes"), ADR-0093 decision 6 (a confined agent is held
only where the holder can enter the same sandbox), ADR-0101 (`Confined` only for a process the node started itself) and ADR-0022
(performance budgets). It changes no published message.

## Context

**What forks today.** std's `Command::spawn` starts a program with `posix_spawn` (a `CLONE_VM | CLONE_VFORK` child that copies no
memory) unless the command has a `pre_exec` step, and then it forks the whole process. On Linux the node forks for:

- **a confined terminal agent** (`unix::start_child`): in the child, `fchdir` into the held folder (F1012), every descriptor from 3
  marked close-on-exec (#1011), the namespaces (ADR-0151), `setsid`, `TIOCSCTTY`, the resource limits and Landlock. The ruleset is
  built and its grants opened and checked (#1150, #1146) in the node before the fork; the child only applies it;
- **a confined adapter** (`confine_command`: Landlock; `keep_only_standard_streams`);
- an unconfined terminal or adapter only when there is no holder (the holder, ADR-0079 and ADR-0093, runs them otherwise), and the
  holder's own start (`detach`, once).

t-2936 moved the two forks that had no step of their own to `posix_spawn` (the Codex probe; `detach`'s descriptor loop). What is left
needs a step in the child. A confined agent is always started by the node: `config.rs` says "the holder does not carry a confinement
yet", although ADR-0079 decision 6 planned it.

**Why a fork matters.** Between the fork and the child's `exec`, the child holds a copy of every descriptor of the node: a lock
another process waits for stays held, a pipe's reader does not see its end, and a file open for writing cannot be run ("text file
busy": F2451, the installer's verify run, the one failure seen in practice, removed by not writing the program in the node). The fork
copies the node's page tables, so the window grows with the memory the node has touched.

**Measured** on blackview (2026-12-06, AMD Ryzen 5 7430U, kernel 7.0, glibc 2.43; `.temp_files/t2936/measure_spawn_window`, agent-86's
harness with kinds added, and the C probes beside it; N=2000 per kind interleaved in one process, in an announced perf window; p50 / p99
ms; the process shaped as the live node, 49 MB touched page by page and 51 threads, and as agent-86's earlier measurement, 120 MB and
35 threads):

| Start | 49 MB, 51 threads | 120 MB, 35 threads |
|---|---|---|
| `posix_spawn` of `/bin/true` (std, no step) | 0.17 / 0.39 | 0.19 / 1.29 |
| fork with an empty `pre_exec` | 3.58 / 7.11 | 7.07 / 17.22 |
| a terminal agent's start, unconfined (`agora_platform::spawn`, to its return) | 3.23 / 7.05 | 5.80 / 17.37 |
| the same, confined (Landlock) | 3.24 / 7.16 | 5.77 / 16.96 |
| `posix_spawn` of the agora binary (38 MB), to its `exec` | 0.15 / 0.34 | 0.19 / 1.99 |

The confined start costs what the unconfined one does: the steps are cheap; the fork is the cost. blackview gives no namespaces
(ADR-0151's AppArmor restriction; a probe shows the confined child in this process's own user namespace), so the confined row is
Landlock alone. Other agents' sessions kept the load at 5 to 6 during the series; the kinds are interleaved, so they shared it.

How the memory was touched matters as much as how much there is: the same 120 MB written page by page forks in 2.4 ms in C, and the
live node's page tables are 892 kB (`VmPTE`) for 44 MB of anonymous memory, so the 49 MB shape is the closer one. Forks of one process
overlap only partly: in C at 49 MB, a fork and the child's exit take 1.95 ms with one thread forking, and 1.03 ms per fork overall with
two threads forking at once, 1.10 with four.

**How often.** Confinement is off by default (`sandbox = off`); a confined start happens once per start or restart of an agent of an
owner who turned it on. It is not a hot path in the sense of ADR-0022's per-frame budgets; the cost is the window above, once per
start, and the latency of the start itself.

**Scope.** Linux only. macOS confines by wrapping the command in Seatbelt and keeps its `pre_exec` start; Windows confines with a
restricted token and has no fork. Neither changes here.

## Options

**(a) The holder starts confined agents (the card's design, ADR-0079 decision 6 as written).** The node builds the plan as today
(grants opened and checked, the folder held, the ruleset made) and sends it to its holder in a new holder-link frame, with the
descriptors (the held folder, the Landlock ruleset, the generated Git file) passed by `SCM_RIGHTS` on the link's unix socket. The holder
(5 MB, one thread) makes the terminal, forks, applies the steps it was given and runs the agent; it never builds or widens a rule
itself.

- The node's descriptors are never in a child: the window is the holder's own fork (0.7 ms at 5 MB), and what that child holds is the
  holder's own descriptors (its link, the masters and pipes of the agents it holds) until its `exec`.
- Confined agents then outlive the node and its updates, as unconfined ones do (ADR-0093 decision 6). ADR-0101's "Confined only for a
  process the node started itself" becomes "only for a start the node or its holder confirmed applied", and the stop of a confined
  agent's grants at a node stop (ADR-0050's `end_confined`, Windows) does not apply on Linux.
- New code: a `StartConfined` frame (a new tag; the link's frames are append-only, golden fixtures), descriptor passing on the link
  (Unix only), the steps' child half moved from `start_child` to a function both the node's fallback and the holder call.

**(b) A start helper bound to the node.** A small process the node starts at its own start (`posix_spawn`, a socketpair as its only
link, ending with the node), which forks for it. Agents become the helper's children, not the node's: their exit status, signals and
waits go through the helper, so the node needs a child type of its own in place of std's `Child`. The lifetimes stay as today. It is
(a)'s mechanism without (a)'s gain, a second program that can start processes, and more code than (a).

**(c) A re-exec step.** The node starts `agora start-step` (a hidden subcommand of the agora binary) with `posix_spawn`, its standard
input one end of a socketpair; it sends the plan and the descriptors (the terminal's slave, the held folder, the ruleset, the Git file)
by `SCM_RIGHTS`. The step, a fresh process that holds none of the node's descriptors but a descriptor another thread left without
close-on-exec at that moment (#1011; it marks every descriptor from 3 close-on-exec first, as the child does today), applies `fchdir`,
the namespaces, `setsid`, the controlling terminal, the limits and Landlock, then `exec`s the agent: the same process, so the agent
stays the node's own child and std's `Child` keeps working. A failure before the agent's `exec` is reported on its close-on-exec copy
of the socket; a closed socket with no report is success, as std's own `exec` report works.

- The node's descriptors are held only while the agora binary is being `exec`ed (the window measured above for it), not while the
  steps run.
- The step is the agora binary, so the AppArmor profile that lets it make user namespaces on Ubuntu (ADR-0151) covers it; a separate
  small binary would start faster but needs a profile of its own (another root step for the owner).
- Lifetimes, ADR-0101 and the Windows path are unchanged. Where a start asks for the parent-death signal (the holder's own starts),
  the step sets it before `exec`; it survives `execve` and is tied to the node's thread that started the step, as today.
- New code: the subcommand and the plan's private encoding (no `schema/` message), the same child half as (a). Confined adapters can
  use it too (Landlock only), their pipes passed the same way.

**(d) `posix_spawn` attributes in the node.** glibc can `setsid` (`POSIX_SPAWN_SETSID`), change folder (`addfchdir_np`), close
descriptors (`addclosefrom_np`) and give the terminal as the controlling one (a slave opened by path after `setsid`; checked by a probe
here). Landlock, the namespaces and the limits have no attribute, so it covers only the unconfined fallback, not the confined starts
this ADR is for. std cannot pass these attributes, so it needs its own child type.

**(e) A `CLONE_VM | CLONE_VFORK` child of the node running today's steps.** It copies no memory, and a probe here shows such a child
may `unshare(CLONE_NEWUSER | CLONE_NEWNS)`. But the steps would run on the node's own memory while its other threads run, where any
touch of shared state (an allocation, a lock, a value written outside the child's stack) corrupts the node; std refuses this for
`pre_exec` for that reason. Not proposed for the most sensitive start of the node.

**(f) Nothing.** Keep the fork; the window is about 3.6 ms median at today's node size, once per confined start, and confinement
is off by default. F2451 removed the failure seen in practice.

## Threat model

- **(a)** The holder becomes where confinement is applied. It can already start unconfined programs as the user, so it gains no power,
  but a holder that ignored or mis-applied the plan would run an agent the window calls confined: the frame is a new tag that an older
  holder refuses (`Refused`), the holder answers only after the steps succeeded, and the node checks the agent's `NoNewPrivs: 1`
  (Landlock needs it; it shows the step ran, not every rule) before it reports `Confined`; anything else ends the agent and refuses the
  start (fail closed). T47 (the holder's
  endpoint reached by another process) then also covers a confined start's plan; the endpoint's checks are unchanged. Confined agents
  that outlive the node run unsupervised as held ones do (approvals still need a node).
- **(c)** A new program that applies confinement, fed only through a socketpair the node made and handed as its standard input: no file
  endpoint, nothing another process can connect to (the T16 lesson). The step runs unconfined until it applies the steps, as the child
  does today; it reads nothing but the plan, refuses a plan it cannot apply in full, and never runs the agent after a failed step.
  Anyone may run `agora start-step` by hand, but it can only confine further what it is given. The grants are still opened and checked
  in the node (#1150, #1146) and the folder checked last (F1012), before the step is started.
- **(b)** as (c), plus a long-lived process able to start programs, bound to the node.
- Both (a) and (c) pass a Landlock ruleset between processes; a probe here confirms that a ruleset made in one process and received by
  `SCM_RIGHTS` is enforced by the receiver (ABI 8). Each new behaviour gets a test on Linux (the confined start applies every step; a
  failed step runs nothing; a refusing older holder is not a confined start).

## Recommendation

(c), although the card asked for (a): it takes the node's descriptors out of the steps without changing who an agent's parent is, what
`Confined` means or any lifetime, and keeps std's `Child`. Its window is the agora binary's `exec`, 0.15 ms median against the fork's
3.6 ms at today's node size (p99 0.34 against 7.1), close to (a)'s 0.7 ms holder fork and with none of the node's descriptors in the
steps. Its child half is the piece (a) needs too, so (a) stays open as a later, separate decision about whether confined agents should
outlive the node (ADR-0093 decision 6).

## Consequences

If (c): a hidden `agora start-step`, the child half moved out of `start_child` into a function in `agora-platform` (`linux.rs`), the
plan's private encoding with fixtures, `start_child` and `confine_command` starting the step on Linux with no `pre_exec`; macOS and
Windows unchanged. The holder link, ADR-0101 and the threat model's rows change only by the step's line. A benchmark in the commit
(the harness above) and the existing confinement tests on Linux.
If (a): the above plus a holder-link frame with descriptor passing, ADR-0079/0093/0101 amendments, and confined agents kept across node
restarts. If (f): the follow-up records the numbers and closes.

## Build notes

Built under card t-3343 in steps of an hour or less, each reviewed; for 0.3.58.

- **Scope: the node's own starts only** (agent-191, the lead, 2026-12-06, on agent-188's recommendation). The holder keeps its own
  fork for the unconfined agents it starts: its image is small (a fork of about 0.7 ms), and it outlives the node's updates, so a
  version skew between the holder and the step's binary would hit it hardest.
- **Step 1, the child half in one function.** `start_child`'s `pre_exec` steps are `TerminalSteps::apply` in `unix.rs` (not `linux.rs`
  as the Consequences say: macOS's fork path applies the same steps, less the Linux-only ones), called by the `pre_exec` in the same
  order as before; the start step calls the same function, so the two paths cannot drift. No behaviour changes.
- **Step 2, the step and its plan** (`linuxstep.rs`; nothing starts through it yet). The plan is a private encoding with a version
  byte, pinned by `crates/agora-platform/fixtures/start-step-plan-v1.bin`; the step refuses another version, a cut-off or over-long
  plan, an impossible field (a folder both held and by its path), descriptors other than the ones it names (their number, a terminal
  first, a folder when one is held) and a standard input that is no socket, each with an exit code of its own (120–124) and a report
  on the socket, and runs nothing then. The plan carries the agent's whole environment and the step is started with none, so no
  variable of the agent's reaches the unconfined step. The step answers one byte once it has taken the plan, and a socket that closes
  without it is a refused start (an older agora on disk ends at its unknown command). It becomes the agent through std's own `exec`,
  which runs the same sequence as the fork path's child (the terminal on 0–2, the folder, `SIGPIPE` back to its default, the steps,
  `execvp` on the agent's `PATH`), so the two cannot differ in order, lookup or errors; `crates/agora/tests/start_step.rs` checks that
  through the real binary, unconfined and with Landlock, by path and held. `agora start-step` is dispatched first in `main`, before
  anything reads or changes the environment; on macOS and Windows it refuses at once (exit 125), as they confine without it.
  Namespaces are not checked on a machine that refuses them (blackview's AppArmor restriction).
- **Step 3, the node starts its terminals through the step** (Linux). `agora node run` says so once, first thing
  (`start_terminals_through_step`); from then on every terminal agent the node starts itself, confined or not, is started as
  `/proc/self/exe start-step`: the running node's own image, never the file at the program's path, which an update may have replaced
  under the running node (a step of another version would refuse every plan or apply other steps; agent-113's condition of the step 2
  review). There is no fork fallback: a step that cannot start or refuses is a failed start, as a failed fork was. The holder, the
  other commands and the tests keep the fork. Where an AppArmor profile is what allows user namespaces (Ubuntu, ADR-0151 decision 4),
  the step gets it by its own `exec` (the kernel names the image by its path, so the profile that names the program attaches), where
  the fork's child was in the node's; CI's namespace job proves that with the restriction on, from a root-owned program under the
  profile (`crates/agora/tests/node_start_step.rs`). A profile that did not attach does not weaken a start, it fails it: under
  Ubuntu's restriction `unshare` succeeds and the namespace's `setgroups` or `uid_map` write is refused, and only a refused `unshare`
  starts the agent without namespaces (ADR-0151), so the step reports the error and runs nothing (checked on blackview). Not verified:
  a confined start after root replaced that program and before the node restarts (the image then has no path the profile names, so
  such starts may fail until the restart; follow-ups). Since t-4575 `agora doctor` says so: when the profile names this program and the
  running node's own program file was replaced since it started (`agora_platform::program_replaced`: `/proc/<pid>/exe` leads to
  another inode than the file at its path now, or the path is gone and the kernel marks it deleted), it asks for the node's restart
  (`confined-namespaces-node-replaced`), and a confined start with namespaces that fails then, with no reason of its own, answers
  `agent.node_restart_needed` instead of `internal`. The node's send now reads the step's answer before it reports a failed send, so
  a step that ended early is known by its report. Measured on blackview (the harness above with the step's kinds, the release binary
  as the step, N=1000 per kind interleaved, in an announced perf window, load about 1.3; p50 / p99 ms, a terminal start to `spawn`'s
  return): at 49 MB and 51 threads the fork path's start took 3.24 / 5.83 unconfined and 3.26 / 5.82 confined, through the step 1.57 /
  2.09 and 1.64 / 2.14; at 120 MB and 35 threads 6.00 / 10.83 and 6.12 / 10.70 against 1.68 / 2.06 and 1.72 / 2.11. The node's
  descriptors are held only for the step's `posix_spawn` (0.14 / 0.21 for `/bin/true` in the same run), and the start no longer grows
  with the node's memory. `strace` of a real release node: `clone3(CLONE_VM|CLONE_VFORK)`, `execve("/proc/self/exe", ["start-step"])`
  with no variables, then the agent's `execve` from the same pid.
- **Plan version 2** (ADR-0162 (b), t-5136, 2026-12-09). A plan that passes one descriptor is version 2: version 1 with one more flag,
  the descriptor after all the others (five at most), and the name of the variable the step sets to the number it received, at the
  end; `fixtures/start-step-plan-pass-v2.bin` pins it. A plan that passes none is written as version 1, byte for byte, so both v1
  fixtures are unchanged. The step refuses a version-2 plan without the flag, a version-1 plan with it, and an empty name or one with
  `=`. The descriptor stays open across the agent's `exec` as on the fork path.
- **Step 4a, a program on pipes** (an adapter; nothing starts through it yet). The plan gains a pipes mode, one more flag under
  version 1 (the step and its plan are always one image since step 3, and `fixtures/start-step-plan-pipes-v1.bin` pins it beside the
  terminal fixture, which is unchanged): the program's standard input, output and error travel as the first three descriptors instead
  of a terminal's slave, the ruleset after them, and a plan on pipes that names a held folder, namespaces, the parent-death signal or
  limits is refused. Its steps are Landlock, then every descriptor from 3 close-on-exec, one function (`apply_command_steps`) that the
  fork path's `pre_exec` and the step both run. `agora_platform::start_piped` is today's adapter start (piped input and output, the
  node's error, exactly the environment given, the Git file of the confinement): by the fork path, or through the node's own image
  once `start_terminals_through_step` was called, where the node makes the pipes and the returned child (the step become the program)
  carries their near ends. `crates/agora/tests/start_step_piped.rs` compares both paths through the real binary, unconfined and
  confined: the starter's process group and session, the pipes and the starter's error, descriptors 0 to 2 only, the folder, the
  environment, `NoNewPrivs` and a refused write (seen failing with the step's ruleset left out).
- **Step 4b, adapters through the step.** The adapter host (`agora-adapters`, an L3 adapter or an ACP agent) starts its program with
  `agora_platform::start_piped`, so on Linux a node that runs `start_terminals_through_step` starts its adapters, confined or not,
  through its own image as well, and nothing of the node's start path forks any more there. The host's own close-on-exec, Landlock
  and console steps are gone from it: `start_piped` runs them on every system. `crates/agora/tests/node_start_step.rs` runs a real
  node with the fake agent's adapter confined by its kind's line: the adapter is the node's own child, runs with `NoNewPrivs`, and
  its agent becomes idle, before and after the program's file was replaced (seen failing with the step's pipes mode broken).
- **Step 4c, flow checks through the step** (t-10811, 2026-12-19). A flow check (ADR-0169) was the node's last frequent fork on
  Linux: confined, and since t-10418 bound to the node by `end_with_parent`, whose watcher is two more forks inside the node-sized
  child. `PipedStart` gains `pipe_stderr` and `end_with_parent`, and the flow check starts with `start_piped_tree`, so through the
  step where the node uses it. The pipes plan accepts `DIE_WITH_PARENT` (still version 1; `fixtures/start-step-plan-pipes-parent-v1.bin`
  pins it, one flag bit more than the pipes fixture): the step binds the program to the node, the process at the other end of its
  socket (`SO_PEERCRED`), with the fork path's own steps (`linux::bind_to_parent`: the parent-death signal, `getppid` against the
  node, the watcher) after its session, so the watcher ends with the program's group. A start the holder would run is refused
  with it (the holder outlives the node). `crates/agora/tests/start_step_piped.rs`: through the real binary, a bound program and
  what it started end when their starter is killed outright, and still run after the start returned; one that ends leaves nothing
  in its group; its error comes on its own pipe by either path; a held start is refused (each seen failing with the step's binding,
  the plan's flag or the refusal left out). Measured on gmktec (`crates/agora/tests/fork_window.rs`, release, at the node's shape of
  77 threads, 300 starts a row, three runs; p50 / p99 ms): at 30 MiB touched the forked check took 8.9 / 12.3 and stalled another
  thread's 1 MiB mapping to 2.9 at p99, through the step 2.6 / 3.5 and 0.05 (`posix_spawn` alone 0.3 / 0.5, 0.05); at 120 MiB the
  forked check took 25 / 31 (5.0) and the step 2.6 / 3.4 (0.05). What still forks on Linux: the holder's own starts (a 3 MiB process,
  1.4 ms), the node's one namespace probe, and the rare detached starts.

## Amendment A (Accepted 2026-12-16, t-6584): a confined agent survives its node's restart: the holder is its parent, the node's own step confines it

Proposed by gmktec-ubuntu/agent-41 on agent-224's card, from the plan
[`docs/reviews/2026-12-12-confined-agents-survive-a-node-restart-plan.md`](../reviews/2026-12-12-confined-agents-survive-a-node-restart-plan.md),
which agent-224 reviewed (3a70fd49d). This takes the decision on option (a) that this ADR left open, in a form that differs from
(a) as written above.

Status: Accepted 2026-12-16, the maintainer, 2026-12-16 (quote on [decisions.md](../backlog/decisions.md)); the earlier status was Proposed.

**Context.** A confined agent ends when its node's process ends, by a restart or an update: F2662 in
[the restart audit](../reviews/2026-12-12-evidence-audit-restart-from-window.md), proved on a real node.

- On Linux and macOS, the confinement itself does not end with the node: Landlock, `NoNewPrivs`, the namespaces and Seatbelt are
  kept by the kernel in the agent's process. What ends is the agent's parent and the terminal or pipes the node holds.
- On Windows, the node ends a confined agent on purpose (`end_confined`, ADR-0050).

### Decision

1. **The holder starts a confined agent on Linux, but never applies or reads its confinement.** The node:
   - builds the plan as today: grants opened and checked, the folder held and checked last, the ruleset made, the namespaces
     chosen;
   - makes the terminal pair (or the pipes) and the step's socket pair;
   - sends the holder a new link frame, `StartStep`. It carries no plan, and its attached descriptors are the node's own image
     (opened from `/proc/self/exe`), the step's socket end, and the master (or the pipes' near ends).

   The holder runs `start-step` from that image descriptor, with:
   - the socket as standard input;
   - an empty environment;
   - no other descriptor;
   - the parent-death signal.

   It answers `Spawned { pid }`. The node then holds the step's conversation itself, unchanged (decision (c), steps 2 to 4b): the
   step and its plan stay one build, the running node's. On success the node sends `Keep` with the final master (the agent's own
   devpts master when the step sent it back), and the agent becomes a held terminal or pipe agent like any other.
2. **Fail closed.** Before the node reports `Confined`, it checks the agent's process: the step's pid, `NoNewPrivs: 1`, and, when
   namespaces were asked for, user and mount namespaces other than its own. Anything else ends the agent and fails the start.
   A holder that does not know `StartStep` (older), or one that is full, gets no confined start. The node starts the agent itself,
   as today, and it ends with the node.
3. **macOS: `StartConfined`.** The Seatbelt profile is already in the argv the node builds (`sandbox-exec -p <profile> --
   <program>`). The frame is version 4's `StartPassing` plus:
   - the held folder by descriptor (the holder changes into it, not into its path);
   - the terminal pair the node made, whose slave path the profile names.

   The holder applies only what it applies to every start. Before reporting `Confined`, the node checks that the process is
   sandboxed. A step on macOS, by path, is not chosen: macOS has no exec of a descriptor, and a path an update replaced gives the
   skew decision (c) step 3 avoided.
4. **Windows is not decided here.** Duplicating the restricted token into the holder and keeping the confinement ledger's grants
   for a held agent change ADR-0050's taking back of grants. That gets its own card and amendment. Until then a confined agent on
   Windows ends with its node.
5. **Take-up.**
   - **The record.** The node's session ledger (private format, its own fixtures) records a held launch's confinement: the sandbox
     kind, how it was applied (`step` or `seatbelt`), and the generated Git file's path.
   - **The next node** reads that record and checks the process again (pid and start time, then `NoNewPrivs` or the sandbox
     check). A record that no longer checks out counts as unconfined.
   - **The Git file** of a kept confined agent is kept at a clean stop, taken over by the next node, and removed when the agent
     ends.
6. **A kept agent runs under the confinement it started with (an explicit choice).** A restart is not a policy event. This applies
   after a node restart or an update, even if the kind's sandbox policy became narrower, or the confinement code changed, while it
   ran. Today a confined agent whose policy narrows keeps running too, and a person who wants the narrower policy applied restarts
   the agent, as today. This matches what t-577 decided for held agents.
7. **The window is told by a capability, `node.holder.confined.v1`.** The node offers it while its holder speaks the link version
   with `StartStep` (Linux) or `StartConfined` (macOS).
   - On such a node, the restart and update dialogs count confined agents as kept.
   - Without it, they say what they say today.
   - The count stays per machine: an agent the holder could not take (full, or an environment that is not UTF-8) still ends, as
     unconfined agents do.
   - **Schema:** none. The capability is a name in the handshake's list, and the holder link is private (link version 7, new tags
     only, golden fixtures).

### Wording this changes in other ADRs (once accepted)

- **ADR-0093 decision 6** ("held only where the holder can enter the same sandbox, otherwise it is resumed"): becomes "held on
  Linux and macOS through the holder (ADR-0160 Amendment A); on Windows it ends with the node and is resumed".
- **ADR-0101 decision 7** ("unconfined for one ... run by the holder"): becomes "confined for one the holder runs after a confined
  start the node checked (ADR-0160 Amendment A), as its ledger record says and a fresh check confirms; unconfined for any other
  the holder runs".

### Threat model

- **The holder** receives descriptors over its link, which it already does since link version 4, and starts a program from one
  of them with no environment. It can already start any program as the user, so it gains nothing.
- **The confined agent is now the holder's child.** It holds none of the holder's descriptors: the holder's are close-on-exec, and
  the step marks every descriptor from 3 close-on-exec first. It is not admitted on the link: it is not the lock holder or that
  holder's child. It cannot open the holder's socket either: the home is closed to it (T16, T47). It signals only its own domain
  (G017, Seatbelt's `same-sandbox`). One test per system checks each of these.
- **T47's row** gains the descriptors of `StartStep` and `StartConfined`.
- **Running without a node.** A confined agent kept with no node runs unsupervised, as held agents do. Approvals still need a node.

### Not proved yet

AppArmor's user-namespace profile on Ubuntu attaches by the program's path, and an `execveat` of a descriptor of the same file is
expected to give it that path, as `/proc/self/exe` does. CI's namespace job proves or refutes this, as the build's first real run.
If it is refuted, those starts fail in the step and the node starts the agent itself: never with less confinement.

### Consequences

- **The code:**
  - link version 7 (`StartStep`, `Spawned`, `Keep`, `StartConfined`);
  - `linuxstep::start` split into the spawn and the conversation;
  - the holder's start from a descriptor;
  - the ledger record and the Git file's take-over;
  - the capability.
- **Tests:**
  - a confined held start applies every step;
  - a refusing step runs nothing;
  - an older holder leads to the node's own start;
  - the take-up checks out;
  - the descriptor, admission and signal tests.
- **Real runs:**
  - a node stopped as a restart stops it keeps its confined agent, and the next node takes it up still confined, on Linux and
    macOS;
  - the namespace job, under the AppArmor profile.
- **Docs:** `docs/specs/holder-link.md`, the threat model's T47, ADR-0093 and ADR-0101 as above, and the window's dialogs.
- **Build:** in steps of an hour or less, each reviewed (the plan's steps 1 to 8).

### Build notes (Amendment A, t-6584)

Recorded with step 8 (2026-12-17, gmktec-ubuntu/agent-42). Each step had a design note in `docs/reviews/` and a review before it was
pushed.

- **What is built (Linux):**
  - step 1, link version 7 and its frames (cd207afb4);
  - step 2, the holder runs the step from the node's image (732dcc228);
  - step 3, `linuxstep::start` split into the spawn and the conversation (0c6f232ef);
  - step 4, the node starts a confined terminal through its holder (bbb6d5293);
  - step 5, the take-up: the ledger record, a fresh check, the Git file (573702a32, f66db9d26);
  - step 6, confined adapters through the holder in pipes mode (522fe1f5f);
  - t-9709, a held adapter started just before its node went is taken up rather than ended (1254675f9, with CI fixes 71ae478e6 and
    9aab2252a);
  - step 8, the window is told (decision 7). The node offers `node.holder.confined.v1` while three things hold:
    - its `sandbox.hold` is on, as the node started;
    - it runs on Linux, whose holder runs the confining step for terminals and adapters alike. Not macOS yet (the leader's
      decision): a macOS holder from before step 7 also speaks link version 7 and answers every confined start `NotHere`, and a
      macOS holder never takes a confined adapter, so the word waits for macOS's real-run proof and a holder-capability distinction;
    - it has a live holder session of link version 7 or later (`holder::holder_confined_offered`). A holder that is gone, or none had
      yet, never counts (agent-246's read): a node offers the word once its first held start opens a session.

    It is read at each dial and while a link is up, so a change redials once. The hub agrees on the word and publishes it: its
    published list was raised from 32 to 48 for it, on the maintainer's word (ADR-0132). The window keeps the word past the cut, and
    its dialogs then count such a machine's confined agents as kept.
  - Amendment B (t-10836), the macOS word. A macOS node offers `node.holder.confined_terminals.v1` while its `sandbox.hold` is on, it
    has a live keeper session of link version 7 or later, and that session has kept a confined terminal agent
    (`holder::holder_confined_terminals_offered`): `HolderSession::start_confined` answered `Ok`, or the take-up of a held confined
    agent passed its fresh check (`daemon/workers.rs`, `note_confined_kept`). The evidence is a flag of the session: a new session, or
    a new node, starts with none. It is read at each dial and while a link is up like the other word, so the first confined start
    redials once. The word is never offered with `node.holder.confined.v1` (they are for different systems, and the capability
    function drops it if the other is on). The hub agrees on it and publishes it (37 of the 48 words, counted at the build). The
    window's `confinedStopping` counts only the confined agents without a terminal as stopping on a machine with the word (an agent
    whose terminal is not known counts as stopping), and the word joins the window's keep-list. The `agora doctor` line for a macOS keeper that
    answered `NotHere` followed (t-10885): the session notes the answer to its probe in `run/hold.nostep` (`pid start`, beside
    `hold.link`), and the doctor's `confined-held-no-step-keeper` (a warning) names that keeper while it runs, since its version passes
    `confined-held-old-keeper`'s check. The note is written when the probe is first asked (the first confined start), so a keeper
    nobody has asked is not named yet.
- **What differs from the text above:**
  - **A switch.** A confined start goes through the holder unless the node's policy says `sandbox.hold = off` (any value but `on`
    or `off` is off too, and a line not understood). It is read when the node starts, as every policy line is. `agora doctor` says
    which way it is (`confined-held`, `confined-not-held`), and names a keeper still running from before link version 7
    (`confined-held-old-keeper`): confined agents start in the node until that keeper is replaced.
  - **The default turned on in a commit of its own** (`sandbox.hold` off by default until then), after the plan's real-run proofs
    and the maintainer's decision. The [default-on note](../reviews/2026-12-17-t6584-sandbox-hold-on-by-default.md) says what
    changes on update day and how to go back.
  - **Adapters too.** Confined adapters (ADR-0093 pipe agents) start through the holder with `StartStep` in pipes mode (step 6).
    Their folder goes by path, as the node's own adapter start sends it.
  - **A test hook.** `Node::hold_supervision` (`#[doc(hidden)]`, in-process tests only, one atomic read under the existing lock) holds
    the supervision tick, so t-9709's race can be tested.
- **macOS (step 7, t-9888, 2026-12-17, mac/agent-1).** `StartConfined` as decision 3 says, with these details:
  - the holder runs the node's argv itself, applying only what it applies to every terminal agent; it checks the descriptors' kinds
    and that the master and slave are one terminal;
  - `agora_platform::confined_as_planned` on macOS is: the holder is the parent, `sandbox_check` says sandboxed (asked again for up to
    5 s, since `sandbox-exec` applies its profile before it runs the program), the start time is the same before and after;
  - the ledger word is `seatbelt` (`agora_platform::CONFINED_BY`), and a node takes up only its own system's word as confined;
  - **adapters stay the node's own start on macOS** (`StartConfined` is terminal-only), so the window's per-machine count of
    confined agents kept is not exact there: a confined adapter still ends with the node;
  - the node must not hold the spawn lock while it waits for the holder's answer (receiving the descriptors takes it on macOS): a
    first version did, and the start never returned. `unix::start_child_with` releases it before it asks and takes it again for the
    node's own start after a `NotHere`.
- **What is proved, and where:**
  - The unit and integration tests named in each step's note, each seen failing with its piece removed.
  - On macOS (step 7), `node_start_step`'s held terminal tests run on a real node: the agent is the holder's child, the system says it
    is sandboxed, a write outside its folder is refused, it outlives its node, the next node takes it up still sandboxed and removes its
    Git file, a lost `Keep` answer ends it; and `agora-platform`'s `confined_start_macos` runs the holder's start on real terminals.
    (Since ADR-0202 decision 1 an answer that is only late no longer gives the link up: that one agent is ended when it comes, and the
    others go on. An answer lost on a link that failed still ends it so.)
  - **"Not proved yet" (the AppArmor attachment).** Measured on gmktec for a node's own start (f65a35be9). With step 8, CI's namespace
    job runs `node_start_step`'s held tests under the root-owned profiled program (`AGORA_STEP_NODE_PROGRAM`). Under
    `AGORA_STEP_EXPECT_NAMESPACES`, a held agent must show a user namespace of its own, so the next CI run proves or refutes it for a
    start through the holder.
- **What is left:**
  - Windows, not decided;
  - the real-run proofs.

## Amendment B (Accepted 2026-12-18, t-10675): a macOS node says it keeps its confined terminal agents, in a word of its own

Proposed by mac/agent-14 on agent-224's card and decision ("B in principle"). It adds one capability name to decision 7, and no
message.

**Accepted** 2026-12-18 by the maintainer, about 23:35, relayed by agent-224: "adr ler için önerilerini onaylıyorum" (his recommendation
was this amendment as written). Built by mac/agent-14; readers agent-224 and agent-249.

**Context.** The window counts a machine's confined agents as stopping at a restart or an update unless the machine offers
`node.holder.confined.v1` (decision 7). A macOS node does not offer it: a confined adapter there stays the node's own start (decision 3
and the build notes), and a macOS keeper from before step 7 also speaks link version 7 and answers every `StartConfined` `NotHere`. The
real run of t-10675 (a supervised node, `kill -TERM`) shows what the word hides: a confined **terminal** agent on macOS and its keeper
keep their pids through the restart, the agent stays sandboxed with no node, and the next node takes it up (`confined_by: seatbelt`).
So a macOS machine's dialog lists those agents as stopping when they are kept. That is the safe side, and untrue. What is run is the
keeper of this build; that a keeper from before step 7 answers `NotHere` is read from the code (`holder.rs`, `holder_confined_offered`'s
note) and was not run: none was at hand.

### Decision

1. **A second word, `node.holder.confined_terminals.v1`.** A node offers it where its keeper keeps its confined **terminal** agents
   and not its adapters, which is macOS (Linux offers `node.holder.confined.v1`, which says both). The two words are never offered
   together.
2. **The word follows what the keeper did, not its link version.** A macOS node offers it while its `sandbox.hold` is on (as it started),
   it has a live keeper session of link version 7 or later, and that session has taken a confined start (`StartConfined` answered and
   kept) or the node took up a held confined agent from its record and the fresh check passed. A keeper that answered `NotHere`, or
   has done neither yet, does not count: the window then says what it says today. The version alone cannot tell a keeper from before
   step 7 from one with `StartConfined`. The evidence belongs to the keeper session: it is forgotten when the session ends or the
   node starts (a new node reads its record again, and a take-up it checks is evidence again), and a keeper that is replaced starts
   with none.
3. **The window counts by the word.** With `node.holder.confined.v1`: none stops (as today). With `node.holder.confined_terminals.v1`:
   the confined agents that have no terminal (adapters) stop, the terminal ones are kept. With neither: every confined agent stops
   (as today). If a machine's list carries both words (one that should not), `node.holder.confined.v1` wins, as the wider word. The
   count stays per machine, and an agent the keeper could not take still ends.
4. **No new message, no schema.** The word is a name in the handshake's list; the hub agrees on it and publishes it (36 of the
   published list's 48 words, ADR-0132).

### Not changed

- A macOS confined adapter still ends with its node. A holder path for adapters (`StartConfined` in pipes mode, about 350-450
  production lines) is a card of its own, if anyone runs confined adapters on macOS; with it the macOS node would offer
  `node.holder.confined.v1` and this word would go.
- Decision 6 (a kept agent runs under the confinement it started with) and the fail-closed checks.

### Consequences

- **The code:** the name in `handshake.rs` (its `NAMED` list), the hub's `HUB_CAPABILITIES` and `PUBLISHED_CAPABILITIES`, the node's
  offer and the keeper session's evidence flag, `nodeRestart.ts`'s count.
- **Tests:** the offer for each system and each evidence; a hub test that the word is agreed and published; the window's count for the
  three cases.
- **`agora doctor`:** a line for a macOS keeper that answered a confined start `NotHere` (a keeper from before step 7), as
  `confined-held-old-keeper` names an older link version today: the version check alone passes it. Its words go in `locales/`.
- **Docs:** `docs/specs/protocol.md` (the capability), `docs/capabilities.md`, this ADR's build notes, the follow-ups line.

## Amendment C (Accepted 2026-12-20, t-11636): a confined Windows agent survives its node's restart: the node makes the token from the holder's, the holder starts it

Proposed by WHITE/agent-134 on agent-224's card. It takes the Windows decision that Amendment A decision 4 left open. agent-249 read it
(the shape is sound; its points are in the text). The measurements are in
[the review](../reviews/2026-12-20-windows-confined-agent-across-a-node-restart.md).

Status: Accepted 2026-12-20 by the maintainer, about 03:55, relayed by agent-224: "ikisine de evet" (yes to both). The earlier status was
Proposed. He took the recommendation:

1. the shape, option (c);
2. step 0 first, before any build;
3. the build goes behind `AGORA_WINDOWS_CONFINEMENT=1` until Windows confinement is switched on.

Nothing beyond step 0 is built before step 0 passes (decision 8).

**Context.**

- **Today a confined Windows agent always ends with its node** (Amendment A decision 4). The node starts it itself
  (`CONFINED_START_THROUGH_HOLDER` is false on Windows), and `end_confined` drops its terminal at a restart or an update.
- **Windows confinement is switched off.** `winconfine::ENABLED = false`; `AGORA_WINDOWS_CONFINEMENT=1` turns it on for one run.
  ADR-0050's real-agent review found that it does not hold yet for Claude Code, Codex and WrongStack. So today no Windows agent is
  confined unless that variable is set, and this amendment changes nothing a person sees until confinement is switched on.
- **What ties the agent to its node, measured:**
  - The pseudo-console's clients end with the process that made it (T3). So a terminal agent can outlive its node only if the
    holder makes the console, as it does for every unconfined held agent.
  - A token the node makes from its **own** token cannot be assigned by the holder: `ERROR_PRIVILEGE_NOT_HELD` (T1), since only a
    restricted version of the caller's own primary token may be assigned without `SeAssignPrimaryTokenPrivilege`.
  - A token the node makes from **the holder's** token, with its own code, can (T1d).
  - A kill-on-close job lives as long as the holder holds a handle to it (T2).
  - A later, unrelated process can read a confined process's restricting SIDs and integrity level (T4).
- **The grants would be taken back under a kept agent.**
  - The ACL ledger's `#owner` line and the hook-grant journal's holder both name the node.
  - The next node's start (`recover_in`) and its hook sweep take back the grants of any record whose named process is gone.

### Options

- **(a) The node hands the holder a token it made from its own.** Refused by Windows (T1). It would need
  `SeAssignPrimaryTokenPrivilege`, which only a service running as SYSTEM holds. That would mean an elevated install, where the node
  today runs as the user alone. Not chosen.
- **(b) The node starts the agent and hands the holder its process and job.**
  - The job part works (T2).
  - A terminal agent's pseudo-console still ends with the node (T3), and a pseudo-console cannot be handed to another process
    (`HPCON` is that process's own).
  - So it covers pipe agents (adapters) only. Not chosen alone.
- **(c) The node makes the grants and the token, the holder makes the console, the job and the process (recommended).**
  - The node opens the holder's token and makes the restricted token from it with the node's own `restricted_token`. The holder only
    assigns it (T1d).
  - The confinement and its code stay the node's build, as Amendment A decision 1 keeps them on Linux.
- **(d) The holder makes the token itself, from SIDs the node sends.** It works (T1c), but the recipe would run in the holder's build,
  which after an update is the older one: the version skew Amendment A avoided. Not chosen.
- **(e) Keep today's behaviour.** The window already counts Windows confined agents as stopping, so it is honest.
  - It is right while confinement is switched off.
  - Once confinement is on, every update ends every confined agent on Windows.

### Decision: option (c)

1. **The start.** On Windows, with `sandbox.hold` on, a confined launch goes through the holder. Terminal agents and adapters take the
   same start: a pseudo-console for one, pipes for the other.
   - **The node makes the `Confinement` as today:** the preflight, the ledger written before each change, and the folder, `#wo`,
     socket and window-station entries. The token is the one exception: the node makes it from the **holder's** primary token, opened
     by the pid and start time the link already checked (T79).
   - **A new link frame** carries the start (as `StartPassing`, no wider) and names the token's handle. The node duplicates it into
     the holder (Amendment D), through the holder's process opened by the pid and start time the link checked.
   - **The holder makes the job first:** kill-on-close, with no breakaway, under a name of 128 random bits that must be new (a name that
     already exists is refused, never joined).
   - **The process is born in that job.** The holder creates it with `CreateProcessAsUserW`, the pulled token,
     `PROC_THREAD_ATTRIBUTE_JOB_LIST` and `CREATE_SUSPENDED`. It is never outside a kill-on-close job, so a holder that dies at any
     point takes it with it. Windows 10 1709 has the attribute, and the pseudo-console already needs 1809.
   - **Only listed handles go to the agent.** The holder gives the process exactly the console or pipe handles, through
     `PROC_THREAD_ATTRIBUTE_HANDLE_LIST`, and nothing else is inheritable.
   - **The answer.** The holder duplicates one handle to the process and one to the job into the node, and answers
     `Spawned { pid }` with them.
2. **Fail closed, before the process runs.** The node checks the suspended process through the process handle the holder gave it. It
   keeps that one handle from before the first check until `Keep`, and never reopens the process by its pid.
   - **The token's restricting SIDs** are exactly the planned ones.
   - **Its integrity is Low.**
   - **No privilege** beyond what `DISABLE_MAX_PRIVILEGE` leaves.
   - **The rest of the token equals the node's own:** the user SID, the logon session, the normal groups and the session id. A holder
     started another way (a scheduled task, an elevated shell) would otherwise give a token with more groups than the node's agents
     get today.
   - **The token is a primary token,** and the main thread impersonates nothing.
   - **The process is in the job the holder handed over:** tested on that handle, never on a job opened by name. The job is
     kill-on-close, with `BREAKAWAY_OK` and `SILENT_BREAKAWAY_OK` clear, and holds this one process.
   - **The start time is the same before and after the check,** read through that same handle.

   Then the node grants the hook settings file, still while the process is suspended and alone in its job (ADR-0050 Amendment D).
   Anything else ends the process and its job, and fails the start.
3. **Who resumes.** The **holder** resumes the process on the node's `Keep`; the node holds no thread handle. A process nobody resumed
   within a short timeout (the node died between its checks and `Keep`, or never answered) is ended by the holder, with its job. A
   holder that does not know the frame (older, `NotHere`) gets no confined start: the node starts the agent itself, as today, and it
   ends with the node. The confinement is never weaker.
4. **The records name the process that holds the job, the holder.**
   - **The ledger's `#owner` line** becomes the holder's pid and start time, rewritten under the ledger lock before `Keep`. If the
     rewrite fails, the node ends the suspended process and its job, and nothing is kept.
   - **The hook-grant record** names the holder as its job's holder, and the node closes the job handle it was given once the agent
     runs.
   - **The holder's end is the job's end.** The next node's start (`recover_in`) and its hook sweep read the same pid and start time,
     so they leave the grants alone while the holder runs. They take them back once it is gone, which is exactly when the job and every
     process in it end. The agent's main process can end before its children, which is why the owner is not the agent itself.
   - **A node that takes the agent up takes its ledger over,** as it takes the agent. It takes the grants back when the agent ends,
     while `line_in_use_elsewhere` keeps a shared line.
   - **An agent that ended while no node ran** keeps its entries until the holder ends. Its SID is random and no running token holds it
     (ADR-0050 decision 5).
5. **Take-up.**
   - **The record.** The session ledger records `confined_by` with a word of its own for Windows (e.g. `token`) and the job's name.
     ADR-0197's reading takes that name from the record for these agents, since the job is made before the pid exists.
   - **`confined_as_planned` on Windows** is decision 2's check on the running process, without the hook grant. The job is opened by its
     recorded name, and its limits are read again through that handle.
   - **The comparison is with what the node would make now,** not with what the ledger says. A record that does not check out counts
     as unconfined (Amendment A decision 5). The process keeps the token it has: Windows never widens a running token.
6. **The window is told by `node.holder.confined.v1`,** for terminals and adapters together (decision 1). There is no new message and
   no schema change. The holder link gets two new frames (Amendment D) and a version, with golden fixtures.
7. **Decision 6 of Amendment A applies:** a kept agent runs under the confinement it started with.
8. **When to build.**
   - **Step 0 is a probe on WHITE** before anything else: one confined console program, started from the holder path (the node's
     grants, including the window station and desktop entry for this agent's SID, and a token made from the holder's), runs and writes
     a file inside its write set, and is refused one outside it.
   - **The maintainer's yes on this shape is conditional on that probe.** A probe that fails brings the shape back to him.
   - **After the probe (his choice):** it is built behind `AGORA_WINDOWS_CONFINEMENT=1`, as the rest of Windows confinement is, and
     tested on scratch homes with synthetic SIDs. It reaches people when Windows confinement is switched on.

### AppContainer

It changes nothing here. A process gets an AppContainer from a `SECURITY_CAPABILITIES` attribute at `CreateProcess`, which needs no
privilege. So the holder in (c) could add the attribute just as the node does today. Who makes the console and holds the job is the
same question either way. ADR-0050 decision 7 keeps AppContainer out for the developer tools agents run. Not measured: making a profile
writes to the user's registry and profile, which WHITE keeps out of probes.

### Threat model

- **The holder** gains one thing: a token handle the node made. With it the holder can start only processes under that token, a
  restricted version of its own, never a wider one. It could already start any program as the user. The node opens the holder's token
  only after the link's checks (T79's server process and token checks, ADR-0137's proof).
- **The token is checked on the process itself** before it runs (decision 2), against the node's own user, groups and session. So a
  holder that assigned another token, or put the process in another job, starts nothing.
- **A squatted job name is refused.** The name is random and must be new. The check uses the job handle the holder gave, and its
  limits are read through a handle.
- **The agent** is the holder's child but holds no handle of it: only the listed console or pipe handles. A holder handle in the agent
  is the whole attack, so the test reads the agent's handle table. It is not admitted on the link: it is not the lock holder, and T79
  refuses a restricted Low token.
- **The ledger's owner** is a pid and a start time, so a reused pid keeps no grants. The ledger folder stays closed to confined agents.
- **The window-station entry (T100)** lives as long as the kept agent, as it does today while the node runs.

### Wording this changes in other ADRs (once accepted)

- **T47:** "and on Windows, every confined agent runs in the node, never in the holder" becomes "on Windows the holder starts a
  confined agent with a token the node made from the holder's own and checked before it runs (ADR-0160 Amendment C)".
- **ADR-0093 decision 6 and ADR-0101 decision 7:** as Amendment A changed them, with Windows added.
- **ADR-0050 Amendment D:** the hook grant's job holder is the terminal holder for a kept agent.
- **ADR-0197's build note:** a held confined agent's job is named at random and read by the name in its record.

### Not proved yet

- ~~No confined process ran from a holder in the probe.~~ **Step 0 passed on 2026-12-20** (WHITE, with the person's yes for the
  window-station and desktop entries): a confined `cmd` started this way ran, wrote inside its write set and was refused outside it.
  Every check of decision 2 passed first. Details are in [the review](../reviews/2026-12-20-windows-confined-agent-across-a-node-restart.md#step-0-2026-12-20).
- ~~The holder was started by the probe's node.~~ **Step D passed on 2026-12-21** (WHITE, with the person's yes): two real node
  processes one after the other on one scratch home. The first node's holder kept a confined terminal agent (the job list together
  with the pseudo-console) through the first node's end, and the second node, a new process, took it up still confined; its writes
  inside its folder worked and outside were refused before and after, and its grants were taken back when it ended. The run found
  that the take-up never kept the agent (the node start sets its holder after it takes its agents up); fixed in the same commit.
  Details are in [the review](../reviews/2026-12-20-windows-confined-agent-across-a-node-restart.md#step-d-2026-12-21).
- **Not run yet:** the node's hook grant for a process and job the holder made (the run's kind had no hooks).

### Consequences

- **The code (about 700–900 production lines, a guess):**
  - the link frame and version;
  - the holder's job-first, suspended start with a pulled token and a handle list;
  - `Confinement` split into the grants and a token made from a given primary token;
  - the ledger owner rewrite and the hook record's holder;
  - `confined_as_planned` and the take-up on Windows;
  - the capability.
- **Tests,** each seen failing with its piece removed:
  - a token from the node's own token is refused and the start falls back to the node;
  - the check refuses a wrong restricting SID, a wrong level, other normal groups than the node's, and a process outside its job;
  - a squatted job name is refused;
  - a holder that dies between the creation and `Keep` leaves nothing running;
  - a process nobody resumed is ended after the timeout;
  - the agent's handle table holds only its console or pipe handles;
  - an older holder means the node's own start;
  - the grants survive a node restart and are taken back when the holder ends;
  - a take-up checks out.

  On Windows these run through `Win32_Process.Create`, outside any tool's job.
- **Real run on WHITE,** with a scratch home and `AGORA_WINDOWS_CONFINEMENT=1`: a node stopped as a restart stops keeps its confined
  agent, and the next node takes it up still confined.
- **Docs:** `docs/specs/holder-link.md`, T47, ADR-0050 Amendment D's note, ADR-0197's build note, this ADR's build notes, the
  follow-ups row.
- **A job on pipes at the lowest priority** (ADR-0197, t-11275, 2026-12-20). The pipes plan accepts `BACKGROUND` (still version 1;
  `fixtures/start-step-plan-pipes-background-v1.bin` pins it, one flag bit more than the pipes fixture; never with a terminal's plan): the
  step sets nice 19 and the idle I/O class after the session and the binding to the node, as the fork path does
  (`crates/agora/tests/start_step_piped.rs`).

### Build notes (Amendment C, t-11636 slice 5)

- **Who attests the agent's SID at a take-up (decision 5).** The take-up compares the token with what the node would make now. The
  agent's SID is random per run, so the node cannot make it again. It is accepted only when an ACL ledger in the node's ledger folder
  names it with this holder as its owner (the node wrote that ledger and handed it to the holder before `Keep`), and every entry of that
  ledger is one the node would make for this agent now: a ledger wider than today's plan is refused (agent-249's M1 of the slice 5
  plan). The ACL ledger is written by the node and closed to confined agents; the session ledger's words (`confined_by`, the level)
  stay untrusted, as on Linux. `Everyone`, `Users` and this machine's program readers SID (as the node reads it now) make up the rest of
  the list, and nothing else may be in it. The agent SID's shape (`S-1-5-21-` and four numbers) also fits a user's SID: no ledger is
  ever written for one, and the node's own user and groups (its logon SID among them) are refused by name. This reads decision 5 for a
  value that cannot be made again; it does not decide anew.
- **`#owner` stays the holder across a take-up (decision 4).** "A node that takes the agent up takes its ledger over" means it takes
  over the duty to take the grants back at the agent's end (once its job is proven over by its recorded name), not the `#owner` line.
  A ledger owned by a node would be taken back by the next node's start (`recover_in`) under a live agent.
- **The take-up's order and the endpoint (slice 5b, agent-249's conditions 1 and 3).** Only for the process the session ledger
  recorded (pid, start time, boot), the node reads the agent SID from its token alone, as the check reads it, and makes the agent's
  mesh endpoint again for that SID: the token holds it whether or not the rest checks out, so a failed check leaves the endpoint
  admitting the same SID it admitted before the restart, and the agent is shown as unconfined. The node then looks at the profile a
  launch of the agent gets now (making nothing: no folder, no Git file) and runs decision 5's check on it; the agent keeps a confined
  level only when that check passes for the SID read before and the recorded process is still the one checked. What the session
  ledger says can only narrow the profile: the account through the node's account registry, the Git file only when it is the node's
  own launch file, the program through the launch resolver. The authority for that SID is the check of the process just made; it does
  not stop the node's own user, who can build a restricted token with any SID and could act as the node anyway. A kind the node no
  longer confines (its policy lowered to `off` across the restart) gets no SID read: its endpoint admits none of the kept agent's, so
  that agent is off the mesh until its next restart, which runs unconfined (a lost function, never a wider one).
- **The sweep of the holder's ledgers at a node start (slice 5c, agent-249's M3).** After it takes up what the holder runs, a node
  takes back each ACL ledger the live holder owns whose agent SID no process in the holder's kept jobs holds (each job named in the
  session ledger, its processes' tokens read now). It takes nothing back when any job, process or token cannot be read, when the
  holder lists an agent the node does not take up, or when a kept agent's record names no job. A SID held by no process in a kept job
  is held by none: the agent SID is random per run and only in the token the node made for it, and a kept job allows no breakaway, so
  a child of the agent stays in it. A kept agent whose check failed keeps its job's name in the session ledger, without the word, for
  this sweep. A session reopen does not sweep.
- **Not asked of a running process.** Decision 2's one thread, its job holding only this process, and no impersonating thread are
  checks of a suspended start; a running agent has threads and children, and the process's own token is what is checked.

## Amendment D (Accepted 2026-12-20, t-11636): the Windows confined start takes two link frames, and every handle in them is pushed

Proposed by WHITE/agent-134 while building Amendment C (its slice 1, the platform part, is
`crates/agora-platform/src/winkeep.rs`). agent-249 read the question and asked for this amendment: it departs from Amendment C as
accepted, and it adds holder link frames.

Status: Accepted 2026-12-20 by the maintainer, about 13:15, relayed by agent-224: "evet". Slice 2 (the frames) is built after slice 1
lands, and agent-249 reads each slice.

**What departs from Amendment C.**

- **Decision 6 says "one new frame". It takes two.**
  - The holder's answer must carry the process handle, the job handle, the job's name and (for a terminal) the terminal reference.
  - `Spawned` carries an agent and a pid only, and its golden fixture is published, so it cannot grow.
  - So there is a new request and a new reply. `Keep` is reused as it is.
- **Decision 1 says the holder pulls the token from the node** with `DuplicateHandle` through `winhold::OtherProcess`. Here the node
  pushes it instead, so one rule holds for every handle on the link (below). The node can push: it opens the holder's process by the
  pid and start time the link already checked (T79), with `PROCESS_DUP_HANDLE`, as it opens the holder's token today. It reads the
  start time again through that same handle, the one it duplicates with, so a holder that died and whose pid came back for another
  process is never given a token.

### Decision

1. **Link version 8**, version 7 plus the two frames below. A holder of 1 to 7 answers `Hello(8)` with `Refused(VersionMismatch)`,
   and the node greets it again with 7, as for every version before. A holder not on Windows answers `StartKept` with `NotHere`. A new
   tag on a link below 8 is `Refused(BadRequest)`, and before `Attach` it is `Refused(NotAttached)`.
2. **`StartKept` (tag 21, node to holder):** `mode: u8` (0 terminal, 1 pipes), then the body of `StartAgent` (mode 0) or of
   `StartPipe` (mode 1), then `token: u64`. Answered `SpawnedKept`, or a refusal (the start then never ran).
3. **`SpawnedKept` (tag 78, holder to node):** `agent: text`, `pid: u32`, `process: u64`, `job: u64`, `job_name: text`, and
   `terminal: bytes`: the reference `StartedRef` carries, for mode 0, and empty for mode 1. The agent is "starting" until `Keep`, in
   no list. If the link closes first, or the holder's timeout passes (Amendment C decision 3), the holder ends the unkept start with
   `TerminateJobObject`. That does not wait for the job's last handle: the node may still hold its copy.
   - **Mode 1 (pipes):** the agent's three pipe ends stay the holder's, as for every held adapter. After `Keep` the node reads and
     writes them through `PipeRead`, `PipeWrite` and `PipeData` (11, 12, 72) and takes them over with `AttachPipes`, all unchanged.
4. **`Keep` (tag 20) is unchanged:** the node's word that decision 2's check passed and the hook grant is made. The holder resumes
   the process and answers `Ok`.
5. **Every handle number in a frame names a handle in the receiver's own table, which the sender put there by `DuplicateHandle` into
   the receiver.** No frame carries a number from the sender's own table, nor one the receiver did not get by such a duplicate. So:
   - the node duplicates the token into the holder, and `StartKept` names that copy;
   - the holder duplicates the process and the job into the node (and the two pipe ends of the terminal reference, as `StartedRef`
     does today), and `SpawnedKept` names those copies.
6. **What the receiver checks before it uses a value**, as `TerminalHandle::import` does for a terminal reference:
   - the holder: the token value is a primary token handle in its table, before `CreateProcessAsUserW`;
   - the node: the process value is a process handle (`GetProcessId` answers the `pid` of the frame), and the job value is a job
     handle (its limits can be read). Then decision 2's check runs on those two handles only.
   A value that fails is refused as `Malformed`, and nothing named by it is closed: it may name a handle the receiver holds for
   something else.
   - `Malformed` closes the link, as it does for every frame. The holder then ends the unkept start (decision 3).
   - The duplicates the sender pushed stay in the receiver's table until that process exits. One leaked handle per refused start
     is accepted: only a peer at the node's own trust level (the holder, or the node) can cause it.
7. **Who owns what.**
   - Once a frame is out, its duplicates belong to the receiver. Until the sender knows it went out, a sender that fails closes them
     in the receiver again (`DuplicateHandle` with `DUPLICATE_CLOSE_SOURCE`), as `ExportedTerminal` does, so a frame that never left
     leaves nothing behind.
   - **The holder keeps its own handles,** not the copies it gave: the job (which must outlive the node, since the job ends with its
     last handle) and the process and thread (to resume and to watch). It closes its copy of the token once the process exists.
   - **The node closes its job copy once the agent runs** (Amendment C decision 4), so the job ends with the holder alone. It keeps
     its process copy only until `Keep`, then follows the agent through the holder as for any held agent.
   - **On every refusal or failed `Keep`, the node closes both its copies,** the process and the job.
   - A node that is not the holder holds no handle that keeps the agent alive after `Keep`.
8. **Golden fixtures,** each a new file: `hello-v8`, `start-kept-terminal`, `start-kept-pipes`, `spawned-kept-terminal`,
   `spawned-kept-pipes`. No published fixture changes; `Spawned`'s stays as it is. `docs/specs/holder-link.md` gets a "Kept confined start (Windows, link version 8)" section.

### Threat model

Nothing widens. The holder is the node's user at the node's level, and it could already start any program as that user. A pushed
handle lands in the receiver's table only through a `DuplicateHandle` that the sender's own access allowed. The receiver checks the
kind of every value before it uses it, so a wrong number fails closed. Neither frame reaches the agent: the agent holds no handle of
the link or of either process (Amendment C, threat model).

### Wording

Amendment C decision 6 now says "two new frames (Amendment D)", and decision 1 says "the node duplicates it into the holder
(Amendment D)", changed in the commit that accepted this.

## Note, 2026-12-22 (t-13471): one variable in the step's environment

The step's environment (decision (c), and Amendment A) is empty but for `AGORA_GIVEN_FILES`, and that only when its starter, the node or
the holder, raised its own soft limit on open files. It holds one number, the soft limit the starter was given. The step sets it again
as its last act before the agent's `exec`. The agent's environment is still the plan's alone, so it does not see the variable, and
nothing else of the starter's reaches the step. A step from before this note ignores it.
