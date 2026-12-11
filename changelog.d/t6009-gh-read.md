- A machine whose GitHub CLI is logged in can show a project's open pull requests, issues and checks with no GitHub App: run
  `agora node github connect` in the project's folder there (`disconnect` removes it). It reads only, never writes, and keeps no token;
  `github.gh_read = off` in the machine's policy file turns it off, and `agora doctor` lists each such connection (ADR-0172, t-6009).
