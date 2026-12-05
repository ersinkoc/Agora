- `agora hub user add|role|remove|grant|revoke` and `agora hub devices forget` now ask the running hub to pass the change to a standby
  copy at once and wait up to 2 seconds, then say whether the standby holds it; the change is saved and the exit code unchanged
  either way (ADR-0086 Amendment C, t-2320).
