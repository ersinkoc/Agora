- `agora hub takeover --from-standby` makes the machine that keeps a standby copy the hub when the hub's machine is lost. It refuses a
  copy that is not shown to be the hub's: removed, withdrawn, diverged, of another group, someone took over already, or a state it does
  not know. It says how far behind the copy was and warns when the old hub still answers. With `--yes` it refuses a copy whose lag
  cannot be told or that lacked any position (`--max-behind-positions N` allows N), and an old hub that answers or cannot be asked
  (ADR-0086 step 4).
