- `agora join` offers to trust the owner's devices right after the machine joins, with their fingerprints, as `agora node enroll` does
  (`--yes --fingerprint FP` for a script), so no `agora node trust --from-hub` needs typing afterwards (ADR-0065).
