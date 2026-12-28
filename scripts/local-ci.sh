#!/usr/bin/env sh
# The Linux jobs of .github/workflows/ci.yml, run on this machine (CI runs only by hand): `scripts/local-ci.sh`.
#
# Order matters. The web bundle is built first, because the `agora` binary embeds apps/web/dist when it is built (a web build while
# cargo builds `agora` fails with "couldn't read dist/assets/..."). Then the checks that need no toolchain, then the cargo steps one at
# a time (CARGO_BUILD_JOBS=4, --test-threads=4, so the machine stays usable), then the browser scripts one by one, read from ci.yml so
# the two lists never drift apart. It stops at the first red step and prints one line per step; what this host cannot run (WebKit
# without its system libraries, pwsh, cargo-deny, shellcheck, or every browser step when PW_DIR is not set) is skipped and said.
#
# Meant for a clean clone of main: it runs `npm ci` (which empties node_modules) and rebuilds apps/web/dist and the target folder, so
# in a checkout where someone has work in progress (the shared one) it would pull those out from under them. It refuses to start while
# the working tree has any change, untracked files included, unless LOCAL_CI_FORCE=1.
#
# Environment: PW_DIR names a folder with node_modules/playwright-core (browser steps); CHROME a Chromium (default: Playwright's);
# CARGO_TARGET_DIR as usual (with PW_DIR, a target folder outside the clone is linked as <repo>/target, below). Logs go to
# .temp_files/local-ci/<step>.log (ignored by git).
# For the WebKit steps on Linux, use the same Playwright version as ci.yml and run
# `"$PW_DIR/node_modules/.bin/playwright-core" install webkit` before local-ci. If WebKit then misses system libraries (`ldd` on
# minibrowser-wpe/bin/MiniBrowser with LD_LIBRARY_PATH=its lib:sys/lib says "not found"), no sudo is needed: `apt-get download` their
# packages (on Ubuntu 26.04 for webkit-2388: libevent-2.1-7t64 libavif16 libmanette-0.2-0 libgav1-2 libhidapi-hidraw0 libyuv0),
# `dpkg -x` each into one folder of your own, and set WEBKIT to a wrapper that does what the bundle's minibrowser-*/MiniBrowser script
# does with that folder's usr/lib/x86_64-linux-gnu added to LD_LIBRARY_PATH (that script sets LD_LIBRARY_PATH itself, so an outer one is
# lost). The browser scripts and the probe below launch WEBKIT when it is set.
set -u
root=$(git rev-parse --show-toplevel) || exit 2
cd "$root" || exit 2
if [ -n "$(git status --porcelain)" ] && [ "${LOCAL_CI_FORCE:-}" != 1 ]; then
  echo "local-ci: $root has uncommitted changes; it is meant for a clean clone of main (it reinstalls node_modules and rebuilds dist)." >&2
  echo "local-ci: commit or move them, run it in a clone of its own, or set LOCAL_CI_FORCE=1 if this checkout is yours alone." >&2
  git status --short >&2
  exit 2
fi
# The browser scripts run <repo>/target/debug/agora and agora-fake-agent, wherever cargo built them. With CARGO_TARGET_DIR elsewhere
# (a clone with a target folder of its own, as the shared machines are told to use), link <repo>/target to it, so the first browser
# step does not stop at "spawn … ENOENT" after the whole run before it; a target folder already there that is not that one is refused
# here, at the start.
if [ -n "${PW_DIR:-}" ] && [ -n "${CARGO_TARGET_DIR:-}" ]; then
  mkdir -p "$CARGO_TARGET_DIR" && target=$(cd "$CARGO_TARGET_DIR" && pwd -P) || exit 2
  if [ "$(cd "$root/target" 2>/dev/null && pwd -P)" != "$target" ]; then
    if [ -e "$root/target" ] || [ -L "$root/target" ]; then
      echo "local-ci: CARGO_TARGET_DIR is $target, but the browser scripts read $root/target, which is another folder." >&2
      echo "local-ci: move $root/target away (it is then linked to CARGO_TARGET_DIR), or unset CARGO_TARGET_DIR." >&2
      exit 2
    fi
    ln -s "$target" "$root/target" || exit 2
    echo "local-ci: linked $root/target to $target for the browser scripts"
  fi
