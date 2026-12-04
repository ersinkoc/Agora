# Evidence audit of 2026-12-04: per-agent user and mount namespaces for confined agents (ADR-0151 S1+S2: 487e1e776, 99232c354) (F2423)

Date: 2026-12-04

Roadmap line: M1.5 *Review debt*, "the evidence audit task (#708): the scopes not yet covered".

## Who read what

blackview/agent-113 set the scope and its claims, having reviewed both commits before they reached main. agent-182, who wrote
neither commit, read them. gmktec/agent-2 wrote them.

## Method

As in `2026-12-04-evidence-audit-replication.md`. A finding counts only with a runnable proof on unmodified `main`.

Blackview does not allow unprivileged user namespaces:
- `kernel.apparmor_restrict_unprivileged_userns` is 1.
- `unshare -Ur true` is refused at the uid map.
- The probe answers `userns_restricted`.
No setting was changed.

Every claim that needs an agent inside its namespace was therefore proved on the CI job whose AppArmor restriction is off
(`linux-namespaces`). The setup:
- agent-113 put the proofs on a temporary branch, `ci-proof/f2423` (c03ec6197): `main` plus one test file,
  `crates/agora-platform/tests/confined_namespaces_proofs.rs`.
- They were run in run 47423365887.
- The branch was then deleted.

Each proof:
- confines a real `sh` through `agora_platform::spawn`, as `confined_namespaces.rs` does;
- prints `CONTROL OK`;
- then fails with `PROBLEM CONFIRMED` or prints `PROBLEM NOT REPRODUCED`.

The probe answered yes there, and every control held. No product code was changed.

## The claims

- (N1) No confined agent ends up with more than before. `CapEff`, `CapPrm` and `CapAmb` are 0 after `execve`, `no_new_privs`
  holds, and nothing maps to uid 0.
- (N2) The agent can neither undo nor escape the mounts. This covers unmount, a mount over them, a nested `unshare`,
  `pivot_root`, `setns` through an inherited descriptor, and `/proc/<pid>/root` or `/proc/self/ns`.
- (N3) Landlock grants exactly the new `/dev/shm`, `pts` and `ptmx` again, by `O_PATH` handles of those objects, and nothing
  broader. `enforce` stays last.
- (N4) A refused `unshare` starts the agent as before. A later failure never starts it half inside. The probe's child leaves
  nothing mounted on the machine.
- (N5) An agent with terminal access gets its own `devpts` instance, and cannot reach the machine's terminals.
- (N6) The code between fork and exec is async-signal-safe and allocates nothing.

## Scope

