# 0083. A confined agent reaches only the unix sockets it is given
Status: Accepted
Amendment B (Linux kernels before 7.1 cannot hold this rule): Accepted 2026-12-22 with option (c), at the end; part 1 built (t-12834), the machine says the word and the window shows it (t-10728).
Date: 2026-11-16
Accepted: 2026-11-17 (the maintainer's own reply in the merger chat, "1 kabul et geç", to the merger's list that named ADR-0081, ADR-0082, ADR-0083 and ADR-0084 as the decisions waiting for them). The open questions' proposed answers stand.
Origin: issue #547, from the third review of #477: under `sandbox = worktree` a confined agent can reach the user's ssh-agent socket and sign with their keys.


## Context
- **What the sandbox says about sockets today.** Only `worktree-offline`, and only on macOS, restricts them
  (`agora-platform/src/macos.rs`: `(deny network*)`, then the agent's own mesh socket and its private temp folder). The `worktree` profile on
  macOS says nothing about the network (the test `a_profile_that_is_not_offline_says_nothing_about_the_network`). The Linux Landlock ruleset
  (`linux.rs`, `ruleset`) handles file rights only: no network right, no scope. The kernel on the machine this was written on reports ABI 8.
  Windows confinement (ADR-0050) is a restricted token; it is off by default and was not measured for unix sockets.
- **The environment is inherited whole.** `Supervisor::launch` (`supervisor.rs`) starts from the node's own environment, adds the
  manifest's `[process] env`, the git variables (ADR-0078) and the temp folder, and removes only Claude Code session markers
  (`inherited_session_markers`). So `SSH_AUTH_SOCK`, `GPG_AGENT_INFO`, `DBUS_SESSION_BUS_ADDRESS`, `DOCKER_HOST`, `TMUX` reach a confined
  agent whenever the node has them (a node started from a login shell, or a service with the variable set).
- **The real impact, honestly.** With the ssh-agent socket a confined agent can have every key in the agent sign, so it can push and log
  in anywhere those keys are accepted. It cannot read the keys. This contradicts a sentence of ADR-0078 ("a confined agent has no
  credentials to push with anyway"). Scrubbing the variable does not remove the socket: the agent can find it (`/tmp/ssh-*/agent.*` on
  Linux, the launchd listener below `/private/tmp` on macOS: file names stay visible) and connect to it. It is not the only such
  socket, and the others are worse: the session D-Bus (`/run/user/<uid>/bus`) lets a process ask the user's service manager to start a
  program, which runs outside the sandbox (`systemd-run --user`); the docker socket is root on the machine; a tmux or screen server
  accepts keystrokes into the owner's shells; X11 (abstract and pathname sockets) reads and injects input; gpg-agent signs and decrypts.
  Most of these were not tried against a node here; they are what the sockets are documented to do. The one fact checked in this
  repository is that nothing stops the connection.
- **What would break if all unix sockets were refused.** `git` over ssh needs the agent only to use the owner's keys, and a confined agent
  cannot read `~/.ssh`, so key-based ssh from a confined agent works today only through the ssh-agent: that is the thing being closed.
  The agent's own mesh socket (`Sandbox::sockets`) and its private temp folder must stay. On macOS name resolution goes through a unix
  socket (`/var/run/mDNSResponder`), so it must be allowed or every network lookup fails (to be measured by the implementing PR; the
  profile cannot be written blind). On Linux `/dev/log` (syslog, optional), the name-service cache and systemd-resolved's socket are
  used by name lookups on some systems; glibc falls back where they are missing.

## Options
1. **Document only.** Cheap, leaves a hole `worktree` is sold as closing ("reduces what a confused agent can touch").
2. **Scrub the environment only.** Stops accidents, not an agent that looks for the socket. A good first step, not the decision.
3. **Allow-list of unix sockets, deny the rest** (chosen). Per system, with the mechanism each offers:
   - **macOS:** Seatbelt can say it today: `(deny network-outbound (remote unix-socket))` then `(allow ... (remote unix-socket (subpath ...)))`
     for the allow-list, the same forms `macos.rs` already writes for `worktree-offline`. No kernel limit.
   - **Linux:** two Landlock features, neither on every kernel. Scoping of abstract unix sockets (ABI 6, Linux 6.12) stops connecting to
     abstract sockets created outside the agent's own domain (X11's abstract socket, `unix:abstract=` D-Bus). A right for pathname sockets
     exists in a later ABI (9, as I understand the kernel documentation; the machine here reports 8 and cannot test it). On older
     kernels there is **no mechanism**: seccomp cannot read the path in `sockaddr`, and a network namespace would break everything else.
   - **Windows:** a restricted token already refuses a pipe or object whose ACL names no restricting SID; AF_UNIX sockets there were not
     measured. Not decided.
