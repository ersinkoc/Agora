- `agora quota show --project PROJECT` shows what a project that shares plan limits sees: each route's state and how fresh it is, the
  machines that don't share, the routes it may use and where a kind could start on them, and its running agents; `agora quota show`
  lists the plan limit groups your machines took; `agora task advice TASK_ID --project PROJECT` says where a task could go and why,
  without moving anything (ADR-0156 slice 2, t-2155).
