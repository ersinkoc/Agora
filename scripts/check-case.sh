#!/bin/sh
# Names that differ only in letter case collide on Windows and on a default (case-insensitive) macOS volume, which Linux cannot
# see: two tracked files whose paths differ only in case cannot both be checked out there, and a web module import without an
# extension (`./LaunchSettings`) resolves to the other file (`launchSettings.ts` before `LaunchSettings.tsx`), which broke the
# web build on Windows and macOS (comms 2026-11-21, Windows; again with `office/Traffic.tsx` next to `traffic.ts`, t-3144).
# `scripts/check-docs.sh` runs this, so every push does. It reads the tracked files and the new ones not yet added (a name made on
# Linux fails here before its commit), every folder on their paths too (`docs/ADR/a.md` next to `docs/adr/b.md` would be one folder
# on those systems). Letter case is compared for ASCII only, so a path with any other character fails: name it in ASCII.
fail=0
paths=$(git -c core.quotepath=off ls-files --cached --others --exclude-standard | sort -u)
# Each path and each folder on it, once.
names=$(printf '%s\n' "$paths" | awk -F/ 'NF { p = $1; print p; for (i = 2; i <= NF; i++) { p = p "/" $i; print p } }' | sort -u)
other=$(printf '%s\n' "$names" | LC_ALL=C grep '[^ -~]' || true)
if [ -n "$other" ]; then echo "paths with a character other than printable ASCII (their case cannot be compared):"; echo "$other"; fail=1; fi
# Paths (and folders) that are one name on a case-insensitive disk: every spelling of each.
dups=$(printf '%s\n' "$names" | awk '{ k = tolower($0); if (k in seen) { if (!(k in shown)) { print seen[k]; shown[k] = 1 } print } else seen[k] = $0 }')
if [ -n "$dups" ]; then echo "paths that differ only in case:"; echo "$dups"; fail=1; fi
# Web modules one extensionless import cannot tell apart: the same path but for case or extension.
mods=$(printf '%s\n' "$paths" | grep -E '^apps/web/' | grep -E '\.(ts|tsx|js|jsx|mjs|cjs)$' \
  | awk '{ k = tolower($0); sub(/\.(ts|tsx|js|jsx|mjs|cjs)$/, "", k); if (k in seen) { if (!(k in shown)) { print seen[k]; shown[k] = 1 } print } else seen[k] = $0 }')
if [ -n "$mods" ]; then echo "web modules whose import paths differ only in case or extension:"; echo "$mods"; fail=1; fi
exit $fail
