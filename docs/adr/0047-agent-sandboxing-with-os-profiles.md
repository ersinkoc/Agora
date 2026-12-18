# 0047. Agent sandboxing with the operating system's own profiles
Status: Accepted
Date: 2026-11-10

## Context
Open question Q13 asks how agents are confined. Threat T8 (`docs/security/threat-model.md`) says an agent that escapes its
worktree is "not prevented in v1". Today an agent runs as the node's user: it can read `~/.ssh`, other projects and the node's own
files (device keys, trust file, usage files). Approvals (ADR-0020) gate what Agora mediates, not what the agent's own shell does.
Agents are data, not code (AGENTS.md), so any confinement must apply to a manifest-described process without agent-specific code.

## Decision
1. **Opt-in, per project and per agent kind:** a `sandbox` setting in the node's policy file with three levels: `off` (today's
   behaviour, still the default), `worktree` (the agent may write only inside its worktree, its own state folder and a temp folder;
   it may read the system and its worktree but not the user's home outside what the manifest lists; no access to `<AGORA_HOME>`),
   and `worktree-offline` (as `worktree`, and no network except what the manifest names, for agents that work through a local model).
   *Implementation note (2026-11-30, built as delegated):* `sandbox = <level>` is every agent's default; `sandbox.project.<id> = <level>`
   (the project's id, compared as ids are, ADR-0115; one without its `#<root>` names every project of that remote, so the natural
   spelling never matches nothing, agora-ac's review) and `sandbox.kind.<kind> = <level>` only **raise** it: an agent's level is the
   strictest of the default, its project's line and its kind's line, so a line never lets an agent out of the default's confinement
   (lowering it for one project or kind is left for the maintainer, `docs/backlog/follow-ups.md`). Two lines for one name keep the
   stricter; a line that names no project or a malformed kind is a policy problem whose level then holds for every agent. What the
   node sets up for any confined agent (its control token, ADR-0082) is set up when any line confines, and a helper (ADR-0057) is never
   started less confined than the agent asking for it (`node.policy_denied`, `rule = sandbox`). `agora doctor` checks the strictest
   level any agent may have.
   *Maintainer's decision (2026-11-30, "evet"):* no exemption lowers confinement for a project or kind; lines only raise. A policy file
   that exists and cannot be read fails closed: no agent is started, launched again after a crash or resumed while it cannot be read,
   since any line in it may have confined it (`node.policy_denied`, `rule = policy_unreadable`), and one that got past would be held to
   `worktree-offline` with no extra folders, never to none. `agora doctor` fails with the file's name.
   *Implementation note (macOS):* Seatbelt names only `localhost` or every host, so on macOS the level allows this machine and the
   node's unix sockets and nothing else; manifest-named hosts are not expressible there. Linux and Windows refuse the level until they
   have network rules.
   *Implementation note (Linux, t-10728, 2026-12-18; decision t-6791):* on Landlock ABI 4 or newer (Linux 6.7) the level refuses every
   TCP connection and listening port, this machine's included (Landlock's network rules name ports, not addresses); UDP has no Landlock
   right and stays open, and pathname unix sockets stay as under `worktree` (ADR-0083). A kernel below ABI 4 still refuses the level.
   `agora doctor` names which one a machine has. Windows still refuses it. *Maintainer's decision (t-6791):* manifest-named hosts are
   dropped from the plan: no system here can express them, so decision 4's network part is not built.
2. **The operating system's own mechanism, no container runtime:** Linux Landlock (kernel 5.13 or newer, applied between fork and
   exec), macOS Seatbelt profiles, Windows a restricted token with the job object that already exists (ADR-0045). The code lives in
   `agora-platform/src/<os>.rs` behind one function (`confine(command, &Policy)`); no `cfg` elsewhere.
3. **Fail closed when asked, honest when unable:** if a level other than `off` is configured and the machine cannot enforce it,
   the agent does not start (`agent.sandbox_unavailable`, a new error code) rather than running unconfined. `agora doctor` shows what
   each machine can enforce, so the UI can say so before a start.
4. **Agents' own needs are declared:** a manifest may list extra read paths and network hosts the agent needs (its CLI's config
   folder, its API host); they are shown to the owner on first start and need a signed grant (ADR-0041) like other widening.
   *Implementation note:* the owner's consent is a line in the node's own `policy` file (`sandbox.trust_manifest = kind, ...`), which
   needs no network and cannot be forged by the hub; it is stricter than a signed grant (the person at the machine decides), and a
   grant-based path can be added later without changing the manifest field.
