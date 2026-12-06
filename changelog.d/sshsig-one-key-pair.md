- A pinned public-key line (a release or publisher key, an allowed-signers line) with a second `ssh-ed25519` pair is refused even when
  that pair is malformed; before, the malformed pair was skipped and the line read as one key.
