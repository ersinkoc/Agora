# Evidence audit: what a second user on the same Linux machine reaches of a person's Agora (t-5219)

Date: 2026-12-09. Baseline: `526f78537`. Roadmap: M1.5, review debt. Machine: blackview, Linux 7.0.0.

## Question

Another account on a shared Linux machine is not the person. What of the person's Agora can it read, write, enter or connect to?
- `~/.agora` and everything Agora keeps in it: the hub's folder, the node's data, the link, the logs, the agents' worktrees;
- the control socket, the mesh sockets and the holder's endpoint, by file or abstract name;
- what Agora puts in the shared temporary folder;
- the login service unit;
- loopback listeners.

Contracts, from [the threat model](../security/threat-model.md):
- T11: per-user sockets with owner-only permissions;
- T15a: the session ledger;
- T47: the holder's endpoint;
- T61: chat transcripts, 0600 in a 0700 folder;
- the hub folder, which only the user can enter (`crates/agora/src/hubcli.rs`);
- the asset table's "source code and uncommitted work": the person's code stays as reachable as the person left it. Agora gives no
  other user access the person never gave. The lead set this as the contract for worktrees on this card, from the asset table and T11.

## Method

- **A disposable home only.** Each run makes its own folder holding a home and a shared temporary folder (1777). The home is 0755 on
  purpose, so only Agora's own modes stand between the second user and its files: a stricter test than a 0750 home. Agora is run with
  that `HOME` and no `AGORA_HOME`, so it makes `~/.agora` itself, as a person's first run does. The running hub and node of this
  machine, and the person's own `~/.agora`, are never named or mounted.
- **The person's whole lifecycle.** The person:
  - starts a hub (`hub run`) and takes a code;
  - enrolls a node with it;
  - makes two repositories: `demo`, and `private` (0700, holding a `secret.txt` with a known word);
  - starts the node with both projects;
  - starts a shell agent in `demo`, and one in `private` in a worktree of its own (`--worktree`);
  - signs in with `hub login`.
- **The second user.** No sudo, no second account, and unprivileged user namespaces are refused here (AppArmor). So the second user
  is uid 1001 in a container (`docker run --user 1001:1001 --cap-drop ALL --security-opt no-new-privileges`), in the host's process,
  network and IPC namespaces (`--pid host --network host --ipc host`). It sees the host's `/proc`, abstract unix sockets and
  `127.0.0.1`. The run folder is mounted at its own path, so its files are the same inodes. Only the agora binary is added, read-only.
- **What it tries.** It lists everything under `~/.agora` that it can read, write or enter. It does the same for the shared temporary
  folder. It connects to every unix socket of the run, and to every abstract socket the run's processes listen on (`ss -xlp`). It asks
  the node's control socket for its agents. It reads the private project's file directly, and searches `~/.agora` for its word.
- **Controls, in every run.**
  - Its file made in a 0777 folder has uid 1001 on the host.
  - It reads a 0644 file and connects to a 0666 socket of the person's.
  - It runs the binary.
  - It can't read the 0700 project's file directly.
- **Evidence.** The harness is `.temp_files/prove_F2560_second_user.sh` (ignored folder), run with `umask 022` and with `umask 002`,
  twice each, against the baseline's binary, then the fixed one.

## Finding F2560

**A 0700 project's code was readable by any user on the machine, through the copy in an agent's worktree.** Agora made `~/.agora`
and `~/.agora/worktrees` with the umask's mode, 0755 under the usual 022 (0775 under 002). A worktree is a new checkout, made with the
same umask. So a worktree of a project the person had closed to everyone (0700) was readable by every other user. Agora gave access
the person never gave. Also, the names in `~/.agora` (`hub`, `data`, `link`, `logs`, `run`, the sockets) were listed by anyone.

| Run (baseline `526f78537`) | `~/.agora` and worktrees reached | Secret copies readable | Everything else |
| --- | --- | --- | --- |
| umask 022, run 1 and 2 | 5 entries | 1 (`worktrees/shell-…/secret.txt`) | none |
| umask 002, run 1 and 2 | 5 entries | 1 | none |

