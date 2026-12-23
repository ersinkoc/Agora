- On a Mac without Apple's command-line tools, Agora no longer calls the `git` stand-in that opens Apple's install dialog, which it did
  many times when an agent started in a checkout and again every few minutes. `agora doctor` and a refused separate worktree now name
  `xcode-select --install`, and Git is used without a restart once it is there. A folder that has become a Git checkout since the last
  start says so when it asks you to accept its new project identity (t-13694).
