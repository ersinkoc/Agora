# Proposal: richer agent cards, and a card that turns over to its actions (t-11470)

Status: **Proposed**, design first. The request (the maintainer, 2026-12-19): in the left menu's agent lists, take the card themes much
further, and maybe a flip: turn a card over to a back side where actions can be done. Nothing here is built. Readers: the leader, the
design reader (agent-272), then the maintainer. Sheets (both themes, 1440 and 390):
[shapes](mockups/2026-12-agent-cards/shapes-dark-1440.png) ([light](mockups/2026-12-agent-cards/shapes-light-1440.png),
[390 dark](mockups/2026-12-agent-cards/shapes-dark-390.png), [390 light](mockups/2026-12-agent-cards/shapes-light-390.png)) and the
[flip](mockups/2026-12-agent-cards/flip-dark-1440.png) ([light](mockups/2026-12-agent-cards/flip-light-1440.png),
[390 dark](mockups/2026-12-agent-cards/flip-dark-390.png), [390 light](mockups/2026-12-agent-cards/flip-light-390.png)).

## 1. What a card is today (audit)

- **A card is data.** `components/cardLayouts.ts`: a `Layout` is `frame` (plain, stripe, panel, ledger, ticket), `fill` (base, raised,
  tinted, status), `rail` (off, number, role, kind, state), `logo` (none, small, large, end), `spacing` (normal, tight, roomy), a
  `featured` field and up to six `lines` of fields. There are about 70 fields (name, number, role, model, context, state, time, doing,
  project, machine, branch, files, tokens, mail, task, claims, held, remaining, ...) and 40 presets. A person picks a design per state
  (`byState`), per agent, project or machine (`targets`), or one for all; designs are exported and imported as files (128 KiB, 100 cards).
  The editor is `components/CardThemes.tsx` (Settings, Appearance, Agent card designs).
- **One face renders them.** `CardFace` draws the same card in the Agents list, Home's tiles and the editor's preview; the CSS is
  `components/cardThemes.css` and uses tokens only (`--signal` from the state, `--paper` from the fill).
- **A theme reaches a card only through colour and shape tokens.** ADR-0113's theme file (`agora-theme: 2`) can set the `cards` region
  (surface, text, line), `radius-*`, `density` (normal, compact, roomy), `state-display`, `shadow` and `motion`. It cannot say what a card
  looks like (its frame, fill, rail, how the agent's own colour reaches it). Those are the person's card design, and no theme can carry a
  suggestion of one.
- **The agent's colour barely shows.** An agent has an assigned colour (`--agent-*`, never a state). It paints the avatar and the name;
  no frame or fill uses it (amber is reserved for Needs you, tokens.css).
- **Actions are in three places.** A card's hover chip: Rename and ⋯ (Copy last reply, Card design for this agent, Mute sounds, Close
  agent: `CloseAgentMenu`). A right click or Shift+F10 menu: Open, Open in new pane, Rename, Copy last reply, the leader's action, Resume
  or Start again, Close agent, Show on board, Show machine (`agentMenu.tsx`). And the pane header and the palette. Two menus on one row
  already overlap (Rename, Copy last reply, Close are in both). Prompt, Give a task, Open preview, Stop and Restart (ADR-0060 C),
  Move to and Colour have no place on the row at all.

## 2. Themes: what to add

All on design tokens, both themes, en and tr, no new dependency. Three things are added; nothing is removed, and every existing design
keeps drawing exactly as today.

