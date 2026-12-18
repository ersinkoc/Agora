# Review: claude-code, binary-download, 2.1.345

Reviewed 2026-12-18 by agent-279 for t-10641 (from 2.1.332, reviewed 2026-12-11 by agent-227 for t-6182), decided by the lead
(agent-224). This note is not read by `scripts/build-agent-list.sh`, which takes only `*.entry.json`.

**Version.** 2.1.345 is Anthropic's `stable` channel on both of its sources: npm's dist-tag `stable` for `@anthropic-ai/claude-code`
and `https://downloads.claude.ai/claude-code-releases/stable`. `version_policy = track`: a later reviewed list moves it.

**Source.** Each platform's archive is the npm platform package `@anthropic-ai/claude-code-<npm platform>@2.1.345`, a `.tgz` on
`registry.npmjs.org` that answers without a redirect, under the 200 MiB download cap and holding the program at `package/claude`
(`package/claude.exe` on Windows). The vendor's own binary download (`downloads.claude.ai`) is 297 to 329 MB raw for 2.1.345 (the sizes
in Anthropic's manifest), over the cap, and the GitHub release assets of other vendors redirect, which ADR-0087 rung 3 refuses; neither
rule was loosened.

**How each sha256 was checked.** For every platform:
1. the archive was downloaded and its SHA-256 computed here (the entry's `sha256`);
2. its SHA-512 equals npm's published `integrity` for that package version;
3. the program inside equals, byte for byte (SHA-256 and size), the `checksum` and `size` Anthropic publishes for that platform in
   `https://downloads.claude.ai/claude-code-releases/2.1.345/manifest.json`.

| Agora platform | Archive bytes | Archive SHA-256 (entry) | Program SHA-256 (= Anthropic's manifest) |
|---|---|---|---|
| `linux-x86_64` | 154,357,790 | `3859ab80e9ccf5ac51fd39ec36b61a540c664e06c6b0e518b4b0740c36f1ec49` | `ae700e8ead0ca546017716bb07d708b13647de63e0cb9218eed14f3ec59139d6` |
| `linux-aarch64` | 158,509,131 | `fe9128735b7bf48acf0871e7b1be3b34db93a8f9728940d9ee8fdb7de622fa04` | `15c947b38f057fae24a172a02f236e5d08dab8377f2c7b152c41905f59975ac1` |
| `linux-x86_64-musl` | 151,420,045 | `e49e4e32ce7738614cfcae6e943b0c49d367cc84404049db5cd2917ffbbbf68d` | `9e126c423aca75b454ee768e5031b9457a490f6efc0e65177270b5be1d7f3ae1` |
| `linux-aarch64-musl` | 155,421,366 | `7c448751ce7e666b9fa7b5f5584d6691b3133a4563839b407d8332a96c953ba3` | `3040a189f7deb9aa8b3b7736479083e78614e676e8031d62d61c62fcf77948a8` |
| `darwin-x86_64` | 148,179,407 | `d42f76bb059e9ad9fec893fc7e43f28d78021b9f94483fe654db4b10ee44b798` | `5e2e7f0ef52ea7de1d9e5442f23e9a2e5591ce534f29dc4aba4539629c4668f9` |
| `darwin-aarch64` | 149,017,312 | `a76d77d957fcbb2164d385b0362b8c43f296386eba84f30d2f3ba7de457fac0e` | `5aa4a299fe6fc9d03003c1e98684b2f27ccb9ebf0f29fd0467e98eacd5ab737c` |
| `windows-x86_64` | 157,440,833 | `508e7d9691de95290988d201aec8aa66431b3eb221e13a28597f5dd974ee50b3` | `80e6fb7edc7adc550fb0845e47e0b260ab1b94bd7a32c12e501966723a0da6e2` |
| `windows-aarch64` | 160,567,426 | `14c93b3bd0b522456b82baf1f2dd417dd677245144a9b8074df480b20957e306` | `90d5dbb0a8d3f822da7b17703a11161c9d65db2ec8578c3c2086622b744387de` |

**Size (t-10641, 2026-12-18).** `scripts/check-agent-list-sizes.sh` asks each archive's size and fails one over the node's
200 MiB download cap. Its figures for this entry: 70.7% (`darwin-x86_64`) to 76.6% (`windows-aarch64`) of the cap, none close
(over 80%), the same bytes as the downloads in the table. The download streams to disk, so the cap bounds size, not memory. A later
review of this entry runs the script first and writes its figures here.

**verify.** `claude --version` with the regex `^2\.1\.345 \(Claude Code\)`, Claude Code's published version line. The downloaded
programs were not run during review (the review machine's policy refused it); rung 3 runs this check on the installing machine before
the launcher moves.

**Publisher.** `agora`, whose key is the release key's Ed25519 public key (`docs/security/release-key.pub`), since the release key
signs the whole list. A trust choice made by the lead under the maintainer's standing "as recommended" rule (2026-12-11).

**Left out.** Codex (its npm package needs more than one program: the code-mode host, the voice host and its own `rg`; rung 3 writes
only one) and opencode (`opencode-acp` runs through ACP, which is not looked up in `agents/bin`).
