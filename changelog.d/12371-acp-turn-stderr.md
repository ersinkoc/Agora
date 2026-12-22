- When an ACP turn fails or returns an empty response, the app reads the last lines of the agent’s error output for that turn
  without waiting 100 ms, even on a busy machine (t-12371).
