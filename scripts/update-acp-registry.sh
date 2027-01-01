#!/usr/bin/env sh
# ADR-0092 step 3, as the project works now (main only, CI by hand): fetches the ACP registry, converts it into
# manifests/agents/registry/ (`registry_convert`, the same pure conversion as ever; nothing from the registry is run) and prints the review
# of what changed against the files there: new and removed agents, version bumps, changed hashes, icons. A hash that changed without a
# new version is a WARNING line, repeated at the end, and the script then exits 3: the same release now names other bytes, which a
# person must explain before it ships.
#
# A person reads the review and the diff, builds and tests as for any change (the agent kinds and icons are compiled in from these
# files), and commits the update with the registry commit in the message. Nodes never read the registry (ADR-0092 decision 2).
#
# Usage: scripts/update-acp-registry.sh   (ACP_REGISTRY_URL names another clone source, for a mirror or a test)
set -eu
# This script makes a repository of its own: the caller's git variables must not send that work to the caller's (scripts/own-git.mjs).
unset GIT_DIR GIT_WORK_TREE GIT_INDEX_FILE GIT_COMMON_DIR GIT_OBJECT_DIRECTORY GIT_ALTERNATE_OBJECT_DIRECTORIES GIT_NAMESPACE
root=$(git rev-parse --show-toplevel)
cd "$root"
out=manifests/agents/registry
if [ -n "$(git status --porcelain -- "$out")" ]; then
  echo "update-acp-registry: $out has changes that are not committed; the review compares against it, so commit or drop them first." >&2
  exit 2
fi
url=${ACP_REGISTRY_URL:-https://github.com/agentclientprotocol/registry}
work=$(mktemp -d "${TMPDIR:-/tmp}/acp-registry.XXXXXX")
trap 'rm -rf "$work"' EXIT
git clone -q --depth 1 "$url" "$work/registry"
commit=$(git -C "$work/registry" rev-parse HEAD)
date=$(TZ=UTC git -C "$work/registry" log -1 --date=format-local:%Y-%m-%dT%H:%M:%SZ --format=%cd)
echo "update-acp-registry: $url at $commit ($date)"
cargo run -q -p agora-adapters --example registry_convert -- "$work/registry" "$out" "$commit" "$date" | tee "$work/review"
echo
git status --short -- "$out"
warnings=$(grep -c '^WARNING' "$work/review" || true)
if [ "$warnings" -gt 0 ]; then
  echo
  echo "!!! $warnings download hash(es) changed WITHOUT a new version. Do not ship this update until each is explained:"
  grep '^WARNING' "$work/review"
  exit 3
fi
echo
echo "Review the lines above and the diff, then build and test as usual and commit with: registry $commit ($date)."
