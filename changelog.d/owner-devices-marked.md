- A machine now keeps which trusted devices are its owner's own (the hub's list of the owner's devices with a yes at the machine, or one
  added by hand), in a file beside the trusted devices so an older version still reads every device; another person's device trusted
  with `--include-others` is never marked. `agora node trust --from-hub` offers to mark an owner's device trusted before this, or
  approved from another device. Only marked devices will be able to confirm your Agora's address record.
