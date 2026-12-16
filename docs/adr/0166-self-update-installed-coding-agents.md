# 0166. Self-update installed coding agents from the window

Status: Accepted 2026-12-10, with the append-only protocol messages of item 5 (the maintainer's explicit answer: "Kabul + şema OK", t-5518)
Date: 2026-12-10

Amends [ADR-0087](0087-install-and-update-coding-agents-from-the-window.md) and builds on
[ADR-0142](0142-installing-an-agent-from-the-window-protocol.md),
[ADR-0020](0020-nodes-enforce-policy-approvals-signed-by-user.md),
[ADR-0075](0075-in-place-node-and-hub-updates-without-stopping-agents.md), and
[ADR-0004](0004-integration-levels-and-agent-manifests.md).

## Context

- Under ADR-0087 and ADR-0142, Agora installs and updates agents only from a node's own signed package list
  (`binary-download` into `<AGORA_HOME>/agents/<name>/<version>/`).
- Executables that the owner installed themselves outside `<AGORA_HOME>/agents/` (`yours = true`,
  `install-row-yours`) are left untouched. Today, the window offers no update action for them, so the
  owner must SSH into each machine and run `claude update`, `codex update`, `wstack update`, or `agy update`
  by hand.
- `AgentInstallAction` is shaped around `binary-download` (`url`, `sha256`, `archive_path`, `publisher`,
  `publisher_key`, `target_dir`, `launcher`, `list_version`), and `AgentInstallFinished` carries no live
  output stream.

## Decision

1. **Preserve the distinction for manually installed executables.**
   - Agora-managed installs (`<AGORA_HOME>/agents/<name>/<version>/`, `yours = false`) keep their
     ADR-0087 / ADR-0142 `binary-download` update and rollback flow.
   - Manually installed executables (`yours = true`, found on `PATH` or `install_dirs` outside
     `<AGORA_HOME>/agents/`) are never overwritten, deleted, or moved into `<AGORA_HOME>/agents/` by
     Agora. Instead, when the kind's manifest declares `[update]`, Agora offers to invoke the tool's own
     updater in place on the owner's behalf.

2. **Manifest `[update]` is the sole authority for command and arguments.**
   - A manifest (`manifests/agents/<kind>.toml`) may declare `[update]`:
     - `command`: exact argv for the self-updater (for example `["claude", "update"]`,
       `["codex", "update"]`, `["wstack", "update"]`, `["agy", "update"]`).
     - `check` (optional): non-mutating check argv when the tool supports one (for example
       `["wstack", "update", "--check-only"]`).
     - `version` (optional, defaults to `[launch[0], "--version"]`) and optional `version_regex` to read
       the installed version before and after the run.
   - Only node-owned manifest configuration (built-in manifests or `<AGORA_HOME>/manifests`) and normal
     executable resolution (`PATH` / `install_dirs`, never a project or worktree folder) are trusted.
   - Neither the hub, the web window, nor any mesh message can supply, modify, or append arguments to
     `[update].command` or `[update].check`.
   - Verified on blackview: `claude` (`2.1.341`), `codex` (`codex-cli 0.175.0`), `wstack` (`WrongStack
     1.8.5`, also `--check-only`), and `agy` (`1.5.27`) all provide these subcommands; `opencode` is not
     installed on blackview and stays omitted until verified on a host with it.

3. **Ownership, policy, and signed authorization.**
   - Only the owner (`Role::Owner`) may plan or start a self-update; members, viewers, agents, and mesh
     messages are refused. There is no mesh tool or mesh route for self-updates.
   - Each remote run from the hub requires a single-use, short-lived (`<= 10 min`) device-signed approval
     (`AgentSelfUpdate` signed over `agent-self-update-v1` against the node's `trusted-devices`), bound to
     `node_id`, `kind`, the resolved executable path, the exact `[update].command` argv, `from_version`,
     `allow_while_running`, and `nonce`.
   - Authorized owner-only local socket calls on the machine follow ADR-0142 (accepted as owner-authorized
     without a hub/device signature), still bound to node-owned manifest configuration and with no mesh
     route.
   - A node policy of `agents.install = off` or `agents.self_update = off` refuses self-updates; the hub
     cannot widen node policy.

4. **Pre-execution re-resolution, mid-turn guard, execution, verification, and restart behavior.**
   - **Re-resolution and drift refusal:** Right before executing, under the node's install/update lock, the
     node re-reads its own manifest `[update]` configuration and re-resolves the updater executable path. If
     either the `[update].command` argv or the resolved executable path drifted from what was signed in
     `AgentSelfUpdate`, the node refuses the run.
   - **Mid-turn guard:** Before starting, the node checks running agents of `kind`. If any agent of `kind`
     is active (especially mid-turn `working` or `blocked`), the node refuses unless `allow_while_running`
     was explicitly set in the signed plan.
   - **Restart behavior:** Following ADR-0075 and ADR-0087, Agora never stops or restarts running agents
     to apply an update. Already-running agents keep their old binary until they exit or the user
     restarts them; the next start picks up the updated binary.
   - **Execution:** The node runs `[update].command` as the person's user outside any agent's confinement,
     with `AGORA_*` and stored credential environment variables scrubbed, one update at a time under the
     node's install/update lock, with a bounded timeout and no `sudo`. Bounded, redacted stdout+stderr lines
     stream to the window's live log.
   - **Verification:** On exit 0, the node re-runs the `version` probe with a short timeout and reports
     `from_version -> to_version` (or a stable `agent.update.*` error code on non-zero exit, timeout, or
     probe failure).
     t-6307 (from the Linux real run): the probe runs after every run that started, and a program that read its version
     before and does not start now ends the run with detail `no_longer_starts`, never as updated. An update npm would
     install without the program's install scripts (npm 12 or newer, `allow-scripts` not naming the package) is refused
     at plan time with `agent.update.no_updater`, detail `npm_scripts`, the package's name and npm's current list; the
     window offers the command that adds the package to that list for good, then a one-time update by hand.

5. **Protocol shape (append-only, awaiting maintainer OK).**
   - Add `AgentSelfUpdatePlan`, `AgentSelfUpdatePlanResult`, `AgentSelfUpdate`, `AgentSelfUpdateStarted`,
     `AgentSelfUpdateOutput`, and `AgentSelfUpdateFinished` rather than overloading `AgentInstallAction`'s
     `binary-download` fields (`url`, `sha256`, `publisher`, `target_dir`, `list_version`).

6. **Window and Fleet.**
   - **Machines → machine → Agents:** Shows each installed kind with its current version, a "Check / Update"
     action when `[update]` is declared, a small live output log, and the `from -> to` result.
   - **Fleet "Update all agents":** Collects per-node plans and signs per node with the owner's device key.
   - Built (t-5518): a machine's page (`#/machines/<id>`) lists its agents with Check and Update (and "Update
     all"); the fleet "Update all agents" sits on the Machines page's head. Settings → Agents links there. The machine page now shows
     installed versions and dated results with the previous and new versions. The node keeps the latest result per kind across
     restarts (t-6651, ADR-0181, docs/ux/main-window.md "Agents' own updates").

7. **Threat model (new row when built; next free: `T129`).**
   - The vendor self-updater fetches over the network and runs as the user—the same trust as running
     `claude update` by hand. Mitigated by node-owned manifest-only command selection, normal executable
     resolution, pre-execution re-resolution and drift refusal, owner device signature, mid-turn guard,
     scrubbed `AGORA_*`/secret env, bounded/redacted log output, no `sudo`, and no mesh route.

## Consequences

- Keeps `AgentInstall` and signed-list rollback intact for Agora-managed installs while removing manual SSH
  chores for owner-installed agents.
- Requires maintainer approval on this ADR (and the append-only protocol messages in item 5) before any
  schema, node, or web implementation begins.
- Cross-platform implementation must resolve `.exe`/`.cmd`/`.bat` and `install_dirs` via `agora-platform`,
  enforce process-tree timeouts on Unix and Windows, and pass `agora-fake-agent` updater tests before
  real-machine verification on Linux, macOS, and Windows.

## Amendment A: a machine says which of its kinds update themselves, and which can check (Accepted 2026-12-12, t-6441)

Accepted 2026-12-12 with its schema (the maintainer, 2026-12-12: "11 öneriyi de kabul ediyorum"). Proposed 2026-12-12 by gmktec-ubuntu/agent-42 for t-6441, with blackview/agent-224 (the lead). It is a schema change, so it waits for
the maintainer's explicit OK, and nothing is built on it before that.

### Context

The Linux real run (`docs/reviews/2026-12-11-agent-self-update-linux.md`, finding 2) found "Check for update" offered for Claude
Code, Codex and Antigravity. They declare no `[update].check`, so the machine refuses the check at its plan with
`agent.update.no_updater`, and the window says "This agent cannot update itself on this machine" though Update works. The window
cannot know better today:

- `AgentKinds` (`AgentKind`, fields 1 to 13) says what a kind runs (`program`) and its level, but nothing of `[update]`.
- Only `AgentSelfUpdatePlan` says it, and asking a plan is not free. For a kind that has the command it runs the person's program (the
  version probe), and it takes the machine's install slot, so an install running then makes it fail with `in_progress`. Asking every
  kind's plan whenever a machine's page opens would run programs on every view and get in the way of installs.

The window already shows one row per program (t-6441, from `AgentKind.program` and `level`: the terminal kind updates a program that a
chat kind runs too). That row's choice of kind is inferred from the integration level; the machine knows it for certain.

### Decision

1. **Two append-only fields on `AgentKind`.** Both are false from an older node.
   - `bool self_update = 14;` The node would plan this kind's update: its manifest has `[update]`, and `[update].command`'s first
     word is the program `[process] launch` starts. This is exactly what `self_update_view` and the plan's first check require
     today. A registry kind is always false.
   - `bool update_check = 15;` The same, and `[update].check` is declared with the same first word, so a check plan would not be
     refused for want of one.
   - Both come from the manifest only. They do not depend on the node's policy (`agents.self_update = off` already withholds
     `agent.self_update.v1`, so no list shows) or on whether the program is found (`installed` says that). They name no path and
     no version.
