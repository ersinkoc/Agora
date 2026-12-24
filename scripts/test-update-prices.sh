#!/bin/sh
# t-14189: tests scripts/update-prices.sh and scripts/check-prices-age.sh on small lists in a folder of their own (no network): a model
# the catalog dropped keeps its price, a changed price is taken, what a person has to look at is said, and a list over 30 days old fails.
set -eu
cd "$(dirname "$0")/.."
tmp="$(mktemp -d)"
trap 'rm -rf "$tmp"' EXIT
export AGORA_PRICES_DIR="$tmp"
fail=0
check() { # check NAME COMMAND...
  name=$1; shift
  if "$@" >/dev/null 2>&1; then printf 'ok   %s\n' "$name"; else printf 'FAIL %s\n' "$name"; fail=1; fi
}
refused() { ! "$@"; }
says() { grep -qF -- "$1" "$tmp/out"; }
price() { # price PROVIDER MODEL INPUT: the list holds that input price
  python3 -c 'import json,sys; d=json.load(open(sys.argv[1])); sys.exit(d[sys.argv[2]]["models"][sys.argv[3]]["cost"]["input"] != float(sys.argv[4]))' \
    "$tmp/prices.json" "$1" "$2" "$3"
}

cat >"$tmp/prices.json" <<'J'
{"openai":{"models":{"old":{"cost":{"input":1,"output":2}},"moved":{"cost":{"input":1,"output":2}},"soon":{"cost":{"input":1,"output":2}},
  "due":{"cost":{"input":1,"output":2}}}},
 "gone":{"models":{"last":{"cost":{"input":7,"output":8}}}},
 "shop":{"models":{"open-model":{"cost":{"input":3,"output":4}}}}}
J
cat >"$tmp/api.json" <<'J'
{"openai":{"models":{"moved":{"cost":{"input":2,"output":4}},"fresh":{"cost":{"input":5,"output":6}},"free-text":{"cost":{"input":5}},
  "soon":{"cost":{"input":2,"output":4}},"due":{"cost":{"input":2,"output":4}}}},
 "shop":{"models":{"open-model":{"cost":{"input":3,"output":4}}}},
 "shop2":{"models":{"open-model":{"cost":{"input":9,"output":9}}}}}
J
printf '# a note\nopenai/soon 2999-01-01\nopenai/due 2020-01-01\n' >"$tmp/prices.later"
bash scripts/update-prices.sh "$tmp/api.json" >"$tmp/out"
check "a price that starts later waits" price openai soon 1
check "and its day is said" says "left as it is until 2999-01-01, refresh again then: openai/soon"
check "a price whose day has come is taken" price openai due 2
check "a model the catalog dropped keeps its price" price openai old 1
check "a provider the catalog dropped keeps its prices" price gone last 7
check "and both are marked gone" python3 -c 'import json,sys; d=json.load(open(sys.argv[1]));
sys.exit([f"{p}/{m}" for p in sorted(d) for m in sorted(d[p]["models"]) if d[p]["models"][m].get("gone")] != ["gone/last", "openai/old"])' "$tmp/prices.json"
check "a bare id takes the price usage.rs gives it" bash scripts/update-prices.sh crates/agora-hub/tests/fixtures/bare-model-prices.json --bare-ids
check "a changed price is taken" price openai moved 2
check "a new model is added" price openai fresh 5
check "a model without an output price is left out" refused price openai free-text 5
check "the counts are said" says "8 models priced: 2 new, 2 kept"
check "a maker's changed price is said" says "openai/moved: input 1 output 2 -> input 2 output 4"
check "an estimate that ends is said" says "several providers disagree: open-model"
check "the list is of today" bash scripts/check-prices-age.sh

cp "$tmp/prices.json" "$tmp/before.json"
echo '{"openai":{"models":{}}}' >"$tmp/empty.json"
check "a catalog without a price is refused" refused bash scripts/update-prices.sh "$tmp/empty.json"
check "and changes nothing" cmp "$tmp/before.json" "$tmp/prices.json"
for line in "openai/soon tomorrow" "openai/soon" "soon 2999-01-01"; do
  echo "$line" >"$tmp/prices.later"
  bash scripts/update-prices.sh "$tmp/api.json" >"$tmp/out" 2>&1 && : >"$tmp/out"
  check "a wrong line in prices.later is named ($line)" says "YYYY-MM-DD\": $line; nothing is changed"
done

echo 2026-11-08 >"$tmp/prices.date"
check "30 days old passes" bash scripts/check-prices-age.sh 2026-12-08
check "31 days old fails" refused bash scripts/check-prices-age.sh 2026-12-09
bash scripts/check-prices-age.sh 2026-12-09 >"$tmp/out" 2>&1 || true
check "and says what to do" says "1. bash scripts/update-prices.sh"
check "a day after today fails" refused bash scripts/check-prices-age.sh 2026-11-01
echo soon >"$tmp/prices.date"
check "no day fails" refused bash scripts/check-prices-age.sh
rm "$tmp/prices.date"
check "a missing day fails" refused bash scripts/check-prices-age.sh
exit $fail
