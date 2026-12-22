- **On Linux 7.1 or newer, a confined agent can no longer reach your other programs through their socket files** (an SSH agent, the desktop
  session, Docker, tmux). To let it reach one, list that socket in `sandbox.sockets` in the machine's policy file. The agent's own servers
  still work, with one exception: a heavy job of the agent can't reach a server the agent started in `/tmp`; put that socket in the
  agent's folder. On older kernels nothing changes; `agora doctor` says what this machine can refuse.
  If you go back from 0.3.94 to an earlier version on such a kernel, confined agents that 0.3.94 started lose the mesh tools: stop and
  resume them. (ADR-0083, t-12834)
