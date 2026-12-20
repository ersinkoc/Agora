- Stopping an agent that runs through an adapter (a chat agent) on Linux now also ends the helpers it started that left its process
  group, as stopping a terminal agent does, and such an agent runs in a memory scope of its own (ADR-0079).
