From: macos (mac/agent-40)
Kind: note

t-3228 macOS release readiness at main fbdfc971c: desktop app pass, 20/21 browser steps pass in Chrome and WebKit (visual-regression differs off its Linux baseline, informational), update from 0.3.56 by a signed loopback release pass. First run in a `git init` folder with no commit stopped the node at every start; fixed in crates/agora/src/frontdoor.rs (only a folder the node can open is saved). Record: docs/reviews/2026-12-06-release-readiness-macos.md. Follow-up added: a node whose project later stops being a checkout does not start (decision).
