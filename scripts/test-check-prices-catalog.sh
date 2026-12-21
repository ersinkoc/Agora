#!/bin/sh
# Tests scripts/check-prices-catalog.sh on small catalogs written here (no network): a catalog with the providers the usage report
# needs passes; one with too few prices, a missing provider, a different shape or no JSON at all fails with a line saying so.
set -eu
cd "$(dirname "$0")/.."
tmp="$(mktemp -d)"
trap 'rm -rf "$tmp"' EXIT
fail=0
say() { printf '%s\n' "$*"; }

python3 - "$tmp" <<'PY'
import json, sys
d = sys.argv[1]
def models(n, start=0):
    return {f"m{start + i}": {"cost": {"input": 1, "output": 2}} for i in range(n)}
good = {"anthropic": {"models": models(6)}, "openai": {"models": models(12)}, "google": {"models": models(9)}, "other": {"models": models(1100)}}
json.dump(good, open(f"{d}/good.json", "w"))
json.dump({**good, "anthropic": {"models": models(2)}}, open(f"{d}/few.json", "w"))
json.dump({k: v for k, v in good.items() if k != "google"}, open(f"{d}/noprovider.json", "w"))
json.dump({**good, "other": {"models": {f"m{i}": {"cost": {"input": 1}} for i in range(1100)}}}, open(f"{d}/unpriced.json", "w"))
json.dump([1, 2], open(f"{d}/list.json", "w"))
open(f"{d}/notjson.json", "w").write("not json")
PY

expect() { # expect NAME STATUS [TEXT]
  name=$1; want=$2; text=${3:-}
  out=$(sh scripts/check-prices-catalog.sh "$tmp/$name.json" 2>&1) && got=0 || got=$?
  if [ "$got" != "$want" ]; then say "FAIL $name: exit $got, wanted $want: $out"; fail=1; return; fi
  if [ -n "$text" ] && ! printf '%s' "$out" | grep -q "$text"; then say "FAIL $name: no \"$text\" in: $out"; fail=1; return; fi
  say "ok   $name"
}
expect good 0 "ok, "
expect few 1 "anthropic: 2 priced models"
expect noprovider 1 "google: 0 priced models"
expect unpriced 1 "priced models in all"
expect list 1 "not an object"
expect notjson 1 "not JSON"
exit $fail
