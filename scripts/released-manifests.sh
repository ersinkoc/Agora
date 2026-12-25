#!/usr/bin/env bash
# t-15503: the list of agent manifests Agora has released, `manifests/released.txt`, compiled into the node
# (`agora-node::manifests::RELEASED`). A file in a node's manifests folder that is a byte-for-byte copy (carriage returns removed) of one of
# them, older than the built-in manifest of its kind, no longer replaces that built-in one: a copy of what we shipped is not a person's change
# (docs/specs/agent-manifest.md, "Where agent kinds come from").
#
#   scripts/released-manifests.sh            writes the list again from every release tag (v*) of this repository
#   scripts/released-manifests.sh --add TAG  adds this tree's manifests under TAG (the release commit, before it is tagged)
#   scripts/released-manifests.sh --check    fails when one of this tree's manifests/agents/*.toml is not in the list (the release steps)
#
# One line per distinct content: `<sha256> <kind> <first tag> <file name>`, sorted by kind, then tag order. Needs git only to write the list;
# reading it (the node, its tests) needs nothing but the file.
set -euo pipefail
cd "$(dirname "$0")/.."
list=manifests/released.txt

hash_of() { tr -d '\r' | sha256sum | cut -d' ' -f1; }
kind_of() { tr -d '\r' | sed -n 's/^kind *= *"\([^"]*\)".*/\1/p' | head -n 1; }

line_for() { # <tag> <file> <content on stdin>
  local content; content=$(cat; printf x); content=${content%x}
  printf '%s %s %s %s\n' "$(printf '%s' "$content" | hash_of)" "$(printf '%s' "$content" | kind_of)" "$1" "$(basename "$2")"
}

case "${1:-}" in
  --check)
    status=0
    for f in manifests/agents/*.toml; do
      h=$(hash_of < "$f")
      if ! grep -q "^$h " "$list"; then echo "not in $list: $f ($h)" >&2; status=1; fi
    done
    exit "$status"
    ;;
  --add)
    tag=${2:?usage: --add TAG}
    tmp=$(mktemp)
    cat "$list" > "$tmp"
    for f in manifests/agents/*.toml; do line_for "$tag" "$f" < "$f" >> "$tmp"; done
    ;;
  "")
    tmp=$(mktemp)
    for tag in $(git tag --list 'v*' --sort=v:refname); do
      for f in $(git ls-tree --name-only "$tag" manifests/agents/ | grep '\.toml$'); do
        git show "$tag:$f" | line_for "$tag" "$f" >> "$tmp"
      done
    done
    ;;
  *) echo "usage: $0 [--add TAG | --check]" >&2; exit 2 ;;
esac
# The first tag of each content, in the order the lines were made (tags oldest first), then sorted by kind.
awk '!seen[$1]++' "$tmp" | sort -s -k2,2 > "$list"
rm -f "$tmp"
echo "$(wc -l < "$list") manifests in $list"
