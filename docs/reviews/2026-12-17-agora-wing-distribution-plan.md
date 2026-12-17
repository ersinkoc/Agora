# Agora Wing: distribution and updates plan (analysis only, no code)

Date: 2026-12-17. Written by agent-248 for agent-224, on `origin/main` ec65f510a (v0.3.83). Read-only: nothing here is built, and
nothing was run against GitHub. Every statement about GitHub's own behaviour is marked **UNVERIFIED** until a probe (section 2) has run.

The maintainer's facts: the product is now Agora Wing (agorawing.com bought), nodes will be called wings, and the repository moves from
`ersinkoc/Agora` to `github.com/agorawing/agora`. The rename of product words is a separate matter (AGENTS.md: one mechanical change);
this plan covers only how files are found and updated.

## 0. The short version

1. **Every installed `agora` has the old address compiled in**, three times (`RELEASE_BASE`). There is no setting, file or environment
   variable that repoints an installed `agora update` or the hub's release check (`--release-url` is a flag only). So an installed
   machine can only keep updating through what GitHub itself does for the old address, or after it first updates to a build that knows
   the new address.
2. **Trust never depended on the host.** The manifest, every binary and the lists are checked against the pinned release key
   (principal `agora-release`, namespaces `agora-release-manifest`, `file`, ...). A host list is therefore safe to ship unsigned: a wrong
   host can only fail to serve, or serve something older, which the C2 rule already refuses. **The release key, its principal and its
   namespaces must not change in this move.**
3. **Old binaries look for exact names** (`agora-<target>[.exe]`, `.sha256`, `.sig`, `agora-manifest.json` and its `.sig`, under
   `<base>/v<version>/`) and for `<base without /download>/latest` redirecting to a tag `vX.Y.Z`. Keep all of these byte-for-byte on
   whatever host answers the old address, for as long as an old install may exist.
4. **Order**: ship a release that knows both hosts (and still publishes the old names), wait until the fleet runs it, only then move the
   repository. Do not rename the program (`agora`), the unit names, `~/.agora`, the key principal or the asset names in the same step.

## 1. Inventory: every hard-coded repository, host and asset name

Excluded on purpose: `docs/adr/`, `docs/reviews/`, `docs/backlog/` and `CHANGELOG.md` (history: old links there are redirected by
GitHub or are plain text; do not rewrite history) and third-party links (THIRD_PARTY.md, themes).

### 1.1 Code that fetches (these decide what happens to installed machines)

| file:line | what | who depends on it |
|---|---|---|
| `crates/agora/src/update.rs:18` `RELEASE_BASE = https://github.com/ersinkoc/Agora/releases/download` | default host of `agora update`; also the base of `hub releases add` (`releasescmd.rs:88-90`), the hub's own check (`hubcli.rs:694-711`, `releasecheck.rs:222-247`) and the desktop's release page (`frontdoor.rs:729`) | every installed program; the hub's "Check now" and the one-click machine update |
| `crates/agora/src/hubcli.rs:3072` second `RELEASE_BASE` | default of `hub ssh install`; the only one with a per-hub override file `<hub dir>/release-url` (`hubcli.rs:3251-3254`) | hub owners installing over SSH |
| `crates/agora/src/update.rs:396-410, 478-540, 710-730` | URL shapes: `<base>/v<ver>/agora-<triple><ext>` (+ `.sha256`, `.sig`), `<base>/v<ver>/agora-manifest.json` (+ `.sig`), `<base minus /download>/latest` read through its redirect (`version_from_redirect`, `update.rs:26`: tag must be `v` plus digits and dots) | every installed program, hub check (`releasecheck.rs:228`) |
| `crates/agora/src/update.rs:179-235` | `agora-agent-list.json`, `agora-agent-list-2.json`, `agora-detection-rules.json` and their `.sig` beside the manifest | nodes taking the signed agent and rule lists |
| `crates/agora-node/src/release.rs:22-25,151-153` and `crates/agora-protocol/src/release.rs:8-27` | `agora-release-manifest`, `agora-desktop-manifest`, list namespaces, `MANIFEST_FILE`, built-in key `docs/security/release-key.pub` | signature checks everywhere; **protocol-level, never renamed** |
| `crates/agora-hub/src/ssh_install.rs:206-278` | the remote machine runs `curl` against `<release_base>/v<ver>/...` (base passed in by `hubcli.rs:3310`) and `ssh-keygen -I agora-release -n file` | `hub ssh install` |
| `apps/desktop/src-tauri/src/main.rs:931` | `release_page: https://github.com/ersinkoc/Agora/releases` shown by the desktop app | desktop app only a link; no auto-updater (no `updater`/`pubkey` in `tauri.conf.json`) |

