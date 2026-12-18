- On Linux 6.7 or newer, the `worktree-offline` confinement level now works: a confined agent can make no TCP connection and listen on
  no TCP port, localhost included, so a local model must be reached through a unix socket. UDP is not refused. Older kernels still
  refuse the level, and `agora doctor` says which case your machine is (t-10728, ADR-0047).
