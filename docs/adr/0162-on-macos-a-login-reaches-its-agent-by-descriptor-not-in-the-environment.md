# 0162. On macOS a login reaches its agent by descriptor, not in the environment
Status: Accepted, option (b) (the maintainer, 2026-12-09: "madde 21 ADR-0162 için ben de b diyorum")
Date: 2026-12-09

Proposed 2026-12-09 by mac/agent-67 for card t-4649 (agent-204: "write it as an ADR with status Proposed … The maintainer decides"),
after the macOS confinement audit's finding F1802
([the round's record](../reviews/2026-12-09-evidence-audit-macos-confinement.md)). It changes how a login reaches a confined agent,
so it waited for the maintainer's decision: option (b), accepted 2026-12-09. It is built after t-4668 and t-4728 have measured Linux and
Windows, so the start change is designed once for every system.

## Context

- **ADR-0084's design.**
  - A kind's login (`credential_env`) is added to that kind's agent environment at start and scrubbed from every other kind.
  - Its context named the leftover read ("on macOS `ps eww` shows it for the same user: a confined agent of another kind could read
    it"), not measured.
  - It left the descriptor variant for later: "Passing the secret by an inherited file descriptor … is possible for the variants that
    exist (`..._FILE_DESCRIPTOR`) but needs a spawn change in `agora-platform` and per-kind support. Later, separate."
- **Measured now (F1802, macOS 27.2).**
  - A confined agent reads the environment and arguments of every process of its user that is not an Apple platform binary, through
    `sysctl(KERN_PROCARGS2)`.
  - That includes another agent's login and the node's own environment.
  - No Seatbelt rule governs that sysctl: `(deny sysctl-read)`, `(deny process-info*)` and `(deny process*)` all leave it open.
  - Hardened runtime does not hide a process.
  - So on macOS the per-kind scrub of ADR-0084 holds only against an agent that does not look.
- **Linux** (measured 2026-12-09, t-4668, [its record](../reviews/2026-12-09-evidence-audit-linux-proc-environ.md)): a confined agent
  gets `EACCES` on another confined agent's, an unconfined agent's and the node's `/proc/<pid>/environ` (and `maps`); the arguments
  stay readable, and no login goes in them.
- **Windows** (measured 2026-12-09, t-4728, [its record](../reviews/2026-12-09-evidence-audit-windows-process-environ.md)): a confined
  agent is refused `OpenProcess` (`ERROR_ACCESS_DENIED`) on another confined agent, an unconfined agent and the node, so it reads
  neither their environment (the PEB) nor their command line. This holds once confinement is switched on there; it is off by default.
  So this is a macOS gap.
- **What the kinds read** (ADR-0084's survey; a variable not checked on a real version is not declared, per ADR-0059):
  - Claude Code has descriptor variants (`CLAUDE_CODE_API_KEY_FILE_DESCRIPTOR`).
  - Codex reads a key from stdin only at `codex login`.
- **What a process's memory exposes.** Reading another process's memory needs its task port. That is refused to a process of the same
  user without the debugger entitlement, and hardened runtime refuses it outright. A login a process holds only in its memory is
  therefore out of a confined neighbour's reach, unlike one in its environment.

## Options

1. **(a) Keep the environment and say so.**
   - T29 and T8 already carry the line (t-4649).
   - Cost: none.
   - Left open: every confined agent on macOS can read every other kind's login.
2. **(b) A descriptor where the kind reads one.**
   - A manifest field (for example `credential_fd_env`, mapping the login's name to the kind's descriptor variable) tells the node to
     write the login into a pipe.
   - The node passes the pipe's read end to the agent as an inherited descriptor and sets the variable to its number. The number is no
     secret.
   - Kinds without a descriptor variant keep (a).
   - Cost:
     - `agora-platform`'s start must keep one named descriptor open across its close-on-exec step (today everything from 3 up is
       closed).
     - The manifest field and its engine version.
     - A check per kind on a real version (ADR-0059).
     - Tests on every system.
   - It closes the read for the kinds that support it, on every system, whatever t-4668 finds.
3. **(c) A file in the agent's own temp folder.**
   - The node writes the login, mode 0600, into the agent's private temp folder. That folder is closed to every other confined agent.
     The kind's variable names the file.
   - Cost:
     - A secret on disk for the run.
     - Its removal after a crash.
     - Only kinds with a `…_FILE` variant can use it.
     - It goes against ADR-0084's "never a file" for the agent.
4. **(d) A user per agent.**
   - The kernel would then refuse the read across agents.
   - Cost: an account per agent, files shared across users, an installer change. Far larger than the gap.

## Recommendation

- **(b)** for the kinds that read a descriptor, with **(a)** for the rest. Build it only after t-4668 (Linux, done) and t-4728
  (Windows, done) have measured them, so the spawn change is designed once for every system.
- On macOS, `agora doctor` should also prefer the node's secret store over its own service environment as the login's source. A
  login in the node's environment is readable from the node's process, and (b) does not change that.
- This needs no protocol change. The manifest field is data (AGENTS.md: agents are data).

## Consequences

- Recorded now: T29 and T8 say what a confined agent on macOS can read (t-4649).
- If (b) is accepted:
  - an `agora-platform` start option for one inherited descriptor;
  - a manifest field and its engine version;
  - a per-kind check;
  - T29's line narrowed to the kinds without a descriptor variant.
- If (a) is chosen, the line stays as it is, and this ADR records why.

### Implementation

- **Step 1, the start option** (t-5136, 2026-12-09; nothing uses it yet). `agora_platform::pass_bytes(variable, bytes)` makes a pipe that
  holds the bytes, with its write end closed and both ends close-on-exec (on macOS marked just after `pipe()`, a residual T29 names),
  and overwrites its own copy of the bytes once written (best effort: copies made before are not reached). More than `MAX_PASSED`
  (8 KiB, ADR-0084's value limit) or none is refused, and so is a pipe that cannot take them at once; nothing is cut short. `PtyConfig::pass` and `PipedStart::pass` carry it: the start sets the variable to the descriptor's number
  in the child (3 or more) and keeps that one descriptor open across the `exec` that closes every other from 3 (an `F_SETFD` right
  after `cloexec_from(3)`, by the fork path and by the Linux start step alike, ADR-0160's plan version 2). The start takes this
  process's copy before anything else, so it is closed when the start returns, started or failed; a second start with the same value
  is refused. Every refusal is a typed `PassRefused` inside the `io::Error` (`Size`, `Full`, `Name`, `Spent`, `Unsupported`, and since step 1b `Kind`) and starts
  nothing; no start falls back to the environment. Windows passes none (`Unsupported`, t-4728); a start through the holder carries it
  since step 1b. `crates/agora-platform/tests/pass_bytes.rs` checks the
  bytes then the end, that the descriptor is the only one from 3 in the child, that no other start inherits it, that this process's
  descriptors are as before after started, failed, refused and unused starts, and a Seatbelt- or Landlock-confined child;
  `crates/agora/tests/start_step.rs` compares the step with the fork.
- **Step 1b, the holder** (t-5136, 2026-12-09). The holder link's version 4 carries the descriptor beside a start frame
  (`StartPassing` 14, `StartPipePassing` 15; [the holder link](../specs/holder-link.md#passing-a-login-adr-0162-b-link-version-4)); the
  holder takes only a pipe's read end under a variable's name and starts the agent as the node does. The node sends a copy and closes
  its own once the agent runs; an ambiguous start fails rather than pass the login twice. The route is chosen from the holder's link
  version before a pipe is made (`holder::login_route`): a holder below version 4 keeps the agent with the login in its environment, as
  before (T29; `agora doctor`'s `holder-link-legacy` line for such a holder and the node's `holder.pass_by_env` line come with step 2,
  which takes the route). On Windows, where no descriptor travels to the holder (`agora_platform::PASSES_DESCRIPTORS`), the route is the
  environment whatever the version. A held start that passes one is no longer refused (`Held` is gone). Only a try that provably
  started nothing is repeated with the same pipe: a frame not sent whole (`NotSent`), a refusal before the spawn; a holder whose start
  with a login fails after its spawn ends the link instead of answering `Failed`, so that start fails too (agent-204's review).
  **Step 2 must** give `launch_held_adapter` (adapters through the holder, `StartPipePassing`, which nothing sends yet) the same
  branches as `launch_held` (`after_passing_try`, and a failure once the agent runs fails the start).
- **Step 2, terminal kinds** (t-5251). A manifest names the variable a kind reads its login's descriptor from
  (`[accounts] credential_fd_env = { NAME = "VAR" }`, engine 25, one per kind; [the manifest](../specs/agent-manifest.md#login-on-a-descriptor-accounts-credential_fd_env-adr-0162-b)).
  For a terminal start with no account chosen, a listed login of such a kind goes into a pipe where this start can pass one
  (`Supervisor::login_route`: a system that passes descriptors, and for a held start a holder of link version 4); its own name is then
  set nowhere, the node's inherited copy included, and the variable holds the descriptor's number. A pipe that cannot be made fails the
  start: it never falls back to the environment. A holder below version 4 keeps the environment route and logs `holder.pass_by_env`
  once; `agora doctor`'s `holder-link-legacy` covers version 3 as soon as a loaded manifest declares the field
  (`doctor::descriptor_logins_in_use`). Adapter (ACP) starts keep the environment: whether an adapter hands an inherited descriptor on
  to the agent it starts needs its own check on a real version, so the note above moves to step 3 (t-5253) with them. No shipped
  manifest declares the field until its variable is checked on a real version (ADR-0059). Claude Code's is: version 2.1.337 on Linux
  (a made-up key, a loopback endpoint that logged only whether the key matched) sends the key it reads from
  `CLAUDE_CODE_API_KEY_FILE_DESCRIPTOR`, sends none when that descriptor is closed, and prefers `ANTHROPIC_API_KEY` when both are set;
  it keeps the descriptor open without close-on-exec, which leaves its children a pipe already at its end. Its manifest declares
  `ANTHROPIC_API_KEY` (engine 25). Its OAuth token followed (t-6741, engine 44): checked the same way on Claude Code 2.1.353 (Linux,
  2026-12-19), it sends `Authorization: Bearer` with the token read from `CLAUDE_CODE_OAUTH_TOKEN_FILE_DESCRIPTOR`, nothing when that
  descriptor is closed, and only the API key when both are on descriptors. A start still passes one descriptor (no holder link
  change): with both listed, the API key goes on the pipe (`credential_fd_first`; checked: with the OAuth token in its environment and
  the API key on a descriptor, the shape before, it sent only the API key, so the login and bill stay the same on update) and the
  OAuth token is set nowhere; `agora doctor` says which.
- **Step 3, adapter kinds** (t-5253): **a login of a kind an adapter starts stays in the environment.** Measured on macOS with
  `@agentclientprotocol/claude-agent-acp` 0.113.0 (Claude Agent SDK 0.3.331, Node 24.13.0) and a stand-in script for the `claude` it
  starts, a made-up key and no endpoint: the adapter itself reads the key on its descriptor, but the SDK starts `claude` with three
  pipes (`stdio: ["pipe","pipe","pipe"]`), so the variable reaches `claude` and the descriptor does not (a closed descriptor: no key);
  the same key in `ANTHROPIC_API_KEY` reaches it. A manifest with `[adapter]` or `[structured] acp` may not declare
  `credential_fd_env` (`accounts.credential_fd_env`); the rule is per kind, so a kind that offers a terminal start beside
  `[structured] acp` loses the descriptor for its terminal start too (no shipped kind does both). The adapter start code stays as it is: `launch_held_adapter` sends no
  `StartPipePassing`, so the "Step 2 must" note above asks nothing of it while this holds. An adapter that does pass a descriptor
  on would need its own check and an amendment.
