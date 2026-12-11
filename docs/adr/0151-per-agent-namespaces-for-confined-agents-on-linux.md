# 0151. Per-agent namespaces for confined agents on Linux: a private /dev/shm and terminal space
Status: Accepted, option (a)
Date: 2026-12-04
Accepted: 2026-12-04, option (a) with the opt-in Ubuntu root step, by the maintainer directly to agent-113.
Proposed by gmktec/agent-2 at agent-113's request (follow-ups "`/dev/shm` is shared between confined agents" and "A private terminal
space per confined agent", G014 option B). It changes how a confined agent is started on Linux and asks the owner for a one-time root
step on Ubuntu, so it waits for the maintainer's decision. Nothing here may be built before then.

Builds on ADR-0047 (confinement: Landlock on Linux) and G014 (the device files a confined agent may use,
`agora_platform::SANDBOX_DEVICE_WRITES`). It changes no published message.

## Context

Linux confinement is Landlock alone: rules applied in the child before it runs the agent. There is no mount or user namespace. Two
holes remain that Landlock cannot close, because its rules are paths and these resources are shared under one path:

- **`/dev/shm`** (POSIX shared memory) is writable to every confined agent, since Chromium (Playwright), Python's `multiprocessing`
  and others fail without it. Its names are flat (`/dev/shm/<name>`, no slash), so no folder of its own can be given to one agent.
  One confined agent can read or replace another's shared-memory objects (threat model T99, `agora doctor` line
  `confined-shared-shm`).
- **Terminals:** a program that makes terminals of its own (`tmux`, `script`, `expect`) needs `sandbox.write = /dev/pts`, which
  opens every terminal of the user, to read and write, to every confined agent.

Both close with a mount namespace per confined agent holding a tmpfs on `/dev/shm` and a `devpts` instance of its own
(`newinstance`, its own `/dev/ptmx`). An unprivileged process gets a mount namespace only inside a user namespace of its own.

Measured on gmktec (Ubuntu 26.04, kernel 7.0, 2026-12-04): `kernel.unprivileged_userns_clone = 1` but
`kernel.apparmor_restrict_unprivileged_userns = 1`, and `unshare -Urm` fails at "write failed /proc/self/uid_map: Operation not
permitted". Ubuntu 24.04 and later restrict unprivileged user namespaces by default: a program gets one only under an AppArmor profile
that allows `userns`. Debian, Fedora and Arch allow them by default.

## Decision (proposed)

