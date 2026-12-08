- A checkpoint fetch (`task.checkpoint_fetch = on`) can no longer be sent to another repository by a `remote.<url>.*` key or a
  `url.<base>.insteadOf` rule an agent writes into its checkout's config while the fetch starts: the fetch uses a remote of its own
  that only it knows, and applies the person's own URL rewrites itself (follow-up of t-3596).
