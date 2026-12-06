- The hub keeps a shared board one row per task (store version 27, migrated on the first start): a task's change writes a few KB
  instead of the whole board, and a big board no longer stops a standby's copy. Update a hub and its standbys together: a standby
  waits until it runs the same version (t-3461).
