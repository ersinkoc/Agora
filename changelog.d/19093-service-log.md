- When many machines reconnect at once, a slow log disk used to make each connection wait its turn. The hub and node now
  write their logs in the background. If the log falls too far behind, it says how many lines it skipped when it catches up.
