# For the Linux machine

Role (see [development-setup](../development-setup.md)): the primary development machine and the one that hosts the hub in the
maintainer's own use. Agents run here, one worktree per task. Since 2026-11-15 this machine's session is the one merger and does all the development; the other machines are asked for
platform checks (see [README.md](README.md), "Who develops"). Read that page first for how machines talk.

## Set up
```sh
git clone https://github.com/ersinkoc/Agora && cd Agora
curl https://sh.rustup.rs -sSf | sh        # the toolchain version is pinned by rust-toolchain.toml
cargo install just cargo-deny --locked
(cd apps/web && npm ci && npm run gen && npm run build)
just check                                 # fmt, clippy -D warnings, tests, i18n lint, docs check
```
Work in `../agora-worktrees/<task-slug>`: `git worktree add ../agora-worktrees/<slug> -b claude/<slug> origin/main`.

## What only this machine can check
1. **Landlock**: `cargo test -p agora-platform --test sandbox` runs a real confined shell (skipped without Landlock; the message says so).
   `agora doctor` must say agents can be confined.
2. **The two-machine run (Phase 5, still open)**: run the hub here, enroll a node on the macOS or Windows machine
   (`agora hub code`, `agora node enroll ...`, see the README's "Try it"), start an agent there, send a mesh message between an agent on
   each machine. Report the exact steps that failed in a `result` message.
3. For **SSH-only machines**, run `agora hub ssh add NAME DESTINATION`, then `agora hub ssh install NAME`. Official releases are
   verified with the built-in release key. To use your own signing key, put its public key in the hub directory's `release-key` file
   in `allowed_signers` format under the `agora-release` principal. From 0.3.50, the installer requires the release manifest and checks
   the remote binary against its version, target, size and digest before running it. For signed releases, a matching existing binary
   skips the download. For an unsigned release, the owner can explicitly pass `--unsigned` when no key is pinned. Downloads still
   require the manifest and binary checks.
4. **Performance budgets**: `just bench`; compare with `docs/design/performance.md` before and after any hot-path change.
5. **A real agent**: install Claude Code or Codex, write a manifest (`docs/specs/agent-manifest.md`), capture screen fixtures.
   This needs a real account, so ask the maintainer in a `request` message first.

## Usually done here
Cross-review of the other machines' pull requests, schema and ADR drafting (the maintainer accepts ADRs), release preparation
(the maintainer authorized the merger to push the tag, `git tag vX.Y.Z && git push origin vX.Y.Z`, once main `ci` and `bench` are
green on the release commit; see `CHANGELOG.md`). Before the release commit, `scripts/update-prices.sh` refreshes the bundled model price snapshot
and `scripts/local-ci.sh` (which runs `scripts/check-prices-catalog.sh`) is green; the release commit also runs
`scripts/released-manifests.sh --add vX.Y.Z`, so the list of released agent manifests (`manifests/released.txt`, t-15503) holds this
release's own (the release workflow's `released-manifests.sh --check` fails the tag otherwise). Before the tag is pushed, [the update is
rehearsed](update-rehearsal.md) from the last two published versions to the candidate, and `scripts/check-release-install.sh` (Linux and
macOS) and `scripts/check-release-install.ps1` (Windows) are green against the release that is out, without their desktop option on a
person's machine. Run them again once the new release is published: only then do they check the new files, and the second name `wing`,
which the installers make from 0.3.99 on. `install.sh` and `install.ps1` are served from `main`: a change to them reaches people with
the push, beside the release that is out, not with the next one. Once SignPath is set up (ADR-0077, the comments in `.github/workflows/release.yml`),
the Windows build of a tag waits up to an hour for the maintainer to approve its signing request in SignPath, so tell them when you
push the tag.
