- When many machines reconnect at once, a slow log disk no longer makes each connection wait: Agora writes logs in the background,
  and notes how many lines were skipped if logging falls too far behind.