fi
logs="$root/.temp_files/local-ci"
mkdir -p "$logs"
export CARGO_INCREMENTAL=0 CARGO_BUILD_JOBS=4
began=$(date +%s)

# `step NAME COMMAND...`: runs COMMAND with its output in NAME's log; one line for it; stops the run when it fails.
step() {
  name=$1
  shift
  start=$(date +%s)
  if "$@" >"$logs/$name.log" 2>&1 </dev/null; then
    echo "ok    $name ($(($(date +%s) - start)) s)"
  else
    echo "RED   $name ($(($(date +%s) - start)) s): see $logs/$name.log"
    tail -n 20 "$logs/$name.log"
    exit 1
  fi
}
skip() {
  echo "skip  $1: $2"
}

# 1. The web jobs (and the schema job's wire check), first: the cargo build below embeds what it builds.
step web-npm-ci sh -c 'cd apps/web && npm ci'
step check-manual-site python3 scripts/check-manual-site.py
step web-gen sh -c 'cd apps/web && npm run gen'
step web-wire sh -c "cd apps/web && node -e \"import('./src/gen/agora.js').then(m=>{const P=m.agora.v1.Ping;const b=Array.from(P.encode(P.create({nonce:42})).finish());if(b.join()!=='8,42')process.exit(1)})\""
step web-typecheck sh -c 'cd apps/web && npm run typecheck'
step web-test sh -c 'cd apps/web && npm test'
# Keep the layout and Markdown wall-clock budgets and the theme reader's strict growth limit away from the parallel test workers (t-14102).
step web-timing sh -c 'cd apps/web && AGORA_WEB_TIMING=1 npm test -- --no-file-parallelism src/net/fleetMap.test.ts src/net/markdown.test.ts src/themes/import/convert.test.ts'
step web-build sh -c 'cd apps/web && npm run build'

# 2. The docs job.
step check-docs sh scripts/check-docs.sh
step check-case sh scripts/check-case.sh
step check-release-manifest sh scripts/check-release-manifest.sh
step test-check-prices sh scripts/test-check-prices-catalog.sh
step test-update-prices sh scripts/test-update-prices.sh
# t-14189: a release never ships a price list older than 30 days.
step check-prices-age bash scripts/check-prices-age.sh
# ADR-0021: the live models.dev catalog still parses as the hub's price table reads it. Exit 1 fails the run (fix it, and refresh the bundled
# snapshot with scripts/update-prices.sh, before the release is tagged); exit 2 (models.dev not reachable from here) is only said.
step_prices() { s=0; sh scripts/check-prices-catalog.sh || s=$?; if [ "$s" = 2 ]; then echo "skipped: models.dev not reachable"; return 0; fi; return "$s"; }
step check-prices-catalog step_prices
step test-check-agent-list-sizes sh scripts/test-check-agent-list-sizes.sh
# t-6182: every archive of the reviewed agent list still fits under the node's download cap (a one-byte range request each); close ones
# are named. Exit 2 (registry not reachable from here) is only said.
step_list_sizes() { s=0; bash scripts/check-agent-list-sizes.sh || s=$?; if [ "$s" = 2 ]; then echo "skipped: the registry is not reachable"; return 0; fi; return "$s"; }
step check-agent-list-sizes step_list_sizes
if command -v shellcheck >/dev/null 2>&1; then
  step shellcheck shellcheck -s sh install.sh scripts/test-install.sh scripts/check-release-install.sh scripts/test-check-prices-catalog.sh \
    scripts/test-check-agent-list-sizes.sh
  step shellcheck-bash shellcheck -s bash scripts/check-agent-list-sizes.sh
else
  skip shellcheck "not installed"
fi
# t-832 F2260: install.sh's checks against a fake release host, with real signatures under a test key (skips itself without ssh-keygen -Y).
step test-install sh scripts/test-install.sh
if command -v pwsh >/dev/null 2>&1; then
  # shellcheck disable=SC2016 # PowerShell's own variables, not the shell's
  step install-ps1 pwsh -NoProfile -Command 'foreach ($f in "install.ps1", "scripts/check-release-install.ps1") { $e = $null; [void][System.Management.Automation.Language.Parser]::ParseFile("$PWD/$f", [ref]$null, [ref]$e); if ($e) { $e; exit 1 } }'
