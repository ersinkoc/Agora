- `agora hub standby run` keeps a standby copy of the hub on a machine the owner allowed (`agora hub standby allow`): it follows the hub
  its node follows, seconds behind, listens on nothing, and deletes the copy only when the owner withdraws the permission with a
  signature this machine checks; otherwise it keeps the copy and asks again (ADR-0086 step 4).
