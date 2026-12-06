- A machine can fetch a handed-on task's checkpoint from the project's remote when its policy file says
  `task.checkpoint_fetch = on` (off by default). The branch goes into `refs/agora/checkpoint/…` only, over https or ssh, and is
  never fetched when the copy's own Git config runs a program or changes how Git connects, and it runs no program the copy's own
  config names (ADR-0156, t-3205, t-3596).
