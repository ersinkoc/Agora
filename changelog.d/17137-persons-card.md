- **A flow no longer takes back a task that is yours.** A task you return, take back or move to Backlog while the flow's check runs, or after a
  waiting time ran out, stays in Backlog. If you return work while its check runs and the flow has a step for returned work, the task goes
  there, not where a failed check would send it.
- When you **take back a flow's review task**, mark it done or delete it, the flow no longer hands it to a reviewer again: the work waits for your
  decision, and the leader is told. A review whose agent ended without a word now stands in To do until the flow gives it again.
- A flow can no longer be started with a step that assigns an accepted task to an agent, because accepted work is already done. An existing flow with such a step keeps running after the update. Remove that step before stopping or changing the flow: it cannot be started again as it stands.
