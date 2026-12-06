- A standby no longer stops following its hub when one stored row is too large to send (a damaged shared board kept whole). The hub
  sends it a fresh copy instead, at most once every 10 minutes, and its audit says `standby.table_too_large[table=settings]` (t-3446).
