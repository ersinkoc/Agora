- Only an agent's own program, or a program it started, can talk to Agora as that agent: a session started some other way that
  reuses an agent's settings for talking to Agora is now refused (`mesh.outside_agent`), and its connection stops instead of
  retrying. (ADR-0158, t-2445)
