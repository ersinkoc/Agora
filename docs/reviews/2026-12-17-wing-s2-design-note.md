# Agora Wing S2: the visible flip, design note

Status: proposal for the leader's read (t-10324, ADR-0188 decisions 2, 3, 5; plan section 5). Nothing here is built. S1 (code takes the name from
`agora_core::brand::NAME`, the version line pinned) is on main (`039f48e1d`); S2 flips what people read.

## 1. What S2 is, and what it is not

S2 changes **the product's name** where it is shown: "Agora" becomes "Agora Wing" in every message, title and page. It does **not** change the
vocabulary (a machine becomes a wing, Turkish *kanat*): that is S4, place by place. Where the mechanical flip reads oddly for a sentence about a
machine's program, S2 accepts "Agora Wing on this machine" and leaves it to S4's wording (list in section 6).

Kept as they are (decisions 6, 7; S1 tests): the version line `Agora <version>` (`brand::VERSION_WORD`, read back by every installed updater and
by `hub ssh install`), commands in backticks, identifiers (`~/.agora`, `AGORA_*`, service names, `dev.agora.desktop`, keychain item, release asset
names, `agora-release`, crate names), history (ADRs, CHANGELOG entries, reviews).

## 2. Inventory (today's tree, `check-brand`)

| Where | en lines | tr lines | What flips |
| --- | ---: | ---: | --- |
| `locales/*/web.ftl` | 229 | 235 | the web window, desktop window text through it |
| `locales/*/cli.ftl` | 429 | 439 | command output, usage, doctor |
| `locales/*/errors.ftl` | 50 | 50 | error sentences |
| `locales/*/tui.ftl` | 28 | 28 | the terminal client |
| `locales/*/notify.ftl`, `desktop.ftl` | 5 | 5 | OS notification title, desktop texts |
| `app-name` (main.ftl, web.ftl) | 2 | 2 | the term itself |

Tests that name the product: 41 vitest files, 13 e2e scripts, 31 Rust test files. Docs: 65 of 108 files outside ADRs/reviews. Root files:
`README.md`, `SECURITY.md`, `AGENTS.md`.

## 3. The flip is a tool, not 1,500 hand edits

`scripts/flip-brand.mjs` (own self-test, like `test-check-brand.mjs`) rewrites a `.ftl` file deterministically and the commit is its output:

- en: a bare `Agora` (not in backticks, not in a comment, not the `app-name` definition) becomes `Agora Wing`; `Agora's`/`Agora’s` keep their
  suffix (`Agora Wing's`). English needs no other rule: the name never inflects.
- tr: the name takes suffixes, and the last vowel of "Wing" is `i` (front, unrounded; the word ends in a voiced consonant), so every
  suffix is the front-vowel form. The table below is closed: the script **fails** on any `Agora'<suffix>` that is not in it, so nothing is
  guessed.

| Today | After | Today | After |
| --- | --- | --- | --- |
| Agora'nın (148) | Agora Wing'in | Agora'nızdan (10) | Agora Wing'inizden |
| Agora'nız (95) | Agora Wing'iniz | Agora'dan (9) | Agora Wing'den |
| Agora'yı (92) | Agora Wing'i | Agora'nızınkinden (4) | Agora Wing'inizinkinden |
| Agora'nızın (59) | Agora Wing'inizin | Agora'ını / 'sını / 'sı | Agora Wing'ini / 'ini / 'i |
| Agora'ya (48) | Agora Wing'e | Agora'ına / 'ından | Agora Wing'ine / 'inden |
| Agora'da (36) | Agora Wing'de | Agora'ınkiyse / 'ınkiler / 'ınkiyle | Agora Wing'inkiyse / 'inkiler / 'inkiyle |
| Agora'nızı (23) | Agora Wing'inizi | Agora'nızınkini / 'nızdaki / 'nızla / 'daki | 'inizinkini / 'inizdeki / 'inizle / 'deki |
| Agora'nıza (18) | Agora Wing'inize | the typographic `’` variants (11) | the same, with `’` kept |
| Agora'nızda (17) | Agora Wing'inizde | | |

Plain uses in Turkish (`Agora uygulaması`, `Agora adresi`, `Agora sertifikası`, `bir Agora`, `bu Agora`) only gain ` Wing`; "bir Agora Wing"
reads as "a Wing", which is the product (no rewording). **Open for the leader / a native read:** the table above (is `Wing'in/Wing'e` how a
Turkish reader says it? the script keeps the Latin `W`; the rare `'ınkiyse`-style forms are about 20 lines, to be read by eye).