else
  skip install-ps1 "pwsh not installed (the by-hand CI parses it)"
fi
# t-4509: ci.yml's release-install job on this system: install.sh installs the newest published release into a scratch folder and it
# runs, and the desktop installers verify (AGORA_OFFLINE=1 skips it; a failed download is red).
step release-install sh scripts/check-release-install.sh

# 3. The Rust job, one cargo at a time; deny; the schema against the latest release.
step fmt cargo fmt --all -- --check
step clippy cargo clippy -j4 --workspace --all-targets -- -D warnings
step test cargo test -j4 --workspace -- --test-threads=4
step i18n-lint cargo run -q -j4 -p agora-i18n --bin i18n-lint
if command -v cargo-deny >/dev/null 2>&1; then
  step deny cargo deny check
else
  skip deny "cargo-deny not installed"
fi
# The latest release by version, not by ancestry: a release tag sits on its release branch, off main (t-3354).
base=$(git tag --list 'v*' --sort=-v:refname --no-contains HEAD | sed -n 1p)
if [ -n "$base" ]; then
  step "schema-since-$base" scripts/check-schema.sh "$base"
else
  skip schema "no release tag outside HEAD"
fi

# 4. The browser scripts of ci.yml's web jobs, one by one, with the binaries built as CI builds them.
if [ -z "${PW_DIR:-}" ] || [ ! -d "${PW_DIR}/node_modules/playwright-core" ]; then
  skip browser "PW_DIR does not name a folder with node_modules/playwright-core"
else
  step browser-build env AGORA_NO_EMBED_WEB=1 cargo build -j4 --locked -p agora -p agora-fake-agent
  # A short temporary folder: the scripts' Unix sockets must fit in about 100 bytes.
  e2e_tmp="$HOME/.cache/agt-e2e"
  mkdir -p "$e2e_tmp"
  trap 'rm -rf "${e2e_tmp:?}"' EXIT
  webkit=yes
  if ! TMPDIR="$e2e_tmp" node --input-type=module -e "import { createRequire } from 'node:module'; import { launchWebKit } from './scripts/webkit-home.mjs'; const pw = createRequire(process.env.PW_DIR + '/x.js')('playwright-core'); await launchWebKit(pw).then((b) => b.close(), () => process.exit(3));" >"$logs/webkit-probe.log" 2>&1; then
    webkit=no
  fi
  # One line per script run: `SCRIPT [--engine ENGINE]`, or `SCRIPT env webkit` for a step of ci.yml that sets
  # `E2E_ENGINE: webkit`.
  awk '
    function flush() { for (i = 0; i < n; i++) print list[i] (env != "" ? " env " env : ""); n = 0; env = "" }
    /^ *- name:/ { flush() }
    match($0, /node scripts\/[a-z0-9-]+\.mjs( --engine [a-z]+)?/) {
      s = substr($0, RSTART, RLENGTH)
      list[n++] = substr(s, 6)
    }
    /E2E_ENGINE: *webkit/ { env = "webkit" }
    END { flush() }
  ' .github/workflows/ci.yml >"$logs/browser-list"
  while read -r script how engine; do
    name=$(basename "$script" .mjs)${engine:+-$engine}
    if [ "${engine:-}" = webkit ] && [ "$webkit" = no ]; then
      skip "$name" "WebKit cannot start here (its system libraries are missing; the by-hand CI runs it)"
      continue
    fi
    # As ci.yml: only the specialist picker runs with its opt-in (without it the script only says SKIP, a green that checked nothing,
    # t-12169); every other script runs without it.
    optin=AGORA_E2E_SPECIALISTS=0
    [ "$script" = scripts/e2e-specialist-picker.mjs ] && optin=AGORA_E2E_SPECIALISTS=1
    # shellcheck disable=SC2086 # the engine flag and its value are two words on purpose
    case "${how:-}" in
      env) step "$name" env TMPDIR="$e2e_tmp" "$optin" E2E_ENGINE="$engine" timeout 900 node "$script" ;;
      *) step "$name" env TMPDIR="$e2e_tmp" "$optin" timeout 900 node "$script" ${how:+$how $engine} ;;
    esac
  done <"$logs/browser-list"
fi

echo "all green in $(($(date +%s) - began)) s at $(git rev-parse --short HEAD)"
