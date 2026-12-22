- An agent that keeps running through a restart or update of Agora on its machine keeps reporting its own state (Claude Code's
  hooks, for example), instead of falling back to its screen until it is started again. This holds for agents held by a keeper of
  this version or later: the keeper is replaced once no agent runs on the machine (t-12359).