5. **Not a claim of safety:** the profile narrows what a compromised or confused agent can touch; it does not make untrusted code
   safe. The threat model keeps T8 as "reduced when enabled", and docs say what each OS does and does not stop.

## Consequences
- Needs a new error code, a policy field, platform code for three systems and tests that run real confined processes in CI
  (Linux Landlock needs a kernel that has it; the test skips and says so otherwise).
- A new dependency on the `landlock` crate or hand-written syscalls on Linux; decided in the implementing PR with its justification.
- Agents that expect the whole home folder (many do) need manifest additions; the default stays `off` to avoid silent breakage.
- Terminals are not confined by this ADR (they are the user's own shell); only agents are.

## Alternatives considered
- **Containers (Docker, Podman):** strongest isolation but needs a runtime on every machine, breaks agents that need host tools, and
  is absent on Windows and many SSH-only servers.
- **bubblewrap/firejail:** an outside program to install and trust; Landlock gives most of the file confinement from the kernel.
- **Do nothing and document:** the status quo; leaves T8 open for the users who run unattended agents.

2026-12-01 (t-577, built): an agent's confinement is shown in the window. The node records the level each run was launched with
and the level a new start would get (its session ledger; `agora agent list` names a stricter one), announces both in `AgentStarted`
(37, 38), and the hub carries them in `AgentSnapshot` (54, 55). The window says "Confined to its folder" (", no network") and, when a
new start would confine more, "restart to apply" with the reason; nothing restarts by itself (docs/design/confinement-restart-to-apply.md).

2026-12-01 (G014, M1.5 audit; decided by agent-113 under the maintainer's standing "confinement fails closed"): on Linux the profile no
longer grants all of `/dev`. A confined agent gets the device files every program needs (`agora_platform::SANDBOX_DEVICE_WRITES`) and its own
terminal by a rule made from that terminal, so it can no longer read or write another terminal of its user (threat model T99). A program
that makes a terminal of its own needs the owner's `sandbox.write = /dev/pts`, which `agora doctor` names because it reopens every terminal
of the user (docs/security/sandbox-recipes.md, "Terminals and device files"). macOS (the same day, G014 on macOS): the Seatbelt profile
gives the device files instead of `/dev`, closes every terminal by name and reopens the agent's own; the same owner line reopens them all.

2026-12-02 (G017, M1.5 audit; decided by agent-113 under the same standing rule): on Linux a confined agent may no longer signal a process
it did not start. Every confined start on a kernel with Landlock scopes (ABI 6) sets `LANDLOCK_SCOPE_SIGNAL` as well, whatever the
agent's sockets: it signals only its own domain, never the node, the holder, another agent or the person's processes (threat model T100).
On macOS the profile has `(deny signal)` and `(allow signal (target same-sandbox))`: the agent signals only its own sandbox (itself and
what it started), and another agent is a sandbox of its own. Windows is to be checked (docs/backlog/follow-ups.md).

2026-12-02 (G018, M1.5 audit; decided by agent-113 under the same standing rule): on Linux a confined agent no longer gets write on its
checkout's whole shared Git folder. It writes only what a commit needs there (`objects`, `refs`, `logs/refs`, its own worktree admin
folder) and reads the rest (`config`, `hooks`, `info/`), as ADR-0050 does on Windows and the macOS profile does
(`agora_platform::GIT_CONFIG_READ_ONLY` on every system): before, an agent could plant a hook or a config line that the person's own git
ran in the main checkout, outside the sandbox (threat model T8b). Landlock cannot grant one new file in a folder without the folder's tree,
so git's `packed-refs.lock` cannot be made and a confined agent on Linux cannot delete a branch or tag; writes to the shared config
(`git push -u`, `git config`) are refused there as on macOS. No owner setting brings the old grant back.

## Status of the build (2026-12-13, t-6777)

Corrections to text above, found by the ADR sweep 0001-0099 (`docs/reviews/2026-12-12-adr-sweep-0001-0099.md`); no decision is changed.

- Decision 2's one function is `confine_command(cmd, &Sandbox)` in `crates/agora-platform/src/lib.rs`, not `confine(command, &Policy)`.
