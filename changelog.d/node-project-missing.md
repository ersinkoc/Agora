- Agora on a machine whose project folder was moved, deleted or is not a git checkout with a commit no longer refuses to start: it
  runs without that project, starts no agent in it, and `agora node run` and `agora doctor` name the folder and what to do (t-3228).
