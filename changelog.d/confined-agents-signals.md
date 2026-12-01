- Confined agents on Linux and macOS can no longer signal processes they didn't start. Before, an agent confined to its folder could end or stop the
  node, the terminal holder (and every agent it keeps), other agents, your shell, or every process of yours at once. On kernels with
  Landlock scopes (Linux 6.12 or newer) a confined agent now signals only what it started itself; a `kill` aimed at anything else, `kill -0`
  included, fails with "Operation not permitted". On macOS a confined agent likewise signals only its own processes. On Windows a confined agent already could not end or suspend a process it didn't start; that is now tested.
