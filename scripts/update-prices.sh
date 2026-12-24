#!/usr/bin/env bash
# Refreshes crates/agora-hub/data/prices.json from the models.dev catalog (https://models.dev/api.json, MIT, see THIRD_PARTY.md), cut
# down to what the hub reads: { provider: { models: { model: { cost: { input, output, cache_read, cache_write } } } } }. Models without
# an input and output price are left out. Usage: scripts/update-prices.sh [api.json]
#
# A model the catalog no longer names keeps its last price here, marked "gone" (t-14189): people still have usage of it, and the hub computes the cost
# when it is asked, so dropping it would take away a cost they already saw. The mark keeps a reseller's old price from outvoting the
# present ones for a bare model id (`price_for` in crates/agora-hub/src/usage.rs). A price that changed is taken from the catalog.
# What a person has to look at is printed: the changed prices of the makers themselves (their own page is the source; models.dev can carry
# a price that starts later), and the models that would lose their estimate because resellers now disagree.
# A price that starts later is left as it is until its day: prices.later beside the list names the model and the day.
# The day of the refresh goes to prices.date beside it, which scripts/check-prices-age.sh reads. A price edited by hand never moves it.
set -euo pipefail
cd "$(dirname "$0")/.."
src="${1:-}"
data="${AGORA_PRICES_DIR:-crates/agora-hub/data}"
[ "${2:-}" != --bare-ids ] || data=--bare-ids
tmp=""
trap 'rm -f "$tmp"' EXIT
if [ -z "$src" ]; then
  tmp="$(mktemp)"
  src="$tmp"
  curl -fsS --max-time 60 https://models.dev/api.json -o "$src"
fi
python3 - "$src" "$data" <<'PY'
import datetime, json, os, sys
# As FIRST_PARTY in crates/agora-hub/src/usage.rs, in its order: whose price a bare model id takes when several list it.
FIRST_PARTY = ("anthropic", "openai", "google", "mistral", "deepseek", "xai")
KEYS = ("input", "output", "cache_read", "cache_write")
src, data = sys.argv[1:]
gone = set()
path = os.path.join(data, "prices.json")

def table(root):
    out = {}
    for pid, p in root.items():
        for mid, m in (p.get("models") or {}).items():
            c = m.get("cost") or {}
            if all(isinstance(c.get(k), (int, float)) for k in KEYS[:2]):
                out[(pid, mid)] = {k: c[k] for k in KEYS if isinstance(c.get(k), (int, float))}
                if m.get("gone") is True:
                    gone.add((pid, mid))
    return out

def by_bare_id(prices):
    """What usage.rs `price` answers for a model id without its provider; None where it gives no estimate. Both are held to the cases of
    crates/agora-hub/tests/fixtures/bare-model-prices.json."""
    listed = {}
    for (pid, mid), c in prices.items():
        if "/" not in mid:
            listed.setdefault(mid, {})[pid] = tuple(c.get(k, 0) for k in KEYS)
    for mid, at in listed.items():
        present = {pid: c for pid, c in at.items() if pid in FIRST_PARTY or (pid, mid) not in gone}
        listed[mid] = present or at
    return {mid: next(iter(at.values())) if len(set(at.values())) == 1 else next((at[f] for f in FIRST_PARTY if f in at), None)
            for mid, at in listed.items()}

if data == "--bare-ids":  # for scripts/test-update-prices.sh: SRC is that table of cases
    wrong = 0
    for case in json.load(open(src)):
        gone.clear()
        got = by_bare_id(table(case["list"])).get("m")
        if (got and got[0]) != case["input"]:
            wrong = 1
            print(f"{case['says']}: {got}")
    sys.exit(wrong)
old = table(json.load(open(path))) if os.path.exists(path) else {}
before = by_bare_id(old)
gone.clear()
new = table(json.load(open(src)))
if not new:
    sys.exit("update-prices: the catalog holds no price; nothing is changed")
today = datetime.datetime.now(datetime.timezone.utc).date()
left = {}
later = os.path.join(data, "prices.later")
for line in open(later) if os.path.exists(later) else ():
    if line.strip() and not line.startswith("#"):
        try:
            name, day = line.split()
            key, starts = tuple(name.split("/", 1)), datetime.date.fromisoformat(day)
            _, _ = key
        except ValueError:
            sys.exit(f"update-prices: {later}: not \"PROVIDER/MODEL YYYY-MM-DD\": {line.strip()}; nothing is changed")
        if today < starts and key in old and key in new and old[key] != new[key]:
            left[key] = (day, new[key])
            new[key] = old[key]
merged = {**old, **new}
gone.clear()
gone.update(set(old) - set(new))
out = {}
for (pid, mid), c in merged.items():
    out.setdefault(pid, {"models": {}})["models"][mid] = {"cost": c, "gone": True} if (pid, mid) in gone else {"cost": c}
for name, text in (("prices.json", json.dumps(out, separators=(",", ":"), sort_keys=True)),
                   ("prices.date", f"{today}\n")):
    with open(os.path.join(data, name + ".part"), "w") as f:
        f.write(text)
    os.replace(os.path.join(data, name + ".part"), os.path.join(data, name))
show = lambda c: " ".join(f"{k} {c[k]}" for k in KEYS if k in c)
print(f"{len(merged)} models priced: {len(set(new) - set(old))} new, {len(set(old) - set(new))} kept though the catalog dropped them")
for k, (day, c) in sorted(left.items()):
    print(f"left as it is until {day}, refresh again then: {'/'.join(k)}: {show(old[k])}, later {show(c)}")
for k in sorted(k for k in old if k in new and k[0] in FIRST_PARTY and old[k] != new[k]):
    print(f"look at the maker's page: {'/'.join(k)}: {show(old[k])} -> {show(new[k])}")
after = by_bare_id(merged)
for mid in sorted(m for m in before if before[m] and not after[m]):
    print(f"no estimate any more by its bare id, several providers disagree: {mid}")
PY
