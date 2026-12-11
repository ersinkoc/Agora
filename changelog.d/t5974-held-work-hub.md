- On a project shared across machines, your Agora tells the project's running leader (else the agents working in that folder) when a
  shared folder on any machine holds changed files no lease covers, or unpushed commits, past the machine's threshold: once, then at
  most once per threshold while it still holds (ADR-0173, t-5974).
