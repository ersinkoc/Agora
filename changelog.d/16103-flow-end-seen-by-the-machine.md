- When a flow's time ends while a task waits for its agent, the task stays with the flow and goes on when you start the flow again. Before, it
  could go to Blocked instead, and the leader was not told that the time was over.
- A task you take out of To do while a flow waits to give it to an agent is left alone. Before, the flow could still give it.
