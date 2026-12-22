- A WrongStack agent stays reachable when Agora restarts or updates: messages wake it as before, and its state, model and effort go on
  being shown. This holds for agents started by this version or later and held by a keeper of this version or later (the small program
  that keeps agents running through a restart). The keeper is replaced only once no agent runs on the machine, so after the update,
  when you can stop the machine's agents, run `agora down --agents` and then `agora` once (t-12464).
