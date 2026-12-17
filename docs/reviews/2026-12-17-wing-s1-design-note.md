# Wing S1: how the name reaches the locale files (design note, 2026-12-17)

Written by agent-249 (t-10321) before any change, because the plan's S1 ("`Agora` becomes a Fluent term `{ -brand }` in every .ftl, no visible
change") meets three facts the rename plan did not measure. This note proposes a different S1 and asks the leader to choose. No code yet.

## What the measurements say

1. **Turkish inflects the name.** 508 Turkish lines write a suffix after the name with an apostrophe: `Agora'nın` 148, `Agora'nız` 95, `Agora'yı` 93,
   `Agora'nızın` 60, `Agora'ya` 48, `Agora'da` 36, `Agora'nızı` 23, `Agora'nıza` 18, `Agora'nızda` 17, `Agora'nızdan` 10, `Agora'dan` 10 (a few with a
   typographic apostrophe). By file: web 178, cli 272, errors 41, tui 14, notify 2, desktop 1. "Agora Wing" ends in a front vowel, so the suffixes change
   (`Agora Wing'in`, `Wing'iniz`, `Wing'i`, `Wing'e`, `Wing'de`, `Wing'den`, `Wing'inizi`, `Wing'inize`, `Wing'inizde`, `Wing'inizden`).
   A term `{ -brand }` followed by the old suffix would read `Agora Wing'nızı`: **a term cannot hold the suffix**. Terms would need one derived
   term per suffix form (eleven), each used in its place.
2. **Three runtimes read the files, and only one is real Fluent.** The web uses `@fluent/bundle` with `web.ftl` alone; the Rust crates use the small
   subset in `agora-i18n/src/catalog.rs`, which does **not** resolve terms (it only treats a `-term =` line as the end of the previous message), and
   it does not load `web.ftl` at all; the desktop adds `desktop.ftl` on the shared catalog. A term would need: term resolution in the Rust subset (with
   tests), the term defined for the web bundle (in `web.ftl` itself, or `main.ftl` added to the bundle: bytes in the entry chunk), `i18n-lint` knowing
   term references, and a test that the copies agree.
3. **Tests and scripts read the text.** 42 web test files (125 lines) and 22 e2e scripts (71 lines) match visible words containing the name; 32 Rust
   test files do too. Replacing the name in the files without changing the rendered text keeps them green; changing the rendered text (S2) updates them
   in any option.

## Options

**A (the plan's S1).** `-brand` term (and eleven Turkish suffix terms), Rust subset gains term resolution, web bundle gets the term, lint and tests. Name in
one place per language afterwards, including the suffix forms. Cost: engine work in two runtimes now, a rewrite of 1,498 lines now (no visible change,
but a big diff to review), and the name still needs a person for Turkish at S2 (the suffix terms).

**B (recommended).** No term. The locale files keep the typed name; the guard makes the flip and the future safe:
- **S1 becomes the code side only**, which has real coupling and no text change: the 123 code literals move to named constants (`BRAND` per crate, one in the
  web) tied by a test to the one place the name is typed per language (`app-name` in `main.ftl`); the window-title unread parser reads the brand from
  that constant; `productName` and the two HTML titles stay literals (AGENTS.md). No `.ftl` line changes. Lowers `check-brand` code-literal count to the allowed list.
- **S2 flips the name in the .ftl files by one deterministic, tested transform**: `Agora` → `Agora Wing` (English, with `Agora's` → `Agora Wing's`), and in Turkish the
  eleven suffix forms by a fixed table (the list above, front-vowel harmony). A test asserts that no Turkish `Agora'…` suffix form remains from the old
  table, that every rewritten line still has its placeholders, and the e2e/Rust/web tests that match the name are updated in the same commit (that is S2's list of
  moved lines). A native Turkish read of a sample of 40 lines is part of the S2 gate.
- **S6's strict rule for .ftl**: `Agora` must be followed by ` Wing` (or the line is on an allowed list of "short name" messages, where the maintainer allowed
  "Agora" alone). New text that types the old name fails the guard.
Cost: nothing now in the engines; the Turkish suffix table is the one piece of linguistics, and it is a table.

Why B: the name changes **once**; a term buys nothing after the flip except a second flip, and it costs engine work in three places plus a rewrite of 1,498
lines with no visible gain. The Turkish suffixes are the real risk and neither option removes it; B handles them where they matter, in the flip commit, with
the person's read.

## Decision needed

1. **A or B?** (Recommended: B.) If A: say so, and the first slice is the Rust subset's term resolution with tests.
2. If B: **may S1 be the constants-and-title-parser slice above** (code only, no locale line, no visible change)? Estimate: 123 literals in 45 files, of which
   about 60 are unit names, keychain labels and update texts that need a constant, the rest are test-only literals inside `src` files that move to `#[cfg(test)]`
   constants or stay on the baseline.
3. **Turkish suffix after "Wing":** is the front-vowel harmony right (`Agora Wing'in`, `Agora Wing'iniz`, `Agora Wing'i`, `Agora Wing'e`, `Agora Wing'de`)? (Yes/No)
