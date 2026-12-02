- `agora hub takeover --from EXPORT` makes this machine the hub of your Agora from the old hub's last export, when that hub is gone:
  it makes its own new certificate authority, signs the move with this machine's terminal key (one of your own devices), names the
  machines that will have to join again, and writes the file `agora node follow` takes (ADR-0086 step 3).
