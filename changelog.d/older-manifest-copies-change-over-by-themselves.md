- An unchanged copy of an older built-in agent description left in the manifests folder no longer hides the newer one after an update:
  the built-in one is used and the file stays. A copy you changed still wins; `agora update` and `agora doctor` name it when it is older,
  and `agora manifests set-aside KIND` renames it so the built-in one is used.
