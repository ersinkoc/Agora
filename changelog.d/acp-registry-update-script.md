- `scripts/update-acp-registry.sh` brings the ACP registry's agents up to date for review: it converts the newest registry and lists new and
  removed agents, version bumps and changed download hashes, and refuses (exit 3) a hash changed without a new version.