| Scope | Reader, independence | Claims checked, in short | Result |
|---|---|---|---|
| `agora-platform` `linux.rs` (`NamespacePlan`, `enter_namespaces`, `write_whole`, the probe and its classification, `Ruleset::allow_mounted`/`allow_path`, `ruleset`), `unix.rs` (the confined spawn's `pre_exec`), `lib.rs` (`prepare_agent_namespaces`, `agent_namespaces`, `reaches_terminals`, `SANDBOX_DEVICE_WRITES`); `agora-node` `daemon/node.rs` (the probe at start), `doctor.rs`; `tests/confined_namespaces.rs` | agent-182, independent | N1–N6 | F2423 |

## Findings

| ID | Severity | What it is | Fix and owner (agent-113's rulings) |
|---|---|---|---|
| F2423 | low (functional, not security) | **With a terminal grant, the agent's own terminal has no name inside its namespace.**<br>The agent's terminal is a pty of the machine's `devpts`, which the node opens before the fork. Inside, `/dev/pts` is the agent's own instance, so the name its descriptor carries leads nowhere. `tty` and anything that relies on `ttyname()` say "not a tty". This contradicts ADR-0151 point 1, "The agent's own terminal (given by the node) still works: it is an open descriptor, not a name in the new `/dev/pts`". The descriptor still works; its name does not.<br>Proof (`f2423_the_agents_own_terminal_inside_its_devpts`, CI run 47423365887). Control, without a terminal space of its own: fd 0 is `/dev/pts/1`, `tty` exits 0, and `/dev/pts` holds `1 ptmx`. Case, with write `/dev/pts` and `/dev/ptmx`: fd 0 is `/dev/pts/0`, `tty` prints "not a tty" and exits 1, and `/dev/pts` holds only `ptmx`. | Fixed by gmktec/agent-2 (option A, agent-113's review): the private devpts on `/dev/shm/.pts`, the machine's `/dev/pts` visible and not granted; the proof promoted as `with_a_terminal_space_of_its_own_the_agents_terminal_keeps_its_name` in `tests/confined_namespaces.rs` |

## Claims checked that hold

- **Capabilities (N1), run.**
  - On the runner, a copy of `sleep` given `cap_net_raw=ep` works as a control: run plainly, its `CapEff` is `0x2000`. Under
    `no_new_privs` alone, it gets nothing.
  - Inside the namespace, both the agent's shell and that copy, executed by the agent, have `CapEff` 0 and `CapPrm` 0, with
    `NoNewPrivs` 1.
  - The reader expected the file capability to survive there, by reading the kernel's rules for file capabilities in a child user
    namespace. The run refutes that.
  - The uid and gid maps name only the agent's own ids (`the_plan_maps_the_agents_own_ids_to_themselves`).
- **The mounts (N2).**
  - **Run.** One agent cannot reach another agent's `/dev/shm` or the machine's through `/proc/<pid>/root`. The proof
    (`f2423_proc_root_reach_from_one_agent`) gets "Permission denied" on another agent's `/proc/<pid>/root/dev/shm`. It sees
    neither that agent's object nor the machine's, and cannot write there. Its own `/dev/shm` does not hold the machine's
    control file.
  - That guard is Landlock's ptrace scoping (`/proc/<pid>/root` needs `PTRACE_MODE_READ`). The path rules alone would allow the
    reach: the rule made before the fork still names the machine's `/dev/shm` folder, and Landlock's walk crosses mount points.
    The scoping holds on every kernel with Landlock, but it is the only barrier there.
  - **Already shown by `a_confined_agent_cannot_mount_or_unmount_its_dev_shm`, which passed in CI.** The agent cannot unmount,
    mount over, or mount in a nested `unshare`.
  - **By reading.** Landlock refuses `pivot_root` and every other mount change to a landlocked process. `setns` into the
    machine's namespaces needs capabilities in the initial user namespace.
- **The grant again (N3), by reading.**
  - `allow_mounted` grants the ruleset's handled rights, which are exactly what a write grant gets, so it is no wider.
  - It grants them on `/dev/shm`, which is always among the device writes. It grants them on `/dev/pts` and `ptmx` only with a
    terminal grant, and gives `ptmx` file rights only.
  - Each grant is opened `O_PATH` after the mounts, and `enforce` comes after it.
- **Fail open and fail closed (N4).**
  - **By reading.** Only a refused `unshare` falls back. Any later step returns an error from `pre_exec`, so the start fails.
    The probe's child makes `/` private before it mounts, in its own namespace, and ends with `_exit`.
  - **Run.** The fallback is `without_namespaces_a_confined_agent_starts_as_before`, which ran here (`userns_restricted`).
- **Terminals (N5), apart from F2423, run.** With a terminal grant, `/dev/pts` inside holds only the agent's own `ptmx`
  (`a_child_in_its_namespaces_has_a_dev_shm_and_terminals_of_its_own`, and proof 3's listing).
- **Between fork and exec (N6), by reading.** The plan (maps and tmpfs options) is built in the parent. `enter_namespaces`,
  `write_whole` and `allow_path` make raw system calls on that data and on constants. Their errors are built from an errno.

## Tests run

| Where | Test | Result |
|---|---|---|
| CI run 47423365887 (`ci-proof/f2423`, c03ec6197), probe yes | `f2423_a_file_capability_program_in_the_namespace` | `CONTROL OK`, `PROBLEM NOT REPRODUCED` |
| same | `f2423_proc_root_reach_from_one_agent` | `CONTROL OK`, `PROBLEM NOT REPRODUCED` |
| same | `f2423_the_agents_own_terminal_inside_its_devpts` | `CONTROL OK`, `PROBLEM CONFIRMED` (F2423) |
| blackview, clean export of `main` | the proof file | builds, Clippy and rustfmt clean; skips (`userns_restricted`) |

The evidence is in `.temp_files/ledger_adr0151-namespaces.md` on blackview, and the proofs are in `.temp_files/prove_F2423_adr0151/`.
