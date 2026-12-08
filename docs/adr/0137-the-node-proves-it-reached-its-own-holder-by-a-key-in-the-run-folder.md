# 0137. The node proves it reached its own holder by a key in the run folder
Status: Accepted
Date: 2026-11-28
Accepted: 2026-11-28 (maintainer approval in chat, as proposed; a version-1/2 holder is still taken up on Unix for one release).

## Context

Before the node trusts the holder link it asks who serves the endpoint (threat model T79, M2.6): on Windows the pipe's server process
id (`GetNamedPipeServerProcessId`) must be the `holder_pid` that `HelloOk` names, its token must be this user's, unrestricted, not an
AppContainer and at the node's integrity or higher, and the node pins that process by the `holder_start` `HelloOk` claims. The main
developer's review of M2.6 (2026-11-28, finding 3) shows what that cannot rule out: a confined agent creates the pipe first (a pipe
name is global on the machine), hands the server end to a child and exits; its pid is given to an unrestricted process of this user;
the child answers `HelloOk` with that pid and that process's start time (readable with `PROCESS_QUERY_LIMITED_INFORMATION`). Every
check then passes, and the node sends `Start` with the agent's whole environment. Finding 3(a), the token check on the handle the
node pinned by start time instead of on a second open, narrows the window but keeps the claim-based identity. On Unix the socket lives
in the owner-only `run` folder that confined agents cannot reach, so the server check only confirms what the folder ensures; Windows
has no such folder for a pipe name.

## Decision

1. **A key in the run folder.** A holder makes a random 32-byte key when it starts and writes it, owner-only, as `run/hold.key` in
   the home's `run` folder (the folder confined agents cannot read: T47, ADR-0047, ADR-0050), replacing any key left there. It keeps
   the key in memory and removes the file when it ends.
2. **A challenge in `Hello`, a proof in `HelloOk`.** The node sends a fresh random 32-byte nonce with `Hello`. The holder answers
   `HelloOk` with HMAC-SHA256(key, "agora-holder-v1" || nonce || holder_pid || holder_start). The node reads `run/hold.key`, checks
   the proof (constant-time), and only then trusts `holder_pid` and `holder_start`; the server-process and token checks of T79 stay as
   a second layer. A wrong or missing proof is `NotHolder`, and nothing of the link is used.
3. **Link version 3**, negotiated in `Hello` as versions 1 and 2 are: new tags for the challenge and the proof (a node of version 3
   refuses a holder that only speaks 1 or 2 on Windows, where it has nothing else to go on, and accepts it on Unix, where the folder
   is the proof, until the next release drops it). No `schema/` message changes: the link is private to Agora (holder-link spec).
4. **Both systems.** The same exchange on Unix, so the code and the tests are one; there it is defence in depth.

## Consequences

- A process that answers on the holder's endpoint must be able to read the run folder: only an unconfined process of this user,
  which already has the user's full rights. The pid-reuse and claimed-start-time paths of finding 3 are closed, on Windows and Unix.
- One file more in `run/`, one HMAC per connect (microseconds); `ring` already gives HMAC-SHA256 (no new dependency).
- A holder from before version 3 is still taken up on Unix; on Windows the flip ships with version 3, so there is none older.
- The Windows flip (`HOLDER_BUILT` on Windows) waits for this decision (main developer, 2026-11-28).

### Upgrade warning (t-4583)

`agora doctor` warns when a running Unix holder negotiated link version 1 or 2. It shows the holder's process ID and version from
the node's note after matching the process start time. It tells the person to run `agora down --agents` at a quiet moment before
updating. Both versions remain accepted on Unix.

## Not decided here

How long a version-1/2 holder is still accepted on Unix (proposed: one release).
