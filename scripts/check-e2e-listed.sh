#!/bin/sh
# Every scripts/e2e-*.mjs is run by a step of a workflow in .github/workflows (`node scripts/<name>`; scripts/local-ci.sh runs
# ci.yml's), or is named in scripts/e2e-outside-ci.txt with why (t-12169). e2e-board-scroll, -view and -drag went red unseen for
# days (t-12166) because no step ran them and nothing said so. A line there is `helper <name> <what imports it>` for a module other
# scripts import, or `by-hand <name> <reason>`. A name listed there and also run by a workflow, or one that no longer exists, fails too,
# so the list stays true. `scripts/check-docs.sh` runs this.
fail=0
dir=$(dirname "$0")
list="$dir/e2e-outside-ci.txt"
# A commented-out step does not run: comment lines are left out.
ran=$(cat "$dir"/../.github/workflows/*.yml | grep -v '^[[:space:]]*#' | grep -o 'node scripts/e2e-[a-z0-9-]*\.mjs' | sed 's|node scripts/||' | sort -u)
listed=$(grep -v '^#' "$list" | awk 'NF { print $2 }' | sort)
for f in "$dir"/e2e-*.mjs; do
  name=$(basename "$f")
  inci=$(printf '%s\n' "$ran" | grep -cx "$name")
  inlist=$(printf '%s\n' "$listed" | grep -cx "$name")
  if [ "$inci" -eq 0 ] && [ "$inlist" -eq 0 ]; then
    echo "scripts/$name: no workflow runs it and scripts/e2e-outside-ci.txt does not name it (add a CI step, or a line saying why not)"
    fail=1
  elif [ "$inci" -gt 0 ] && [ "$inlist" -gt 0 ]; then
    echo "scripts/$name: a workflow runs it, so scripts/e2e-outside-ci.txt must not name it"
    fail=1
  elif [ "$inlist" -gt 1 ]; then
    echo "scripts/$name: scripts/e2e-outside-ci.txt names it $inlist times"
    fail=1
  fi
done
grep -v '^#' "$list" | awk 'NF' | while read -r kind name reason; do
  if [ ! -f "$dir/$name" ]; then
    echo "scripts/e2e-outside-ci.txt: $name does not exist"
    echo x
  elif [ "$kind" != helper ] && [ "$kind" != by-hand ]; then
    echo "scripts/e2e-outside-ci.txt: $name is '$kind', not helper or by-hand"
    echo x
  elif [ -z "$reason" ]; then
    echo "scripts/e2e-outside-ci.txt: $name has no reason"
    echo x
  fi
done | { bad=0; while read -r line; do if [ "$line" = x ]; then bad=1; else echo "$line"; fi; done; exit $bad; } || fail=1
exit $fail
