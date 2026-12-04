- `agora hub standby enable` makes a machine keep its standby copy of the hub as a role of the machine: started with Agora and at
  login, stopped by `agora down`, and shown by `agora status` and `agora doctor`. `agora hub standby disable` stops it and keeps the
  copy unless `--delete-copy` (ADR-0086 step 4).
