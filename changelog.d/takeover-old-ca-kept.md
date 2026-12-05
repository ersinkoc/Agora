- After a hub takeover, a machine that reconnects to the new hub keeps the old hub's certificate authority, so it can still tell the old
  hub that it was replaced. Before, a second connection replaced the kept authority with the new one, and the old hub was never told
  (t-2260).
