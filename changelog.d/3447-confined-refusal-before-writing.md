- A confined agent whose confinement would reach the node's control token or secrets is refused before its start writes anything (its
  worktree, its files), so a full disk no longer turns that refusal into an internal error (t-3447).
