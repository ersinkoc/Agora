- `agora doctor` and `agora status` tell a local service that runs without answering, for example because it has too many files open, from
  one that does not run. Doctor asks for up to five seconds, then reports a problem and ends with an error code. Before, it advised to start
  a service, said that everything was in place and ended with 0. Status no longer waits without end for such a service.