A node never talks to the release host in the normal flow: it takes releases from its hub over the release stream
(`agora-hub/src/releases.rs`), so only **hubs, `agora update` runs and install scripts** reach the host.

### 1.2 Scripts and workflows

| file:line | what | who depends on it |
|---|---|---|
| `install.sh:4-5,32,40,376` (`REPO=ersinkoc/Agora`, `base=https://github.com/$REPO/releases`, `latest` redirect at 452-470, manifest at 137, desktop at 178-204) | Linux and macOS installer, the `curl ... raw.githubusercontent.com/ersinkoc/Agora/main/install.sh \| sh` line | every doc, blog and chat that quotes the one-liner |
| `install.ps1:3-4,48,54,80-104,380` (`$Repo = 'ersinkoc/Agora'`; the `releases/latest` redirect, then the **API** `api.github.com/repos/$Repo/releases/latest` as fallback) | Windows installer | same |
| `scripts/check-release-install.sh`, `.ps1` | check the installers against a release | CI and release checks |
| `.github/workflows/release.yml:5,308` | tag `v*`, `gh release create "$TAG" dist/* --repo "$REPO"` with `REPO=${{ github.repository }}`: **follows the repository by itself**; the asset names come from `dist/` (`agora-<triple>[.exe]`, desktop `agora-desktop-*`, `agora-manifest.json`, `agora-desktop-manifest.json`, lists); signing key is a repository secret (line ~230) | the release; secrets and variables (release key, SignPath) are repository-bound: **UNVERIFIED** whether a transfer keeps them, check before the move |
| `scripts/release-manifest.mjs:19-34` | only files matching `agora-<target>[.exe]` become manifest targets | the manifest format old binaries read |
| `scripts/desktop-manifest.mjs`, `release.yml:206-221` | desktop installers `agora-desktop-linux-x86_64.AppImage`, `agora-desktop-linux-amd64.deb`, `agora-desktop-macos-<arch>.dmg`, `agora-desktop-windows-x64.setup.exe` | `install.sh --desktop` and `install.ps1` (no released `agora` reads this file) |
| `.github/workflows/ci.yml`, `desktop.yml`, `bench.yml` | no repository name; only dispatched by hand | nothing to change |
| `.github/CODEOWNERS:2` (`* @ersinkoc`), `.github/ISSUE_TEMPLATE/config.yml:4` (security advisory URL) | owner handle and advisory link | the new repository needs the same owner or a team |

### 1.3 Documents and docs that quote the old address

`README.md:22,25,27`; `docs/getting-started.md:6-7`; `docs/guides/install.md:26,30,109,122-123`;
`docs/fordevs/for_linux_dev.md:9`, `for_macos_dev.md:14`, `for_windows_dev.md:13` (git clone); `SECURITY.md` (no address, but the
verification recipe names `agora-<target>` files, the key and `-I agora-release -n file`); `docs/security/release-key.pub` and the key
copy inside `install.sh:36` and `install.ps1` (`scripts/check-docs.sh` keeps them equal); `docs/security/threat-model.md:170` (T134
mentions the release host). `apps/web/src/net/secretText.test.ts:37` holds the old pull request URL only as test text.
No Docker image or container registry is published (`scripts/visual/Dockerfile` is the visual-test image only).

## 2. What happens to installed machines when the repository moves

The facts that matter are what an **old binary** does: `curl --fail --location` (`update.rs:34-39`), so it follows redirects, and
`--version` skips `latest`.

