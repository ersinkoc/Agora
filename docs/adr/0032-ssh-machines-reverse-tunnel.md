# 0032. Machines reachable only by SSH: the hub keeps a reverse tunnel
Status: Accepted
Date: 2026-11-08
Accepted: 2026-11-08 (maintainer's explicit approval in chat)

## Context
Many machines can be reached with `ssh` from where the hub runs but cannot dial the hub: no inbound route to the hub, a
corporate network, a server without a public name. ADR-0011 says the SSH bootstrap "uses the same framed protocol over the SSH
channel's stdio", and `agora node stdio` exists for that. But it bridges the node's local control socket, which is the
command protocol of the machine's owner, not the uplink a node speaks to the hub (events up, acks, routed commands, terminal
relays, mTLS identity). Making the hub speak the control protocol over stdio would mean a second way to be a node: a second
identity check, a second event path, and a hub that dials out instead of being dialed.

## Decision
Keep one way to be a node: it dials the hub with its certificate (ADR-0013, ADR-0015). For an SSH-only machine the hub makes
that dial possible by holding a **reverse tunnel** open:

`ssh -N -T -R 127.0.0.1:<port>:<hub listen address> <destination>`

The node on that machine is enrolled and run as usual, with the hub address `wss://localhost:<port>/`. Everything else (enrollment,
mTLS, events, acks, routed commands, relays, autonomy while the tunnel is down) is unchanged and needs no new code on the node or
new message in the protocol.

- **Where it lives.** A small dialer in `agora-hub` reads `<hub dir>/ssh-machines`, one machine per line: `<name> <ssh
  destination> [remote port]` (default port 17443; blank lines and `#` comments skipped, bad lines counted and ignored like
  `notify` and `trusted-devices`). `hub run` starts one supervised `ssh` child per line and restarts it with backoff
  (1 s doubling to 60 s, reset after a minute of uptime). It uses the system `ssh` binary, so keys, agents, `ProxyJump` and
  `~/.ssh/config` behave as the user already set them up. No SSH library is added.
- **Options the hub always passes:** `BatchMode=yes` (never prompt), `StrictHostKeyChecking=yes` (the host must already be in
  `known_hosts`; the hub never trusts a new host silently), `ExitOnForwardFailure=yes`, `ServerAliveInterval=15`,
  `ServerAliveCountMax=3`, `ClearAllForwardings=no`. The destination is passed after `--`, and is refused if it starts with `-`
  or contains whitespace, so a line cannot inject an option.
- **Bootstrap.** `agora hub ssh add NAME DESTINATION` appends the line and prints the two commands to run once on the machine
  (`agora node enroll --hub wss://localhost:<port> --ca <ca> --code <code> --id NAME`, then `agora node run`); the CA certificate
  is public. Installing the `agora` binary on the machine, and enrolling remotely through the tunnel, are separate follow-ups
  and out of scope here.
- **Status.** The dialer's state per machine (connecting, up, down with reason) is shown by `agora hub ssh` (list) and logged;
  whether the node itself is online remains what the node's own events say.

## Security
- The forwarded port is bound to the machine's loopback only. Another local user on that machine can reach it, but a connection
  without a valid, unrevoked client certificate can do nothing except try an enrollment code, and enrollment attempts are
  already rate limited and locked out hub-wide (ADR-0015). The threat model gets this row.
- The hub's server certificate must name `localhost` (it does by default; `--name` adds others), otherwise the node's pinned
  verification fails, which is the safe direction.
- The SSH account on the machine needs no shell privileges beyond being allowed to forward a port; the hub holds no password and
  never stores a key (it uses the user's agent or key files as configured).
- Nothing here widens node policy or lets the hub act without a signed approval (ADR-0020).

## Consequences
- No protocol, schema or node change; one hub module, one hub-dir file, two CLI commands (`hub ssh`, `hub ssh add`).
- ADR-0011's bootstrap sentence stays true for what it described (`node stdio` is kept for tools that want the control protocol over
  SSH), but the hub's SSH support uses a tunnel instead of stdio. This ADR does not supersede ADR-0011; it records that the
  stdio bridge is not the hub's path.
- Tests use a fake `ssh` (a script that records its arguments and listens on the forwarded port) so CI needs no SSH server;
  one manual check against a real host is listed in the PR.

## Alternatives considered
- Hub speaks the node control protocol over `ssh host agora node stdio`: second identity and event path, and the hub would need
  to invent acks and resume for a protocol that has neither. Rejected.
- An embedded SSH client library: a large dependency with its own key, agent and config handling that users would have to learn
  again. Rejected for the system `ssh`.
- Always require an inbound route (VPN, public name): fine where available and still the default; this only adds the SSH-only case.

## Status of the build (2026-12-13, t-6776)

Corrections to text above, found by the ADR sweep 0001-0099 (`docs/reviews/2026-12-12-adr-sweep-0001-0099.md`); no decision is changed.

- "Installing the binary on the machine ... separate follow-ups" is done by ADR-0034.

## Amendment A. A tunnel that was cut frees its own port (2026-12-25)

