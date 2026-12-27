- **A flow no longer waits for ever on a check that never answers.** It stops at that task as lost, and the project's leader is told.
- **A flow waits for a reviewer that is busy** when the only free one did the work itself. Before, it stopped for its owner.
- **A flow starts no check while its project is being paused**, on a shared board too: it waits and asks again. The same when that agent's
  machine still runs another check. Before, a flow on a shared board stopped for its owner.
