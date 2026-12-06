- Agents get `task_checkpoint` on a project kept on their machine's own board: the agent holding a task records the commits, branch,
  paths and a short summary of where its work stands, so the task can later be handed on from there; the record is kept with the task
  through restarts and dropped when the task changes hands (ADR-0156, t-3205).