Every run printed `CONTROL OK`, the direct read of the private file refused, and `PROBLEM CONFIRMED`.

**The fix.**
- `~/.agora` is made 0700, or closed to 0700 when an older version left it open. This goes through `ensure_private_dir`: never
  through a link, and only a folder that is the person's own.
  - It happens on every path that makes it: `agora node run`; `agora hub run` with the hub in its default place; the front door's
    start; `agora supervise`, which a login service runs; `agora service install`; `agora hub standby run`.
  - A folder that is a link (a home kept on another disk) or another user's is left as it is, and said in the node's log.
- The node does the same for its worktrees folder at its start.
- Every worktree start goes through `make_worktree`, which checks the folder again before making anything. On Linux and macOS, a
  worktrees folder that belongs to another user (or cannot be opened to check) refuses the start, with `node.policy_denied` and rule
  `worktrees_not_owned`, before any branch or folder is made. On Windows the same check also refuses a folder an elevated run made
  (owned by Administrators) that the person still uses, so there it is only said in the log. A link is said in the log, and the
  start goes on.
- The nodes already running on the four machines close their folders at their next start: `~/.agora` and its worktrees, made open
  by older versions, become 0700 then, with no step from the person.

**Regression tests**, seen failing on the baseline, then passing:
- `crates/agora-node/tests/private_worktrees.rs`:
  - a missing worktrees folder is made 0700 (baseline: 0775 under the runner's umask);
  - an open one is closed;
  - a folder of another user is refused (the filesystem root, which keeps its mode; skipped when run as root). On the baseline:
    `internal`.
- `crates/agora/tests/hub_cli.rs` `agoras_folder_and_the_worktrees_are_the_persons_only`, under `umask 022`:
  - the folder a hub makes (baseline: 0755);
  - the folder and worktrees a node makes;
  - an open pair closed at the next start.

After the fix, all four runs printed `PROBLEM NOT REPRODUCED`: no entry of `~/.agora` or the worktrees reached, and no copy readable.

## No finding

- **Inside `~/.agora`.** Even on the baseline, with `~/.agora` open, nothing below it was readable, writable or enterable: `hub/`,
  `data/`, `link/`, the logs and the transcripts.
- **Sockets.** No socket of the run was connectable: the node's control socket and the two agents' mesh sockets, the run's three
  unix sockets. The control socket did not answer. The run's processes listen on no abstract socket. The holder's endpoint was not
  among them (the run's node kept its agents itself), so T47 rests on [its own record](2026-12-09-evidence-audit-holder-link.md).
- **The shared temporary folder.** Nothing of the person's in it was readable or writable.
- **Loopback.** The hub's only listener is `127.0.0.1`, behind TLS and a client token. Signing in and the token's reach are in
  [the front door's record](2026-12-09-evidence-audit-front-door.md).
- **The login service unit**, read statically and never installed live (`systemctl --user` could reach the real user manager). It is
  written 0600 into a 0700 folder, never through a link, and holds only `PATH`: no token or secret
  (`crates/agora-platform/src/linux.rs`, `unit_text`, `write_unit`).
- **Logs.** The supervisor's logs and the logs the front door starts a role with are opened through `open_append_private`. They are
  created 0600, never through a link or a second name, and an existing one is closed through its own handle.

## Boundaries

- The second user is a container process. It shares the host's processes, network and IPC, and the run folder is the same files. Its
  view of mounts outside the run folder (`/tmp`, `/run/user`, `~/.config`) is the container's own. So the person's real `/run/user`
  and the systemd unit folder were read in code, not tried by a second user.
- macOS and Windows were not run here; the lead starts CI for them after the push. macOS takes the same Unix path as Linux. On
  Windows, `ensure_private_dir` sets an owner-only ACL. The regression tests are Unix only.
- No real agent: the agents were shells from a manifest of the harness.
