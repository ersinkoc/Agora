# Review: claude-code, binary-download, 2.1.332

Reviewed 2026-12-11 by agent-227 for t-6182, decided by the lead (agent-224). This note is not read by `scripts/build-agent-list.sh`,
which takes only `*.entry.json`.

**Version.** 2.1.332 is Anthropic's `stable` channel on both of its sources: npm's dist-tag `stable` for `@anthropic-ai/claude-code`
and `https://downloads.claude.ai/claude-code-releases/stable`. `version_policy = track`: a later reviewed list moves it.

**Source.** Each platform's archive is the npm platform package `@anthropic-ai/claude-code-<npm platform>@2.1.332`, a `.tgz` on
`registry.npmjs.org` that answers without a redirect, under the 200 MiB download cap and holding the program at `package/claude`
(`package/claude.exe` on Windows). The vendor's own binary download (`downloads.claude.ai`) is 373 to 403 MB raw, over the cap, and the
GitHub release assets of other vendors redirect, which ADR-0087 rung 3 refuses; neither rule was loosened.

**How each sha256 was checked.** For every platform:
1. the archive was downloaded and its SHA-256 computed here (the entry's `sha256`);
2. its SHA-512 equals npm's published `integrity` for that package version;
3. the program inside equals, byte for byte (SHA-256 and size), the `checksum` and `size` Anthropic publishes for that platform in
   `https://downloads.claude.ai/claude-code-releases/2.1.332/manifest.json`.

| Agora platform | Archive bytes | Archive SHA-256 (entry) | Program SHA-256 (= Anthropic's manifest) |
|---|---|---|---|
| `linux-x86_64` | 186,117,258 | `1c89f2f1e0bee93742cff8de9181fc07c702ce0651f1492bb3b97487d3a84af1` | `a2df1f41bb00250992926420d0063f89b127cb81abdd284dbefb80c50ff1d026` |
| `linux-aarch64` | 183,973,219 | `171a15f1192f411094f606a6602d11617e20d69984733ded2a79e85d9f5cc236` | `50c305fcb8912851ce774429131d94ed6f84edbe3d8d0ed7a59dade5d893acc0` |
| `linux-x86_64-musl` | 177,257,601 | `58665225171bf037406decce027e97242741136c58b53411da8de3647ab47eb3` | `81f466623d672aed9504ad29b8bb2f240b24f3cc05c255054649250720a1900f` |
| `linux-aarch64-musl` | 175,579,523 | `dfab66c0dd4e017e9edf69aa2a84aadcb21fc22df9af2b1c802caa7ec5e7222a` | `122dd3751257a9e769d8c08b19d16e45f3e86c43a09e18d7182fc01c81143246` |
| `darwin-x86_64` | 180,917,252 | `c4ca1282b0d7bf9cc550268e37fa5d4c2bd19e39c61715cc7466eb5c41d5015a` | `3ceb285194091d45b150561ac5d58ab5a58cddcdc6d086f883039a652c037cfa` |
| `darwin-aarch64` | 174,555,309 | `5595da3b4ae283732a85a8588c5f8c6bc50ad39d0dd3de678c4d6307dd9a079d` | `5b8214f8f082f3187420b27b4063b9b4f4d9412cd66ea436d6d1966ad582700f` |
| `windows-x86_64` | 186,724,863 | `69362d15b1d9817a1b346b65be57e901ce581a1119a2cf1cf9ca448b62ed1f66` | `e6652f9170a07df45f1db3e0520f1df0f7b385181ff74f70f49398a67b5fd320` |
| `windows-aarch64` | 183,524,980 | `570f78856f4c3dc5479ef1259c0028c808496901004b7f6d70872902b9be185a` | `3e5f5a60279364592f2be7b35a7812f8474e5c8ac809203ceb0a4b12bcd02f32` |

**Size (t-6182, 2026-12-18).** `scripts/check-agent-list-sizes.sh` asks each archive's size and fails one over the node's 200 MiB
download cap. The table's archives are 83.2% (`darwin-aarch64`) to 89.0% (`windows-x86_64`) of it: they fit, close. Newer versions
are smaller (npm's `stable` 2.1.345 at most 76.6%, `latest` 2.1.352 at most 79.5%), and the download streams to disk, so the cap
bounds size, not memory. A later review of this entry runs the script first and writes its figures here.

**verify.** `claude --version` with the regex `^2\.1\.332 \(Claude Code\)`, Claude Code's published version line. The downloaded
programs were not run during review (the review machine's policy refused it); rung 3 runs this check on the installing machine before
the launcher moves.

**Publisher.** `agora`, whose key is the release key's Ed25519 public key (`docs/security/release-key.pub`), since the release key
signs the whole list. A trust choice made by the lead under the maintainer's standing "as recommended" rule (2026-12-11).

**Left out.** Codex (its npm package needs more than one program: the code-mode host, the voice host and its own `rg`; rung 3 writes
only one) and opencode (`opencode-acp` runs through ACP, which is not looked up in `agents/bin`).