| old binary action | request | works after a transfer? |
|---|---|---|
| `agora update`, hub check: find newest | `GET github.com/ersinkoc/Agora/releases/latest`, read the final URL | **UNVERIFIED**: GitHub documents that web and git URLs of a transferred or renamed repository redirect; `releases/latest` is a web URL, so it should end at `.../agorawing/agora/releases/tag/vX.Y.Z` and the tag still parses |
| download program, `.sha256`, `.sig`, manifest | `GET github.com/ersinkoc/Agora/releases/download/vX.Y.Z/<name>` | **UNVERIFIED**: should redirect (web URL) and then to the release asset store; `--location` follows both |
| `install.sh` / `install.ps1` one-liner | `raw.githubusercontent.com/ersinkoc/Agora/main/install.sh` | **UNVERIFIED** for the raw host (the web redirect is documented; the raw host is not). Probe before relying on it |
| `install.ps1` API fallback | `api.github.com/repos/ersinkoc/Agora/releases/latest` | **UNVERIFIED**: API calls to a moved repository answer 301 with the new location; `Invoke-RestMethod` follows it |
| `git clone https://github.com/ersinkoc/Agora` in the developer docs | | documented to redirect |

**The risk that cannot be fixed afterwards**: GitHub's documentation says the redirect stops working if a new repository named
`ersinkoc/Agora` is created later (and a redirect can be taken by whoever owns the old name once the repository is gone). A stranded old
install has no setting to escape (section 0, item 1). So:

- The maintainer keeps the name `ersinkoc/Agora` unused for as long as an old install may exist (or keeps one stub repository there that
  holds nothing but, if ever needed, the same `v*` release files, see 3.4).
- The probe (read-only, no GitHub write): after the move, from a machine with an old build,
  `curl -sIL https://github.com/ersinkoc/Agora/releases/latest`, `.../releases/download/vX/agora-manifest.json`,
  `https://raw.githubusercontent.com/ersinkoc/Agora/main/install.sh`, `https://api.github.com/repos/ersinkoc/Agora/releases/latest`,
  then a real `agora update --check` and `agora update --version <current> ` with a build that has not been changed. If any of these
  fails, the old-name stub (3.4) is the fallback. I cannot run this before the move.

**Asset names.** An old binary builds the name itself (`agora-{triple}{ext}`, `update.rs:401`) and `release-manifest.mjs` accepts only
`agora-*` names, so a release that publishes **only** new names (for example `wing-<triple>`) makes every old `agora update`,
every old hub check and every old `hub ssh install` fail with "nothing was changed" (the first two are safe failures, but the machine
is stranded). If new names are wanted at all, publish **both** sets for the whole transition:

- `agora-<triple>[.exe]` + `.sha256` + `.sig` + `agora-manifest.json` + `.sig`: exactly as today (same bytes, same key).
- `wing-<triple>[.exe]` + checksums and signatures, and a second manifest `wing-manifest.json` (+ `.sig`, own namespace
  `wing-release-manifest`) read by new programs only. The manifest regex in `release-manifest.mjs` ignores `wing-*`, so the old manifest
  does not change.
- The same bytes under both names (one build, two copies; about double the asset storage; the largest asset stays far under
  `MAX_PROGRAM_BYTES` of 200 MB).

My recommendation: **do not rename the assets at all** in this move. The name `agora-<triple>` is an identifier, not branding; the
cost of a rename is a second manifest, a second signature namespace and a longer transition, with no user-visible gain (nobody types
it). Revisit once the fleet is on the dual-host release.

## 3. How agorawing.com should be used

### 3.1 What it is good for

- **Install URL**: `curl -fsSL https://agorawing.com/install | sh` and `irm https://agorawing.com/install.ps1 | iex`: short, ours, and
  independent of where the repository lives. It must serve the same bytes as `install.sh` / `install.ps1` in the repository (the scripts
  are verified by the key they carry and they verify everything they download; the key line in the script is the one trust anchor, so
  the host that serves the script is trusted exactly as raw.githubusercontent.com is today, no more).
- **Docs site**: a plain rendering of `docs/guides/`; optional, not on the update path.
- **A redirect page** for the old address (text in 3.4).

### 3.2 Release files on his hosting (optional, needs his hosting)

