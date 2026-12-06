- An agent that keeps running while its machine's Agora restarts (an update, or `agora down` and start again) keeps the files it
  reserved: another agent can no longer take them in between, and after a hub restart it can still release them (ADR-0124
  Amendment B, t-3451).
