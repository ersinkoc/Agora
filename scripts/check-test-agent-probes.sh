#!/usr/bin/env bash
# On Unix, run the Rust integration suites with inert coding-tool names ahead of the person's PATH.
# Use the machine's normal Cargo lane and a private CARGO_TARGET_DIR for large suites.
# First, and alone with `--text` (scripts/check-docs.sh runs that): no test file and no bench source starts a node without the guard that hides the
# person's installed host program (`hide_installed_host` or `guarded_manifests`, crates/agora-fake-agent/support/mod.rs).
set -euo pipefail
cd "$(dirname "$0")/.."
# shellcheck disable=SC2016 # Perl's own variables.
unguarded="$({ find crates \( -path '*/tests/*.rs' -o -name '*tests.rs' \) -print0; find bench/src -name '*.rs' -print0; } | sort -z | xargs -0 perl -0777 -ne 'print "$ARGV: starts a node without fake_agent_bin::hide_installed_host\n" if !/hide_installed_host|guarded_manifests/
  && /"node",\s*"run"|"supervise",\s*"node"|(?<!\w)Node::start(_with(_holder|out\w*))?\(\s*[^)\s]/')"
if [[ -n "$unguarded" ]]; then
  printf '%s\n' "$unguarded" >&2
  exit 1
fi
if [[ "${1:-}" == --text ]]; then exit 0; fi
export CARGO_HOME="${CARGO_HOME:-$HOME/.cargo}"
export RUSTUP_HOME="${RUSTUP_HOME:-$HOME/.rustup}"
base="${AGORA_TEST_PROBE_BASE:-$HOME/.cache}"
mkdir -p "$base"
scratch="$(mktemp -d "$base/agora-test-probes.XXXXXX")"
trap '[[ "$scratch" == "$base"/agora-test-probes.* ]] && rm -rf -- "$scratch"' EXIT
mkdir -p "$scratch/bin" "$scratch/home/.wrongstack/bin" "$scratch/tmp" "$scratch/xdg-config" "$scratch/xdg-data" "$scratch/xdg-cache" "$scratch/xdg-state" "$scratch/xdg-run" "$scratch/agora-home"
chmod 700 "$scratch/xdg-run"
: > "$scratch/markers.log"
for name in wstack codex claude gemini; do
  cat > "$scratch/bin/$name" <<'MARKER'
#!/bin/sh
printf '%s\n' "$0" >> "$TEST_AGENT_MARKER_LOG"
exit 42
MARKER
  chmod +x "$scratch/bin/$name"
done
ln -s "$scratch/bin/wstack" "$scratch/home/.wrongstack/bin/wstack"
export TEST_AGENT_MARKER_LOG="$scratch/markers.log"
export HOME="$scratch/home" USERPROFILE="$scratch/home"
export TMPDIR="$scratch/tmp"
export XDG_CONFIG_HOME="$scratch/xdg-config" XDG_DATA_HOME="$scratch/xdg-data"
export XDG_CACHE_HOME="$scratch/xdg-cache" XDG_STATE_HOME="$scratch/xdg-state"
export XDG_RUNTIME_DIR="$scratch/xdg-run" AGORA_HOME="$scratch/agora-home"
export DBUS_SESSION_BUS_ADDRESS="unix:path=$scratch/xdg-run/bus"
export GIT_CONFIG_GLOBAL=/dev/null GIT_CONFIG_NOSYSTEM=1
export GIT_CONFIG_COUNT=1 GIT_CONFIG_KEY_0=commit.gpgsign GIT_CONFIG_VALUE_0=false
export PATH="$scratch/bin:$PATH"
status=0
if (( $# == 0 )); then
  set -- -p agora -p agora-node
fi
cargo test "$@" --no-fail-fast -j4 || status=$?
if [[ -s "$scratch/markers.log" ]]; then
  sort "$scratch/markers.log" | uniq -c >&2
  echo "A Rust test tried to start an installed coding agent." >&2
  exit 1
fi
exit "$status"
