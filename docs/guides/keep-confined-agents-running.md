# Keep confined agents running through a restart or update

If you run agents with a sandbox (`sandbox` and its `sandbox.*` lines in the machine's policy), the machine can keep them running
when Agora restarts or updates. What survives depends on the system and the type of agent. Check the table below.

## What changes, and for whom

- **Nothing**, on a machine that runs no confined agent. That is the default: no `sandbox` lines.
- For the starts marked **kept** below, a small program (the keeper) holds the agent through a restart or update.
- **The update that turns this on still ends the confined agents that were running at that moment.** They were started the old way.
  They come back as the machine's Resume setting says, and the kept way starts with the next confined start.
- Nobody is asked anything, no agent is restarted for this, and the policy file is not rewritten.

## What is kept on each system

| System | A confined terminal agent | A confined chat agent |
|---|---|---|
| Linux | kept | kept |
| macOS | kept | stops, then comes back as Resume says |
| Windows | kept for eligible starts with Windows confinement enabled and a compatible keeper | cannot start with confinement on Windows |

The built-in **Shell** is an exception. When confined, it runs in the local service and stops with it.
For example, after `agora down` and `agora`, `agora agent list` shows the old confined Shell as
`interrupted`. Use a terminal coding agent to check whether the keeper works.

On Windows, 0.3.92 does not keep confined terminal agents. Support starts with 0.3.93. Windows confinement is off by
default. It requires `AGORA_WINDOWS_CONFINEMENT=1` in the local service's environment. Keeping a confined terminal
also requires `sandbox.hold = on` (the default) and a compatible keeper. An older keeper or a login passed on a
file descriptor can leave the local service responsible for the agent. In that case restarting the service ends
the run and the Resume setting applies.

After a restart the local service checks the identity of each kept Windows agent. If it cannot verify the
confinement, the process keeps running with its existing restrictions, but the service counts it as unconfined.

A kept agent keeps the confinement it started with. A narrower policy reaches it at its next start.

## What confinement does not hold on Linux

On Linux, confinement guards against mistakes: an agent's own commands cannot write outside the folders it was given. It does not hold a
program that wants out. Linux before 7.1 cannot refuse a connection to a socket that is a file, and Agora does not use the newer kernels'
right for it yet. So such a program can ask a service that runs as you, such as systemd or docker, to start something outside the
confinement. This is so with `sandbox = worktree` and with `sandbox = worktree-offline`. Checked on 2026-12-22 (Ubuntu, Linux 7.0): in
both, a confined agent had the user's systemd run a program that does nothing.

For work you do not trust, use a machine or an account of its own. With confinement on, look for “unix sockets” in
`agora doctor`. It says which connections the machine can restrict.

## Go back

1. Add this line to the machine's policy file (`policy` in the machine's data folder):
   ```
   sandbox.hold = off
   ```
2. Restart the machine's local service: `agora down`, then `agora`, or restart its login service.

The policy is read when the local service starts. Only `on` and `off` are understood: any other value (`ON`, `true`, a typo) counts
as `off`, and `agora doctor` lists it as a line it did not understand, so a typo never keeps more than you wrote.

Agents the keeper already holds keep running, and the next local service takes them up still confined. To end them, stop them or
run `agora down --agents`.

## Check it

On Linux and macOS, run `agora doctor` on the machine that runs the agents. The keeper checks appear only
when confinement is enabled. With the default `sandbox` policy of `off`, or on Windows, these lines are absent.

- “Confined agents start through this machine's agent keeper” means keeping is enabled.
- “Confined agents start in the local service” means keeping is off. Check the `sandbox.hold` line and any
  warning about a policy line the machine could not understand.
- “The agent keeper running now” warns that an older keeper cannot handle these starts yet. This includes
  a Mac keeper that refused a confined start. You see it only where a new keeper cannot start beside the old one (the
  path of the data folder is too long). Wait for its agents to finish. If you can stop all of them,
  run `agora down --agents`, then `agora`.