4. **Make `worktree` refuse to start where it cannot enforce this.** Too harsh for older Linux: `worktree` would stop working on kernels
   that run it today. Rejected as the default; an owner may ask for it.

## Decision
1. **Scrub, on every system, now.** A confined agent's environment never carries `SSH_AUTH_SOCK`, `GPG_AGENT_INFO`,
   `DBUS_SESSION_BUS_ADDRESS`, `DOCKER_HOST`, `TMUX` or `TMUX_PANE` from the node (listed in `agora-node`, applied through the existing
   `env_remove` patterns; a manifest's own `[process] env` still wins). The owner may let one through with a policy line
   `sandbox.pass_env = NAME, ...`. This is honest as a first step only.
2. **Deny unix sockets outside an allow-list under `worktree` and `worktree-offline`, where the system can say it.**
   - macOS: the Seatbelt form above, in `agora-platform/src/macos.rs` only.
   - Linux: Landlock scoping of abstract sockets where ABI >= 6; pathname-socket control where the kernel reports it; both added
     to the ruleset in `linux.rs`, chosen by the version the kernel reports, as the truncate and refer rights already are. On a
     kernel with neither, nothing changes and `agora doctor` says "unix sockets are not restricted on this kernel (needs Linux X)".
3. **The allow-list.** The agent's own mesh socket; its worktree; its private temp folder; on macOS `/var/run/mDNSResponder` and the
   other system sockets the implementing PR measures a real agent to need; on Linux the same measured set. The owner adds to it with
   `sandbox.sockets = <path>, ...` (absolute or `~/`; relative paths dropped, as for `sandbox.read`). A node's own folders stay closed
   as today, and ADR-0082's token still guards the control socket.
4. **The sockets are fields on the existing `Sandbox`** (`sockets` already exists): no new type, no `cfg` outside `agora-platform`.
5. **Threat model wording** (no new T-id): the T8 row (agent escapes its worktree) gets a sentence saying that under `worktree` a
   confined agent can connect to any unix socket the user can (ssh-agent, gpg-agent, the session bus, docker, tmux, X11), that the
   environment scrub covers only the variables, and which systems enforce the allow-list once this is implemented. T16 keeps naming
   the control socket only. The same sentence is added now, in this PR, as a fact about today (it does not depend on the decision).
6. **`agora doctor`** names per machine: unix sockets restricted (yes / no, and why not) and which socket variables the node would have
   scrubbed.

## Not decided here
- The exact macOS and Linux allow-list: it must be measured with real agents (Claude Code, Codex) by the implementing PR.
- Windows named pipes and AF_UNIX under ADR-0050.
- TCP to `localhost` (a local proxy, an SSH tunnel on a port): `worktree` has no network rules; ADR-0047 `worktree-offline` is the answer.
- Whether `worktree` may one day refuse to start where the mechanism is missing (option 4).

## Consequences

- The node uses a compact worktree-derived name for each private temp folder (t-5285). A 48-byte Mac `TMPDIR`, three separators
  and Agora's eight-byte folder use 59 bytes of the 104-byte Unix socket path field before a helper's own components. The
  folder keeps the same confinement policy. Program-directory auto-grants refuse both the current and legacy names. A failed
  start cleans up only a new folder it created. Removing the worktree cleans up both names.
- A confined agent can no longer sign with the owner's ssh-agent or start a program through the session bus, on macOS and on Linux
  kernels that have the rights. `git push` over ssh from a confined agent stops working if it relied on the agent; the owner's way is
  to push from their own checkout, or to list that one socket with `sandbox.sockets`, knowing that it hands over every key in the agent.
- On macOS a missing allow-list entry shows as a broken tool (DNS, a dev server using a unix socket in `/tmp`): the cost of an allow-list.
  The implementing PR measures common tools and ships the list in `docs/security/sandbox-recipes.md`.
- No hot-path impact: the rules are made once per agent start.
- Old Linux kernels keep the hole, and say so in `doctor`.

## Open questions (for the maintainer)
1. Is the environment scrub (decision 1) acceptable as the first step to ship alone? Proposed: yes.
2. Should the allow-list be the default under `worktree` on macOS, or only `worktree-offline` plus an opt-in `sandbox.sockets = restrict`? Proposed: default under `worktree`; the sandbox exists for this.
3. On a kernel that cannot restrict pathname sockets, run `worktree` anyway with the `doctor` note? Proposed: yes (option 4 stays an owner's choice).

## Built
Built on 2026-11-17 (issue #547). Step 1 on every system: `agora-node::sandbox` (`SOCKET_VARIABLES`, `sandbox.pass_env`, parsed by `parse_pass_env`
where one entry that is not a plain name empties the list; `sandbox.sockets` as paths), applied through `env_remove` at a confined terminal start;
an adapter agent's environment is an allow-list that never held these names, and `pass_env` does not change that (a choice this PR made). Step 2 in `agora-platform` (`Sandbox::confine_sockets`, `socket_confinement()`): Linux Landlock scoping of abstract sockets from ABI 6 (tested here, ABI 8). The kernel headers and the `landlock` ABIs available when this was built have no right for pathname sockets, so on Linux those are not restricted and `agora doctor` says so (`sockets-abstract`); nothing pretends otherwise. Open question 3 as proposed: `worktree` still starts on such a kernel. The allow-list is the agent's mesh socket,
its worktree, its private temp folder (macOS), the name resolver and the owner's `sandbox.sockets` (entries under the node's own folders, also through a link, are
ignored). **macOS step 2 is on.** Its first version nested a second `subpath` inside `remote unix-socket`, so `sandbox-exec` refused the whole profile (exit 65, `unexpected sbpl-filter argument`) and the agent never started; CI showed that as a confined `git commit` with no output within 15 s, and it was first taken for a stalled rule. Fixed in step 2's follow-up (one filter form per `remote unix-socket`), the `UNIX_SOCKET_DENY_VERIFIED` switch is gone, and a macOS-only test runs every profile shape through `sandbox-exec`. Measured on a real Mac (macOS 27.2.1) by the macOS developer on 2026-11-17: the agent's own socket connects, another one is refused (negative control: it connects without the rule), the name resolver works, a confined `git commit` with the copied identity works, and `agora-node`'s suite passes. **Still unmeasured with real agents:** the other system sockets (DNS in every tool, git over https, cargo, npm, Claude Code, Codex under `worktree`, the agent's mesh bridge reconnect, the ADR-0082 control socket); the allow-list holds only `/private/var/run/mDNSResponder` and the owner adds more with `sandbox.sockets`. `agora doctor` reports the rule as in place and says what is unmeasured.

