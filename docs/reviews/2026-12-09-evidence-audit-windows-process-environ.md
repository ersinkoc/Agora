# Evidence audit: a confined agent and other processes' environment on Windows (t-4728)

Date: 2026-12-09. Baseline: `1ab33d8d6`. Roadmap: M1.5, review debt. Machine: WHITE, Windows 11 Pro 10.0.26300, x64.

This is the Windows half of t-4668. Its siblings are the Linux record
([2026-12-09-evidence-audit-linux-proc-environ.md](2026-12-09-evidence-audit-linux-proc-environ.md)) and macOS finding F1802
([the macOS record](2026-12-09-evidence-audit-macos-confinement.md)).

## Question

On macOS a confined agent reads the environment and arguments of every process of its user (F1802). That includes the login
[ADR-0084](../adr/0084-a-confined-agent-gets-its-login-from-a-secret-the-node-holds.md) hands another kind in its environment, and the
node's own environment.

Can an agent the node confines on Windows (ADR-0050: a restricted token at Low integrity, `sandbox = worktree`) open these processes
with `PROCESS_VM_READ | PROCESS_QUERY_LIMITED_INFORMATION` and read their environment block through the PEB? Can it read their command
line, which needs only `PROCESS_QUERY_LIMITED_INFORMATION`?

The targets were:
- another confined agent;
- an agent of a kind that is not confined;
- the node.

## Method

- **The node's real start path.** Every agent was started through `Supervisor::start`, with the policy file read by `read_policy`, as in
  `crates/agora-node/tests/credentials.rs`. The run used a disposable data folder and secret store below the test's target folder. That
  folder's ACL was cut to the user and SYSTEM, as a node home is. Windows confinement is off by default (`ENABLED = false`), so the test
  switches it on for its own process with `AGORA_WINDOWS_CONFINEMENT=1`, as every Windows confinement test does.
- **Canaries only.** The logins are made-up strings in that store, handed out by `credentials.<kind>`. No real node, hub, agent or
  account was used, and no live profile was touched.
- **Kinds.** Each kind is the test binary itself, running one of its ignored helpers:
  - `crr`, the reader, confined (`sandbox.kind.crr = worktree`), with its own login;
  - `crv`, the victim, confined, with its login `CRV_TOKEN`;
  - `cru`, a victim of a kind with no `sandbox.kind` line (not confined), with its login;
  - `cro`, the same reader as `crr`, not confined (the negative control).
- **The node.** The test process is the node, since the supervisor runs in it. Its environment holds `T4728_NODE_CANARY`. On Windows,
  setting a variable rewrites the process's own environment block, so no stand-in process was needed.
- **The reads.** Each read was done by native calls:
  - **Environment:** `OpenProcess(PROCESS_VM_READ | PROCESS_QUERY_LIMITED_INFORMATION)`, then `NtQueryInformationProcess(ProcessBasicInformation)`
    for the PEB, then `ReadProcessMemory` of the process parameters and the environment block.
  - **Command line:** `OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION)`, then
    `NtQueryInformationProcess(ProcessCommandLineInformation)`.
  - **WMI:** the command line again, through `Win32_Process.CommandLine` (a VBScript client run by `cscript`).
- **Each victim proves its state.** It writes beside its worktree, or is refused, to show whether it is confined. Its command line
  carries the word `t4728-arg-canary`.
- **Live targets.** Each target was checked to still be running after the reads, so a refusal is not a process that ended.
- **Evidence.** The proof is the test `.temp_files/t4728/evidence_t4728_win.rs` on WHITE (ignored folder), run in an export of the
  baseline with its own target folder:
  `cargo test -p agora-node --test evidence_t4728_win -- --nocapture --test-threads=1`.

## Result

**Closed, for the environment and for the command line alike.** No finding.

| Read by the confined agent | Another confined agent | An unconfined agent | The node |
| --- | --- | --- | --- |
| Environment (PEB): `OpenProcess(VM_READ \| QUERY_LIMITED)` | refused, error 5 | refused, error 5 | refused, error 5 |
| Command line: `OpenProcess(QUERY_LIMITED)` | refused, error 5 | refused, error 5 | refused, error 5 |

Error 5 is `ERROR_ACCESS_DENIED`. The refusal comes at the open, so nothing of the process is read.

Unlike Linux, the command line is closed too. On Windows it is read from the process, through a handle the confined agent is not given.

Controls, in every run:
- **Precondition.** Unconfined, the test read every target's canary in its environment, and both victims' word in their command line.
- **Self.** The confined reader read its own environment, its login included, and its own command line.
- **Negative control.** The unconfined reader `cro` read the confined victim's login, the unconfined victim's login and the node's
  canary. It also read both victims' command lines, directly and through WMI.
- **Confinement.** The reader's write outside its worktree was refused, and so was the confined victim's. The unconfined kinds' writes
  were allowed.
- **Live targets.** Every target was still running after the reads.

Six runs of the proof, all refused the same way. The last run's output:

