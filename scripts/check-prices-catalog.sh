#!/usr/bin/env bash
# ADR-0021: checks that the models.dev catalog (https://models.dev/api.json, or the file given) still parses the way
# `scripts/update-prices.sh` reads it and still holds what the hub's price table relies on, so a catalog that changed shape is noticed
# at the release and not by a hub that quietly prices nothing. Exit 0 when it holds, 1 with one line per failure. Usage:
#   scripts/check-prices-catalog.sh [api.json]            check the live catalog (or the file)
# It does not touch `crates/agora-hub/data/prices.json`: refreshing the bundled snapshot is `scripts/update-prices.sh`, run before the
# release commit (docs/design/usage-and-cost.md, "The bundled snapshot").
set -euo pipefail
cd "$(dirname "$0")/.."
src="${1:-}"
tmp=""
trap 'rm -f "$tmp"' EXIT
if [ -z "$src" ]; then
  tmp="$(mktemp)"
  src="$tmp"
  curl -fsS --max-time 60 https://models.dev/api.json -o "$src" || { echo "check-prices-catalog: the live catalog could not be fetched" >&2; exit 2; }
fi
python3 - "$src" <<'PY'
import json, sys
# The providers whose first-party prices the usage report needs, and the fewest priced models each must hold. The floors are well
# under today's counts (anthropic 17, openai 48, google 34 of the 2026-11 snapshot) so a catalog may drop some and still pass.
EXPECT = {"anthropic": 5, "openai": 10, "google": 8}
MIN_TOTAL = 1000
try:
    root = json.load(open(sys.argv[1]))
except (OSError, ValueError) as e:
    print(f"check-prices-catalog: the catalog is not JSON ({type(e).__name__})")
    sys.exit(1)
fail = []
if not isinstance(root, dict):
    print("check-prices-catalog: the catalog is not an object of providers")
    sys.exit(1)
total = 0
priced = {}
for pid, p in root.items():
    n = 0
    models = p.get("models") if isinstance(p, dict) else None
    if not isinstance(models, dict):
        continue
    for mid, m in models.items():
        c = m.get("cost") if isinstance(m, dict) else None
        if isinstance(c, dict) and isinstance(c.get("input"), (int, float)) and isinstance(c.get("output"), (int, float)):
            n += 1
    priced[pid] = n
    total += n
for pid, floor in EXPECT.items():
    if priced.get(pid, 0) < floor:
        fail.append(f"{pid}: {priced.get(pid, 0)} priced models, at least {floor} expected")
if total < MIN_TOTAL:
    fail.append(f"{total} priced models in all, at least {MIN_TOTAL} expected")
if fail:
    print("check-prices-catalog: the catalog is not what the hub's price table expects:")
    for f in fail:
        print("  " + f)
    sys.exit(1)
print(f"check-prices-catalog: ok, {total} priced models in {len(priced)} providers")
PY
