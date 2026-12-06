#!/usr/bin/env bash
# ADR-0156 slice 2's acceptance demonstration (t-2155): a scratch hub, four scratch machines and fake agents reporting plan limits
# through the real `agora agent statusline`; what a project sees (`agora quota show`, `agora task advice`, the agents' `quota_status`,
# `task_route_advice` and their `quota_changed` notices) step by step, then a scan of everything the project was given. The steps
# live in `crates/agora/tests/quota_demo.rs` (an ignored test: it needs the owner's terminal key registered in the hub's store, which
# only Rust can do); this runs it by itself and keeps its transcript. About 12 minutes: the hub looks once a minute and tells a route's
# change at most once in 5 minutes. No real account, token or provider is reached.
#
#   scripts/demo-quota-routes.sh [TRANSCRIPT]      (default: target/demo-quota-routes.txt)
#
# Run it alone on the machine (it starts five agora processes and builds `agora` and `agora-fake-agent`); TMPDIR is a scratch folder
# of its own (AGORA_DEMO_TMP, default ~/.cache/agt-tests-demo), never /tmp, and its folder is removed when the run passes.
set -euo pipefail
cd "$(dirname "$0")/.."
out="${1:-target/demo-quota-routes.txt}"
tmp="${AGORA_DEMO_TMP:-$HOME/.cache/agt-tests-demo}"
mkdir -p "$tmp" "$(dirname "$out")"
TMPDIR="$tmp" cargo test -p agora --test quota_demo -- --ignored --nocapture --test-threads=1 2>&1 | tee "$out"
echo "transcript: $out"
