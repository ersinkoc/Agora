- An agent that waits for messages (`inbox_wait` with `since`) no longer gets an error when Agora restarts or updates on its machine:
  the wait goes on and gives the messages once the service is back. An agent keeps the mesh connection program it was started with, so
  this helps an agent from its next start on.
