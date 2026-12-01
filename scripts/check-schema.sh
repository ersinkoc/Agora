#!/usr/bin/env sh
# A published message never changes (ADR-0006, schema/README.md "Breaking changes"): compare schema/ with a base and refuse a published
# fixture changed, removed or retyped, then run agora-schema-check. The base is origin/main (what this checkout pushes onto after
# `git pull --rebase`) unless one is given: `scripts/check-schema.sh [<commit>]`. Run it before pushing a change under schema/ or
# crates/agora-protocol/ (AGENTS.md); the release workflow runs it against the previous v* tag, CI's `schema-breaking` job against the
# latest one when CI is started.
set -eu
cd "$(git rev-parse --show-toplevel)"
base=${1:-origin/main}
git rev-parse --verify --quiet "$base^{commit}" >/dev/null || { echo "check-schema: no commit $base"; exit 2; }
fail=0
if ! git diff --no-renames --exit-code --name-status --diff-filter=DMT "$base" -- schema/fixtures; then
  echo "check-schema: published fixtures above were changed, removed or retyped since $base (a fixture is only ever added)"
  fail=1
fi
tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT
if git cat-file -e "$base:schema" 2>/dev/null; then
  git archive "$base" schema | tar -x -C "$tmp"
else
  mkdir -p "$tmp/schema"
fi
cargo run -q -p agora-schema-check -- "$tmp/schema" schema || fail=1
exit "$fail"
