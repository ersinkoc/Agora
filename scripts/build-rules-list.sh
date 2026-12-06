#!/usr/bin/env sh
# ADR-0117 Amendment A (step 6, S3): the detection-rule list's payload, from the shipped manifests in manifests/agents/ (each kind's
# [detection], [[anchor]] and [[rules]], with its version and min_engine), then the fixture replay: every captured screen in
# manifests/agents/fixtures/ must still read as it expects with the list's rules laid over the built-in manifests, or the list is
# removed and the script fails. The same files give the same bytes on every run, so the signature the release step makes over it can
# be made again and compared.
#
# It signs nothing itself: the release workflow signs its output with the release key under the namespace `agora-detection-rules` and
# publishes both as `agora-detection-rules.json` and `.sig`.
#
# Usage: scripts/build-rules-list.sh VERSION EXPIRES_MS OUT
set -eu
if [ "$#" -ne 3 ]; then
  echo "usage: scripts/build-rules-list.sh VERSION EXPIRES_MS OUT" >&2
  exit 2
fi
out=$(cd "$(dirname "$3")" && pwd)/$(basename "$3")
root=$(git rev-parse --show-toplevel)
cd "$root"
cargo run -q -p agora-adapters --example assemble_rules_list -- manifests/agents "$1" "$2" "$out"
# The replay must have run: a filter that matches no test would pass with nothing checked.
replay=the_detection_rule_list_replays_every_shipped_fixture
if ! log=$(AGORA_RULES_LIST="$out" cargo test -q -p agora-adapters --test shipped_manifests -- --exact "$replay" 2>&1) ||
  ! printf '%s\n' "$log" | grep -q 'test result: ok. 1 passed'; then
  printf '%s\n' "$log" >&2
  rm -f "$out"
  echo "build-rules-list: the fixture replay failed; no list" >&2
  exit 1
fi
echo "build-rules-list: the fixture replay passed"
