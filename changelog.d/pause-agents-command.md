- You can now pause all agents of a machine before you restart it: **Pause all agents…** on the machine's Updates tab, or
  `agora agent pause --all`. The agents are told to save their work and start nothing new, and once they are ready they are stopped. After
  the restart **Resume all** (`agora agent resume --paused`) brings them back with their conversations, or they go on by themselves when you
  chose that. A project's Overview and `--project ID` do the same for one project's agents.
