# Shelved cards

Cards taken off the board on the maintainer's word because nothing in them can start without a person first. Each keeps its whole text and
its number; to start one, make a card from it and take it out here. A line "On main" says what was already built when it was shelved
(2027-01-01): read it first, the card's text below it is older.

## More coding tools (M6.1)

Starts when a person has installed and signed in the tools on a scratch machine.

### t-6721: M6.1: more coding tools out of the box: L1 terminal manifests from real screens, and the ACP registry checked (parent)

**Why.** Roadmap M6.1 (G1, human, "the largest gap"). Gap review G1: others detect about two dozen tools from the screen.

**Shipped today:**
- L1 terminal manifests: claude-code, codex, wrongstack, antigravity.
- ACP: antigravity-acp, opencode-acp, wrongstack-acp.
- manifests/agents/registry/ holds about 40 ACP registry kinds, unchecked against the real programs.

**The order:**
1. The person installs and signs in the tools (human card, linked below).
2. One manifest card per tool. Each depends on the human card and can go in any order:
   - Gemini CLI;
   - GitHub Copilot CLI;
   - Cursor CLI;
   - Qwen Code;
   - one card for the next four (Amp, Kiro, Droid, Cline), split when started.
3. The ACP registry check, batch by batch (its own card, also after the human card).

**Split with M1.2:** M1.2 keeps the refreshed WrongStack and OpenCode screens and the kanban dispatch with real Claude Code
and Codex. This card's human step covers the new tools' installs.

**Done means:**
- every child card is done;
- roadmap M6.1 lists the shipped kinds;
- manifests/agents/README.md and docs/specs/agent-manifest.md list them.

**Size:** L in all.

### t-6722: M6.1: the person installs and signs in the next coding tools on a scratch machine, for an agent to capture their screens (human)

