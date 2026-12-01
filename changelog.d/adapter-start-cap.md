- An adapter that writes more than 64 MiB before its session starts is stopped and the start fails, instead of the node holding all
  of it; a resumed agent replaying a long conversation still starts as before
