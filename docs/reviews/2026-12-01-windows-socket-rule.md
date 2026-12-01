# Windows: what a confined agent can connect to (ADR-0083, M2.3)

Date: 2026-12-01

Machine: WHITE, Windows 11 Pro 10.0.26300. A debug build of `main` at a4c5b1a5. The question is the one ADR-0083 leaves open for Windows
("Windows named pipes and AF_UNIX under ADR-0050"): under `sandbox = worktree`, which local endpoints can a confined agent reach?

**Result: the restricted token already refuses them.** The user's own named pipe, Docker's pipe and an AF_UNIX socket outside the
agent's folders are refused. An AF_UNIX socket in the agent's worktree is reachable. Without confinement every one of them connects.

## Setup

- A scratch node (`agora node run`, its own `AGORA_HOME`) with `AGORA_WINDOWS_CONFINEMENT=1` and the policy line `sandbox = worktree`, and
  one project. The scratch folder holds only the user and SYSTEM (`icacls /inheritance:r`): on this data volume the inherited entries
  refuse a confined start with `label_failed` (ADR-0050 Amendment B).
- The agent: `cmd.exe /c <probe>` started with `agora agent start probe2 --worktree`. Its groups (`whoami /groups`) include Low
  Mandatory Level, Everyone, Users, INTERACTIVE and the user's own groups (here `docker-users` too). The restricting list is the agent's
  SID, Everyone, Users and the logon SID (`winconfine.rs`).
- The targets, each served by a process of the user's own at Medium integrity (PowerShell 7):
  - **a named pipe**, `\\.\pipe\agora-probe-user` (.NET `NamedPipeServerStream`, its default security);
  - **Docker Desktop's** `\\.\pipe\docker_engine` (the real one on this machine; the user is in `docker-users`);
  - **an AF_UNIX socket outside the agent's folders**, `<scratch>\outside\s.sock`;
  - **an AF_UNIX socket in the agent's worktree**, created by the same user after the worktree was made.
- The probe: `(echo hello> \\.\pipe\<name>)`, a write open, for the pipes. For the sockets, `C:\Windows\System32\curl.exe --unix-socket
  <path>`, answered by the servers with a fixed HTTP reply. Every server logs each connection it accepts.

## Results

| Target | Unconfined (control) | Confined agent |
|---|---|---|
| The user's named pipe | connects (server logs it) | `Access is denied.` |
| `\\.\pipe\docker_engine` | opens | `Access is denied.` |
| AF_UNIX socket outside the agent's folders | connects, reply `ok` | `curl: (7) ... Could not connect to server`; the server logs nothing |
| AF_UNIX socket in the agent's worktree | connects | connects, reply `ok`; the server logs it |

The socket file in the worktree inherits the worktree's entries: the agent's SID with modify, and the Low label with no-write-up
(`icacls`). That is what makes it reachable.

## Why

Windows grants a restricted token an access only when two checks pass:
- the normal check, against the user and their groups;
- the check against the restricting SIDs.

The Low label adds a third: a Low process cannot write to an object at Medium (any object with no label of its own).

Connecting to a pipe or an AF_UNIX socket asks for write access. So the confined agent reaches only what both names one of its
restricting SIDs for writing and is labelled Low. Only the folders the node granted it are labelled Low: its worktree, its Git admin
folder, its private temp folder, and its account folder. Its own mesh endpoint is a pipe whose ACL names the agent's SID
(`local_listen_agent`).

## What is not covered

- **A Low-labelled endpoint that grants Everyone, Users or the logon SID write.** Examples are one made by another Low-integrity program,
  or made with such a descriptor on purpose. It stays reachable. None was found on this machine; this run did not search for them.
- **A pipe with a NULL DACL** passes the access check. The integrity check should still refuse it to a Low process (no label means
  Medium), but that was not measured here.
- **TCP to `localhost`** (Docker's TCP port, a local proxy): `worktree` has no network rule on any system, as ADR-0083 says.
- **The owner's `sandbox.sockets` list does nothing on Windows.** The confinement grants only `read` and `write` folders, so a socket the
  owner lists stays refused. An AF_UNIX socket file could be granted like a write path; a named pipe of another program cannot be
  granted without changing that program's own ACL.

The proposal is ADR-0083 Amendment A.
