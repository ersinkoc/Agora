- Codex agents now start, resume and carry on with `--no-daemon`, so they never run inside Codex's shared background server, outside
  the agent's own process group and the machine's confinement. Codex needs codex-cli 0.156.0 or newer; an older one refuses to start
  (update it with `codex update`).
