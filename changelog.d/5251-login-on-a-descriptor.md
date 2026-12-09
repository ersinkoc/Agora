- An agent kind can now take its sign-in on a private pipe instead of its environment, where its manifest says it reads one
  (`[accounts] credential_fd_env`). No shipped agent uses it yet: each is checked on a real version first (ADR-0162, t-5251).
