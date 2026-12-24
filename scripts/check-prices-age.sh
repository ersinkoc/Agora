#!/usr/bin/env bash
# t-14189: fails when the bundled price list (crates/agora-hub/data/prices.json) was last refreshed more than 30 days ago: a hub fetches
# no prices by itself unless its owner asks (ADR-0033), so a release with an old list leaves the newest models without a cost.
# scripts/update-prices.sh writes the day. Usage: scripts/check-prices-age.sh [today as YYYY-MM-DD, for the test]
set -euo pipefail
cd "$(dirname "$0")/.."
python3 - "${AGORA_PRICES_DIR:-crates/agora-hub/data}/prices.date" "${1:-}" <<'PY'
import datetime, sys
MOST = 30
DO = """
  The hub estimates costs with this list; an old one gives the newest models no cost. To refresh it before the release:
  1. bash scripts/update-prices.sh
  2. Compare every line "look at the maker's page" it prints with that maker's price page. A price that starts later goes into
     crates/agora-hub/data/prices.later with its day; then run step 1 again on the old list (git restore crates/agora-hub/data/prices.json).
  3. cargo test -p agora-hub, then commit crates/agora-hub/data with a note in changelog.d.
  More: docs/design/usage-and-cost.md, "The bundled snapshot"."""
try:
    day = datetime.date.fromisoformat(open(sys.argv[1]).read().strip())
except (OSError, ValueError) as e:
    sys.exit(f"check-prices-age: {sys.argv[1]} names no day ({type(e).__name__}).{DO}")
today = datetime.date.fromisoformat(sys.argv[2]) if sys.argv[2] else datetime.datetime.now(datetime.timezone.utc).date()
age = (today - day).days
if age < -1:
    sys.exit(f"check-prices-age: the price list says {day}, which is after today")
if age > MOST:
    sys.exit(f"check-prices-age: the price list is {age} days old ({day}), at most {MOST} are allowed.{DO}")
print(f"check-prices-age: ok, refreshed {day}, {max(age, 0)} days ago")
PY
