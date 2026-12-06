- `agora team grant PROJECT_ID [--hours N] [--actions …] [--include-skip-permissions]` lets a project's leader give its open tasks to
  the project's agents (`task_give`) for a few hours, signed by the owner's terminal key; `agora team grant PROJECT_ID end` takes it
  back. A machine's `team.leader_give` policy decides whether it takes a leader's gives (ADR-0155 slice 2, t-2128).
