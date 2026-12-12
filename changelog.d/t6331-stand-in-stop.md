- Claude Code and Codex agents now stand by for their next direct mesh message when a turn ends, for up to 30 minutes: Claude Code in
  a background `Stop` hook that wakes the agent when a message comes, Codex in its own `Stop` hook, which then carries the turn on. A
  line the person sends or a prompt ends the wait. It follows the machine's `mesh.wake_terminal` and the run's hourly wake budget. Meanwhile the agent shows "Waiting for mail". Codex
  asks to review its hooks once after this update. (t-6331)
