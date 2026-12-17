# Agora Wing: the rename plan for the product and client names (read-only analysis, 2026-12-17)

Written by agent-249 at the leader's request (t-10319). **No code and no rename is part of this note.** It measures what the
change touches, proposes the vocabulary, the stages and the guard, and ends with the questions only the maintainer can answer.

The maintainer's words, as relayed by the leader: the product is now **Agora Wing** (agorawing.com is bought); the concept
"node" is called a **wing**; the repository moves from `ersinkoc/Agora` to `github.com/agorawing/agora` (a transfer, same
repository). Everything an installed machine depends on has to keep working.

Counts below are from `git grep` on `origin/main` at `ec65f510a` (v0.3.83) and are exact for that tree.

## 1. Inventory

### 1.1 What a person reads today: the name "Agora"

| Place | Files | Hits of `Agora` | Note |
| --- | --- | --- | --- |
| `locales/en/*.ftl` | 7 | 751 (cli 430, web 236, errors 50, tui 29, notify 4, desktop 1, main 1) | the product word in sentences: "Restart Agora on that machine" |
| `locales/tr/*.ftl` | 7 | 764 (cli 440, web 241, errors 50, tui 28, notify 4, desktop 1, main 1) | same keys |
| `locales/*/*.ftl`, lower case `agora` | 8 | 440 en (cli 387, web 31, errors 12, tui 10), 436 tr | **commands and paths** inside sentences (`agora hub code`), not the brand |
| `README.md` | 1 | 7 | |
| `docs/getting-started.md`, `docs/manual/` (8 files), `docs/guides/` (14 files) | 23 | 213 | user documents: these are rewritten |
| `docs/ux/` (18 files) | 18 | 95 | design documents |
| `docs/adr/` (55 files), `docs/specs/`, `docs/security/`, `docs/design/`, `docs/backlog/`, `docs/reviews/` (88 files) | 165 | 702 | **history**: not rewritten (section 4, rule R7) |
| Window titles | 2 `<title>` literals (`apps/web/index.html`, `apps/desktop/ui/index.html`) | 2 | AGENTS.md allows exactly these |
| `locales/*/main.ftl` `app-name = Agora` | 1 key | 2 | the one place a client can read the name; only `SignIn.tsx` uses it today (5 uses in the tree) |
| Desktop app (`apps/desktop/src-tauri/tauri.conf.json`) | 1 | `productName`, window `title`, `longDescription`; `identifier = dev.agora.desktop` | see 1.4 |
| Code outside locales (comments and literals, no tests, no ftl) | | 518 lines: about 143 in string literals (a regex count), the rest comments. Web 14, desktop 16, `crates/agora` 22, `agora-node` 42, `agora-platform` 54, `agora-hub` 10, `agora-mesh` 5, `agora-tui` 5, `agora-core` 4 | these literals are not all user text: unit names, keychain item, window-title parser (1.4) |
| Repo URL `ersinkoc/Agora` (any case) | 32 | 105 | install scripts, updater, desktop release page, ADR-0115 project-identity tests |

### 1.2 What a person reads today: "node" and "machine"

The UI does **not** say "node" (ADR-0024 / `docs/ux/visual-language.md`: node → "Machine"). Measured:

| Word | Where | Count |
| --- | --- | --- |
| "machine" (en) | web 984, cli 450, tui 130, errors 121, desktop 3, main 2, notify 1 | **1,691 lines** |
| "makine" (tr) | web 698, cli 394, tui 103, errors 122, desktop 3, main 2 | **1,322 lines** |
| "node" in an English sentence for a person | web 12 lines (audit action ids, one `agora node github connect` command), cli 89 (commands), errors 20, tui 6, main 1, notify 1 | 129 lines, nearly all **command words** (`agora node trust`) or policy keys (`node.restart`) |
| `agora node <word>` commands | `crates/agora/src/main.rs`: run, enroll, trust, untrust, follow, typing, flow, trust-alternates, secret, account, github, stdio | 12 |
| "Machines" place, "This machine", "Add a machine", `machine-*` keys | web | the whole vocabulary of 1,691 lines |

So "wing" replaces **the Machine vocabulary in the UI** (about 3,000 lines in two languages) and the **`node` command words**; it does not
replace "node" anywhere a person reads prose, because the UI already avoided the word.

### 1.3 Surfaces an installed machine depends on (must not break)

