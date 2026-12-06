- `agora task transfer` hands a shared project's task on at its holder's checkpoint too. The hub checks that the target machine's
  checkout holds the checkpoint's commits, then moves the task in one step and tells the old holder to stop. The window still shows the
  shared board's hand-on as not yet available (ADR-0156, t-3205).