## Amendment A: the Windows rule (Accepted, 2026-12-01)

Status: **Accepted** 2026-12-01: the maintainer's words, "ben ADR-0083 Ek A yı kabul ediyorum" ("I accept ADR-0083 Amendment A"),
passed on by agent-113. Proposed the same day by white/agent-73 (M2.3). It answers the item "Windows named pipes and AF_UNIX under ADR-0050" in "Not decided here".

**What was measured** ([review of 2026-12-01](../reviews/2026-12-01-windows-socket-rule.md), WHITE, Windows 11):
- A confined agent (ADR-0050: restricted token, Low integrity) is refused these, while the same probes connect when not confined:
  - the user's own named pipe;
  - Docker Desktop's `\\.\pipe\docker_engine`;
  - an AF_UNIX socket outside its folders.
- It reaches an AF_UNIX socket in its own worktree.

The reason is the token itself. A connection asks for write access. A restricted token gets it only where:
- the object's ACL names one of its restricting SIDs for writing (the agent's own SID, Everyone, Users; the logon SID too until t-817 (b));
- and the object is labelled Low.

Only the folders the node grants the agent are labelled Low.

**Decision** (as proposed):
1. **Windows reports the rule as in place.** `socket_confinement()` answers `Full` on Windows while the Windows confinement is on, and
   `None` while it is off (ADR-0050, off by default). No new mechanism: the token already enforces it. `agora doctor` says it in
   Windows words (a new message: the confinement refuses pipes and sockets the agent was not given; measured on 2026-12-01). The
   remaining gaps it names are the ones the review lists: a Low-labelled endpoint that grants Everyone or Users, and TCP to localhost.
