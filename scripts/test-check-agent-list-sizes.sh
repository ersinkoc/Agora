#!/bin/sh
# Tests scripts/check-agent-list-sizes.sh on entries and sizes written here (no network): archives under the cap pass and those over
# 80 % of it are named as close; one byte over the cap, an archive of unknown size or a folder with no entries fails with a line saying
# so; two platforms sharing one archive count it once.
set -eu
cd "$(dirname "$0")/.."
tmp="$(mktemp -d)"
trap 'rm -rf "$tmp"' EXIT
fail=0
say() { printf '%s\n' "$*"; }
cap=$((200 * 1024 * 1024))

entry() { # entry DIR NAME URL... : one entry with a platform per URL
  d=$1; n=$2; shift 2
  mkdir -p "$d"
  python3 - "$d/$n.binary-download.entry.json" "$n" "$@" <<'PY'
import json, sys
out, name, urls = sys.argv[1], sys.argv[2], sys.argv[3:]
platforms = {f"p{i}": {"url": u, "sha256": "0" * 64, "cmd": "x"} for i, u in enumerate(urls)}
json.dump({"name": name, "version": "1.0.0", "installer": {"kind": "binary-download", "platforms": platforms}}, open(out, "w"))
PY
}

entry "$tmp/fits" a https://h/a1 https://h/a2
entry "$tmp/fits" b https://h/b1 https://h/b1
printf 'https://h/a1 %s\nhttps://h/a2 %s\nhttps://h/b1 %s\n' 1000 $((cap * 85 / 100)) $cap > "$tmp/fits.sizes"
entry "$tmp/over" a https://h/a1 https://h/a2
printf 'https://h/a1 1000\nhttps://h/a2 %s\n' $((cap + 1)) > "$tmp/over.sizes"
entry "$tmp/unknown" a https://h/a1 https://h/a2
printf 'https://h/a1 1000\n' > "$tmp/unknown.sizes"
mkdir -p "$tmp/empty"
: > "$tmp/empty.sizes"

expect() { # expect NAME STATUS [TEXT...]
  name=$1; want=$2; shift 2
  out=$(bash scripts/check-agent-list-sizes.sh "$tmp/$name" "$tmp/$name.sizes" 2>&1) && got=0 || got=$?
  if [ "$got" != "$want" ]; then say "FAIL $name: exit $got, wanted $want: $out"; fail=1; return; fi
  for text in "$@"; do
    if ! printf '%s' "$out" | grep -q -- "$text"; then say "FAIL $name: no \"$text\" in: $out"; fail=1; return; fi
  done
  say "ok   $name"
}
expect fits 0 "ok, 3 archives under the 200 MiB cap, 2 close to it" "a 1.0.0 p1: 85.0% of the cap" "b 1.0.0 p0: 100.0% of the cap"
expect over 1 "a 1.0.0 p1: 209,715,201 bytes, over the 200 MiB cap"
expect unknown 1 "a 1.0.0 p1: unknown size (https://h/a2)"
expect empty 1 "no archives in"
exit $fail
