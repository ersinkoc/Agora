# Testing strategy

- **Unit:** `agora-core` pure logic; manifest rule engine against fixture screens.
- **Protocol:** golden fixtures per message (binary + JSON), compatibility tests between generations.
- **Fake agent:** `agora-fake-agent` simulates screens (L1), ACP (L2), and the adapter protocol (L3) from a
  script, so integration tests never need real agents, accounts, or tokens. A test process runs its own copy of it
  (`crates/agora-fake-agent/support/mod.rs`, included by every test that starts one): it builds the binary under a lock file and
  copies it to `target/<profile>/fake-agent/<pid>/`, because on macOS every `cargo build` removes and copies the shared binary again
  (cargo#10060), and a test process that started an agent from that path while another one built got a missing or partial file.
- **Target folder outside `/tmp`:** on Linux every confined agent may write `/tmp`, and the node refuses a grant that reaches one of
  its protected paths. The tests that start a confined agent keep the node's folders under `CARGO_TARGET_TMPDIR`, so with
  `CARGO_TARGET_DIR` (or the checkout) under `/tmp` they fail with `protected_path_reachable`, `control_token_reachable` or
  `agent.sandbox_unavailable`. Put an export's target folder elsewhere (e.g. under `~/.cache`);
  `crates/agora-node/tests/target_outside_tmp.rs` fails first and says so.
- **Integration:** in-process hub + multiple nodes + fake agents; scenarios: disconnect/replay, handoff,
  leases, approvals with signatures, update with live handoff.
- **Platform:** CI matrix Linux, macOS, Windows; PTY/ConPTY conformance tests in `agora-platform`.
- **Performance:** benchmarks for PTY → VT → detection → fanout with 1 and 20+ terminals and several clients;
  regressions fail CI above a threshold.
- **Real-agent smoke tests:** manual or nightly, opt-in, with dedicated accounts.
