#!/usr/bin/env sh
# Builds what scripts/e2e-node-update.mjs (t-645 step 5) and scripts/e2e-update-everything.mjs (t-5509 C3d) need: this checkout's
# `agora` and `agora-fake-agent` (the version the nodes start on), the web assets, and the same code stamped two patch versions higher
# (the good release, and the hub that keeps it), from a plain clone of HEAD in a temporary folder with a target folder of its own, both
# removed afterwards except the built program.
# Prints the line to run the rehearsal with. Run from the repository root (Git Bash on Windows):
#   scripts/e2e-node-update-build.sh [<where to put the newer program>]
set -eu
root=$(pwd)
ext=""
case "$(uname -s)" in MINGW*|MSYS*|CYGWIN*) ext=".exe" ;; esac
out=${1:-"$root/target/e2e-node-update"}
mkdir -p "$out"
cargo build -p agora --bin agora -p agora-fake-agent --bin agora-fake-agent
# The web build needs its packages and the generated types (`apps/web/src/gen`, not committed), neither of which a fresh clone has.
if [ ! -d apps/web/node_modules ]; then
  echo "apps/web/node_modules is missing: run \`npm ci\` in apps/web first" >&2
  exit 1
fi
(cd apps/web && npm run gen >/dev/null && npm run build >/dev/null)
current=$(sed -n 's/^version = "\([0-9]*\.[0-9]*\.[0-9]*\)"$/\1/p' Cargo.toml | head -n 1)
newer=$(echo "$current" | awk -F. '{ printf "%d.%d.%d", $1, $2, $3 + 2 }')
work=$(mktemp -d "${TMPDIR:-/tmp}/agora-e2e-build.XXXXXX")
trap 'rm -rf "$work"' EXIT
git clone --quiet --no-hardlinks "$root" "$work/src"
# The workspace version only (its first line of that form), with awk: the same on GNU and BSD systems.
awk -v cur="version = \"$current\"" -v new="version = \"$newer\"" '!done && $0 == cur { print new; done = 1; next } { print }' \
  "$work/src/Cargo.toml" > "$work/Cargo.toml"
mv "$work/Cargo.toml" "$work/src/Cargo.toml"
# The web build too (`apps/web/dist` is not committed), so the newer program serves the same window as this one when a hub runs it
# without `--web` (scripts/e2e-update-everything.mjs).
cp -R apps/web/dist "$work/src/apps/web/dist"
(cd "$work/src" && CARGO_TARGET_DIR="$work/target" cargo build -p agora --bin agora)
cp "$work/target/debug/agora$ext" "$out/agora-$newer$ext"
# A release's program is at most 200 MiB (release::MAX_PROGRAM_BYTES), which a debug build's symbols pass on Linux; the release workflow
# publishes a release build. Its debug symbols go (`strip -S` on GNU and BSD; on Windows they are in the .pdb beside it).
if [ -z "$ext" ]; then strip -S "$out/agora-$newer$ext"; fi
echo "AGORA_NEW_BINARY=$out/agora-$newer$ext PW_DIR=<dir with playwright-core> node scripts/e2e-node-update.mjs"
