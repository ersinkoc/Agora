- opencode (structured) agents get the skills shared with agents, as Claude Code agents already do: each agent reads them from a
  folder of the machine's own that holds nothing else, a restart keeps what it was given, and a resume gets the current ones; a
  restart of any agent now writes its skills folder again whole, so a file put in it since is gone (ADR-0122, M8.4).
