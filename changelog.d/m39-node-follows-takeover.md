- A machine follows its owner's takeover of the hub to another machine: it trusts the new hub's certificate authority, renews its own
  certificate there, and never goes back to the hub before it. `agora node follow FILE` does it by hand on a machine that cannot find
  the new hub, after the person compares its fingerprint; `agora status` says when a machine has not reached the new hub yet
  (ADR-0086 step 3).
