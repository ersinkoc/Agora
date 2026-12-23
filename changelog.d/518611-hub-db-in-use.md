- Windows: `agora hub restore` and `agora hub import` say when another program has the hub's database open and change nothing, in
  place of the system's own error; a failed restore or import no longer leaves its copy (`hub.db.restoring`, `hub.db.importing`)
  behind (F518611).
