- When the local service runs but takes no connection, for example because it has too many files open, the commands that need it say so.
  They no longer advise to start a second one.
  `agora workspaces clean` removes nothing then, since the service cannot say which workspaces are in use.
