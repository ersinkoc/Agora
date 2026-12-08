- The node no longer types a reminder of waiting mesh messages into an agent you started: `mesh.tell_idle` is off by default, and
  turned on it reaches only helper agents another agent started and agents working on a task given to them through the board, after
  their first turn. For your own agents the window's unread count is the signal (ADR-0147 Amendment C, t-4524).
