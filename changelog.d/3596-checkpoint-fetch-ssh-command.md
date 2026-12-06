- With `task.checkpoint_fetch = on`, a transfer's checkpoint fetch runs ssh as the person set it outside the checkout: a
  `core.sshCommand` an agent writes into its checkout's config after the node's check is never run.
