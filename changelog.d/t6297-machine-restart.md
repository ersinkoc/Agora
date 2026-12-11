- The owner can restart a machine's Agora from its card (**Restart Agora on this machine** in its ⋯ menu), without an update and
  without a shell on that machine: the device signs the decision and the machine checks it, its own `node.restart = on | off` policy
  (on by default), and that it started at least 2 minutes ago. Agents keep running on Linux and macOS (ADR-0019 Amendment D, t-6297).