| Surface | Today | Count / where |
| --- | --- | --- |
| Binary | `agora` (also `agora-fake-agent`); the platform code opens the program by this name (`crates/agora-platform/src/linux.rs`: `bin.join("agora")`, `root_update_open_at(..., c"agora", ...)`, `lib.rs`) | 6+ places in platform code |
| Commands | `agora node …`, `agora hub …`, `agora tui`, `agora mesh stdio`, … | `main.rs` command table |
| Data folder | `~/.agora`, `AGORA_HOME`; `<AGORA_HOME>/machine.toml` | `.agora` in `agora-adapters`, `frontdoor.rs` |
| Environment variables | 205 distinct `AGORA_*` names (AGORA_HOME 197 uses, AGORA_LANG 85, AGORA_TEST_BINARY 45, AGORA_INSTALL_DIR 17, AGORA_MCP_SOCKET, AGORA_AGENT_SOCKET, AGORA_REPORT_TOKEN, …) | 550 files |
| Service names | systemd `agora-node.service` (48 uses of `agora-node`), `agora.service`, `agora-standby.service`, `agora-root-step*.service`; launchd and Windows service names written by `servicecmd.rs` and `agora-platform` | `crates/agora`, `crates/agora-platform` |
| Installed updaters | `RELEASE_BASE = https://github.com/ersinkoc/Agora/releases/download` baked into **every installed binary** (`crates/agora/src/update.rs:18`, `hubcli.rs:3072`); `releases/latest`, `agora-manifest.json(.sig)`, `agora-<target>` assets, `agora-desktop-*` assets, `agora-agent-list.json` | every machine already installed (0.3.83 and older) |
| Install scripts | `install.sh` (`REPO=ersinkoc/Agora`, raw.githubusercontent URL in the header and in its own help), `install.ps1` | 2 |
| Signing | principal `agora-release`, `docs/security/release-key.pub`, hub's pinned `<hub dir>/release-key` | release.yml |
| Protocol and storage | schema names, protocol package, `agora-accounts` format words, UserSettings keys, ledger and store formats | append-only (AGENTS.md): **never renamed** |
| Project identity | `ProjectId` is derived from the Git remote URL plus the root commit (ADR-0115 already folds the URL's case) | `crates/agora-core/src/project.rs`: a clone's remote `github.com/ersinkoc/agora` |
| Desktop | `identifier = dev.agora.desktop` (the app-data folder, WebView storage and saved connections live under it), macOS login-keychain item "Agora WebCrypto Master Key", window title parsed by `waiting()` in `apps/desktop/src-tauri/src/main.rs` (it reads "(3) Agora" for the unread count) | `apps/desktop` |
| Crate names | `crates/agora-*`, package names | internal |

### 1.4 Findings that change the plan

1. **The repository transfer changes project identity.** A project's id is `remote URL + root commit`. A clone of this repository on a
   machine that already registered it carries `github.com/ersinkoc/agora`; a clone made after the transfer carries
   `github.com/agorawing/agora`. They would become two projects (the same trap ADR-0115 closed for letter case). Needs a
   fold rule (an alias table in `agora-core`, golden tests, an ADR because it is project identity) **before** the transfer.
2. **Installed updaters hold the old repository URL.** GitHub redirects a transferred repository's web, raw and release-download URLs
   until someone creates a repository with the old name. So the rule is: the old name `ersinkoc/Agora` is never reused, and the
   old asset names stay published (the baked-in updater asks for `agora-manifest.json` and `agora-<target>`). New builds can point at the new
   base; old ones follow the redirect. This must be **tested before the transfer** with the v0.3.83 binary (a signed manifest fetch through the redirect).
3. **Changing the desktop `identifier` would orphan every installed desktop app's saved connections and keys.** The display name can change, the
   identifier and the keychain item name must not (or need a tested migration).
4. **The window-title unread parser is a hidden coupling** to the product word (`"(12) Agora — Activity"`). A new title changes the parser, the web code that builds the title,
   and their tests together.
5. **The binary name is called by name in platform code** (updates by file descriptor, root step). Renaming the binary is a risky change; adding a second name is not.
6. **The user-facing text already has the right shape**: Fluent files. Product word occurrences can become one Fluent **term**
   (`-brand = Agora Wing`) that `.ftl` messages reference, so the product name, like `app-name`, lives in one place per language.

## 2. What AGENTS.md says, and the proposal to stay inside it

AGENTS.md today: the name is a working name; "renaming must be a single mechanical change, so never hardcode the name outside
`crates/agora-*` names, the binary name, and user-facing strings in `locales/`. The desktop app's name (`tauri.conf.json`
productName and window title) counts as the binary name, and the two HTML bootstrap `<title>`s are allowed single literals."

