#!/usr/bin/env sh
# Repository hygiene checks that do not need a Rust toolchain.
set -eu
fail=0
# Every ADR listed on disk must appear in the ADR index.
for f in docs/adr/[0-9][0-9][0-9][0-9]-*.md; do
  n=$(basename "$f" | cut -c1-4)
  grep -q "| $n |" docs/adr/README.md || { echo "ADR $n missing from docs/adr/README.md"; fail=1; }
done
# The index says each ADR's status as its file does (architecture review R7: one status, not two that drift apart).
# An Accepted ADR must not still say it is not accepted (a Proposed ADR's warning line left behind when it was accepted).
for f in docs/adr/[0-9][0-9][0-9][0-9]-*.md; do
  if grep -q '^Status: *Accepted' "$f" && grep -q '^Not accepted\. Nothing here may be built' "$f"; then
    echo "$f: Accepted, but still says \"Not accepted. Nothing here may be built\""; fail=1
  fi
done
for f in docs/adr/[0-9][0-9][0-9][0-9]-*.md; do
  n=$(basename "$f" | cut -c1-4)
  file_status=$(sed -n 's/^Status: *\([A-Za-z]*\).*/\1/p' "$f" | head -n 1)
  index_status=$(grep "^| $n |" docs/adr/README.md | head -n 1 | awk -F'|' '{gsub(/ /, "", $(NF-1)); print $(NF-1)}')
  if [ -n "$index_status" ] && [ "$file_status" != "$index_status" ]; then
    echo "ADR $n: docs/adr/README.md says $index_status, $f says $file_status"; fail=1
  fi
done
# A document outside docs/adr that calls an ADR proposed is wrong once that ADR is accepted (dated reviews in docs/reviews are records
# of their day and are not rewritten).
for hit in $(grep -rnoiE "ADR-[0-9]{4}[,:]? *\(?proposed" --include='*.md' docs README.md 2>/dev/null | grep -v -e '^docs/adr/' -e '^docs/reviews/' | tr ' ' '_'); do
  n=$(printf '%s' "$hit" | sed -n 's/.*ADR-\([0-9]\{4\}\).*/\1/p')
  f=$(ls docs/adr/"$n"-*.md 2>/dev/null | head -n 1)
  [ -n "$f" ] || continue
  if grep -q '^Status: *Accepted' "$f"; then
    echo "$(printf '%s' "$hit" | cut -d: -f1-2): calls ADR-$n proposed, but $f is Accepted"; fail=1
  fi
