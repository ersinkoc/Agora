- Linux: agents get a systemd scope of their own again when the first check came too early, for example at login on a busy machine. Before,
  one check without an answer in two seconds left every later agent without one until Agora was restarted there.
