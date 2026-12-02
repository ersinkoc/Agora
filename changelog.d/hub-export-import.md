- `agora hub export FILE` and `agora hub import FILE [--replace]` move a hub's state to another disk or machine: the database's named
  tables only, never the CA key, the token or any other key; the import says what the machines need (the old CA carried by hand, or
  joining again) (ADR-0086).
