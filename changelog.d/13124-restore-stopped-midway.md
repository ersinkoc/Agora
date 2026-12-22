- **A hub restore or import that was stopped midway no longer costs you the hub's last changes.** Run the command again, or start the hub:
  it has the database it had before. `agora hub restore` and `agora hub import` also refuse while an Agora or another command has the
  database open, and a second restore keeps what the first one replaced and says under which name. (t-13124)