2. **The owner's `sandbox.sockets` on Windows.** An AF_UNIX socket file the owner lists is granted to the agent like a write path:
   the agent's entry and the Low label, recorded in the confinement ledger and taken back when the agent ends. A named pipe cannot be
   listed: granting it would change another program's ACL. `agora doctor` names an entry it ignores for that reason.
3. **A Windows test** (`agora-node`, the confinement switched on for its process, like `confined_account_folder.rs`). A confined agent:
   - reaches its own mesh pipe and a socket in its worktree;
   - is refused the test's own user pipe (the platform's `local_listen`) and an AF_UNIX socket outside its folders;
   - each case has a negative control that connects without confinement.

**Not proposed:** a rule for TCP to localhost (`worktree-offline` is the answer there, and it is not built on Windows).

**As built** (2026-12-01):
- `socket_confinement()` answers `Full` while `AGORA_WINDOWS_CONFINEMENT` is on; `agora doctor` says it in Windows words
  (`sockets-token`) and names the named pipes in `sandbox.sockets` that it ignores (`sockets-pipes-ignored`).
- The grant takes only an entry that is an AF_UNIX socket file when the agent starts (a reparse point tagged `IO_REPARSE_TAG_AF_UNIX`).
  A folder, a regular file listed by mistake, a path not made yet and a named pipe are left out, so a wrong entry never makes a file
  writable to the agent. So is a socket whose own ACL lets `Users` or `Everyone` write (the check write folders get,
  `broad_write_grant`): labelled Low it would be open to every Low process on the machine. A socket the owner's service makes after the
  agent started is reached from the agent's next start.
- A socket is not a write path (found by an automated security review of the first version): each is opened once as itself (a link
  or junction at that name is opened, never followed), checked and changed through that handle only, and nothing is inherited. Its
  entry is only what a connection asks for (`FILE_WRITE_DATA` and `SYNCHRONIZE`, measured), and its label inherits nothing. Its ledger lines are of their own
  kind (`#socket`, `#socketlabel`), so the end of the agent and recovery reopen it the same way and leave alone a name that is no
  longer a socket. A name swapped for a junction after the check (in a folder an agent may write) therefore reaches nothing. Treated
  as a write path, it would have given the agent, through the path, write access and the Low label on the junction's whole target, and
  the take-back would have walked that target. Like a folder's, a socket's label is shared: it stays while another live agent uses it,
  and one the user put there on purpose is left as it is.
- The tests:
  - `crates/agora-node/tests/confined_sockets_windows.rs`: one confined agent and one not confined run the same probes through the
    node's supervisor, its mesh hook serving each agent's own pipe. The listed socket carries the agent's entry (`WD`, `S` and nothing else) and the
    Low label while it runs, and neither after. Neither a listed regular file nor a listed socket every user may write gets either; the
    agent cannot reach that socket, the control can. Two confined agents share a listed socket until the last one ends.
  - `winconfine`: a junction, a folder, a plain file and a missing path are never opened as a socket; a swapped name is left alone by the
    take-back, its target untouched.
  - Without the grant, or without the broad-writer check, or with a wider entry, the tests fail.
