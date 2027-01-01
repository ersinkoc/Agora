#!/usr/bin/env sh
# Builds what scripts/e2e-node-update.mjs (t-645 step 5) and scripts/e2e-update-everything.mjs (t-5509 C3d) need: this checkout's
# `agora` and `agora-fake-agent` (the version the nodes start on), the web assets, and the same code stamped two patch versions higher
# (the good release, and the hub that keeps it), from a plain clone of HEAD in a temporary folder with a target folder of its own, both
# removed afterwards except the built program. On Windows it also makes `agora-<newer>-hubless.exe`, the newer program with a drill-only
# patch (in the clone only) that ends `hub run` while `<home>\hubless.flag` exists: the program of the drill's case (b), where Unix uses
# a shell script (scripts/e2e-update-everything.mjs says why a wrapper will not do on Windows).
# The web app is built first: `crates/agora/build.rs` embeds `apps/web/dist` when the program is built, so a program built before it
# has no window (its hub answers "not found").
# Prints the line to run the rehearsal with. Run from the repository root (Git Bash on Windows):
#   scripts/e2e-node-update-build.sh [<where to put the newer program>]
set -eu
# This script makes a repository of its own: the caller's git variables must not send that work to the caller's (scripts/own-git.mjs).
unset GIT_DIR GIT_WORK_TREE GIT_INDEX_FILE GIT_COMMON_DIR GIT_OBJECT_DIRECTORY GIT_ALTERNATE_OBJECT_DIRECTORIES GIT_NAMESPACE
root=$(pwd)
ext=""
case "$(uname -s)" in MINGW*|MSYS*|CYGWIN*) ext=".exe" ;; esac
out=${1:-"$root/target/e2e-node-update"}
mkdir -p "$out"
# The web build needs its packages and the generated types (`apps/web/src/gen`, not committed), neither of which a fresh clone has.
if [ ! -d apps/web/node_modules ]; then
  echo "apps/web/node_modules is missing: run \`npm ci\` in apps/web first" >&2
  exit 1
fi
(cd apps/web && npm run gen >/dev/null && npm run build >/dev/null)
cargo build -p agora --bin agora -p agora-fake-agent --bin agora-fake-agent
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
if [ -n "$ext" ]; then
  # Windows: the newer program again, with `hub run` ending at once while `<home>\hubless.flag` exists (the program sits in
  # `<home>\bin`). Inserted at the top of `main` in the clone only, after the line `fn main() -> ExitCode {` (a CRLF checkout too).
  cat > "$work/hubless.rs.txt" <<'RS'
    // Drill only (scripts/e2e-node-update-build.sh): a hub that never starts while <home>\hubless.flag exists.
    {
        let a: Vec<std::ffi::OsString> = std::env::args_os().collect();
        if a.get(1).is_some_and(|x| x == "hub") && a.get(2).is_some_and(|x| x == "run") {
            if let Ok(exe) = std::env::current_exe() {
                if exe.parent().and_then(|b| b.parent()).is_some_and(|h| h.join("hubless.flag").exists()) {
                    return ExitCode::from(1);
                }
            }
        }
    }
RS
  awk -v block="$work/hubless.rs.txt" '{ print } { line = $0; sub(/\r$/, "", line) } !done && line == "fn main() -> ExitCode {" { while ((getline l < block) > 0) print l; close(block); done = 1 }' \
    "$work/src/crates/agora/src/main.rs" > "$work/main.rs"
  grep -q hubless.flag "$work/main.rs" || { echo "scripts/e2e-node-update-build.sh: \`fn main() -> ExitCode {\` not found in crates/agora/src/main.rs" >&2; exit 1; }
  mv "$work/main.rs" "$work/src/crates/agora/src/main.rs"
  (cd "$work/src" && CARGO_TARGET_DIR="$work/target" cargo build -p agora --bin agora)
  cp "$work/target/debug/agora$ext" "$out/agora-$newer-hubless$ext"
fi
echo "AGORA_NEW_BINARY=$out/agora-$newer$ext PW_DIR=<dir with playwright-core> node scripts/e2e-node-update.mjs"
