- On Linux a node starts its terminal agents through a small step of its own program instead of a copy of the whole node, so a
  confined agent's start no longer holds the node's open files for milliseconds, and it still starts after an update replaced the
  program on disk before the node restarted (ADR-0160, t-3343).