The updater only needs three things from a host: `GET <base>/latest` that ends at a tag URL `.../vX.Y.Z` (a redirect; a static site needs
a redirect rule updated per release, which is why this part is **not** preparable without his hosting), `GET <base>/download/vX.Y.Z/<file>`
for the files above, and nothing else. A mirror therefore needs a small publish step (copy `dist/*` and write the `latest` redirect). Worth
doing only as a second host (3.3): GitHub stays primary, so a hosting outage never blocks an update.

### 3.3 What we can prepare without his hosting (code, in one release, all unsigned lists are safe: the key does the trusting)

1. **A release-host list in the updater.** `RELEASE_BASE` becomes a list (new GitHub address first, then the old address, then a
   mirror when it exists); `latest` is asked of each in turn and the highest version wins; downloads go to the host that named it, then the
   next on a failure. Today's three constants (`update.rs:18`, `hubcli.rs:3072`, and the uses in `frontdoor.rs:729`) become one definition.
   `--release-url` stays and means "only this host". New: an environment variable `AGORA_RELEASE_URL` and a file
   `<AGORA_HOME>/release-url` as the owner's repoint, as `hubcli.rs:3253` already has for `hub ssh install`; this is what the installed fleet
   lacks today.
2. **`install.sh` and `install.ps1` take a base URL** (`--base URL` / `AGORA_BASE_URL`, `-Base`), defaulting to the new address, with the
   old address as the automatic second try for `latest` and downloads. The key line stays.
3. **Hub check**: the same list, per hub setting `<hub dir>/release-url` (read by `hubcli.rs:694` as it is at `3253`).
4. **A one-time `hosts` hint inside the signed manifest** is *not* proposed: it would be a schema change (needs the maintainer's OK and an
   ADR) and old binaries ignore it anyway.

