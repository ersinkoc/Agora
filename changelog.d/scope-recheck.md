- Linux: when one agent fails right at its start, agents started in the same moment keep a systemd scope of their own, so stopping them
  still ends everything they started. An agent whose start systemd refused runs without a scope, also when its restarts are used up.
