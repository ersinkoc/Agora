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
   TCP connection and every port bound with `bind` (a socket that listens without `bind` still gets a port, Amendment B), this
   machine's included (Landlock's network rules name ports, not addresses); UDP has no Landlock right and stays open, and pathname
   unix sockets stay as under `worktree` (ADR-0083). A kernel below ABI 4 still refuses the level.
   Amendment B (below, t-12328) closes UDP and every other IP socket with a seccomp filter.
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

## Amendment B: Linux `worktree-offline` refuses every IP socket but TCP (Accepted, 2026-12-21, t-12328)

Status: Accepted. The maintainer, 2026-12-21 ~18:35: "ADR-0047 ek b için ben evet dedim" ("I said yes to ADR-0047 Amendment B"),
on the before → now below.

**Context.** Landlock refuses only TCP connections and ports. That holds up to ABI 8, measured on gmktec with Linux 7.0: the kernel
has no network right but those two and no right for pathname sockets. So under `worktree-offline` an agent still sends UDP (DNS, QUIC
and anything else), ICMP "ping" sockets (most distributions let every group make them) and, where its program can, SCTP or vsock
traffic.

**Decision.** On Linux the level also installs a seccomp filter. It is built by the node before the fork and installed in
the child after `NO_NEW_PRIVS`, before Landlock. Every refusal is `EACCES`, the answer Landlock gives a TCP connection. The filter:
- refuses `socket` and `socketpair` of every family but unix, netlink, IPv4 and IPv6;
- of IPv4 and IPv6, allows only a TCP stream (type `SOCK_STREAM`, protocol 0 or TCP), which Landlock then refuses every connection and
  port bound with `bind`: so UDP, ICMP, raw, SCTP and multipath TCP are refused;
- refuses `io_uring_setup`, because an io_uring makes sockets a filter never sees;
- ends the process (`SECCOMP_RET_KILL_PROCESS`) on any call of another architecture (a 32-bit program) or, on x86_64, an x32 call
  (any number with that bit set, `syscall(-1)` included), rather than refusing it: a refused `exit_group` could leave such a program
  spinning.

It is fail-closed like the rest of the level. A machine whose kernel takes no seccomp filter, or whose architecture the filter is not
written for (anything but x86_64 and aarch64), refuses `worktree-offline` (`agent.sandbox_unavailable`), and `agora doctor` says so.

**What stays open.** Recorded in T8 and `agora doctor`:
- pathname unix sockets: a docker socket, the user's D-Bus, an SSH agent. The variable scrub of ADR-0083 is the only layer.
- a local name service behind such a socket (systemd-resolved's varlink or D-Bus, avahi). The agent's own DNS queries are refused,
  but a lookup through one still works and carries a name out. Measured on gmktec: `varlinkctl` to
  `/run/systemd/resolve/io.systemd.Resolve` resolves under Landlock. Its `nsswitch.conf` uses `dns`, so glibc's own lookups fail
  offline. A system whose `nsswitch.conf` names `resolve` keeps glibc lookups working.
- a TCP socket that calls `listen` without `bind`. The kernel binds it to a free port without the hook Landlock checks, so a process
  outside the domain can connect to it (measured on Linux 7.0, Landlock ABI 8). A filter cannot tell that socket from a unix one at
  `listen`.
- abstract unix sockets below Landlock ABI 6;
- netlink (this machine's addresses and routes; it reaches no other machine);
- descriptors a process already holds or receives (`SCM_RIGHTS`, `pidfd_getfd` within its domain).

TCP Fast Open needs nothing more: Landlock refuses `sendto(MSG_FASTOPEN)` and `TCP_FASTOPEN_CONNECT` as it refuses `connect`
(measured on Linux 7.0).

**What changes for a person (before → now).**
- UDP (so the agent's own DNS queries), ICMP ping, io_uring and other IP protocols: they worked under `worktree-offline` before;
  they are refused now.
- A 32-bit program: it ran before; it is now ended at its first call.
- A Linux machine without seccomp filters: it ran the level TCP-only before; it now refuses the level.

**Alternative kept.** An empty network namespace in namespace mode (ADR-0151) would close all of the IP side in one step, but only
where unprivileged user namespaces are allowed. The filter works everywhere Landlock does.

## Status of the build (2026-12-13, t-6777)

Corrections to text above, found by the ADR sweep 0001-0099 (`docs/reviews/2026-12-12-adr-sweep-0001-0099.md`); no decision is changed.

- Decision 2's one function is `confine_command(cmd, &Sandbox)` in `crates/agora-platform/src/lib.rs`, not `confine(command, &Policy)`.