Parent: t-6721. **Why:** each L1 manifest needs real fixture screens (docs/specs/agent-manifest.md: "Detection rules must be
evidence-based: captured from real screens"), and that needs the tool installed and signed in on a dedicated or free account. Integration
tests never use real accounts; only these captures do.

**The person's exact steps** (about 10 min per tool; the agent waits beside them):
1. Pick a scratch Linux machine on the mesh (gmktec), with a scratch folder such as `~/capture-scratch` holding a small sample project:
   `git init`, a README and one source file.
2. For each tool, install it with its own installer, check its binary name, and record `<binary> --version`. The tools (correct the binary
   names on install):
   - Gemini CLI (`gemini`);
   - GitHub Copilot CLI (`copilot`);
   - Cursor CLI (`cursor-agent`);
   - Qwen Code (`qwen`);
   - Amp (`amp`);
   - Kiro CLI (`kiro-cli`);
   - Factory Droid (`droid`);
   - Cline CLI (`cline`).
3. Sign each in, with a free or dedicated account, never a work account with private repositories.
4. Tell the agent which tools are ready. Each ready tool unblocks its manifest card.
5. During each capture (the agent records it), drive the tool when asked:
   - the first-run screens (trust or folder prompts), each answered;
   - idle with nothing typed, then with text typed but not sent;
   - a turn that works for a few seconds;
   - a permission dialog, left open about 5 s, then answered;
   - a slash or help menu;
   - an error if one is easy to cause safely (a bad model name, for example);
   - then exit.

**Done means:** the list of ready tools, with versions, is posted on this card or to the leader. A tool that cannot be installed or signed
in is listed with the reason, and its manifest card is closed as "not now".

**Machine:** gmktec, with the person. **Size:** S–M for the person.

### t-6729: M6.1: Gemini CLI as an L1 terminal agent (manifest, fixture screens, shipped test)

After: t-6722.

Parent: t-6721. Start once t-6722 says Gemini CLI is installed and signed in. The model to follow is t-5515 (Antigravity CLI as a terminal
agent beside its ACP kind). The registry already has a `gemini` ACP kind.

**Done means:**
- `manifests/agents/gemini.toml`: kind, display_name, `[process] names`, launch, and screen rules for ready, working, blocked (permission,
  trust, first-run) and idle. `[hooks]` only if the tool has documented hooks (a later card if so).
- Fixtures in `manifests/agents/fixtures/gemini/`: raw 120x40 captures, each with `.expect`, scrubbed of paths and names. At least: trust,
  idle, typed, working, permission, answered, menu.
- `crates/agora-adapters/tests/shipped_manifests.rs` passes, and `agora agent explain gemini --file X` reads each screen as expected.
- An `icons.json` entry (a plain mark, not the maker's logo).
- The kind is listed in manifests/agents/README.md and docs/specs/agent-manifest.md.
- A changelog fragment.

**Steps (each under 1 h):**
1. Capture with `script -q -T g.timing g.raw -c gemini` in a 120x40 Shell while the person drives (t-6722 step 5).
2. Write the rules and fixtures, then run the tests.
3. A start-to-idle-to-prompt run in Agora with the real tool; record the result in the README line.
4. Docs and the fragment.

**Gates:** fmt; agora-adapters tests; a node smoke run; check-docs.

**Risky:** no (data only). **Machine:** gmktec. **Size:** M.

### t-6730: M6.1: GitHub Copilot CLI as an L1 terminal agent (manifest, fixture screens, shipped test)

After: t-6722.

Parent: t-6721. **Start once** t-6722 says GitHub Copilot CLI is installed and signed in. The registry has a `github-copilot-cli` ACP
kind. The steps and done-means are those of the Gemini CLI card (t-6721's first child), with kind `copilot`, or `github-copilot-cli` when
the terminal and ACP names must differ (antigravity and antigravity-acp show how), and the binary as installed.

**Done means:**
- `manifests/agents/<kind>.toml` and its fixtures (raw 120x40 captures, scrubbed): trust, idle, typed, working, permission, answered and
  menu;
- `shipped_manifests.rs` passes, and `agora agent explain` reads each screen as expected;
- an `icons.json` entry (a plain mark);
- the README and agent-manifest.md lists;
- a changelog fragment;
- a real start-to-idle-to-prompt run in Agora.

Copilot's sign-in is a device-code screen: capture it as blocked (needs you), as codex's sign-in menu was (t-2848).

**Risky:** no. **Machine:** gmktec. **Size:** M.

### t-6731: M6.1: Cursor CLI as an L1 terminal agent (manifest, fixture screens, shipped test)

After: t-6722.

Parent: t-6721. **Start once** t-6722 says Cursor CLI is installed and signed in. The registry has a `cursor` ACP kind. The steps and
done-means are those of the Gemini CLI card, with the binary as installed (likely `cursor-agent`; check it).

**Done means:**
- the manifest and fixtures (raw 120x40 captures, scrubbed): trust, idle, typed, working, permission, answered and menu;
- `shipped_manifests.rs` passes, and `agora agent explain` reads each screen as expected;
- an `icons.json` entry (a plain mark);
- the README and agent-manifest.md lists;
- a changelog fragment;
- a real start-to-idle-to-prompt run in Agora.

If its permission prompt is a numbered menu, follow codex's hook-menu note (docs/reviews/0432-codex-hook-menu.md) for the rule shape.

**Risky:** no. **Machine:** gmktec. **Size:** M.

### t-6732: M6.1: Qwen Code as an L1 terminal agent (manifest, fixture screens, shipped test)

After: t-6722.

Parent: t-6721. **Start once** t-6722 says Qwen Code is installed and signed in. The registry has a `qwen-code` ACP kind. The steps and
done-means are those of the Gemini CLI card, with the binary as installed (likely `qwen`).

**Done means:**
- the manifest and fixtures (raw 120x40 captures, scrubbed): trust, idle, typed, working, permission, answered and menu;
- `shipped_manifests.rs` passes, and `agora agent explain` reads each screen as expected;
- an `icons.json` entry (a plain mark);
- the README and agent-manifest.md lists;
- a changelog fragment;
- a real start-to-idle-to-prompt run in Agora.

Qwen Code descends from Gemini CLI's screens. If its rules can share shapes with the gemini manifest, keep them as two plain manifests
anyway; the engine has no inheritance, and agents are data.

**Risky:** no. **Machine:** gmktec. **Size:** M.

### t-6738: M6.1: Amp, Kiro CLI, Factory Droid and Cline as L1 terminal agents (split into one card per tool when started)

After: t-6722.

Parent: t-6721. The next four tools from roadmap M6.1. The registry has ACP kinds for each: `amp-acp`, `kiro`, `factory-droid` and
`cline`.

**Split before starting:** make one card per tool (`task_create_subtask` or a new card with the same labels), each with the Gemini CLI
card's done-means and steps. Close this card with the new ids. **Start** with the tools t-6722 lists as installed and signed in.

**Done means, per tool:**
- `manifests/agents/<kind>.toml` and fixtures (raw 120x40 captures, scrubbed): trust, idle, typed, working, permission, answered and menu;
- `shipped_manifests.rs` passes, and `agora agent explain` reads each screen as expected;
- an `icons.json` entry;
- the README and agent-manifest.md lists;
- a changelog fragment;
- a real start-to-idle-to-prompt run in Agora.

**Risky:** no. **Machine:** gmktec. **Size:** M per tool.

### t-6739: M6.1: the 40 ACP registry kinds checked against their real programs, batch by batch (human accounts, agent runs)

After: t-6722.

**Parent:** t-6721.

**Why:**
- Roadmap M6.1: "the 41 ACP registry kinds checked with real programs".
- manifests/agents/registry/ holds 40 kinds converted by `registry_convert` (ADR-0092) from the ACP registry commit 92b4e7a5 (2026-11-30).
  Six were skipped (SKIPPED).
- None has been run against its real program. The window offers them all the same.

**Done means:**
- A dated table in docs/reviews/ with one row per kind:
  - the version;
  - installs from its package entry (yes or no, with the error);
  - `initialize` answered;
  - one prompt round trip;
  - a permission request answered;
  - sign-in needed;
  - the verdict: works, works after sign-in, broken (why), or not tried (why: paid only, region…).
- Every broken entry is fixed as data, or marked so the window says it is unchecked. If marking needs a manifest field, that is a schema
  question: stop and tell the leader.
- Roadmap M6.1's line names the counts.

**Steps (each batch under 1 h, about 8 kinds):**
1. Batch 1: the kinds with free sign-in. The person signs in where needed (as in t-6722).
2. Batches 2–4: the rest, alphabetical.
3. Refresh against the registry's current commit (`registry_convert`, a reviewed diff), then the docs.

**Integration tests** keep using agora-fake-agent. These runs are manual evidence only, with no tokens in the repo.

**Risky:** no (data and a note). **Machine:** gmktec, with the person for sign-ins. **Size:** L, about 5 batches.

## Signed programs for Windows and macOS (M2.12, M4.2)

Starts with the two applications only the maintainer can make.

### t-6637: M2.12: code-sign the Windows binary (SignPath Foundation) and the macOS app (Developer ID + notarization), one signed release recorded

**On main:** step 3 is built for `agora.exe` (see t-6662). Nothing else is: no release has been signed for Windows or by an Apple
Developer ID so far.

Why: roadmap M2.12 (ADR-0077 Accepted 2026-11-15: SignPath Foundation first, option 2 only if SignPath refuses; MFA for every team member)
and M2.5/M4.2 (signed and notarized desktop builds wait on it).
Parent card; steps in order (the person's are human):
1. (human, the maintainer) Apply to SignPath Foundation for the open-source project: the repository URL, Apache-2.0, the release workflow
   name; turn on MFA on GitHub and SignPath. Record the answer.
2. (human, the maintainer) Apple Developer Program membership; create a Developer ID Application certificate and an app-specific password
   or API key for notarytool; store them as GitHub Actions secrets (names agreed in step 3's card).
3. (agent, after 1) release.yml: submit the Windows artifacts (agora.exe, the NSIS installer) to SignPath from the named workflow run; the
   README line "Free code signing provided by SignPath.io, certificate by SignPath Foundation". Risky (release pipeline): lead review.
4. (agent, after 2) release.yml + Tauri config: sign the macOS binary and the DMG with Developer ID, notarize and staple;
   `scripts/check-release-install.sh` checks `codesign --verify` and `spctl -a` on macOS.
5. (human + agent) One release built signed on both; on WHITE, SmartScreen shows the publisher; on the Mac, Gatekeeper opens the app
   without the right-click workaround. A dated review records it.
Done means: step 5's review on main; M2.12 ticked.
Risky: yes (release pipeline, secrets). Machines: the maintainer; CI; WHITE and mac for step 5. Size: L.

### t-6659: M2.12 step 1: the maintainer applies to SignPath Foundation (human)

**On main:** `release.yml` reads four settings, and only the first is a secret: the secret `SIGNPATH_API_TOKEN` and the repository
variables `SIGNPATH_ORGANIZATION_ID`, `SIGNPATH_PROJECT_SLUG` and `SIGNPATH_SIGNING_POLICY_SLUG`. All four or none: with only some of
them a release fails. Its comment above "Signing set up" holds the artifact configuration to paste, for `agora.exe` alone.

Parent: t-6637 (ADR-0077). The maintainer's own steps: apply at signpath.org for the open-source program with the repository URL, the
Apache-2.0 license and the release workflow (`.github/workflows/release.yml`); turn on MFA for every team member on GitHub and SignPath;
when accepted, create the SignPath project and artifact configuration for agora.exe and the NSIS installer, and put the API token in the
repository's Actions secrets as SIGNPATH_API_TOKEN (and the organization id as SIGNPATH_ORGANIZATION_ID). Post the answer (accepted or
not) to the lead: not accepted means ADR-0077 option 2 (the maintainer's own certificate), a new Decide card. Size: S of the person's
time; SignPath's review takes days.

### t-6660: M2.12 step 2: the maintainer's Apple Developer ID and notarization credentials (human)

Parent: t-6637 (ADR-0077's macOS half; ADR-0048 F's DMG). The maintainer's own steps: join the Apple Developer Program; create a
"Developer ID Application" certificate, export it as .p12 with a password; create an App Store Connect API key for notarytool (key id,
issuer id, .p8); put them in Actions secrets: APPLE_CERTIFICATE (base64 .p12), APPLE_CERTIFICATE_PASSWORD, APPLE_API_KEY_ID,
APPLE_API_ISSUER, APPLE_API_KEY (base64 .p8), APPLE_TEAM_ID. Post "done" with the team id to the lead. Size: S of the person's time
(enrollment can take a day).

### t-6662: M2.12 step 3: release.yml signs the Windows artifacts through SignPath

**On main:** half of it. `release.yml` sends `agora.exe` to SignPath once the four settings of t-6659 are there, waits, and fails the
release unless the signature is valid and timestamped; the `.sha256` and the release key's `.sig` are made afterwards. Until then it
publishes unsigned. Left: the desktop installer (NSIS) is not sent to SignPath; the README has no SignPath line;
`scripts/check-release-install.ps1` does not look at the Authenticode signature; no preview tag has tried it.

After: t-6659.

Parent: t-6637. After t-6659 (SignPath accepted, secrets set). Done means: release.yml's Windows job submits agora.exe and the NSIS
installer to SignPath (the SignPath GitHub Action, from the named workflow run), waits for the signed artifacts and publishes those (their
.sha256 and the release key's .sig computed after signing); the README carries "Free code signing provided by SignPath.io, certificate by
SignPath Foundation"; scripts/check-release-install.ps1 checks `Get-AuthenticodeSignature` is Valid with the SignPath Foundation
publisher. Tested with a preview tag first. Risky: yes (release pipeline, secrets) -> lead review. Machine: CI + WHITE for the check.
Size: M.

### t-6664: M2.12 step 4: release.yml signs and notarizes the macOS binary and the desktop DMG

**On main:** nothing of it. The desktop app is signed ad hoc (`signingIdentity: "-"` in `tauri.conf.json`), which needs no account and
which Gatekeeper does not accept for a download.

After: t-6660.

Parent: t-6637. After t-6660 (Developer ID and notary key in secrets). Done means: the macOS jobs import the certificate into a temporary
keychain, `codesign --options runtime --timestamp` the agora binary and the Tauri app (Tauri's signing config, entitlements kept minimal),
notarize the DMG (and a zip of the bare binary) with `notarytool submit --wait`, staple the DMG; the .sha256/.sig are computed after;
scripts/check-release-install.sh on macOS checks `codesign --verify --strict` and `spctl -a -t exec`/`-t open`. Tested on a preview tag.
Risky: yes (release pipeline, secrets) -> lead review. Machine: CI + mac for the check. Size: M.

### t-6666: M2.12 step 5: one signed release checked on Windows and macOS (human + agents)

After: t-6662, t-6664.

Parent: t-6637. After t-6662 and t-6664. The person's checks on the first release built with both: on WHITE, download the installer from
the release page in Edge, run it: SmartScreen shows the publisher (SignPath Foundation) and no "unknown publisher"; `agora --version` runs
from a new terminal. On the Mac: download the DMG in Safari, open it, drag the app, open it with a double-click: no "cannot be opened" or
right-click workaround; `agora` from the release tarball runs without `xattr -d`. Agents run scripts/check-release-install.{sh,ps1} on
both. Record a dated review docs/reviews/<date>-signed-release.md; the lead ticks M2.12 and M4.2's signing line. Risky: no. Machines:
WHITE, mac. Size: S.

### t-6669: M4.2: install guides with no warnings to click away, once releases are signed on every OS

**On main:** the sentence below that the macOS programs "are already signed" means the ad hoc signature and the release key's
signature, not an Apple Developer ID. `docs/guides/install.md` still tells how to get past Gatekeeper and SmartScreen, and has to until
t-6666 is done.

Why: roadmap M4.2, which needs M2.12 (code signing, the M2 cards; SignPath for Windows, Apple Developer ID for macOS). The macOS
CLI and DMG are already signed and verified (2026-12-11 run).
Done means: on each OS, a fresh user installs from docs/guides/install.md with no SmartScreen, Gatekeeper or "unknown publisher" step. The
guides lose their warning steps, and a dated note records each OS's newcomer install with screenshots.
Steps:
1. Once M2.12's first signed release exists, run install.ps1 and the desktop installer on WHITE as a fresh user and record every prompt.
2. The same on the Mac (DMG and the curl install).
3. The same on Linux (no signing prompts, but check that the checksum and signature steps read plainly).
4. Remove the warning steps from the guides and push.
Risky: no. Machines: WHITE, mac, gmktec. Size: S once signing is done.

## The name Agora Wing (M4.1, ADR-0188)

Starts with the maintainer's explicit word.

### t-10324: Wing S2: the visible flip: Agora Wing in titles, About, productName, README, install texts

**On main:** the tool is ready: `scripts/flip-brand.mjs` with its closed table of Turkish endings, tested in `scripts/check-docs.sh`. On
2027-01-01 it would change 1,901 lines in 18 locale files, 416 in tests and 760 in documents, and knows every ending. What is left
by hand: `productName` and the window title in `tauri.conf.json`, the two HTML titles, the install scripts' texts, the pictures. Slice
S3, the second command name `wing` (t-10325), is out since 0.3.99, so this flip no longer shares a release with it.

After: t-10321.

ADR-0188, plan S2. The -brand term says "Agora Wing" (en and tr); productName and desktop window title, the two HTML titles, About,
README, install script texts. Window-title unread parser and the web title code change together with tests. Desktop identifier
dev.agora.desktop and the keychain item stay. Release of its own with S3. Docker visual baselines that move are listed in the commit;
desktop launch test on 3 OSes.

### t-10326: Wing S4: the UI vocabulary Machine -> Wing (en) / makine -> kanat (tr), in slices by place

**On main:** nothing of it. The counts below are from December 2026; count again before the slices are cut.

After: t-10322.

ADR-0188 decisions 2, 3, 5. ~1,691 en / 1,322 tr lines (web 984/698, cli 450/394, tui 130/103, errors 121/122). Slices: (1) Machines place
-> Wings + glossary + visual-language table, (2) Usage/Start/Board/Needs texts, (3) errors, (4) TUI, (5) CLI texts and the manual/guides.
Rules: no sentence uses both words for one thing; "computer" only for hardware; Hub stays ("Hub wing"). Turkish: kanat, formal siz,
suffixes checked by a person. Per slice: i18n lint, Docker visual, a Turkish read. After S2.

### t-10327: Wing S5: transfer to github.com/agorawing/agora, install address agorawing.com/install.sh, update base

**On main:** what it waited for is done: a moved repository stays one project (t-10323, since 0.3.85), and the updater and the installers
follow GitHub's redirect on https only (t-10322, since 0.3.95). Only the maintainer's word is missing.

After: t-10323.

ADR-0188 decision 7. After t-10323 (fold, in a release every machine runs) and the redirect test are green and the maintainer says go:
transfer; RELEASE_BASE, install.sh/ps1 and the desktop release page point at agorawing/agora; https://agorawing.com/install.sh (+ .ps1)
serve the same script (the site repository is the maintainer's); old name ersinkoc/Agora never reused; old asset names kept. Test: update
from an installed 0.3.83 through the redirect.

### t-10328: Wing S6: remove the last typed names; scripts/check-brand.mjs --strict becomes the rule

**On main:** most typed names in code already come from one constant (t-10321): `scripts/check-brand.mjs` finds 26 in code, not 123, and
1,897 in the locale files, which S2 changes. Several files have grown past `scripts/brand-baseline.json`, because nothing runs the
`--ratchet` mode.

After: t-10322.

ADR-0188 decisions 9, 10. Move the ~123 typed name literals in code to constants tied to the Fluent term (unit descriptions, keychain
label, update texts), docs outside history, screenshots; glossary/AGENTS.md/map carry the new name. Then check-brand --strict in local-ci
and the justfile, baseline file deleted.

### t-10751: After the repository transfer: probe update, install.sh and install.ps1 through the old GitHub address

After: t-10327.

Split from t-10375 (R1, f41982a2d). Do this once the repository has moved from ersinkoc/Agora to agorawing/agora (Wing S5, t-10327). Then,
on real GitHub:
- `agora update` from a machine that still has the old address;
- install.sh and install.ps1 run through the old address.
All three must follow GitHub's redirect and verify signatures as before. Record the outputs. This complements t-10322, which tests the
redirect before the transfer.
