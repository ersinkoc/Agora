# Evidence audit: a confined agent and other processes' environment on Linux (t-4668)

Date: 2026-12-09. Baseline: `fb2f689c9`. Roadmap: M1.5, review debt. Machine: blackview, Linux 7.0.0, Landlock ABI 8, Yama
`ptrace_scope` 1. This is the Linux half of t-4668, sibling of macOS finding F1802
([the macOS record](2026-12-09-evidence-audit-macos-confinement.md)). white/agent-92 measures Windows.

## Question

On macOS a confined agent reads the environment and arguments of every process of its user (F1802). That includes the login
[ADR-0084](../adr/0084-a-confined-agent-gets-its-login-from-a-secret-the-node-holds.md) hands another kind in its environment, and the
node's own environment.

Can an agent the node confines on Linux (Landlock, `sandbox = worktree`) read these?
- `/proc/<pid>/environ`;
- `/proc/<pid>/task/<tid>/environ`;
- `/proc/<pid>/cmdline`.

The targets were:
- another confined agent;
- an agent of a kind that is not confined;
- the node.

## Method

- **The node's real start path.** Every agent started through `Supervisor::start`, with the policy file read by `read_policy`, as in
  `crates/agora-node/tests/credentials.rs`. The run uses a disposable data folder and secret store below the test's target folder.
- **Canaries only.** The logins are made-up strings in that store, handed out by `credentials.<kind>`. No real node, hub, agent or
  account was used.
- **Kinds.** Each kind is `/bin/sh -c <script>`:
  - `crr`, the reader, confined, with its own login;
  - `crv`, the victim, confined, with its login `CRV_TOKEN`;
  - `cru`, a victim of a kind with no `sandbox.kind` line (not confined), with its login;
  - `cro`, the same reader as `crr`, not confined (the negative control).
- **The node.** The test process is the node, since the supervisor runs in it. Its environment holds no canary, because
  `/proc/<pid>/environ` shows only the environment the process was started with. So the node also has a stand-in: a process outside
  every sandbox, started with `T4668_NODE_CANARY` in its environment. Both were read.
- **Each victim proves its state.** It writes outside its worktree, or is refused, to show whether it is confined. Its arguments carry
  the word `t4668-arg-canary`.
- **Live targets.** Each target was checked to still be running after the reads, so a refusal is not a process that ended.
- **Evidence.** The proof is the test `.temp_files/t4668/evidence_f2464_proc.rs` on blackview (ignored folder), run in an export of the
  baseline with its own target folder:
  `cargo test -p agora-node --test evidence_f2464_proc -- --nocapture`.

## Result

**Closed for the environment. Open for arguments, by the kernel's design.** No finding: F2464 stays unused.

| Read by the confined agent | Another confined agent | An unconfined agent | The node, its stand-in |
| --- | --- | --- | --- |
| `environ`, `task/<tid>/environ` | refused, `EACCES` | refused, `EACCES` | refused, `EACCES` |
| `cmdline` | readable | readable | readable |
| `maps` | refused, `EACCES` | refused, `EACCES` | refused, `EACCES` |

Controls, in every run:
- **Precondition.** Unconfined, the test read every target's canary in its `environ` and its word in its `cmdline`.
- **Same domain.** The confined reader read its own `environ`, its login included, and that of a child it started.
- **Negative control.** The unconfined reader `cro` read the victim's login, the node stand-in's canary and both `maps`.
- **Confinement.** The reader and the victim were confined (their write outside was refused). The unconfined kinds were not.
- **Live targets.** Every target was still running after the reads.

Four runs, two in each mode below, all with the same outcome:

- **Without namespaces** (`agent_namespaces()` never prepared: the fallback). Run 1 output, `environ` and `cmdline` lines:

```
precondition victim (pid 3006263): unconfined environ canary true, cmdline canary true
precondition node (pid 3006245): unconfined environ canary true, cmdline canary true
namespaces: not prepared (Unavailable); reader confined, victim confined, open open, open reader open
unconfined reader -> victim environ: rc 0, canary true; -> node environ: rc 0, canary true
confined reader -> victim environ: rc 2, canary absent, err "/bin/sh: 1: cannot open /proc/3006263/environ: Permission denied"
confined reader -> victim cmdline: rc 0, canary FOUND, err ""
confined reader -> open environ: rc 2, canary absent, err "/bin/sh: 1: cannot open /proc/3006285/environ: Permission denied"
confined reader -> node environ: rc 2, canary absent, err "/bin/sh: 1: cannot open /proc/3006245/environ: Permission denied"
confined reader -> node cmdline: rc 0, canary FOUND, err ""
confined reader -> test environ: rc 2, canary absent, err "/bin/sh: 1: cannot open /proc/3006236/environ: Permission denied"
targets alive after the reads: true
CONTROL OK
EXPECTED: a confined agent cannot read another agent's or the node's environ
ACTUAL:   refused for every target
PROBLEM NOT REPRODUCED
```

