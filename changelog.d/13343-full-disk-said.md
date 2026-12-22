- **When the disk is full, Agora says so.** `agora` names the folder and says to free some space, instead of "No space left on device (os
  error 28)". `agora status` says it too. `agora doctor` reports a full disk as a failure, also inside a container, on a network disk and
  when a quota is used up (t-13343).
