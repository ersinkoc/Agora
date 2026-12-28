# 0138. Tool steps in a chat log are coloured by their kind
Status: Accepted
Date: 2026-11-29
Accepted: 2026-11-29 (the maintainer, in the Windows session's chat: "Kabul, uygula", as proposed).
Amended: 2026-12-28 (Amendment A below: a step is one line with a bar)

## Context

The maintainer (2026-11-29) asked for the tool calls of a chat (ACP) agent to look like a reference design they supplied (sixteen
screenshots, dark and light, 360 and 900 px wide): one card per group of calls whose header says "9 steps · 15 s", a red "1 failed"
pill and the kinds ("read ×4 · grep · edit · bash ×2 · write"), with a thin strip under the header made of one short segment per step;
under it, the steps on a vertical timeline, each with a round icon tinted by its kind (read blue, search violet, edit and write amber,
run green, a failed step red); consecutive reads folded into one row ("Read 3 files" with a chip per file); paths as a dim folder and a
bold file name; an edit's diff indented under its row in a rounded box; a failed command's output open under its row in a red-tinted
box with a red bar on its leading edge; and the Files changed card restyled to match. The design comes from another project of the
maintainer's; it is taken over for Agora as it looks, and completed where Agora has more than it shows (the kinds fetch, delete, move
and think, a call that waits for the person, a stopped call, an older node's calls without status, the phone width). They chose the
design as it looks, with an ADR first, over a version that keeps to ADR-0102 (asked and answered in the Windows session's chat).

Three parts of that design are against ADR-0102 (Accepted) and the colour rules in `docs/ux/visual-language.md`:
1. **Amber for edits.** ADR-0102 decision 2: amber means only "needs you"; nothing else is amber.
2. **Kind colours at all.** Colour is reserved for state and the accent ("calm surfaces, vivid state"; "one meaning per colour"): blue
   is working and green is finished, so a blue read icon and a green run icon reuse state colours for something that is not a state,
   and violet is no role at all.
3. **The red bar on the failed output's edge.** ADR-0102 decision 4: never a stripe; the only edge bars are the diff's 2 px line bar and
   a quote.

The rest of the design (the timeline, grouped reads, chips, the path shape, the indented diff, the open failed output, the "N failed"
pill, the Files changed card) is layout and needs no decision.

## Decision

1. **Kind colours, inside a step group only.** A tool step's icon is a round chip tinted by its kind: read and fetch **blue**, search
   **violet**, edit, write, delete and move **amber**, run **green**, think and other calls neutral grey. A step whose call failed uses
   the danger red whatever its kind. These colours appear only on the step icons, on the strip under a group's header (decision 2) and
   nowhere else in the window; there they name a kind, not a state, and every one is paired with its own icon and its verb ("Read",
   "Searched", "Edited", "Ran"), so colour never carries the meaning alone. This is an exception to ADR-0102 decision 2 and to "colour is
   reserved for state", scoped to these two places; outside them amber still means only "needs you" and blue and green still mean working
   and finished.
2. **The step strip.** Under a group's header, one segment per step in the group's order, tinted by that step's kind colour, red for a
   failed step. It is decoration that repeats what the rows say (it is `aria-hidden`); the header's words ("9 steps", "1 failed", the
   kinds) carry the meaning. On a narrow screen the strip is as wide as its segments need, never wider than the header.
3. **The failed output's edge.** A failed call's output, shown open under its row, sits in a box with the danger tint as its background
   and a 2 px danger bar on its leading edge, the same bar the diff gives a deleted line. It is content (what the program printed), not
   chrome, which is the reason the diff's bar is allowed; this is an exception to ADR-0102 decision 4 for that box only.
4. **Tokens.** The four kind colours are new tokens `--kind-read`, `--kind-search`, `--kind-edit` and `--kind-run`, fixed per light and
   dark like `--diff-removed` (a theme cannot set them), each with a derived soft tint for the chip's background. The icon on its chip
   reaches 3:1 and any text on a kind tint 4.5:1 on every built-in surface, checked by the existing contrast test from the real tokens
   (ADR-0102 decision 6).

## Consequences

- `docs/ux/visual-language.md` names the kind colours as a second content exception beside the diff colours, with their scope, and the
  failed output's bar beside the diff's; `docs/ux/main-window.md` describes the new step group. ADR-0102 stays Accepted: this ADR only
  carves out the step group.
- A person sees amber, blue and green in a chat log that do not mean "needs you", working or finished. The words and icons next to them,
  and the fact that the colours never leave the step group, are what keep that readable; if users mistake an amber edit for something
  that needs them, the edit colour is the first thing to change (decision 1 can move it to another hue without touching the rest).
- An older node's conversation (no per-call status) is drawn in the same card; its steps have kind colours but never red.
- What the reference does not show keeps today's meaning: a call that waits for the person keeps the needs-you amber of its group's
  flag (the group's border and words, never the step's icon, so the two ambers do not meet on one row), a stopped call keeps its still
  square, a running call its spinner, and the deleted file a delete step names stays red in the Files changed card as ADR-0102 says.
- Screens in both themes and at phone width are taken for the change (ADR-0024).

## Alternatives considered

- **Keep to ADR-0102** (offered to the maintainer and not chosen): the same layout with neutral round icons, the strip coloured by each
  step's status (green done, blue running, red failed, grey waiting) and the failed output in a red tint with a hairline border and no bar.
  No exception needed, but it is not the look the maintainer asked for.
- **Kind colours from hues that mean nothing else** (teal, indigo, rose): no clash with the state colours, but again not the requested
  look, and three more colours to keep apart from the accent and the themes.

## Amendment A (2026-12-28, t-16001): a step is one line with a bar

Status: Accepted (the maintainer, 2026-12-28, relayed by agent-305: "konuşma evet", on the drawings c1 to c10 of the conversation's new
look; this is what drawing c6 shows of a step group). Drafted by agent-36. The text above stays as the rule before this amendment.

1. **A bar in place of the round icon.** A step is one line that starts with a thin bar in its kind's colour, the failed step's in the
   danger red. The step group itself is one line too, with the same bars in a row, one per step, in place of the card's header and the
   strip under it. This replaces the round chip and the strip of decisions 1 and 2; the colours, their tokens and where they may appear
   stay as decided.
2. **The verb in words.** Every step says what it did in words ("Read", "Edited", "Ran", "Searched") beside its bar, so a colour never
   carries the meaning alone. The bars are `aria-hidden`.
3. **The tint and the red word in place of the red bar.** What a failed call printed stands on the danger tint, with no bar on its edge:
   decision 3's exception to ADR-0102 decision 4 is no longer used. The step's line says "failed" in red, and its group's line counts the
   failed ones in red words. A failure is never told by colour alone: the word stays.

**Contrast.** Every kind's bar reaches 3:1 on every surface of every built-in theme, held by `kitContrast.test.ts` from the real tokens; the
colours are the ones measured before. The rule for an icon on its own tint goes with the icon.
