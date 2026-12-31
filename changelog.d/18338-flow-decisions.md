- Stopping a task in a flow now also cancels a message still waiting for its first terminal write. Accepting or returning work during
  a check no longer leaves the flow paused because the check lost its agent.
- A flow running several tasks keeps the leader’s notice when the machine restarts just after a task finishes. Plan warnings now
  retry on time after a clock change and reach the leader again when you start the same flow again.
