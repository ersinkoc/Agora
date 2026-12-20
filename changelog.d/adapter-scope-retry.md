- On Linux, starting an agent that runs through an adapter no longer fails when the user's service manager went away since the
  node last checked it: the start is tried once more without its own memory scope.
