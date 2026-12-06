- `agora task checkpoint TASK --project P [--board MACHINE]` shows a task's checkpoint (the holder's words, commits, branch, files, the
  other copy's check) and its last hand-on; `agora task transfer TASK --project P --to MACHINE/AGENT --board MACHINE` hands a task on a
  machine's own board to another agent there at that checkpoint, with `--id` and `--claim` to repeat a request safely (ADR-0156, t-3205).
