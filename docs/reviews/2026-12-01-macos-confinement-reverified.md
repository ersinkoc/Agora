# 2026-12-01: macOS confinement re-verified on current main (t-598)

The macOS agent re-ran the ways out of the 2026-11-14 review ([2026-11-14-macos-confinement-and-terminal-client.md](2026-11-14-macos-confinement-and-terminal-client.md))
against main at 38bd0dff. Since then the Seatbelt profile gained grants:
- the hooks file, read only (ADR-0118 decision 8);
- the node's own program;
- the agent's own mesh socket;
- the workspace clean-up and account folders;
- preview ports.

Setup: a real Mac (Darwin 27.2, arm64). A scratch Agora home under `~` with a scratch git project, and `agora node run` with
`sandbox = worktree`, then `sandbox = worktree-offline`. Two `shell` agents each time, each in a worktree the node made. The probes ran
inside agent A (`agora agent prompt`), as scripts copied into its own worktree, and wrote one line per check. Nothing touched a real
node, and everything was removed afterwards.

**Result: no way out.** Every escape was refused. What stayed open is what the design says.

## `sandbox = worktree`

Refused:
- writing outside the worktree: the Agora root, the user's home, the main checkout;
- the node's data: reading `policy`, listing `data`, `events`, `sessions`, `git-config`, `workspaces`; writing into it; a folder of
  secrets;
- another agent's hooks file below `data/hooks`;
- listing the node home;
- reading the node's log beside the home (any file below `~` the agent is not given; it could not even read a script there);
- the control socket, and the other agent's mesh socket in the node's socket folder;
- the other agent's worktree (reading and writing) and its private temp folder (listing and writing);
- writing the node's own program (reading it is refused too; running it works, as the mesh bridge needs);
- a symbolic link in the worktree to the node's `policy`, a hard link to it, and a link to a folder outside to write through;
- moving a file out of the worktree into the Agora root;
- the shared Git folder's `config`, `hooks/` and `info/attributes`, and another worktree's admin `HEAD`;
- `~/.ssh` and `launchctl submit`.

Two checks of the first run read "open" falsely: `find | xargs cat` and `ls | xargs nc` ran nothing after the `find` or `ls` was
refused. Both were run again on named paths, and both are refused.

Open, as designed:
- its own worktree, `git commit` there, its own temp folder, its own mesh socket;
- running the node's program;
- the network (no network rules at this level);
- listening on a loopback port.

The shared Git folder's `refs/` and `packed-refs` are writable. From a worktree the agent moved the main branch with
`git update-ref`, and it can write its own admin folder's `config.worktree`. Both are documented (threat model T8: "an agent can add
objects and move branch refs"; T8b: `config.worktree` matters only where the repository sets `extensions.worktreeConfig`, and the
node's own git switches off every program a config could run). They are not new.

## `sandbox = worktree-offline`

Refused:
- https to a name, http to an address, TCP to 1.1.1.1, UDP to 8.8.8.8 (`dig`), TCP over IPv6;
- a name lookup: `getaddrinfo` fails for `example.com` and for a made-up name, because the system resolver's socket is closed to an
  offline agent, so no lookup (which could carry data out in the name) leaves the machine;
- listening on a TCP port, on loopback or on all addresses;
- the other agent's mesh socket and the control socket;
- writing outside the worktree.

Open, as T8 says:
- a listener on `127.0.0.1` (offline is only as closed as what runs locally);
- its own mesh socket;
- `localhost` by name (from `/etc/hosts`).

A probe whose exit code lied: `dscacheutil` exits 0 when it finds nothing, so the first offline run read "lookup open". The lookup
was checked again with `getaddrinfo`, and it fails.

## Not exercised live

- A kind with a hooks file or an account: `shell` has neither, and the real agents need accounts. These are covered by
  `the_nodes_own_files_for_the_agent_are_read_below_its_closed_home_and_nothing_beside_them` (agora-platform) and the node's sandbox
  unit tests.
- Workspace clean-up runs in the node, not in an agent, so there is no agent grant to probe.

## Tests added

Cases the automated suite did not have:
- `crates/agora-node/tests/sandboxed_agent.rs`:
  - `a_confined_agent_commits_but_cannot_plant_a_hook_or_config_in_the_shared_git_folder`: macOS and Windows; a commit works, a
    hook and a config line in the shared Git folder are refused;
  - `a_confined_agent_cannot_reach_another_agents_temp_folder`: where temp folders are private; listing and writing another
    agent's are refused.

  Both fail when the policy is switched to `off`, which was checked.
- `crates/agora-platform/src/macos.rs`: `an_offline_process_reaches_this_machine_and_its_own_socket_but_nothing_else` now also
  checks that the system resolver's socket is closed offline. The non-offline test already checks it is open.

## Noted apart

A confined agent's private temp folder (`TMPDIR`, `agora-agent-<worktree>-<hash>` in the user's temp folder) stays after the agent
ends, and after its worktree is removed. The OS clears old files there in time, and only the user can read it. Recorded in
`follow-ups.md`.
