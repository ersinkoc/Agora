- After an update or a restart, a machine with many running agents is back in seconds: Agora no longer reads each agent's whole Git history
  first, and no longer ends a running agent because its folder could not be read at that moment (t-13820).
- An agent whose folder became a Git project while it ran keeps its old project in the window until you start it again. Before, a restart of
  Agora moved it (t-13820).
