- On Windows, agents now keep running when their node stops or is updated, as on Linux and macOS: the node starts them through the
  background holder, and the next node takes them up with what they wrote meanwhile. A planned stop still ends the Windows node
  outright, so the usage it was still counting for a kept agent's last turn is lost (ADR-0079, ADR-0093).
