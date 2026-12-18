# Review: codex, archive-tree, 0.177.3

Reviewed 2026-12-12 by agent-75 for t-6554 (ADR-0142 Amendment C), decided by the lead (agent-224). This note is not read by
`scripts/build-agent-list.sh`, which takes only `*.entry.json`. The entry is in the second list only (`"format": 2`): the first list
leaves `archive-tree` entries out, since its readers do not know the kind.

**Version.** 0.177.3 is npm's `latest` for `@openai/codex` on the day of review. `version_policy = track`: a later reviewed list
moves it.

**Source.** Each platform's archive is the npm platform package `@openai/codex@0.177.3-<npm platform>` (the `optionalDependencies` of
`@openai/codex@0.177.3`), a `.tgz` on `registry.npmjs.org` that answers without a redirect, under the 200 MiB download cap. Codex
needs more than its one program: the code-mode host, the voice host with its libraries, its own `rg`, and on Linux `bwrap` and on
Windows the command runner and the sandbox setup, all from the same archive. So the entry is a tree: `root` is the package's
`package/vendor/<target triple>` folder, and every file in it is listed; the archive's `package/package.json` and `package/README.md`
are outside the root and are not written.

**How each archive was checked.** For every platform:
1. the archive was downloaded and its SHA-256 computed here (the entry's `sha256`);
2. its SHA-512 equals npm's published `integrity`, and its SHA-1 npm's `shasum`, for that package version;
3. its listing was read without unpacking: one folder under `package/vendor/`, only plain files (no link, folder entry, device or
   special file), no setuid or setgid bit, every name within the entry rules; the `files` list is that listing, in full.

| Agora platform | Archive bytes | Archive SHA-256 (entry) | Files (programs) | Inflated | Entrypoint SHA-256 |
|---|---|---|---|---|---|
| `linux-x86_64`, `linux-x86_64-musl` | 156,489,197 | `1f073be2c74e5e2377e7e0590ba428b1638f38e22939bc1796f8d9040187c008` | 43 (5) | 400 MiB | `09896056e5ecc23fa753f5bc300cdde6bf0226f5d09aa2fe9f3e7271bfc72d5e` |
| `linux-aarch64`, `linux-aarch64-musl` | 158,888,667 | `b0e25a0111b6302ede307ce9736daa7623c88cfe174dab345d0a94f6840a91dd` | 43 (5) | 401 MiB | `84ca8a7c07da3efff57c517d4e7936b73c6297d6be744c2281acebcd48de82f8` |
| `darwin-x86_64` | 152,428,509 | `6b2129bbbca3acd3cc297a2d882c6a011cc4b10666331afa5bff750108d5c8ef` | 41 (4) | 378 MiB | `c55dde71aca623ba749c57dd0ef70415d7d0f64a952ba4c247b42ccde6306a97` |
| `darwin-aarch64` | 141,270,815 | `36c1be20358cb69de2152265ebede052e9fc5cc0160f26a739d429e87cebe357` | 41 (4) | 355 MiB | `cc8389183181e651fcab5c92413918be51dfaf8fda5b03fb610dd52546fff377` |
| `windows-x86_64` | 165,841,936 | `f519573db75b9a5174d8e28339e7a5d523c663ab5d66b1fdaee822092324dcc3` | 45 (6) | 469 MiB | `93964f27dbf1e66e88abb933a8dc31e8e8985228ed3a12d001edff8753d082c2` |
| `windows-aarch64` | 154,308,568 | `ba9d34945cb789b52f072f93cdfb8bdd0a6e7c505be16ac262eab658e59dd407` | 45 (6) | 405 MiB | `6c349112a1c3e95cabaea1114cb4ef64b9d300a140cf57ccbbc332ebc3a9bd2b` |

The Linux programs are static musl builds, so one archive serves both the glibc and the musl keys.

**Size (t-6182, 2026-12-18).** `scripts/check-agent-list-sizes.sh`: the archives are 67.4% (`darwin-aarch64`) to 79.1%
(`windows-x86_64`) of the node's 200 MiB download cap, and the largest tree inflates to 469 MiB of the 800 MiB inflate bound. A later
review of this entry runs the script first and writes its figures here.

**exec.** A file is a program (`exec`) when the archive marks it executable and it is not a library or data file: `bin/codex`,
`bin/codex-code-mode-host`, `codex-path/rg`, `codex-resources/voice/bin/codex-voice-host`, and `codex-resources/bwrap` on Linux; on
Windows, where the archive marks only the `.exe` files, those six. The archive also marks its shared libraries (`.dylib`, `.so`) and
`codex-resources/voice/runtime.json` executable; they are listed without `exec` (written `0600`), since loading a library needs read
access only, so the window's "program" tag stays on what runs. The runs below ran only `codex --version`: the voice host loading its
libraries from `0600` files is not tested.

**verify.** `codex --version` with the regex `^codex-cli 0\.177\.3\b`; Codex prints `codex-cli 0.177.3`.

**Installed and run once per system** (ADR-0142 Amendment C), each by `agora agent install` from a list signed for the run, into a
throwaway `AGORA_HOME` and `HOME` under `env -i`, running only `codex --version`; the live install untouched:
- macOS arm64 (the mac machine, 2026-12-12, the person's OK first): all 41 files written, programs `0700`, the rest `0600`,
  `.agora-entrypoint` = `bin/codex`, `.agora-origin`'s last line = the entrypoint's SHA-256, the launcher a link into the version
  folder, `codesign -v` passes, the verify passed in 19.6 s with the whole install. It also showed that the verify, whose home was
  then the version folder, left Codex's `.codex/tmp/arg0-macos/…/.lock` there; the verify now runs with a throwaway home beside the
  stage that is removed when it ends (S5b, `a_verify_leaves_nothing_in_the_version_folder`), so the folder is exactly the list.

- Linux x86_64, glibc host (gmktec, agent-42, 2026-12-13, `agora` from main e81fba085; the person's OK): exit 0 in 43 s with the download;
  43 files, 5 programs (`bin/codex`, `bin/codex-code-mode-host`, `codex-path/rg`, `codex-resources/bwrap`,
  `codex-resources/voice/bin/codex-voice-host`) `0700`, every other file `0600`, folders `0700`; the version folder holds exactly the
  listed files and the two records (no `.codex/`, no `.tmp-*`); the launcher is a link into it; `.agora-origin` ends in the entrypoint's
  SHA-256 above; `codex --version` prints `codex-cli 0.177.3`. The `linux-x86_64-musl` key (the same archive) was not run: no musl host.
- Windows x86_64 (WHITE, agent-108, 2026-12-13, `agora` from main 765c82f58; the person's OK): exit 0 in 39.9 s with the download and the
  verify, no Defender pause; 45 files, 6 programs; the version folder holds exactly the listed files and the two records (no `.codex`,
  no `verify-home`, no `.tmp-*`); `.agora-entrypoint` reads `bin/codex.exe` and `.agora-origin` ends in its SHA-256 above; `agents\bin\codex.exe`
  is a copy and prints `codex-cli 0.177.3`; the version folder's ACL is the owner and SYSTEM only.
- macOS arm64 was run before the verify-home fix (the `.codex/` it left is why the fix exists); Linux and Windows ran after it. The
  macOS row was not repeated: the unit test `a_verify_leaves_nothing_in_the_version_folder` covers the fix on every OS.

**Publisher.** `agora`, whose key is the release key's, as for Claude Code: the release key signs the whole list.
