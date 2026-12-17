# 0188. Agora Wing: the product's name, and the wing
Status: Accepted
Date: 2026-12-17
Task: t-10319 (plan), S0 of the rename

Accepted: 2026-12-17 (the maintainer, answering the eleven questions of
[the rename plan](../reviews/2026-12-17-agora-wing-rename-plan.md), relayed by the project leader: "1 yes … 11 yes", and, for the
Turkish word, "kanat"). The plan has the measurements; this record keeps the decisions and the compatibility rule.

## Context

The working name was "Agora" (AGENTS.md; `docs/open-questions.md`). The maintainer bought agorawing.com, named the product
**Agora Wing**, and wants what the documents call a node to be a **wing**. The repository moves from `ersinkoc/Agora` to
`github.com/agorawing/agora` (a transfer). Measured on v0.3.83: the product word is in 751 English and 764 Turkish locale lines; the
UI vocabulary for a node ("Machine") is in 1,691 English and 1,322 Turkish lines; `agora node` has twelve command words; machines
already installed hold the old repository URL, `~/.agora`, 205 `AGORA_*` names, service names, the desktop `identifier` and a keychain
item.

## Decision

1. **The product is "Agora Wing".** The UI says "Agora Wing". The short form "Agora" alone is allowed only where space is tight and
   nothing else is named Agora (a tab title, a compact heading).
2. **A node is called a wing in the UI.** "Machine" (the unit Agora runs on) becomes "Wing": the Wings place, "This wing", "Add a wing".
   "Computer" is used only in sentences about the hardware ("Install it on that computer"). One sentence never uses both words for one
   thing. The internal term stays **node** in code, protocol, schema and the glossary.
3. **The hub stays.** "Your Agora Wing" names the whole; **Hub** remains the role of the wing the others report to ("Hub wing"),
   as [ADR-0024](0024-simplicity-and-visual-quality.md) Amendment A has it.
4. **Commands.** `agora wing …` is the main command word, in help, guides and the manual, forever. `agora node …` stays as an alias that
   always works. The binary stays **`agora`** (the platform code opens it by name); a second name **`wing`** is installed beside it. The
   old name is never removed.
5. **Turkish.** A wing is **kanat** (it inflects normally: kanatta, kanada). The brand "Agora Wing" is not translated, and the
   command word stays `wing`. Turkish sentences keep the formal "siz".
6. **Identifiers stay.** `~/.agora` and `AGORA_HOME`, every `AGORA_*` name, service, unit and launchd names, the desktop
   `identifier` (`dev.agora.desktop`) and its keychain item, release asset names (`agora-<target>`, `agora-manifest.json`, `agora-desktop-*`),
   the signing principal `agora-release`, crate and package names (`agora-*`), and every protocol, schema and store name are not
   branding and are not renamed. They are the compatibility surface (rule below).
7. **The repository** moves to `github.com/agorawing/agora` only after the project-identity fold
   ([ADR-0189](0189-a-repository-transfer-keeps-its-projects.md)) and a redirect test with an installed v0.3.83 binary are done and
   green. The old name `ersinkoc/Agora` is never used again for another repository. The install address is
   `https://agorawing.com/install.sh` (and `install.ps1`); the maintainer creates a separate repository for the site.
8. **Order.** The brand layer (a Fluent term for the name, no visible change) rides in the release after 0.3.83; the visible flip and the
   commands together in the one after; the vocabulary in slices by place afterwards.
9. **History.** ADRs, reviews and old changelog entries keep the old name. The glossary says that Agora Wing was called Agora.
10. **One place for the name.** The product name lives in Fluent terms (`-brand`) in `locales/`; code reads one constant tied to the
    term by a test; the allowed typed places are the ones AGENTS.md lists. A guard script lists every other typed use
    (`scripts/check-brand.sh`; warn mode first, fail mode at the end of the rename).

### The compatibility rule

Nothing an installed machine depends on breaks. Old commands, the data folder, environment variables, service names, release asset
names, the signing principal, the stores and every protocol string keep working, or are migrated by a signed, tested migration. Old
words stay accepted as aliases; they may disappear from help but are removed only by a new ADR and a major version.

## Consequences

- The stages S1–S6 of the plan are cards on the board; S4 (the vocabulary) is the large one, by place. Order by dependency:
  t-10321 (S1, brand term) → t-10324 (S2, flip) and t-10325 (S3, commands) → t-10326 (S4, vocabulary) → t-10328 (S6, strict guard);
  t-10323 (the ADR-0189 fold) and t-10322 (the redirect test) → t-10327 (S5, transfer).
- The glossary, `docs/ux/visual-language.md` (the UI vocabulary table), `docs/map.md` and AGENTS.md carry the new name in the commit
  that builds each stage, not before: until the flip (S2) the product still shows as "Agora" and the Machines place as "Machines".
- Installed machines never need to act: the old binary, commands and update address keep working through the transfer.
- Screenshots, the desktop installers' display name, About and the README change at S2; baselines are listed in that commit.
