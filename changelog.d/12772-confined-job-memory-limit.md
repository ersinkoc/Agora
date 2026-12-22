- **On Linux, a confined agent's heavy job now has a memory limit and ends cleanly, as any other agent's job does.** Before, it ran with no
  limit, and a process that left the job kept running after it. Where the limit can't be set, the job doesn't start. On a machine with no
  systemd user session, or with one that has no message bus (some servers and containers), nothing changes. (ADR-0197, t-12772)
