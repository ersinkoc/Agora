- On Linux and macOS a machine with many agents no longer runs out of open files: past about 90 agents on Linux, and fewer where the
  system's limit is lower, it refused new agents and could lose its connection. Agents run under the limit they had before (t-13471).