1. **The namespace.** On Linux, before Landlock, the confined child calls `unshare(CLONE_NEWUSER | CLONE_NEWNS)`, maps its own uid
   and gid to themselves (no root inside, so setuid programs gain nothing and execve drops the namespace's capabilities), makes `/`
   recursively private (nothing it mounts reaches the user's namespace), mounts a tmpfs on `/dev/shm` (mode 1777, size
   `min(1 GiB, RAM / 4)`) and, when the agent may make terminals, a `devpts` instance with `newinstance,ptmxmode=0666` on
   `/dev/pts`, with `/dev/ptmx` bound to its `ptmx`. Then Landlock as today. The agent's own terminal (given by the node) still works:
   it is an open descriptor, not a name in the new `/dev/pts`.
2. **What it changes for the agent.** Its `/dev/shm` holds only what it and its children make; its `/dev/pts` holds only terminals
   it made. `sandbox.write = /dev/pts` then opens only its own terminal space, and the doctor line about reopening every terminal
   goes away where the namespace is in use. Lost inside the agent: setuid and file-capability programs (`sudo`, `ping`), and
   shared memory with a process outside the agent (rare today: PipeWire and Wayland use memfd, X11 MIT-SHM uses SysV memory, not
   `/dev/shm`). Nested containers (rootless podman) still work, up to the kernel's nesting limit.
3. **A probe at node start, and a fallback to today.** The node forks a throwaway child that tries the namespace and both mounts, and
   records the answer (`yes`, or why not: `userns_restricted` by AppArmor, `userns_disabled`, `max_user_namespaces`, `mount_refused`).
   With `yes` every confined agent gets the namespace. Otherwise agents start as today (shared `/dev/shm`, `/dev/pts` only by the
   owner's opt-in): **fail open to today's behaviour, never closed**, since refusing confined starts would leave the owner without
   confinement at all. `agora doctor` and the machine's card say which applies and why.
4. **Ubuntu: a one-time root step, stated honestly.** `sudo agora confinement enable-namespaces` (Linux only) writes one AppArmor profile,
   `/etc/apparmor.d/agora`, for the installed `agora` binary's path, with `userns,` and nothing else (`flags=(unconfined)`, as
   Ubuntu's own profiles for browsers do), and loads it (`apparmor_parser -r`). What it changes on the system: that one file and the
   loaded profile; every other program keeps the restriction. It names the binary by path, so after `agora update` moves the binary
   the command must run again (the doctor says so). `sudo agora confinement disable-namespaces` removes the file and unloads it. The
   node never runs `sudo` itself and never asks for a password.
5. **Testing.** Unit tests in `crates/agora-platform/src/linux.rs` for the probe's outcomes. Real confined children
   (`crates/agora-platform/tests/confined_namespaces.rs`): two confined agents, one makes `/dev/shm/agora-test-*` and a terminal pair,
   the other sees neither, and both see their own; skipped with a printed reason where the probe says no. Our Ubuntu machines can run
   them only after step 4. So they also run in CI on a distribution that allows user namespaces (a Debian or Fedora container job,
   started by hand like the other jobs), and on one of our machines after step 4.

## Options

- (a) Approve as proposed (recommended): closes both holes where the system allows it, changes nothing where it does not, and the
  root step is opt-in and reversible.
- (b) Approve without decision 4: namespaces only where the distribution already allows them (not stock Ubuntu).
- (c) Keep today's behaviour and the documented residual (T99, sandbox recipes, the doctor line).

## Consequences

Platform code in `linux.rs` only (the probe, the child's setup before Landlock), a doctor line and card text, the Linux-only
`agora confinement` command with its AppArmor profile, the tests above, a CI job, and the threat model and sandbox recipes updated
to say where the namespace applies.

## Build notes

- S1 (487e1e776) and S2 (99232c354): the probe (`agora_platform::probe_agent_namespaces`, once at node start) and the start path in
  `unix.rs`. The agent's own uid and gid map to themselves, never to 0, so `execve` leaves it no capability; `no_new_privs` stays set.
  The namespace is entered before the parent-death signal and long before Landlock; the new `/dev/shm`, `/dev/pts` and `/dev/ptmx` are
  granted again right before `enforce()`, which stays last and then refuses the agent every mount, unmount and `pivot_root`. A
  refused `unshare` starts the agent as before; a later step failing ends the start. The machine's card is not built (it needs a
  schema field); `agora doctor` says which applies. CI's hand-dispatched `linux-namespaces` job runs the namespace tests with
  Ubuntu's restriction switched off on the runner (first green: run 47422335666).
- Nested namespaces: an agent inside its user namespace may make more namespaces of its own (a network namespace, for one). They are
  children of its namespace and own nothing of the machine's, and Landlock still holds in them (no mount anywhere). Seccomp is not part
  of this decision; what a nested namespace adds to the kernel's attack surface is the residual it always is for unprivileged user
  namespaces.
- S3: decision 4's profile is written only for a root-owned install. The profile attaches `userns` to a path, so a program its user
  owns (Agora's usual `~/.local/bin/agora`) would hand user namespaces to anything that user's processes put there, which is what
  Ubuntu's restriction exists to prevent. `enable-namespaces` refuses (`program_writable`) unless the program and every folder above it
  are root's and closed to group and others, with no link in the path, and says how to install a root-owned copy; `agora doctor` warns
  when a profiled program later becomes writable by others, or an update moved it.
- F2426 and F2427 (agent-182's audit of S3) change how the profile is handled.
  - Pattern characters. AppArmor reads `*`, `?`, `[ ]`, `{ }` and `@{VAR}` in a quoted attachment as a pattern, so a program path
    holding one gets no profile (`bad_program`). Otherwise the profile would attach to every matching program, while the root-owned
    check saw only the literal path.
  - What counts as Agora's file. A file is Agora's only when it is, byte for byte, the profile the command writes for the program it
    names. `disable-namespaces` removes, and the doctor reads, only such a file. `enable-namespaces` refuses (`profile_exists`) to
    replace any other file under that name, since it may be a profile that confines the program. An earlier version could have written
    a profile for a pattern path. Only root could make such a path. That profile no longer counts as Agora's, so its owner removes
    `/etc/apparmor.d/agora` by hand (`sudo apparmor_parser -R /etc/apparmor.d/agora`, then delete the file).
  - A refused load. The file being replaced stays as `.agora.prev` until the new profile loads. If the parser refuses the new one, the
    previous file is put back, or the new one removed when there was none, so the folder holds what the kernel still has loaded.
  - A failed write removes its `.agora.part`.
  - `apparmor_parser` runs with none of the caller's environment: only the system's `PATH` and `LANG=C`.
- F2423 (agent-182's audit): with a terminal grant, a `devpts` mounted on `/dev/pts` hid the name of the agent's own terminal (a pty of
  the machine's `devpts`), so `tty` and `ttyname` failed. The private `devpts` was then mounted on a folder of the agent's private
  `/dev/shm` (until t-4050, below) (`/dev/shm/.pts`, `/dev/ptmx` bound to its `ptmx`), and the machine's `/dev/pts` stays visible. Such
  an agent's rules are made without the grants that reach `/dev/pts`: a private pty and a machine's pty share their device numbers
  (every `devpts` numbers from 0 under the same major) and glibc names a pty `/dev/pts/N` wherever its `devpts` is, so a grant there
  would let a name meant for a private pty open another terminal of the user. Only the agent's own terminal is given, by its
  descriptor. New terminals come from `openpty`/`forkpty` (glibc 2.29 and later open the slave from the master, by no name: tmux,
  `script`, Python, node-pty). Residual: a program that opens a new pty's slave by its name (`posix_openpt`, `ptsname`, then `open`) is
  refused (`EACCES`), never given another terminal. A refused `unshare` starts such an agent without namespaces and without the
  terminal grant. On kernel 7.0, the only one measured, that does not hold (t-2100, below): `TIOCGPTPEER` on a master opened through
  the bound `/dev/ptmx` answers `ENODEV`, so `openpty` falls back to the slave's name and is refused.
- t-2100 (2026-12-07, gmktec-ubuntu: stock Ubuntu, kernel 7.0.0-44, glibc 2.43, `apparmor_restrict_unprivileged_userns` 1). The person
  installed a root-owned copy as `/usr/libexec/agora-step/agora` and ran
  `sudo /usr/libexec/agora-step/agora confinement enable-namespaces`. Then
  `scripts/e2e-confined-namespaces.sh /usr/libexec/agora-step/agora expect-yes`, with no sudo: the node gives confined agents
  namespaces; A's `/dev/shm` starts empty, B and the machine do not see A's object; no capability, `no_new_privs`, mount refused; the
  agent's own terminal keeps its name with and without a terminal grant; the doctor's line; the private `devpts` on `/dev/shm/.pts`;
  another terminal of the machine refused. One check fails: an agent with a terminal space of its own cannot make a terminal
  (`os.openpty()` answers `EACCES`). In that agent `open("/dev/ptmx")`, `posix_openpt`, `grantpt` and `unlockpt` succeed and `ptsname`
  says `/dev/pts/2`, but `ioctl(TIOCGPTPEER)` answers `ENODEV`; glibc then opens the slave by its name, a pty of the machine's `devpts`
  there, which Landlock refuses. Opening `/dev/shm/.pts/ptmx` itself works, but programs open `/dev/ptmx`. The likely cause, from the
  kernel's `devpts_mntget` (read, not yet traced on this kernel): it finds the master's `devpts` from the path the master was opened
  by, walks a single-file bind mount (`/dev/ptmx`) up to the folder holding it and looks up `pts` there, which is the machine's
  `/dev/pts`, not the private one. A second check, by hand, of two confined probe agents of a node run from that program: each had its
  own user and mount namespace, saw only its own `/dev/shm` object, and kept its terminal's name. The fix is follow-ups' "A confined
  agent with a terminal space of its own cannot make a terminal" (a platform fix, agent-22, t-4050).
- t-4050 (2026-12-07, agent-22; agora-ac's design review D1–D6): measured in a plain user and mount namespace under the root-owned
  program, without Landlock: with the private `devpts` on `/dev/shm/.pts` and `/dev/ptmx` bound to its `ptmx`, `TIOCGPTPEER` on
  `/dev/ptmx` answers `ENODEV` and on `/dev/shm/.pts/ptmx` works; with the private `devpts` on `/dev/pts` and no bind, `/dev/ptmx`
  opens the private instance and `TIOCGPTPEER` works, but the node's terminal loses its name (F2423). So the private `devpts` is
  mounted on `/dev/pts` again (point 1 as written, `max=64` so one agent cannot use up the machine's `kernel.pty.max`, no bind), and
  the agent's own terminal is made in it: right after the namespaces and before `setsid`, the child (or the start step) opens
  `/dev/ptmx`, takes the slave by `TIOCGPTPEER`, gives it the size of the node's terminal, puts it on 0, 1 and 2 and sends the master
  to the node on a socket (one byte, the master attached). Where `unshare` was refused it sends a byte that says so instead, and the
  node's own pair stays; the node never infers either from silence. The node takes exactly one such message with one descriptor that
  must be a pty's master (refused otherwise, every descriptor closed) and closes its own pair. Through the start step the byte follows
  the acceptance on the step's socket. Landlock grants the private `/dev/pts` and `/dev/ptmx`; the machine's `/dev/pts` is hidden and
  never granted. The node's probe also makes a terminal there, so a kernel where `/dev/ptmx` does not reach the private instance gets
  no namespaces rather than agents without a terminal.

## Amendment A (Accepted, 2026-12-11): the window says when one root step is left after an update

Status of this amendment: **Accepted** by the maintainer on 2026-12-11, with its schema; proposed by gmktec/agent-42 for t-6046, with agent-224's answers to the design note (2026-12-11). It adds
fields to published messages, so it waits for the maintainer's decision. Nothing here may be built before then.

### Context

On a machine with the root step (decision 4), the login services run the root-owned copy the profile names
(`/usr/libexec/agora-step/agora` on gmktec), while `agora update` replaces the person's own copy (`~/.local/bin/agora`). The services
keep running the old version until someone runs one install as administrator and restarts them. In the 0.3.66 rollout (2026-12-11)
gmktec stayed on 0.3.65 that way until the maintainer ran the install by hand.

Since t-6046 step a, `agora update` ends with exactly that install line and the restart command. It says so only when a registered
login service runs the profile's root copy, and leaves out the install once that copy is the new version. Nobody may be at that
terminal, though: the update can come from the window or from an agent. The window knows the node's `build` and `binary`, but not that
a newer build waits for this step. Follow-ups' "The window does not say when namespace mode ended…" (t-5130) owes a field of the same
kind.

### Decision

1. **The update leaves a note.** When `agora update` prints the install line, it also writes `<home>/update/root-step.json`: owner-only,
   written atomically, `{ "build": "<the version installed>", "command": "<the exact install line>" }`. A later update replaces it.
2. **The node reports it, and only while it holds.** At each start and resync the node reads the note.
   - The note holds while the node's own running build is not the note's build. If the node already runs that build, the step was
     taken (and the restart done), and the node removes the note.
   - A note that cannot be read, or holds more than 4 KiB, or a build or command with a control character, is ignored and logged.
     It is never shown.
   - The command is never free text (agent-224's review, 2026-12-11): the owner pastes it into a root shell. It is kept only as exactly
     `sudo install -o root -g root -m 0755 <path> /usr/libexec/agora-step/agora` (`agora_protocol::ROOT_STEP_PROGRAM`, so it can
     overwrite nothing else as root), the first path absolute and ending in `/agora`, both of `[A-Za-z0-9._/-]` with no empty, `.` or
     `..` part, and the build only of `[A-Za-z0-9.+-]` (`agora_protocol::root_step_kept`). A root copy at another path still gets
     `agora update`'s lines, but no window notice: never show a root command whose target is not pinned. The node also requires the
     second path to be the program the namespaces profile names. The hub and the window check the pattern again and show nothing on a
     mismatch.
3. **Schema** (append-only; needs the maintainer's explicit OK):
   - `NodeOnline`: `string root_step_build = 13;` and `string root_step_command = 14;`. Both are empty when no step is left, or from
     an older node.
   - `NodeSnapshot`: the same two, as 32 and 33: this node's latest start, the owner's full snapshot only. (30 and 31, as first
     written, went to `display_name` and `cert_ends_at_ms` before this step was built.)
   - Like `binary`, the command names the machine's folders, so only the owner's full window receives it. The hub clears both for every
     other window, an owner's device limited to some projects too. No new command, capability or error code: a window that does not
     know the fields shows nothing new.
4. **The window.** While `root_step_build` is set, the machine's card and the Machines page's update line say "One step left on
   <machine>: run this as administrator" with the command in a copy box. The card adds that the local service needs a restart
   afterwards. The line goes away when the node announces itself running that build. The window runs nothing.
5. **What stays.** The node still never runs `sudo` itself and never asks for a password (decision 4). `agora doctor`'s lines are
   unchanged. A self-restart of the services after the install (the supervisor sees its program file replaced) and an opt-in sudoers
   rule are out of scope. The first is a follow-up for its own ADR; the second widens what the account may do as root.

### Consequences

- An update started from the window, or by an agent, on a machine with the root step tells the owner what is left, on that machine's
  card, until it is done.
- The note is the node's own file in its home. A confined agent is not given that folder (ADR-0047). The fields carry only a version
  and the install line `agora update` already printed.

### Steps

- b1: this amendment, then the schema (fixtures, protocol.md, the hub's clearing for non-owners).
- b2: `agora update` writes the note; the node reads, reports and removes it. Tests use a scratch home.
- b3: the window: the card and the Machines line with the copy box, screenshots in both themes.
