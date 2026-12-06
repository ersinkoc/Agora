- On Linux a node starts its adapters (L3 adapters and ACP agents) through the same small step as its terminal agents, without
  copying the whole node, so their start no longer grows with the node's memory (ADR-0160, t-3343).
