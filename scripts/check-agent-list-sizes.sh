#!/usr/bin/env bash
# t-6182: checks that every archive a reviewed agent-list entry downloads fits under the node's download cap, and names the ones close
# to it. A node refuses a download over `MAX_DOWNLOAD_BYTES` (`crates/agora-adapters/src/agent_install.rs`, read from there) as
# `too_large`, so an entry whose archive grew past it would fail on every machine at install. Run it when a list entry is reviewed or
# moved to a new version, before it is committed, and write its table into the entry's `.review.md`.
#
# Each archive's size is asked with a one-byte range request (the total in `Content-Range`), so nothing is downloaded. An archive over
# the cap fails: no node could install it. One above 80% of the cap is named as close, so the review sees the room shrink before a
# version is refused. A node already out keeps the cap it was built with, so raising the constant does not help those: the check reads
# the cap of this tree, which must not be above the cap of any node the list is still signed for.
# Exit 0 when every archive fits (close ones named), 1 with one line per archive over the cap or of unknown size, 2 when an archive
# could not be asked.
# Usage:
#   scripts/check-agent-list-sizes.sh [DIR [SIZES]]
# DIR is the folder of `*.entry.json` (default manifests/agents/list); SIZES, for tests, a file of `URL BYTES` lines used instead of
# asking the network.
set -euo pipefail
cd "$(dirname "$0")/.."
dir="${1:-manifests/agents/list}"
sizes="${2:-}"
python3 - "$dir" "$sizes" <<'PY'
import glob, json, os, re, subprocess, sys

dir, sizes_file = sys.argv[1], sys.argv[2]
CLOSE = 0.80
src = open("crates/agora-adapters/src/agent_install.rs").read()
m = re.search(r"pub const MAX_DOWNLOAD_BYTES: u64 = ([0-9 *_]+);", src)
if not m:
    print("check-agent-list-sizes: MAX_DOWNLOAD_BYTES not found in agent_install.rs")
    sys.exit(1)
cap = 1
for factor in m.group(1).replace("_", "").split("*"):
    cap *= int(factor)
close_line = int(cap * CLOSE)

known = {}
if sizes_file:
    for row in open(sizes_file):
        parts = row.split()
        if len(parts) == 2:
            known[parts[0]] = int(parts[1])

def size_of(url):
    """The archive's size, or a word saying why it is not known."""
    if sizes_file:
        return known.get(url, "unknown size")
    # --max-filesize 1: a server that ignores the range answers 200 with the whole archive; curl then stops before the body (exit 63)
    # and its Content-Length is the size. No -L: a redirect is named, never followed (ADR-0087 rung 3 refuses one).
    run = subprocess.run(
        ["curl", "-sS", "--max-time", "60", "--max-filesize", "1", "-r", "0-0", "-D", "-", "-o", os.devnull, url],
        capture_output=True, text=True,
    )
    if run.returncode not in (0, 63):
        print(f"check-agent-list-sizes: could not ask {url}")
        sys.exit(2)
    lines = run.stdout.splitlines()
    status = lines[0].split()[1] if lines and len(lines[0].split()) > 1 else ""
    headers = {}
    for header in lines[1:]:
        name, _, value = header.partition(":")
        headers[name.strip().lower()] = value.strip()
    if status.startswith("3"):
        return "redirect"
    if status == "206":
        total = headers.get("content-range", "").rsplit("/", 1)[-1]
    elif status == "200":
        total = headers.get("content-length", "")
    else:
        return f"answer {status or 'none'}"
    return int(total) if total.isdigit() else "unknown size"

fail = []
close = []
rows = 0
for path in sorted(glob.glob(os.path.join(dir, "*.entry.json"))):
    entry = json.load(open(path))
    name = f"{entry.get('name')} {entry.get('version')}"
    seen = set()
    for platform, spec in sorted(entry.get("installer", {}).get("platforms", {}).items()):
        url = spec.get("url")
        if not url or url in seen:
            continue
        seen.add(url)
        n = size_of(url)
        rows += 1
        if isinstance(n, str):
            print(f"  {name:28} {platform:20} {n}")
            fail.append(f"{name} {platform}: {n} ({url})")
            continue
        share = n / cap
        print(f"  {name:28} {platform:20} {n:>12,} B  {n / 1048576:6.1f} MiB  {share:6.1%} of the cap")
        if n > cap:
            fail.append(f"{name} {platform}: {n:,} bytes, over the {cap // 1048576} MiB cap ({share:.1%})")
        elif n > close_line:
            close.append(f"{name} {platform}: {share:.1%} of the cap")
if rows == 0:
    print(f"check-agent-list-sizes: no archives in {dir}")
    sys.exit(1)
if close:
    print(f"check-agent-list-sizes: close to the cap (over {CLOSE:.0%}):")
    for c in close:
        print(f"  {c}")
if fail:
    print("check-agent-list-sizes: archives no node can download:")
    for f in fail:
        print(f"  {f}")
    sys.exit(1)
print(f"check-agent-list-sizes: ok, {rows} archives under the {cap // 1048576} MiB cap, {len(close)} close to it")
PY