Measured against that rule the tree is **not yet clean**: 143 string literals with the name exist in code (many are unit names, a
keychain item, test strings, help text built in Rust). The rule says the rename is one mechanical change; the measured work is the guard (section 5) and a pass that moves
the remaining literals to Fluent terms or to named constants first.

Proposal that stays inside the rule:

- The **product name** (long and short) is two Fluent terms per language: `-brand` (`Agora Wing`) and, if the maintainer wants a short form, `-brand-short`. Every
  `.ftl` message uses `{ -brand }` instead of a typed name.
- Code that needs the name outside the UI (the keychain item, a unit description, a window title) reads one constant per crate (`BRAND`) which a test ties to the term.
- Allowed typed places after the change: `crates/agora-*` and `agora-*` package names, the binary name(s), `locales/` terms, the desktop `productName`/title, the two `<title>`s,
  `install.*` (it must run before any binary exists), and `docs/` history. AGENTS.md gets one added sentence naming the wing word.
- **Crate names and package names stay `agora-*`** (internal, no person sees them, renaming breaks the lockfile, ADRs and the history for no gain).

## 3. Vocabulary proposal (exact words)

The glossary keeps the internal terms; the UI vocabulary table (`docs/ux/visual-language.md`) is the thing that changes.

| Internal (code, docs) | Today in the UI | Proposed in the UI |
| --- | --- | --- |
| Agora (the product) | Agora | **Agora Wing** (long, titles, installers, About); **Agora** alone only where space is tight and nothing else is named Agora (to decide, Q3) |
| Node | Machine | **Wing** (one machine's Agora: "Studio wing", "This wing") |
| Hub | "Your Agora" for the whole; Hub only as a role (ADR-0024 Amendment A) | "Your Agora Wing" for the whole; **Hub** stays as the role of the wing that the others report to ("Hub wing") |
| Machine (the computer itself) | Machine | **computer** only where the sentence is about the hardware ("Install it on that computer"), never as the name of the unit |
| "Machines" place | Machines | **Wings** |
| Turkish | makine | **kanat** (formal "siz" sentences as today); brand stays "Agora Wing" untranslated |
| `agora node …` | n/a | `agora wing …` (section 4, stage 3) |

Rules: a sentence never says both "machine" and "wing" for one thing; "machine" survives only when the thing is the physical computer; the
Wings place is the one that lists them; errors keep their stable codes (only the text moves).

The cost: **1,691 English and 1,322 Turkish lines** carry the Machine vocabulary, plus 129 lines of command words, plus screenshots and
docs. This is the largest single piece of work; it is mechanical for keys and manual for grammar (Turkish needs "makine" → "kanat" with the
right suffix: "makinede" → "kanatta", "makineye" → "kanada"/"kanada" cases checked by hand).

## 4. Stages, with the compatibility rule

**Compatibility rule (applies to every stage).** Nothing an installed machine depends on breaks: old commands, `~/.agora`, `AGORA_*`, service names, unit and
launchd labels, the data and store formats, release asset names, the signing principal and every protocol string keep working or are migrated by a
signed, tested migration. Old words stay accepted forever as aliases; they may be hidden from help but never removed without an ADR and a major version.

| Stage | What | Ships | Gate |
| --- | --- | --- | --- |
| **S0** | Decisions (section 6), one ADR ("Agora Wing": names, vocabulary, compatibility rule), glossary + `visual-language.md` table + AGENTS.md sentence. **The guard (section 5) in warn mode** with the current hits as a baseline | docs and a script only | maintainer OK |
| **S1** | Brand layer. `-brand` Fluent term; every `Agora` in `.ftl` becomes `{ -brand }` (751 + 764 lines, mechanical, no wording change yet: the term still says "Agora"); constants for non-UI uses; the two HTML titles and `productName` unchanged. Window-title parser reads the brand from one place. | next release | lint passes; screenshots identical (the term still says Agora); i18n tests |
| **S2** | The name flips: the term says **Agora Wing**, `productName`, desktop title and the two HTML titles, About, README, install script texts. Window-title parser and web title code change together with tests. `identifier` and keychain item **unchanged**. | a release of its own | Docker visual (titles/About baselines move, listed), desktop launch test on 3 OSes, unread-count title test |
| **S3** | Commands: `agora wing …` added beside `agora node …` (aliases both ways; help shows the new word, mentions the old); binary alias: a second name **`wing`** (or `agorawing`, Q4) installed beside `agora` by the install scripts and the updater (a link or copy; no code looks the program up by the new name); the old name stays the real one for platform code. | next release | command table tests for both words; `check-release-install` on the alias; old scripts run unchanged |
| **S4** | Vocabulary: Machine → Wing in the UI, glossary, manual and guides, both languages, in slices by place (Machines place first, then Usage/Start/Board texts, then errors/TUI/CLI). | several releases | per slice: i18n lint, Docker visual, a Turkish read by a person |
| **S5** | Repository and install. Before the transfer: the project-identity fold (finding 1; ADR, golden tests) and a **redirect test with the v0.3.83 binary** (finding 2). Transfer. Then: `RELEASE_BASE` and install scripts point at `agorawing/agora`; `https://agorawing.com/install.sh` (and `.ps1`) serve the same script; the old raw URL keeps working through GitHub's redirect. | after the ADR and the tests | the redirect test run on a fresh machine with the old installed build; an update from 0.3.83 through the redirect |
| **S6** | Cleanup: the 143 literals, docs outside history, screenshots, the CHANGELOG voice. History (ADRs, reviews, old changelog entries) is **not** rewritten; the glossary says "Agora Wing was called Agora". | rolling | the guard in **fail** mode |

Never in scope without a separate ADR: `~/.agora`, `AGORA_*`, service/unit/launchd names, the desktop `identifier`, the keychain item, release asset names, the signing principal,
crate and package names, protocol and schema names.

## 5. A guard that keeps the name in one place

1. `scripts/check-brand.sh` (and a CI step in `local-ci.sh`; CI stays by hand): fails when the product name or the words "Machine"/"machine" (as the unit)
   appear typed where they must come from a term:
   - in `locales/*/*.ftl`, any bare `Agora` outside the term definitions (`-brand`, `app-name`) and outside a command or path in backticks;
   - in `apps/web/src` and `crates/*/src` string literals, the product name outside the allowed list;
   - in `apps/desktop` and the two HTML files, anything beyond the allowed literals.
2. The allowed places live in one file, `scripts/brand-allowed.txt` (path + reason). A new hit fails. The file starts as today's baseline (143 literals, 14 web, 16
   desktop) and may only shrink. This is how the rename stays one mechanical change.
