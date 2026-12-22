- `agora hub restore` and `agora hub import` no longer lose a hub's last changes when they are stopped midway and run again: the hub
  starts with the database it had. They refuse while an Agora or another command has the database open. A second restore keeps what the
  first one replaced, and says under which name (t-13124).
