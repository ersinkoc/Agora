- A manifest's screen rules are bounded (64 rules a list, 16 conditions a rule, 32 regexes, each within 256 KiB), so a short manifest
  can no longer make the node use hundreds of MiB for each of its agents
