- When Agora's local service runs but gives no answer, for example because it has too many files open, `agora status`, `agora doctor` and
  the other commands say so. Before, some waited without end, and others said it was not running and advised to start a second one. A
  command now waits up to 15 seconds for an answer, then ends without having sent anything. `agora doctor` ends with an error code then,
  `agora workspaces clean` removes nothing, and when `agora down` cannot stop such a service, it names the process to end by hand.
