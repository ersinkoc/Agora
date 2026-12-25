- **Flows go on after an update.** A flow's check ran only for an agent that had been started since the machine's own last start, so after
  each update the next check was refused and the flow waited until you started the agent again and turned the flow on again. Now the
  check runs under the same limits the agent was started with. Where those limits have changed since, it is still refused.