The same tool runs in `--check` mode in the local gate after S2: a bare `Agora` not followed by ` Wing` in a `.ftl` is a finding, which is what
`check-brand --strict` becomes in S6.

## 4. Where the short name "Agora" stays (decision 3: only where space is tight)

Proposed, to be decided by the leader: the OS notification title (`notify-title`), the TUI alert title (`tui-alert-title`) and the TUI header
(a few columns), any tray or window-switcher label the desktop shell sets; everything else, including the browser tab title and the sign-in page, says
"Agora Wing". Each short use is a named message so S6's strict rule can allow exactly those.

## 5. Other texts typed in code or files (flip together, tested)

- `brand::NAME` and `app-name` flip in the same commit as the Rust-side `.ftl` files: the S1 test holds them equal.
- Agent-facing text typed by code (the hook line, the terminal notice `[Agora] New messages are waiting …`) goes to "Agora Wing". Two
  consequences that the slice must carry: `notice_box::is_old_notice` also recognises the 0.3.57 to 0.3.84 fixed line under `[Agora]`, or a
  leftover one in an agent's input box is taken for a person's draft; and the tests that hold the text read it from `brand::NAME`.
- Window title: both unread parsers read only the `(N) ` prefix (S1 pins them), so `(2) Agora Wing` needs no parser change; the two HTML
  bootstrap `<title>`s become `Agora Wing` (the allowed literals).
- Desktop: `tauri.conf.json` `productName` and the window title become "Agora Wing"; `identifier`, the keychain item and the release asset
  names stay. This is the one part that needs real builds: the macOS bundle becomes `Agora Wing.app` and the Windows folder follows
  `productName`, so installed-app detection (`agora-platform` linux/macos/windows, `install.sh`/`install.ps1` `APP_NAME`/`$AppProduct`,
  `update.rs`' desktop notes) must find **both** names and an upgrade must not leave two apps. That is its own slice with the old-app
  migration tested on the Mac and on WHITE.
- Install scripts and release notes: the script's own messages say "Agora Wing"; the release body in `release.yml` and `docs/guides/install.md`
  say it too; download addresses stay until S5.

## 6. Where "Agora" means a machine's program (S4 will say "wing", S2 does not guess)

About 62 en and 52 tr lines (patterns such as "a machine's Agora", "Restart Agora on this machine", "Agora on this machine", Turkish "makinenin
Agora'sı", "makinedeki Agora"). S2 leaves them as "Agora Wing …" and writes their ids to `docs/reviews/…-wing-s4-lines.md` (generated), so S4's
slices (Machines place first) start from a list. The product-versus-program wording of "your Agora" (about 390 en lines, which today means the
hub) is a vocabulary question for S4, not S2: the flip gives "your Agora Wing", which is true of the whole product.

## 7. Slices (each passes the full gates before its push)

| Slice | Content | Gates beyond the usual |
| --- | --- | --- |
| S2-0 | Tests read the name from the term (`t('app-name')`, `brand::NAME`, a shared helper in the e2e scripts) instead of typing it: 41 + 13 + 31 files, no `.ftl` change | all suites, Docker visual unchanged |
| S2a | `flip-brand.mjs` + self-test + the closed Turkish table, no `.ftl` change | self-test, the table's golden cases |
| S2b | Rust-side catalogs (`cli`, `errors`, `tui`, `notify`, `desktop`) + `brand::NAME` + `app-name` + the notice recognizer + the manual/usage pages | workspace tests, `agora-i18n` lint, `check-docs` |
| S2c | `web.ftl` + web strings | vitest, tsc, build and the size budget (about +2 KB raw of the 53 KB margin), Docker visual (26 screens move: a new baseline commit), e2e |
| S2d | desktop `productName`/window title/HTML titles/install scripts with both-names detection | Tauri builds on the Mac and WHITE, old-app migration run |
| S2e | README, `SECURITY.md`, `AGENTS.md` sentence, docs sweep (not ADRs, reviews, CHANGELOG history), `check-docs` | `check-docs`, link check |

Order: S2-0 and S2a first (no visible change, can ship in 0.3.84), then S2b, S2c together in one release (a half-flipped window is the worst
outcome), S2d with them or one release later, S2e last. Release notes: "Agora is now Agora Wing" with what stays (commands, folders, services).

## 8. Questions for the leader

1. The Turkish table in section 3 (`Wing'in`, `Wing'e`, `Wing'de`, `Wing'i`, `Wing'den`, `Wing'iniz…`).
2. The short-name places in section 4.
3. S2d (desktop productName) with the release, or one release later after the migration has run on the Mac and WHITE.
