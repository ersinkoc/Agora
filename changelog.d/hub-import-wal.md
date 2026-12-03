- `agora hub import` and `agora hub takeover` now bring in the commits still in a hub database's write-ahead log. Before, a `hub.db`
  from a hub that stopped without closing it (a crash, a disk from a machine that died) could be imported with part or all of its
  state missing, while the import said it succeeded (ADR-0086, t-832).