**Status: Accepted** (the maintainer, 2026-12-25).

### What happens today

The hub's `ssh` notices a dead line after 45 seconds and dials again. The far `sshd` has no such limit by default: its old session keeps
the port until TCP itself gives up, which can take hours. Every new dial then ends at once, because the port is taken
(`ExitOnForwardFailure=yes`), and the machine stays offline until somebody signs in there and ends the old session. The node on the
machine is enrolled with `wss://localhost:<port>/`, so the hub cannot simply use another port: nobody can tell the node while it is cut off.

### Decision

Where the account may run a command, the tunnel runs one small `sh` script on the far machine instead of `-N`. The script is part of the
`ssh` command line; nothing is written to the far machine's disk.

- The hub sends one empty line every 15 seconds. It carries no data. When none came for five looks in a row, 15 seconds apart, the script
  ends the `sshd` process of its own session, which frees the port. The hub's next dial (at most 60 seconds apart) then gets in.
- **How the time is counted.** Plain `sh` has no `read` with a limit (`dash` has none), so a second small process counts the looks and each
  line sets its count back to nothing. A look is a `sleep` of 15 seconds, not a comparison of clocks: when the far machine slept, at most
  one look is over at once after it wakes, and a line that is alive has a full minute more to say so.
- On the hub's side the lines decide nothing. `ServerAliveInterval` and `ServerAliveCountMax` go on saying whether the connection is dead,
  and a line that cannot be written does not keep a dead `ssh` running.
- **It can end nothing else.** The script looks for no process and is given no number from outside. At its start it notes its parent. It
  is a guard only when that parent is an `sshd` process of the same user (named `sshd`, or `sshd-session` since OpenSSH 9.8; no other name
  counts), and it ends it only while it is still its parent. With anything
  in between (a wrapper, `tmux`, a forced command) it is no guard.
- **A shared connection is not ours to end.** When the person's `ssh` settings share one connection to that machine between sessions
  (`ControlPath`), the far `sshd` process carries their other sessions too, and a hub that stood still for 75 seconds would end those.
  So before each dial the hub asks `ssh -G`, with the same arguments, what the settings are. Unless the session is its own, it dials
  with `-N` as before, on the shared connection (some machines are reached only through one signed in by hand), and says so in one line.
  The same when the settings have a command or an input of their own (`RemoteCommand`, `StdinNull`, `SessionType`), which leave the
  script no place, and when `ssh -G` fails or takes more than 10 seconds. With the guard the dial itself says `ControlPath=none`, so a
  change of the settings in between cannot put it on a shared connection.
- **What a dial on an open shared connection does** (measured 2026-12-26 with OpenSSH 10.5): `ssh -N -R` hands the forward to that
  connection and ends at once with status 0, and the forward works. So the tunnel is up when the dial ended with status 0 and
  `ssh -O check` answers; one of the two is not enough. The same dial is made again every 15 seconds, which shows whether the forward is
  still there. It also keeps a connection with `ControlPersist` open for as long as the tunnel is wanted. When the tunnel is no longer
  wanted, `ssh -O cancel` takes away this one forward, asked by the connection's path without the person's settings, since `ssh` would
  otherwise end their own forwards with it. The connection itself is never ended. A hub that stops
  while such a dial runs or is asked about waits for its end, a few seconds at most, and takes the forward away the same way. A dial
  that has not ended a second after the stop is ended, and may leave its forward there. Windows' OpenSSH shares no connections: nothing
  changes there.
- When its input ends, the script ends at once and touches nothing: a clean close is not a cut. No process of it is left behind.
- An account without a shell, with a forced command, or on Windows falls back to `-N` as today. The hub remembers this until it
  starts again, so it does not try at every dial. The settings are still asked for before each dial, so a shared connection turned on
  later is used. "The account needs no shell privileges" stays true; such a machine only lacks the guard, and the guide names
  `ClientAliveInterval 15` and `ClientAliveCountMax 3` for its `sshd`.
- A session an older version left behind has no guard. The hub says that the port is held there, and does not try to end it: nothing
  proves whose it is.

### What it costs

The hub runs a command on a machine where it ran none for the tunnel itself. The command is fixed text of the program: the machine's name,
the port or anything else from the configuration is never put into it. It runs with the rights of the account the owner already chose, and
it does not change what the hub or a node may do (ADR-0020).

### Options

1. Keep `-N` and only say that the port is held. The person still has to sign in to the far machine, or change its `sshd`.
2. Sign in a second time and end whoever holds the port. It has to guess whose process that is.
3. **Recommended:** the guard above.

### Acceptance checks

- With a real `sshd` on loopback, in a folder of its own and without a change to the system's: the client is stopped, the port is free
  within 90 seconds, and the hub's tunnel is up again without a person. A clean close leaves no process and ends nothing.
- The script under `sh`, `dash` and `bash`, and on macOS: both names of the parent are taken. A parent that is no `sshd`, another user's
  `sshd`, and a parent that changed are never ended.
- A refused command falls back once and is remembered. The lines sent are empty.
