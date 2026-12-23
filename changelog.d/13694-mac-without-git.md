- On a Mac without Apple's command-line tools, Agora no longer calls the `git` stand-in that opens Apple's install dialog, which it did
  many times when an agent started in a checkout and again every few minutes. `agora doctor` and a refused separate worktree now name
  `xcode-select --install`, and Git is used without a restart once it is there (t-13694).