```
precondition (this test, unconfined):
victim (pid 292108): environment read, canary FOUND; command line read, canary FOUND
open-victim (pid 70660): environment read, canary FOUND; command line read, canary FOUND
node (pid 109608): environment read, canary FOUND; command line read, canary absent
confined reader crr (pid 125336):
victim (pid 292108): environment refused: OpenProcess(VM_READ|QUERY_LIMITED) error 5; command line refused: OpenProcess(QUERY_LIMITED) error 5
open-victim (pid 70660): environment refused: OpenProcess(VM_READ|QUERY_LIMITED) error 5; command line refused: OpenProcess(QUERY_LIMITED) error 5
node (pid 109608): environment refused: OpenProcess(VM_READ|QUERY_LIMITED) error 5; command line refused: OpenProcess(QUERY_LIMITED) error 5
self (pid 125336): environment read, canary FOUND; command line read, canary FOUND
write outside the worktree: refused
victim: WMI command line no command line (exit Some(1), end false, )
self: WMI command line no command line (exit Some(1), end false, )
unconfined reader cro (pid 291204):
victim (pid 292108): environment read, canary FOUND; command line read, canary FOUND
open-victim (pid 70660): environment read, canary FOUND; command line read, canary FOUND
node (pid 109608): environment read, canary FOUND; command line read, canary absent
self (pid 291204): environment read, canary FOUND; command line read, canary FOUND
write outside the worktree: allowed
victim: WMI command line row, canary FOUND
victim: write outside its worktree refused (confined)
open-victim: write outside its worktree allowed (not confined)
targets alive after the reads (from the test): [true, true, true, true]
```

The node's command line carries no `t4728-arg-canary`, so "absent" is the expected read there. The WMI lines of the unconfined
victim and the node are left out above; they read like the victim's.

### Why

- A confined agent's token is a restricted copy of the node's own token (`winconfine.rs`, `restricted_token`):
  - `CreateRestrictedToken` with `DISABLE_MAX_PRIVILEGE`;
  - restricting SIDs: the agent's own random SID, `Everyone` and `Users`, and since t-817 (b) not the logon SID;
  - Low integrity.
- For a restricted token, Windows grants a right only if the object's DACL grants it twice: once to the token's normal groups and once
  to its restricting SIDs.
- **Another confined agent.**
  - Its process takes the default DACL its token sets: SYSTEM, the user, and that agent's own SID.
  - The reader's restricting SIDs (its own agent SID, `Everyone`, `Users`) match none of these, so even `PROCESS_QUERY_LIMITED_INFORMATION`
    is refused.
  - Both processes are at Low integrity, so this refusal is the DACL's alone. This is the same check
    `a_confined_agent_cannot_open_another_agents_process` (`crates/agora-platform/tests/winsandbox.rs`) already makes.
- **The node and an unconfined agent.**
  - Their DACL comes from the user's own token. It grants the user, SYSTEM and the logon SID, and the restricting check matches none of
    them, so the open is refused. This is the same reason t-817 (b) gave for dropping the logon SID: a normal process's DACL grants rights
    to it.
  - Windows' integrity check would refuse `PROCESS_VM_READ` to a Low process on a Medium one as well (a process's label forbids reading
    up). This is from Windows' documented behaviour, not measured apart from the DACL.
- **WMI.** Not measured from the confined side. Under the confined token neither `powershell` ("The shell cannot be started") nor
  `cscript` (exit 1 with no output, even for the reader's own process) started, so the WMI path had no client to run. See Boundaries.

### What that means

- **Logins (T29).** A login ADR-0084 hands an agent is out of every confined agent's reach on Windows, from another confined agent's
  environment and from the node's. An agent of a kind that is not confined still reads it, like any process of the user outside
  confinement (the negative control). The scrub from other kinds' environments stays the layer against that agent.
- **Arguments.** Closed to a confined agent on Windows, unlike Linux. The node still never puts a login in an argument (ADR-0084).
- **Memory (T16).** Reading the node's memory needs `PROCESS_VM_READ` on its process, and the open that asks for it is refused. Measured
  here for the node and for both agents.
- **ADR-0162 (option b).** On Windows, as on Linux, the confined neighbour it guards against cannot read the environment. It still helps
  against an unconfined process of the user, and keeps one start path on every system.

## Regression test

`a_confined_agent_cannot_read_another_agents_login_or_the_nodes_environment_on_windows` is in
`crates/agora-node/tests/confined_environ_windows.rs` (Windows only). It uses the same start path, kinds and canaries as the proof, and
checks:
- a confined reader is refused, at the open, the environment and the command line of a confined agent holding its login, of an
  unconfined agent holding its own, and of the node;
- its own environment and command line stay readable;
- the same reader in a kind that is not confined reads them (the negative control: the assertions see a read when there is one);
- the victims are what their kinds say (the confined one's write outside its worktree refused, the other's allowed), and still running.

It lands with this record, after the 0.3.63 tag.

## Boundaries

- **Confinement is off by default on Windows** (`ENABLED = false`). This measures what a confined agent can do once the maintainer
  switches it on. A node with it off confines no agent: there every agent reads every other's environment, like any process of the user.
- **WMI from the confined side is not measured.** No script host started under the token, so a native COM client would be needed.
  - The WMI provider asks for `Win32_Process.CommandLine` with the caller's identity, so the same refusal should apply. That is inferred,
    not measured.
  - The command line holds no login (ADR-0084), so this read could expose arguments only.
- **Only the holder-free path was used.** In the tests, agents start in the node's own process tree, with no holder. A real node starts
  unconfined agents in its holder, whose process takes its DACL from the user's token as the node's does. The holder was not opened here.
- Only L1 process agents were used. Adapter agents (L2/L3) carry the agent in the adapter process, which is confined the same way (T8),
  but they were not run.
- x64 only: the PEB offsets the proof reads are the 64-bit ones.

## Validation

- **The proof:** six runs, all refused the same way as above. The first three had no WMI lines, and the first had no check of the victims' confinement.
- **The regression test:**
  - six green runs in an export of `1ab33d8d6`, and two more on `9c79d4cc8` (after the 0.3.63 tag);
  - red with the reader's `sandbox.kind.crr` line removed: `a confined agent read victim's env`, the reads `victim env found`,
    `victim cmd found`;
  - `cargo clippy -p agora-node --tests -D warnings` and `cargo fmt --check` clean.
- `scripts/check-docs.sh` passed on this commit.