3. A Rust test in `agora-i18n` (it already has `lint.rs`) reads the terms and asserts: `app-name` and `-brand` exist in both languages, the Turkish term equals the English
   one, no message in either language has a bare product name. The platform's unit/keychain constants are asserted equal to the term.
4. A test that the old command words still resolve (`agora node trust` and `agora wing trust` reach the same handler) and that the old repository and asset names appear
   only in the compatibility constants (`RELEASE_BASE_COMPAT`), so the next cleanup cannot drop them by accident.
5. `docs/`: `scripts/check-docs.sh` gets a rule that user documents (manual, guides, README, getting-started) do not use the old unit word after S4; history folders are excluded.

## 6. Questions for the maintainer (short; yes/no where possible)

1. **Vocabulary:** is the UI word for what is now "machine" always **wing** (Wings place, "This wing"), with "computer" kept only for sentences about the hardware? (Yes/No)
2. **Hub:** keep **Hub** as the role of the wing the others report to ("Hub wing"), as ADR-0024 Amendment A does today? (Yes/No)
3. **Short name:** may the UI say plain "Agora" where space is tight, or always "Agora Wing"? (Always "Agora Wing" / Short allowed)
4. **Binary:** keep `agora` as the real name and add a second name, **`wing`** or **`agorawing`** (which)? Never rename the old one. (`wing` / `agorawing` / none)
5. **Commands:** `agora wing run` etc. with `agora node …` kept as aliases forever (hidden from help after S4)? (Yes/No)
6. **Turkish:** wing = **kanat**, brand untranslated? (Yes/No)
7. **Stay as they are, as identifiers:** `~/.agora`, `AGORA_*`, service/unit/launchd names, the desktop `identifier`, release asset names, the signing principal, crate names. Agree? (Yes/No)
8. **Repository transfer:** may it wait until the project-identity fold (ADR) and the redirect test with the installed 0.3.83 binary are done and green? (Yes/No) Is the old name `ersinkoc/Agora` to stay unused for good? (Yes/No)
9. **Install address:** is `https://agorawing.com/install.sh` (a redirect or copy of the repository script) the new documented address? (Yes/No)
10. **Order:** S1 (brand layer, no visible change) in the release after 0.3.83, the visible flip (S2) and the commands (S3) together in the one after, the vocabulary (S4) in slices afterwards? (Yes/No)
11. **History:** ADRs and reviews keep the old name, with one glossary line saying Agora Wing was called Agora? (Yes/No)
