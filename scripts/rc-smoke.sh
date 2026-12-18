#!/usr/bin/env bash
# Run only against a local binary. No remote hub, real agents or installed settings.
set -euo pipefail
if [[ $# != 1 || ! -f "$1" || ! -x "$1" ]]; then
  echo 'Usage: scripts/rc-smoke.sh /path/to/agora' >&2
  exit 2
fi
root=$(cd "$(dirname "$0")/.." && pwd)
fake=${AGORA_FAKE_AGENT:-"$root/target/debug/agora-fake-agent"}
if [[ ! -x "$fake" || ! -f "$fake" ]]; then
  echo 'Build agora-fake-agent or set AGORA_FAKE_AGENT to its executable.' >&2
  exit 2
fi
umask 077
exec env -i PATH="$PATH" ${TMPDIR:+TMPDIR="$TMPDIR"} LANG=C.UTF-8 GIT_CONFIG_NOSYSTEM=1 \
  PW_DIR="${PW_DIR:-$root/apps/web}" CHROME="${CHROME:-$HOME/.cache/ms-playwright/chromium-1248/chrome-linux64/chrome}" \
  node "$root/scripts/rc-smoke.mjs" "$1" "$fake"
