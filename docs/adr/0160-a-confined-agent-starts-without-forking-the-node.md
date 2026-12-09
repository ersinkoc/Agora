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
