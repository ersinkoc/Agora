- A standby no longer stops following its hub when a shared board grows past about 1 MiB. The hub sends it a fresh copy instead,
  at most once every 10 minutes, and its audit says `standby.table_too_large[table=settings]` (t-3446).