done
# docs/capabilities.md says each ADR's decision as its file does.
for pair in $(grep -oE "ADR-[0-9]{4} (Accepted|Proposed|Superseded|Rejected)" docs/capabilities.md | tr ' ' '='); do
  n=$(printf '%s' "$pair" | cut -c5-8); claimed=${pair#*=}
  f=$(ls docs/adr/"$n"-*.md 2>/dev/null | head -n 1)
  if [ -z "$f" ]; then echo "docs/capabilities.md: ADR-$n does not exist"; fail=1; continue; fi
  actual=$(sed -n 's/^Status: *\([A-Za-z]*\).*/\1/p' "$f" | head -n 1)
  [ "$actual" = "$claimed" ] || { echo "docs/capabilities.md: ADR-$n is $actual, the table says $claimed"; fail=1; }
done
# changelog.d: every fragment is CHANGELOG bullets (lines starting "- ", continuation lines indented), never empty; CHANGELOG.md keeps
# its "## Next" section for the release to fold them into.
for f in changelog.d/*.md; do
  [ -e "$f" ] || continue
  [ "$(basename "$f")" = README.md ] && continue
  if ! grep -q '^- ' "$f"; then echo "$f: no '- ' bullet"; fail=1; fi
  if grep -nvE '^(- |  |$)' "$f" | grep -q .; then echo "$f: a line that is neither a bullet nor an indented continuation"; fail=1; fi
done
grep -q '^## Next$' CHANGELOG.md || { echo "CHANGELOG.md: no '## Next' section"; fail=1; }
# Every Fluent key used must exist in the source locale (placeholder until the i18n lint exists).
[ -f locales/en/main.ftl ] || { echo "locales/en/main.ftl missing"; fail=1; }
# The install scripts check releases against the key they carry: it must be the published release key.
key=$(cat docs/security/release-key.pub)
for f in install.sh install.ps1; do
  grep -qF "'$key'" "$f" || { echo "$f: its release key is not docs/security/release-key.pub"; fail=1; }
done
# Check examples against the usage text without building the program or executing a guide.
awk -f scripts/check-guide-commands.awk locales/en/cli.ftl README.md docs/guides/*.md docs/manual/*.md docs/manual/tr/*.md || fail=1
# docs/manual is printed on a terminal by `agora manual`: a Markdown link or image there points nowhere (0.3.80's blocker, 3aa62b0ce,
# which only `cargo test -p agora` caught). Each one is named by its file and line here, at the gate every docs change runs.
for f in docs/manual/*.md; do
  if grep -q '](' "$f"; then
    grep -n '](' "$f" | cut -d: -f1 | while read -r n; do
      echo "$f:$n: a Markdown link in a manual topic (agora manual prints it as plain text: name the page in words)"
    done
    fail=1
  fi
done
# The manual pages that have no Turkish twin yet (report only, t-10730).
sh "$(dirname "$0")/check-manual-twins.sh" | tail -1
# Names that differ only in letter case break checkouts and the web build on Windows and macOS (t-3144): run on every push from here.
sh "$(dirname "$0")/check-case.sh" || fail=1
# Every scripts/e2e-*.mjs is run by a CI step or named, with why, in scripts/e2e-outside-ci.txt (t-12169: three board scripts went red
# unseen while nothing ran them, t-12166).
sh "$(dirname "$0")/check-e2e-listed.sh" || fail=1
# A script starts Vite's server through scripts/vite-server.mjs only: with the shared cache folder one script's server deletes the
# packages another one's page is loading, and that page never draws (t-16055).
grep -nE "resolve\\(['\"]vite['\"]\\)|from ['\"]vite['\"]|import\\(['\"]vite['\"]\\)" scripts/*.mjs | grep -v '^scripts/vite-server\.mjs:' | while IFS=: read -r f n _; do
  echo "$f:$n: starts Vite by itself: import { createServer } from './vite-server.mjs'"
done | grep . && fail=1
# A Rust test that starts a node hides the person's installed host program from it: read by its text, so an ignored test, one behind a
# feature and one of another system count too.
bash "$(dirname "$0")/check-test-agent-probes.sh" --text || fail=1
# The script that writes the product's new name into every text knows every Turkish ending the texts hold: a new one takes a rule in its
# table, or the day of the rename stops there (ADR-0188; the self-test was red for days with nothing running it, t-17810).
if command -v node >/dev/null 2>&1; then
  flip=$(node "$(dirname "$0")/test-flip-brand.mjs" 2>&1) || {
    printf '%s\n' "$flip" | grep 'no rule for the suffix' || printf '%s\n' "$flip" | tail -20
    echo "scripts/test-flip-brand.mjs is red (a new ending goes into TR_SUFFIX in scripts/flip-brand.mjs)"; fail=1
  }
  # A script that makes a git repository of its own never writes into the one the caller's GIT_DIR names (t-18770).
  node "$(dirname "$0")/test-own-git.mjs" >/dev/null || fail=1
else
  echo "node is not installed: scripts/test-flip-brand.mjs and scripts/test-own-git.mjs were not run"
fi
# Every shell script keeps its executable bit in git (100755): a commit made from a temporary index that wrote each file as 100644
# dropped it from check-docs.sh and local-ci.sh (0cc9f1cc6) and from install.sh and test-install.sh (c44429b89), and `./install.sh`
# from a checkout then says "permission denied". Read from the index, so a commit's own index is checked before it is made.
git ls-files -s -- install.sh 'scripts/*.sh' | while read -r mode _ _ path; do
  [ "$mode" = 100755 ] || echo "$path: mode $mode in git, not 100755 (git update-index --chmod=+x $path)"
done | grep . && fail=1
exit $fail