- Follow-ups of the reviews of 0048689b (the first push), same day:
  - The entry was read and write (`FILE_GENERIC_READ | FILE_GENERIC_WRITE`). That let the confined agent strip the socket's reparse
    tag (`fsutil reparsepoint delete`, measured), after which the take-back no longer found a socket and left the entry and the label
    on what became a plain file. Now the entry is only what a connection needs (the agent's `fsutil` is refused, also measured), and
    the take-back also cleans a plain file at that name, the same socket without its tag (a user's own process can still strip it).
    It still leaves alone a folder, a link or a junction.
  - The broad-writer check, for sockets and folders to write alike, also refuses a write entry for the logon SID of the node's
    process (agent-113's review). That SID is in every confined agent's restricting list, so a folder or socket it may write would,
    once labelled Low, be open to every confined agent of the logon session. *2026-12-06 (t-3040):* no longer. Since t-817 (b) the
    restricting list holds no logon SID, so such a grant opens nothing to a confined agent, and the check refuses only `Users` and
    `Everyone` write grants (ADR-0050, note of 2026-12-06).

## Amendment B: Linux, the kernel's own right and the kernels without it (Accepted 2026-12-22, t-12813)

Proposed by gmktec-ubuntu/agent-69 for the project leader (blackview/agent-305). Accepted as recommended on 2026-12-22: option (c) with the
build of part 1, and the one new field from the node that (c) needs; no other schema change (the maintainer's "her şey evet" to the list of open decisions, about 10:49, relayed by blackview/agent-305).
Part 1 is built and tested on Linux 7.3 (t-12834). The node says the field and the hub hands it to every window that sees the machine
(t-10728, 2026-12-25). Where it is not `full`, the label's tooltip says that this protects against mistakes, not against an agent that
tries to get out. The rule for it: the field only ever takes away from the label and never adds, since it speaks of the machine,
and an agent kept since before an update may be held to less.

### What was seen

On gmktec (Linux 7.0, Landlock ABI 8), a terminal agent started by a scratch node had the user's service manager run a unit (`true`). It
worked under `sandbox = worktree` and under `worktree-offline`, with the environment as given and with the path written by the agent
itself. The agent was confined: a write to its HOME was refused. So the scrub of decision 1 does not stop it. What a unit started this way
may do beyond `true` was not tried; it is started by the service manager, not by the agent.

A confined job was not tried. It has the same Landlock rules and can write the same path, so the same is expected.

### 1. The kernel's right: already decided, now it exists

Decision 2 says "pathname-socket control where the kernel reports it". Linux 7.1 has it: Landlock ABI 9,
`LANDLOCK_ACCESS_FS_RESOLVE_UNIX`. Checked in the source of the released tags: v7.0 has ABI 8 and no such right, v7.1 has ABI 9 and the
right. The kernel's documentation says that it refuses `connect` and `sendmsg` to a socket by its path, for servers made outside the
agent's own Landlock domain, with `EACCES`; servers the agent starts itself stay reachable.

This needs no new decision, only a build, as a card of its own. It covers terminal agents, chat agents and jobs alike, since all of them
get the ruleset. To measure there, with tools and no real agent:

- **The allow-list.** The agent's mesh socket, its worktree and `sandbox.sockets` are already in the plan. A name lookup may need
  systemd-resolved's socket.
- **What breaks.** Under this rule the shared helpers of WrongStack, whose sockets are in `/tmp`, are outside an agent's domain. A job is
  a domain of its own, so it would not reach a server its agent started in `/tmp`.
- **The rule names a folder, because it names files.** Landlock ties a rule to the file that is there when the agent starts, not to its
  path. A node that starts again makes the agent's mesh socket anew at the same path, and the rules of an agent that kept running would
  not cover it. So where the right is used, a confined agent's socket is `<node dir>/m/<agent>/s` in a folder of its own (made before the
  start, owner only, kept until the agent ends, no write grant on it), and the rule names that folder. That the folder is there is the
  record of which path the run was given. Every other agent keeps `<node dir>/m/<agent>.sock`. The same holds for a socket listed in
  `sandbox.sockets`: when its service restarts, a running agent loses it until it is started again. The node does not widen the rule to
  that socket's folder.
- **A machine to test on.** None of the project's Linux machines has 7.1 (gmktec and blackview have 7.0). A disposable virtual machine
  on gmktec would do: QEMU is there (KVM too, but the node's user may not open it, so without KVM or after the maintainer gives
  access). It takes a cloud image of a distribution below that has 7.1 or newer, and is deleted afterwards. Nothing is downloaded
  before the maintainer says so.

**Tested on 2026-12-22** in such a machine (Ubuntu 26.10's cloud image, Linux 7.3.0, Landlock ABI 11, without KVM; deleted since), with
stand-ins for the agents and a scratch node:

| | Terminal agent | Chat agent | Job |
| --- | --- | --- | --- |
| The user's service manager runs `true` | refused | refused | refused |
| Session bus, an ssh-agent's socket | refused | refused | not tried |
| A server in `/tmp` | refused | refused | refused, its own agent's server there too |
| A socket listed in `sandbox.sockets` | connected | connected | not tried |
| A socket in the worktree, one it made itself | connected | connected | connected |
| Its mesh socket, also after two node restarts | works | works | not tried |

The terminal agent's name lookup, `git ls-remote` over https and `git commit` worked with nothing added to the list. An agent that is not
confined reached everything. No real agent was run there.

Which kernel each distribution gives, from its own package pages on 2026-12-22:

| Distribution | Kernel | Has the right |
| --- | --- | --- |
| Arch | 7.3.9 | yes |
| Fedora 44, 45 | 7.3.10 | yes |
| Debian testing | 7.3.9 | yes |
| Debian stable | 6.12.122 | no |
| Ubuntu `stonking` | 7.3.0 | yes |
| Ubuntu `resolute` | 7.0.0 | no |
| Ubuntu `noble` | 6.8.0 | no |

"Yes" is by version number; of these only Ubuntu `stonking` was run. When the last three get 7.1 or newer was not found.

### 2. Kernels before 7.1

**(a) Hide the sockets with ADR-0151's mount namespace.** Measured on gmktec with a stand-in (`bwrap`, then the Landlock rules), an empty
folder over `/run/user/<uid>` and `/dev/null` over the docker socket:

| | Today | Hidden |
| --- | --- | --- |
| The user's service manager runs `true` | runs | refused, no such file |
| Session bus, gpg-agent | connected | no such file |
| Docker socket | connected | refused |
| The session bus through `/proc/<another process>/root` | refused | refused |
| Taking the cover away from inside | - | refused |
| A name lookup | works | works |

It is a list of what to hide, not of what is allowed. A socket in `/tmp` stays, because an agent works in `/tmp`: a tmux server there still
takes keystrokes into the person's shells, and X11 has its socket there too. It exists only where the owner ran
`agora confinement enable-namespaces`, and only for terminal agents, not for chat agents or jobs. By reading, not measured, it also takes
the desktop from the agent's tools: Wayland, sound and the keyring have their sockets in that folder. It would close the easiest doors and
leave the sentence "a program that wants out can get out" true.

**(b) Refuse to start confined agents there.** Option 4, rejected for the reason given above: `worktree` would stop on most Linux machines
of today.

**(c) Keep it as it is, and say it where the person sees it.** `agora doctor`, the guide and the threat model say it since t-12813. The
window still says "Confined to its folder" on every machine alike. It could say on such a machine that this guards against mistakes only.
The window does not know today which machine can hold the rule, so this needs one new field from the node: a schema change.

**Recommended: (c)**, with the build of part 1. Not (a): it costs the agent's tools and does not change what may be promised.

### Question for the maintainer

On Linux older than 7.1, a confined agent is kept from mistakes but not from getting out on purpose. May confined agents go on starting
there as today, if the window says so next to "Confined to its folder" (one new field in the protocol)? Recommended: yes. Answered yes on
2026-12-22.
