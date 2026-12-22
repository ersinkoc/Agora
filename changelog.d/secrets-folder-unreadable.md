- **A folder of stored secrets that cannot be read is no longer taken as an empty one.** An agent that could reach it is refused, an
  agent's updater does not run meanwhile, the values already known stay out of the chat history, and `agora node secret list` says so.
  (ADR-0084)