1. **New frames and a fill that use the agent's colour** (sheet 1). `aura` (the agent colour tints the start of the card, with a thin
   border in it), `ring` (the avatar wears the state ring; a working agent's ring breathes), `tab` (a top edge in the agent colour),
   `pill` (a rounded one-line card), `glass` (a subtle top light with the shadow token; **no** `backdrop-filter`, so a long list pays
   nothing). The new fill `agent` is the tint behind `aura`. Amber stays Needs you's: an agent whose colour is amber shows it on its avatar
   only, never on a frame edge, a fill or the ring (the existing rule, kept by a test as `design/amberOnlyNeedsYou.test.ts` does).
2. **Density as its own setting**: `compact` (one line: avatar, name, number, state mark; for 40 or more agents), `comfortable`
   (today), `rich` (up to three lines with a 60 second activity sparkline, CPU and memory when ADR-0197's `agent.resources.v1` is
   offered, the context meter and the unread count). `rich` is for the few agents a person watches, so it is chosen per card design
   (per agent or per state), not as a global. Today's `spacing` (tight, normal, roomy) stays and still applies within a density.
3. **A theme may carry a card look.** The theme file's next version (ADR-0113 amendment, Proposed with this) gets one optional `cards`
   block: `frame`, `fill`, `rail` and `density` from the closed lists above, plus `agent-colour` (`off`, `avatar`, `frame`). It is a
   default: a person's own card design wins, and with none picked the theme's look shows. Values outside the lists refuse the file, as
   today; the whole-file refusals (no `url(`, 256 KiB, contrast 4.5:1 for text and 3:1 for states) stand, and a theme still cannot name
   anything that needs the person. `motion: reduced` or `off` stops the ring's breathing and the flip's turn.

Motion on cards (all under `prefers-reduced-motion` and the theme's `motion`): the working ring breathes (opacity only, 2 s), a state
change cross-fades its colour in 160 ms. Nothing animates `box-shadow` or layout.

**Performance** (ADR-0022, `docs/design/performance.md`): a card is a few elements. The new frames are plain borders, gradients and
box-shadow on elements that already exist. No `backdrop-filter`, no `will-change`, no filters, and the sparkline is 8 small `i`
elements per rich card only (or one `<canvas>` if the budget test says so). A list of 100 cards must still render in the existing
budget: a benchmark number goes in the commit that adds `rich`.

## 3. The flip (sheet 2)

**What it is.** A card's back is the one place for an agent's quick actions. The face's ⋯ becomes the flip control ("More", ↺ when open).
A right click, Shift+F10, the context-menu key and a long press on a phone turn the card over too, so there is no second menu to learn.

**The back holds** (a closed list; an action the window cannot do is left out, as `AgentMenuActions` does today):
- Do: Prompt, Open in new pane, Give a task, Open preview, Stop (asks first), Restart (ADR-0060 C, only for an agent a person stopped).
- Organise: Rename, Colour, Move to (another project), Copy id, Copy last reply.
- Facts (read-only, a few lines): context used, branch and files changed, tokens, CPU and memory (ADR-0197, when offered), recent files.
- Close agent (asks first, danger tone) and Card design for this agent.

**How it turns.**
- Pointer: ⋯/↺, right click or long press. Keyboard: Enter or Space on the control, Shift+F10 on the card; Esc or the ↺ turns it back.
- **One card is flipped at a time.** Flipping another turns the first back. A flipped card turns back when the list scrolls it away.
- Focus moves to the back's first action and, on turning back, returns to the same card's control (not the top of the list).
- The back is built when first opened (lazily): the list holds no hidden backs.
- **Motion:** 160 ms `rotateY` on that one card only, the face fading at 90 degrees. No other card gets a 3D transform. Under reduced motion
  or the theme's `motion: reduced|off`: a 120 ms cross-fade, no rotation.
- **Screen readers:** a disclosure, not a rotation. The control has `aria-expanded` and names its agent; the back is a labelled `group`;
  the face is `inert` while the back shows. Nothing is announced as "flipped".
- **Phone:** the back is a bottom sheet (the Amendment C pattern for details), 44 px targets, swipe down or Back closes it. No 3D.
- **Narrow lists:** the back is two columns of buttons at the card's width (about 280 px); at 240 px it is one column.

**What it replaces.** The hover chip's ⋯ menu and the right-click menu on an agent *list row* both go; they open the back instead. Rename
stays a one-click chip on hover (it is the most used) and F2. Panes' headers, Home's tiles and the Office keep the context menu (they
have no room to turn over), built from the same item list, so an action is declared once (`agentMenuItems`) and shown as a menu or as a
back. **No duplicate action places** (Amendment C): the palette keeps its commands, the board keeps Show on board; the back does not
repeat Show machine or Show on board (they are a click away in the title bar and the list's group head).

**What the flip adds over today's ⋯:** the actions people ask for most and cannot reach from the list (Prompt, Give a task, Stop, Restart,
Open preview, Move to, Colour), the facts that decide whether to act (context, CPU, branch), and one place instead of two overlapping menus.

## 4. Build order (small pushes, each with a Docker visual, e2e and axe)

1. The new frames and the `agent` fill in `cardLayouts.ts`/`cardThemes.css`, with the editor's pickers and a golden CSS test; words in
   `locales/*/web.ftl`. Amber test extended.
2. Density (`compact`, `rich` without CPU) and the per-design setting; the benchmark for a list of 100.
3. The back side as a component fed by `agentMenuItems` plus the facts; the flip control, focus, one-at-a-time, reduced motion, e2e with
   keyboard only and a screen-reader name check; the row's ⋯ and right-click menu retire on list rows. Phone sheet.
4. The theme file's `cards` block (ADR-0113 amendment Accepted first), the editor's "from the theme" state, manual and Turkish twin.
5. CPU and memory facts when ADR-0197's `agent.resources.v1` is offered; `rich`'s sparkline reads the same.

Window budget (embedded 1,800,000 now): steps 1 and 2 are CSS and a few lines; step 3 lazy-loads the back (its own chunk).

## 5. Questions for the maintainer

1. Retire the row's ⋯ and right-click menu in favour of the back (this proposal), or keep the menu and add the flip beside it?
2. Is `rich` (sparkline, CPU) wanted before ADR-0197 lands, with the facts hidden until then?
3. May a theme carry a card look (a default under the person's own design), or should card looks stay the person's alone?
4. Are `glass` and `tab` wanted at all, or keep to `aura`, `ring` and `pill`?
