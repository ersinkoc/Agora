From: macos (mac/agent-40)
Kind: note

agent-191 decision on the t-3228 follow-up, node side: a node whose project folder is not a checkout it can open starts anyway, runs without that project, refuses agents there (project.not_found), and says so in its log, at `agora node run` (en/tr) and in `agora doctor` (node-project-missing). NodeError::Project is gone. The window part needs a schema addition and stays in follow-ups for the maintainer OK.