Schema note: nothing above touches `schema/`; the host list is local code and settings. ADR-0019 gets an Amendment ("the release host is
a list; the key is the trust") before building.

### 3.4 The old address after the move

- First choice: let GitHub's redirect carry everything (section 2) and never reuse the name.
- Text for a page he can host at the old place if a README is ever served there ("Agora is now Agora Wing. Install: `curl -fsSL
  https://agorawing.com/install | sh`. Programs you already have update by themselves: run `agora update` once."). A redirect page
  **cannot** serve `latest` or assets to old binaries; only a repository at the old name that still holds `v*` releases (a stub) can. The
  stub is only worth it if the probe in section 2 fails, because it must be kept current by the release workflow.

## 4. Install scripts, units and names: what stays, what changes

| item | today | proposal |
|---|---|---|
| program name on PATH | `agora` (`install.sh:30` `BIN=agora`; `install.ps1:47`) | **stays**. Configured agents' MCP entries, shell aliases, service units and docs all say `agora`. Add a `wing` alias (a second name for the same file, or a shim) later, as an addition |
| install folder | `~/.local/bin` (unix), `%LOCALAPPDATA%\Programs\agora` (Windows), "over the copy on PATH" | stays; a folder rename would leave two programs on PATH |
| data folder | `~/.agora`, `AGORA_HOME`, `AGORA_*` variables | **stays** (keys, hub state, release pin live there); `WING_HOME` may be read as an alias later, never instead |
| service units | Linux `agora-node.service`, `agora-standby.service` (user units, `agora-platform/src/linux.rs:1755,2143`); macOS and Windows entries of the same family | **stay**; a rename needs a migration (stop, disable, remove old, enable new) and every old node's updater restarts by the old unit name (`linux.rs:1755`). Only the description text may say "Agora Wing" |
| release key | principal `agora-release`, namespaces `agora-release-manifest`, `agora-desktop-manifest`, `agora-agent-list(-2)`, `agora-detection-rules`, `file` | **stay** (protocol; changing one invalidates every pinned machine) |
| desktop app | `productName` "Agora", `identifier dev.agora.desktop` (`tauri.conf.json:3,5`), installers `agora-desktop-*` | product name may become "Agora Wing" (a single mechanical change). **Keep the bundle identifier**: changing it makes the OS treat it as another app (settings, keychain entries, auto-start are lost). Installer file names stay (the desktop manifest of old install scripts names them) |
| uninstall hints | printed by the installers and `agora service` | new text mentions both names where a file name is shown; the commands do not change |
| PATH hint | the installers' PATH notes | unchanged except the printed product name |
| `agora` terms in UI/docs | | the product rename is a different card (locales, docs, `Agora` in titles); this plan does not depend on it |

## 5. Rollout order that never strands an old install

1. **Preparation, in one release R1 (no move yet).** The host list (3.3.1) with the new address *and* the old one, `release-url`
   file and environment variable, installers with a base URL, the docs now saying `agorawing.com/install`, the new address as the
   documented primary. Assets: exactly today's names only. Key: unchanged.
2. **Prove R1 on a scratch host** (section 6) before tagging.
3. **Tag R1 on the old repository.** Machines update to it by the normal route (old address, nothing changed yet).
4. **Wait** until every machine of the maintainer's fleet runs R1 (the hub's release view shows it) and a probe from a machine with an
   *older* build shows `agora update --check` still works against the old address. A machine that never reaches R1 relies on the redirect
   (section 2); that is the stranded set, and its size is the risk.
5. **Move the repository** (transfer), then run the probe of section 2 from an R0 build and an R1 build; check repository secrets and
   variables (release key, SignPath) and the `release.yml` run on the new repository before the next tag.
6. **Tag R2 on the new repository**, and verify an R0 build updates to R2 through the redirect and an R1 build through the new address.
7. Only then: product name changes, optional `wing-*` assets and manifest (section 2), the `wing` alias, and any retirement of the old
   address from the list (never sooner than the oldest R0 machine the maintainer still wants to reach; there is no telemetry of that:
   the hub's machine list is the only count).

If step 5's probe fails for R0 builds: create the old-name stub (3.4) with the R2 release files, or hand-update the R0 machines
(`agora update --release-url <new>`: an R0 build accepts the flag).

## 6. The test that proves it (scratch, no GitHub)

`crates/agora/tests/update.rs` already runs `agora update --release-url http://127.0.0.1:P/...` against a local fixture server with a signed
manifest (`:492, :558, :705, :926`). Extend that fixture (and, for the shell, `/tmp`-style scratch like `up/serve.py`):

| scenario | server | build | must |
|---|---|---|---|
| T1 transfer redirect | `/old/releases/latest` answers 302 to `/new/releases/tag/vX`, `/old/releases/download/vX/*` 302 to `/new/releases/download/vX/*` | R0 (unchanged) with `--release-url http://host/old/releases/download` | update succeeds, same bytes, "Nothing was changed" never printed |
| T2 new names only | `/new/...` serves only `wing-*` files and `wing-manifest.json` | R0 | fails with `cli-update-failed`, nothing installed, current program intact (shows why dual names) |
| T3 dual names | both sets | R0 and R1 | both succeed |
| T4 dead old host | old host refuses connections, new host serves | R1 with the host list | updates from the new host; one visible line says the old host was skipped |
| T5 old host serves an older signed release | old host `latest` = vX-1, new host = vX | R1 | picks vX (the highest), never installs vX-1 as an update |
| T6 hostile host | new host serves a manifest signed by another key | R1 | refused as today (`cli-update-signature`), the next host is tried only for availability errors, never for a signature failure |
| T7 installers | `install.sh --base http://host/new` and the same with the old base | installer | install and print the right PATH note; the key line check fails closed with a wrong key |

T1 and T2 can run today against the current code (R0) as the first evidence; T3-T6 need R1; T7 needs the installer change.

## 7. Questions for the maintainer (short)

1. Move by **transfer** (redirect from the old name, also covers issues and stars) and promise never to create `ersinkoc/Agora` again?
   Or accept keeping a stub repository there?
2. Keep the program, units, `~/.agora`, key principal and asset names as `agora` (only the product text changes), with `wing` added later
   as an alias? (My recommendation: yes.)
3. Keep the desktop bundle identifier `dev.agora.desktop` while the visible name becomes "Agora Wing"?
4. Will agorawing.com serve only the install pages and docs, or also mirror the release files (needs a publish step and a `latest` redirect
   rule on his hosting)?
5. Ship R1 first (both hosts known, no rename) and wait for the fleet, as in section 5, even if that delays the move by a release?
6. Do the repository secrets (release key, SignPath) survive his transfer, or must he set them again in the new repository before R2?
