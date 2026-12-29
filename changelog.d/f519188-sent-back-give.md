- A flow no longer starts a task over from the beginning when a failed check sent the work back and the message never reached its agent.
  The agent gets the task again with what the check said, and the number of tries the flow allows still counts.
