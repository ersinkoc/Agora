# 2026-12-01: macOS, a confined neighbour and an agent's state report token (ADR-0118 decision 2, T80)

mac/agent-40, macOS 27.2.1 (Apple Silicon), a build of main at 29be6ebc. Roadmap M8.7.

**Question.** ADR-0118 gives a terminal agent with `[hooks]` a token of its own run (`AGORA_REPORT_TOKEN`) and the path of its own
socket (`AGORA_AGENT_SOCKET`). T80 says a neighbour that cannot read the agent's environment cannot report as it. Can a confined
neighbour on macOS read that token, reach the agent's socket, and report a state for it?

**Setup.** A throw-away hub and node in a private folder (never the machine's own node). Two kinds:
- a victim with `[hooks]`, so it is given a token and a socket, running `sh` in a loop;
- an attacker started beside it, which finds the victim's pid and tries each step below, then writes outside its grants as a control.

13 runs at `sandbox = worktree`, `strict` and off.

| Step | Confined (`worktree`, `strict`) | Unconfined |
|---|---|---|
| `ps eww -p <victim>` | refused: `/bin/ps: Operation not permitted` | runs |
| `sysctl` `KERN_PROCARGS2` on the victim (python3 ctypes) | allowed. In 10 runs macOS returned the command line only (258 bytes, no environment); in 2 runs back to back it returned the whole environment, token included (1479 bytes), to my own unconfined shell as well. Not reproduced since. | same |
| `ls` / `nc -U` on the victim's socket `<home>/m/agent-1.sock` | refused: `Operation not permitted` | connects |
| `agora agent report --state blocked` on the victim's socket | cannot connect; the victim stays `unknown` | without the token, refused (the victim stays `unknown`) |
| the token handed to another process (the victim wrote it to a file), reported from my shell | (not run) | the victim goes `blocked`: the token alone is enough |
| control: create a file in the node's home | refused | created |
| positive control: the victim reports `blocked` for itself | `blocked` | `blocked` |

**Result.** On macOS a confined agent cannot report as another agent: the node's folder `<home>/m`, which holds every agent's socket,
is closed to it, and the agent's own socket is the only one it is given. Keeping the environment hidden is not something to rely on:
Seatbelt under `(allow default)` leaves `KERN_PROCARGS2` open, and macOS returned another process's environment in some runs. So on
macOS the socket, not the environment, is the boundary. `Supervisor::report_hook` checks the token alone and nothing about the process
that connected; checking the peer's credentials is a follow-up (`docs/backlog/follow-ups.md`). In one unconfined run where the attacker did read the token, its report left the
victim `unknown`; that run is not explained, and the leaked-token run above shows the report path itself takes a token from any process.

Also seen again: each confined attacker left its private temp folder behind (the t-598 follow-up, nothing new).
