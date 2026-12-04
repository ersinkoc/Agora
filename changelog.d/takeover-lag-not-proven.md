- `agora hub takeover --from-standby` no longer says a standby copy was caught up: the copy knows the hub's newest position only from
  when it last connected, so it now says how many positions the copy at least lacked and how old that is. An unattended takeover
  (`--yes`) goes ahead only with the new `--accept-unknown-lag`, which the takeover's audit records; `--max-behind-positions` only
  refuses a copy known to lack more.
