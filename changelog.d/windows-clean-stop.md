- On Windows, `agora down`, a service stop and the restart after an update now stop the node, its supervisor and the agent holder
  cleanly, as on Linux and macOS: the node logs the usage it was still counting for a kept agent's last turn, and the holder ends its
  agents and tidies up when asked to stop them (ADR-0104).