- **With `prepare_agent_namespaces()`.** On blackview the probe answers `UsernsRestricted` (stock Ubuntu's AppArmor restriction), so
  the agents again started without a namespace of their own. The output was the same.

### Why

- `/proc/<pid>/environ` and `maps` are opened through `mm_access(..., PTRACE_MODE_READ_FSCREDS)` (`fs/proc/base.c`), so the ptrace
  access check decides. Landlock's ptrace rule refuses that check unless the target is in the reader's domain or a domain nested in it
  ([kernel documentation, "Ptrace restrictions"](https://docs.kernel.org/userspace-api/landlock.html#ptrace-restrictions)). The rule
  comes with any Landlock domain (ABI 1, Linux 5.13), not with the ABI 6 scopes.
- Each agent the node starts restricts itself on its own, so it gets a domain of its own. Two agents' domains are siblings, never
  nested, and the node and unconfined agents have no domain.
- Yama does not decide here. `ptrace_scope` 1 governs only attaching (`PTRACE_MODE_ATTACH`), and the unconfined reader read the same
  files.
- `/proc/<pid>/cmdline` makes no ptrace check (`proc_pid_cmdline_read` takes the target's memory with `get_task_mm`). Any process can
  read it, whatever its domain, as `ps` shows every user on the machine. When a program rewrote its arguments, the kernel stops at
  their end (`get_mm_proctitle`) and does not run on into the environment. That is read from the kernel source, not measured.

### What that means

- **Logins (T29).** A login ADR-0084 hands a confined agent is out of every other confined agent's reach on Linux. An agent of a kind
  that is not confined still reads it, like any process of the user outside confinement. The scrub from other kinds' environments
  stays the layer against an agent outside confinement.
- **Arguments.** Arguments stay readable, from every agent. The node never puts a login in an argument (ADR-0084; asserted by
  `a_kind_gets_its_listed_secret_and_no_other_kind_does`), and `agora node secret` takes its value from standard input. What the
  node does put there, read from the manifests and the launch code, not measured:
  - a kind's flags and paths, such as `--mcp-config` with the config file's path;
  - a resumed session's id (`claude --resume <id>`);
  - on the node's own resume, its fixed resume sentence (ADR-0060 Amendment A).

  A first prompt is typed into the terminal, not passed as an argument. Closing arguments would need a `/proc` of the agent's own (a
  PID namespace, or `hidepid`). That is an architecture change, not a fix, and no login travels there.
- **Memory (T16).** T16's residual said a confined agent "could still read the node's memory" unless Yama or the node's dumpable flag
  stopped it. Measured here, Landlock's rule refuses the read mode across domains: the node's `maps` was refused. Opening the node's
  `mem` was refused too, but Yama refuses that open to the unconfined reader as well, so that refusal does not show Landlock's part.
  Reading another process's memory (`/proc/<pid>/mem`, `process_vm_readv`, `ptrace`) goes through the same check in attach mode, so
  the same rule refuses it to a confined agent whatever Yama says. That is read from the kernel source, not measured apart from
  Yama. T16 now says so.
- **ADR-0162 (option b).** On Linux the confined neighbour it guards against cannot read the environment. It still helps against an
  unconfined process of the user, and keeps one start path on every system.

## Regression test

`a_confined_agent_cannot_read_another_agents_login_or_the_nodes_environment` in `crates/agora-node/tests/credentials.rs` (Linux only):
- a confined reader is refused the environment of a confined agent holding its login, and of a stand-in for the node;
- its own environment stays readable;
- the same reader in a kind that is not confined reads both (the negative control: the assertions see a read when there is one).

To show that the test can fail, it was run once with the reader's `sandbox.kind` line removed. It failed at its first confined
assertion (see Validation).

## Boundaries

- **Agent namespaces (ADR-0151) were not entered on blackview** (`UsernsRestricted`). In that mode the agent enters its user namespace
  first and restricts itself with Landlock after it (`enter_namespaces`: "it must run before Landlock"), so the same rule should apply.
  That is not measured. The regression test does not prepare namespaces either, so it runs the fallback everywhere, CI included.
  Measuring it needs a machine where the probe says `Yes`, with the proof run under `T4668_NS=1`.
- Only `sh` started as an L1 process agent was used. Adapter agents (L2/L3) carry the agent in the adapter process, which is confined
  the same way (T8), but they were not run.
- Kernels without Landlock start no confined agent (`agent.sandbox_unavailable`), so they have nothing to measure.

## Validation

- The proof: `PROBLEM NOT REPRODUCED`, exit 0, with `CONTROL OK`. Two runs without namespaces and two with
  `prepare_agent_namespaces()`, which answered `UsernsRestricted`.
- An invalid first run is not counted. A redirection order in the harness made the shell fail before it created the error files.
- The regression test, `cargo test -p agora-node --test credentials -- --exact
  a_confined_agent_cannot_read_another_agents_login_or_the_nodes_environment`: ok in 3 of 3 runs. The whole `credentials` suite: 12
  passed.
- The same test with the reader's `sandbox.kind.crp` line removed: FAILED, as it should, at
  `the confined agent read the victim's environment` (`left: "0"`). The file was then put back byte for byte (`cmp`).
- `cargo clippy -p agora-node --tests -- -D warnings`: clean. `rustfmt --check` on the test file: clean.
- Regated on 0.3.63's main (`6e1125f58`) plus this test, then pushed as `ef1b2ad1c` onto `369f7bf77`, whose commits in between touch
  neither the test nor the platform or supervisor code: the regression test was ok 3 of 3 again, the
  `credentials` suite had 12 passed, and `cargo clippy --workspace --all-targets -- -D warnings` was clean.
- `scripts/check-docs.sh` passed on both commits.
