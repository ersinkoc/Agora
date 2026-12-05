- A standby continues its copy only when the hub proves the copy's last event is its own, so a hub restored from an older export
  sends a fresh copy instead of mixing two histories; and each batch of events carries the hub's head, so `agora hub takeover`
  knows how far behind the copy was and `--max-behind-positions` is a real bound again (ADR-0086 Amendment D, t-2320).
