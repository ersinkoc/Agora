- The node no longer types a reminder of waiting mesh messages into an agent you started: `mesh.tell_idle` is off by default,
  and turned on it reaches only helper agents another agent started and agents working on a task given to them through the
  board, after their first turn. The window's unread count is the
  signal for your own agents (t-4524, ADR-0147 Amendment C).
