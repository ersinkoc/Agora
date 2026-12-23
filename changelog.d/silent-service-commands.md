- A command no longer waits without end for a local service that hangs. It asks for an answer first, for up to 15 seconds, and then says that
  the service runs but does not answer; nothing was sent to it. `agora node github forget` no longer takes such a service for a stopped one.
  When `agora down` cannot stop a service that hangs, it names the process to end by hand.
