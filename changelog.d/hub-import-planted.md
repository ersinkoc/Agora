- `agora hub import` and `agora hub takeover` refuse a hub database that holds a trigger, view, index or table the hub did not
  make, so a file edited to put back a removed device on every change cannot be brought in (ADR-0086, t-832).
