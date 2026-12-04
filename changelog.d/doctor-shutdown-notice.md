- `agora doctor` says when a Linux machine does not tell the node it is shutting down (no logind, as in a container), so the node
  cannot save its state ahead of a shutdown there (K19). It also gives the right sentence for `files.show_secret = true` and for an
  agent's install folder it does not search, which it described as an unreadable agent description before.