2. **The window.** When at least one kind of a machine says `self_update`, "Update agents on this machine" and "Update all" list only
   kinds that say it, still one row per program. Their row's updater is the kind that says it, not the one inferred from the level.
   **Check for update** shows only where `update_check` is true. When no kind says `self_update` (an older node), the window keeps
   today's behaviour: every installed kind, both buttons, and the level-based choice.
3. **No new capability word.** A current node always carries built-in kinds with `[update]` (Claude Code, Codex, WrongStack,
   Antigravity), so "no kind says it" means an older node in practice. The one case it misreads is a newer node whose manifests
   all lack `[update]`; there the window offers what it offers today, and the machine refuses each plan in its own words, as now.
4. **Protocol docs.** `docs/specs/protocol.md` describes both fields in the step that adds them, with a golden fixture for an
   `AgentKindsResult` that carries them. The fixtures already published stay as they are.

### Consequences

- Finding 2 is fixed with nothing run on the machine to find out. The follow-ups line "Check where there is none" goes in the window
  step.
- The window's row for one program stops depending on the integration level once the machine says which kind updates.
- Cost: two bools per kind in an answer the window asks for when a machine's page opens or a start is chosen. Nothing on a hot path.

### Built

- Step 1, the schema and the node (t-6441): `AgentKind.self_update` (14) and `update_check` (15), set by the node from each kind's
  manifest (`supervisor::report::update_flags`, the plan's own rule), with the golden fixture
  `schema/fixtures/agent-self-update/agora.v1.CommandOk.kinds_self_update.json`. The window's step follows.
- Step 2, the window (t-6441): a machine that says `self_update` of any kind lists only the programs one of whose kinds says it, updated
  through that kind, with **Check for update** only where it says `update_check`; an older machine keeps the level rule and both
  buttons (`MachineAgentUpdates.updateKinds`). The demo kinds say what their built-in manifests say.

## Status of the build (2026-12-13, t-6792)

Corrections to text above, found by the ADR sweep 0100-0176 (`docs/reviews/2026-12-12-adr-sweep-0100-0176.md`); no decision is changed.

- Amendment A: "nothing is built on it before that" is stale: accepted with its schema 2026-12-12 and built (`6d5fcf743`, `f65472903`).
