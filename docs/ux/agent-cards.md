# Proposal: richer agent cards, and a card that opens to its actions (t-11470)

Status: **Proposed**, design first (revised after agent-272's read and the leader's word, 2026-12-19). The request (the maintainer, 2026-12-19):
in the left menu's agent lists, take the card themes much further, and maybe a flip: turn a card over to a back side where actions can be
done. The flip stays the default, being his own idea; the design reader's in-place opening is shown as the alternative (section 3), and
`glass` and `tab` stay in the sheet as an open question. Nothing here is built. Readers: the leader, the design reader
(agent-272), then the maintainer. Sheets (both themes, 1440 and 390):
[shapes](mockups/2026-12-agent-cards/shapes-dark-1440.png) ([light](mockups/2026-12-agent-cards/shapes-light-1440.png),
[390 dark](mockups/2026-12-agent-cards/shapes-dark-390.png), [390 light](mockups/2026-12-agent-cards/shapes-light-390.png)) and the
[flip](mockups/2026-12-agent-cards/flip-dark-1440.png) ([light](mockups/2026-12-agent-cards/flip-light-1440.png),
[390 dark](mockups/2026-12-agent-cards/flip-dark-390.png), [390 light](mockups/2026-12-agent-cards/flip-light-390.png)).

## 1. What a card is today (audit)

- **A card is data.** `components/cardLayouts.ts`: a `Layout` is `frame` (plain, stripe, panel, ledger, ticket, aura, ring), `fill` (base, raised,
  tinted, status, agent-colour), `density` (comfortable, compact, rich; the editor says "Comfortable", "One line", "With activity"), `rail` (off, number, role, kind, state), `logo` (none, small, large, end), `spacing` (normal, tight, roomy), a
  `featured` field and up to six `lines` of fields. There are about 70 fields (name, number, role, model, context, state, time, doing,
  project, machine, branch, files, tokens, mail, task, claims, held, remaining, ...) and 40 presets. A person picks a design per state
  (`byState`), per agent, project or machine (`targets`), or one for all; designs are exported and imported as files (128 KiB, 100 cards).
  The editor is `components/CardThemes.tsx` (Settings, Appearance, Agent card designs).
- **One face renders them.** `CardFace` draws the same card in the Agents list, Home's tiles and the editor's preview; the CSS is
  `components/cardThemes.css` and uses tokens only (`--signal` from the state, `--paper` from the fill).
  A vertical state label can make the card taller, up to 12rem, then wraps. Other rails are limited to 7rem.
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

All on design tokens, both themes, en and tr, no new dependency. Nothing is removed, and every existing design keeps drawing as today.

1. **New frames and a fill that use the agent's colour** (sheet 1). `aura` (the agent colour tints the start of the card, with a thin border
   in it; this is the new fill `agent`) and `ring` (the avatar wears the state ring; a working agent's ring breathes). `compact` (a rounded
   one-line card, one name for it) is a density, below. Open question for the maintainer: `glass` (a top light and the shadow token, no
   backdrop-filter) and `tab` (a top edge in the agent colour). The design reader would drop both: `glass` reads as `panel`, and a coloured bar on
   each card is the thick decorative edge the visual language retired and reads as DetailTabs.
2. **The colour rule.** An agent's colour (`--agent-*`) is assigned, never a state. Amber is Needs you's, so an amber agent shows its
   colour on its avatar only. Rose sits next to the error hue, and beside a failed or exited state it would read as an error, so a rose agent
   shows its colour on its avatar only too. Violet, teal, slate, sky and mint may tint a frame, a fill or the ring. The frame of an amber or
   rose agent falls back to `--border`. A test like `design/amberOnlyNeedsYou.test.ts` pins the colours kept off frames.
3. **Density as its own setting**: `compact` (one line: avatar, name, number, state mark; for 40 or more agents), `comfortable` (today),
   `rich` (up to three lines with a 60 second activity sparkline, CPU and memory when ADR-0197's `agent.resources.v1` is offered, the
   context meter and the unread count). `rich` is for the few agents a person watches, so it is a card design's setting (per agent or per
   state), not a global. Today's `spacing` stays and applies within a density. The sparkline is fed from a per-card store that updates at
   most once a second, so it never re-renders the list; a test keeps 100 rich cards within the list budget.
4. **A theme carrying a card look is deferred.** ADR-0113's contract is colours and shape tokens, and a theme that sets the look of the
   person's own cards blurs who owns the design. Steps 1 to 3 are built first; then the maintainer is asked with the built thing in hand.
   No ADR-0113 amendment in this round.

Motion on cards (all under `prefers-reduced-motion` and the theme's `motion`): the working ring breathes (opacity only, 2 s), a state change
cross-fades its colour in 160 ms. Nothing animates `box-shadow` or layout except the opening of a card (section 3).

**Performance** (ADR-0022, `docs/design/performance.md`): a card is a few elements. The new frames are plain borders and gradients on
elements that already exist. No `backdrop-filter`, no `will-change`, no filters. A list of 100 cards must still render in the existing budget:
a benchmark number goes in the commit that adds `rich`.

## 3. The card's actions: the flip (default) and an in-place alternative (sheet 2)

**What it is.** A card's back is the one place for an agent's quick actions. The face's ⋯ is the **More** control (↺ when the card is turned).
A right click, Shift+F10, the context-menu key and a long press on a phone turn the card too, so there is no second menu to learn on a list row.
The user words say **More**, never "flip".

**Default: the card turns over** (the maintainer's idea): 160 ms `rotateY` on that one card, its box easing to the back's height in the same
time (the back is about ten times the face's height, so the neighbours move down). The face fades at 90 degrees; the back is built then.
**Alternative (the design reader's):** the card opens in place, a panel growing under its face by height and cross-fade, with no 3D on any
path; the reduced-motion path is then the only path. Both hold the same actions and the same focus rules; the choice is only how it moves
(question 4). The rest of this section applies to both; "the panel" means the back or the opened part.

**The back (or panel) holds** (a closed list; an action the window cannot do is left out, as `AgentMenuActions` does today):
- Do: Prompt, Open in new pane, Give a task, **Stop or Resume, never both** (Stop asks first; Resume only for an agent a person stopped or one
  that ended by itself and its machine still keeps, ADR-0060 C), Open preview (**only for an agent that has one**), Copy last reply.
- Organise: Rename, Colour, Move to (another project), Copy agent address, Card design for this agent.
- Facts, one per line: Context, Branch, Changed, Tokens, CPU (ADR-0197, when offered), Recent files.
- Close agent, last and alone, in danger tone (asks first).

**How it opens.**
- Pointer: More, right click or long press. Keyboard: Enter or Space on More, Shift+F10 on the card; Esc or More closes it.
- **One card is open at a time.** Opening another closes the first. An open card closes when the list scrolls it out of view.
- Focus moves to the first action and, on closing, returns to More of the same card.
- The panel is built when first opened (lazily): the list holds no hidden panels.
- **Motion:** flip: 160 ms `rotateY` on that one card only, no other card gets a 3D transform or `will-change`; alternative: 160 ms height and
  cross-fade. Under reduced motion or the theme's `motion: reduced|off`: a cross-fade (flip) or at once (alternative), never a rotation.
- **Screen readers:** a disclosure, not a rotation: More has `aria-expanded` and names its agent; the back or panel is a labelled `group`.
  With the flip the face is `inert` while the back shows; the alternative hides nothing. Nothing is announced as "flipped".
- **Phone:** the same list opens as a bottom sheet (the Amendment C pattern for details), 44 px targets, swipe down or Back closes it.
- **Narrow lists:** two columns of buttons at the card's width (about 280 px); at 240 px one column.
- **Build notes (design read):** an action whose label does not fit its column takes the full row (span 2) rather than wrapping to two lines.
  One control, one glyph and one name whichever way the card moves: More / Less, with `aria-expanded`.

**Built first (step 3a, the desktop list).** More (a chevron, name "More for {agent}", `aria-expanded`) sits in the card's hover chip beside Rename and ⋯. It turns the card in place (`rotateY`, 160 ms on that one card; at once under reduced motion or the Motion setting) to the back: the menu's own items without Show on board and Show machine, Close agent last and alone, and the facts the agent has (Context, Branch, Changed, Tokens). One back is open at a time; it closes on Escape, on Less, on pressing an action, when its agent goes and when the list scrolls it out of view; focus lands on the first action and returns to More. It also holds what the hover ⋯ holds besides (Choose card design, a session's title), before Close agent. **Give a task** (step 3b-2): where the window can give tasks and the agent's project has open tasks the agent may take, the back has a Give a task menu of up to 12 of them; a pick opens the ordinary Give dialog at its confirmation for this agent (Back goes to the picker). Prompt is Open. Stop (a turn) stays in the composer; Close agent ends the agent and is on the back. The maintainer deferred Open preview, Move to another project and Colour on the back (t-11470). Preview remains available from the phone’s agent tool row and More. **Phone (step 3c, the maintainer's yes of 2026-12-20, "önerilerine evet").** The phone's Agents rows keep only More (44 px; Rename, ⋯ and the other hover actions stay out of a touch row, as in t-4361). It opens the same actions as a bottom sheet over the list (`AgentSheet`, a labelled dialog): the card's back, the Give a task menu inside it (which is itself a phone sheet), 44 px actions, a tap outside or Escape or Less closes it and focus returns to More. Swipe down and the phone's Back closing it are not built. Still to come: swipe down and the phone's Back closing the sheet.

**What it replaces (revised: nothing is removed).** The maintainer's rule of 2026-12-20 (t-11613) is that no slice removes or hides anything until he has read the before-and-now table. So More is **added** and the hover chip's ⋯ menu and the right-click menu on a list row **stay as they are**; retiring them is a separate question for him, after he has used More. The text below describes the end state he may choose.

End state if he chooses it: the ⋯ menu and the right-click menu on an agent *list row* go; they open the panel instead. Rename stays a
one-click chip on hover (the most used) and F2. Panes' headers, Home's tiles and the Office keep the context menu (no room to open), built
from the same item list, so an action is declared once (`agentMenuItems`) and shown as a menu or as a panel. **No duplicate action places**
(Amendment C): right click and More open the same panel on a list row, which is one place; the palette keeps its commands; Show machine and
Show on board stay out of the panel (a click away in the title bar and the list's group head).

**What it adds over today's ⋯:** the actions people ask for most and cannot reach from the list (Prompt, Give a task, Stop, Resume, Open
preview, Move to, Colour), the facts that decide whether to act, and one place instead of two overlapping menus.

## 4. Build order (small pushes, each with a Docker visual, e2e and axe)

1. The frames `aura` and `ring` and the `agent` fill in `cardLayouts.ts` and `cardThemes.css`, with the editor's pickers and a golden CSS test;
   words in `locales/*/web.ftl`. The colour rule's test.
2. Density (`compact`, `rich` without CPU), the per-design setting, the per-card store for the sparkline and the benchmark for a list of 100.
3. The panel as a component fed by `agentMenuItems` plus the facts; the More control, focus, one-at-a-time, reduced motion, e2e with keyboard only
   and an accessible-name check; the row's ⋯ and right-click menu stay (nothing is removed, t-11613). Phone sheet: it closes on a tap
   outside, Escape, its close button, a swipe down from its grab or head (64 px; a shorter drag springs back, and the list below still
   scrolls) and the phone's Back (t-11990). Opening it adds one history entry on the same address, which Back takes; any other close
   takes it back off, so Back after a closed sheet leaves the page as before. An action that opens another page leaves the closed
   sheet's entry under that page: Back from the page steps over it, and Forward from the page below goes on to the page again (t-12015).
4. CPU and memory facts when ADR-0197's `agent.resources.v1` is offered; `rich`'s sparkline reads the same. Built: the `cpu` and `ram`
   fields, the Agent resources design, and the default card's `12% · 1.2 GB` (t-11669 step 4, docs/ux/agent-resources.md section 3); the
   sparkline is still to come.
5. A theme's card look: decided (b) on 2026-12-20 (section 6); built in the steps of the ADR-0113 amendment "a theme may suggest a
   card look".

Window budget (embedded 1,800,000 now): steps 1 and 2 are CSS and a few lines; step 3 lazy-loads the panel (its own chunk).

## 5. Questions for the maintainer

1. The menus stay and More is added beside them (the build default under t-11613). Later, retire the row's ⋯ and right-click menu in favour of the panel, or keep both?
2. Is `rich` (sparkline, CPU) wanted before ADR-0197 lands, with the facts hidden until then?
3. Are `aura` and `ring` the right two new frames, with `compact` as a density? Are `glass` and `tab` wanted?
4. Should a card turn over (the default, 3D on the one card) or open in place (the design reader's alternative)?

## 6. Step 5: may a theme carry a card look? (sheet for the maintainer, agent-272, 2026-12-20)

Steps 1 to 4 are on main: frames `aura` and `ring` with the `agent-colour` fill (0972053ea), densities (d68e2e837), the back side and More
(83cbc7de3, 55867c1a3), Give a task (d006e8316), the phone sheet (ab2233d3f, 821c01c15), and CPU/RAM on cards (7a4150074, 2a4bbc9a3). What
is left is whether a theme may say how cards look, beyond its colours.

**What a theme reaches today (ADR-0113, `themes/look.ts`).** The `cards` region's surface, text and line colours; `radius-*`; the window's
density (compact, normal, roomy); how a state is shown (dot, symbol, word); shadow strength; motion; fonts. It never reaches the card's
frame, fill, rail, logo, density or lines: those are the person's card design (`cardLayouts.ts`).

**Three answers.**

- **(a) Keep it as it is.** A theme colours cards; their shape stays the person's. Nothing to build.
- **(b) Recommended: a theme may suggest a card look, from the card's own closed lists, and the person picks whether to follow it.**
  - Theme format 2 gains an optional `card` block whose every value is a word from the lists the card designs already use, never CSS:
    `frame` (plain, stripe, panel, ledger, ticket, aura, ring), `fill` (base, raised, tinted, status, agent-colour), `rail` (off,
    number, role, kind, state), `logo` (none, small, large, end), `density` (comfortable, compact, rich) and `spacing` (normal, tight,
    roomy). An unknown word refuses the theme whole, as today. A theme pack carries it too.
  - **No lines.** What a card says (its fields) stays the person's, so a theme can never hide a card's state, machine or project.
  - **The person decides.** Agent card designs gets one more choice, "Follow the theme". It is not the default: everyone keeps the
    design they have, and nothing on screen changes until a person picks it. A design the person set per agent, project, machine or
    state still wins over the theme's.
  - **The floor holds.** The state mark and its word, the Needs you treatment, the approval card and the focus ring are untouched. The
    colour rule stays (an amber or rose agent's colour never reaches a frame or fill). The theme's `motion` governs the working ring's
    breathing and the back side's turn.
  - **Every client.** The TUI ignores the block, visibly, in its theme list (ADR-0113 decision 4).
- **(c) A theme sets the whole card, lines included.** Not recommended: a theme could leave out the state or the machine, and who owns a
  card's content would blur.

**What (b) costs.** An ADR-0113 amendment (Proposed) for the `card` block: the theme contract changes, the schema does not (themes are
the window's data, and the hub keeps them opaque). The build is about 1 KB: the block's validation beside the other chrome lists, the
"Follow the theme" choice, and the built-in themes left without a block, so they draw as today. Gates: a golden test that a theme cannot
reach `lines`, and the Docker visual of one sample theme with a block, in both themes at 1440 and 390, plus e2e of the choice.

**Decided.** The maintainer chose (b) on 2026-12-20 ("önerilerine evet", relayed by agent-224). The ADR-0113 amendment "a theme may
suggest a card look" holds the decision and the build steps.

## 7. Group titles as cards (t-15521, built 2026-12-26)

The head of a group in the Agents list, whether it groups by machine, project, agent or state, can be a card in the group's colour. The
maintainer chose from a sketch of four looks and asked for all of them:

- **Tint** (the first suggestion): the colour, soft, under the whole head. **Card**: a raised, framed head, 44 px high, the mark on a tile.
  **Solid**: the full colour, its words in the surface's. **Line**: a coloured line under the head, and the name in the colour.
- **Off** is the head without a card (`classic` where it is kept), its mark alone in the group's colour, and stays until a person chooses.
- One look is for every grouping (Machine, Project, Agent, State), and each can have its own.
- The colour is the group's own: a machine's frame colour (chosen on its page), a project's colour (its menu), a state's own colour, and for
  a kind of agent one of the same four colours, no two alike while they last. A kind's and a state's can be changed in the dialog. What has
  no project or no kind is grey.
- **Any colour** (ADR-0113, the amendment of 2026-12-26): wherever a colour is chosen, **Custom colour…** beside the four opens the
  browser's own picker and a field for the colour's code, and a chosen colour can go back to the automatic one. The head stays readable
  whatever the colour (`themes/custom.ts`): black or white words on a solid head, and a line, an icon or a name moved towards the text's
  colour where the chosen one would be lost on the theme. A state's mark keeps its own colour.

It is chosen in the list itself: the **View** menu (section 8) has **Group titles** with Off and the four looks, the one in force marked. A
grouping with a look of its own takes that choice, else every grouping does. **Colours and more…** below them opens the window with the looks,
a look for each grouping and the colours of kinds and states; the colour window lies over it (t-17164). A choice shows at once. It is kept on this device under `fleet.groupTitles.v1`,
`{ v: 1, all, byGroup, kindColours, stateColours }` (`net/groupTitles.ts`). That is a key of its own because an older window that saves the card designs
drops fields it does not know. The Needs you, Other agents and Closed sections are no groups of a grouping and keep their heads.
`scripts/e2e-agents-list-fit.mjs` measures every look in every grouping at 220 and 288 px in both themes: nothing leaves the head, and its
words have a contrast of 4.5:1 at least.

Under the pointer a head keeps its own colour, a step towards the text's; the solid one moves away from the words written on it and takes a
thin line, so it never reads worse there (t-15591). A colour that needs other words than the surface's
brings them as `--group-ink`, and its ground under the pointer as `--group-lift`. The same script points at every head and its button, presses it and reaches
it by the keyboard, in eight themes of both layouts, and measures what is painted, and does so for five hard custom colours: yellow, white,
black, red and grey.

## 8. The list's views (t-15603, accepted 2026-12-28)

Few people found the 40 designs: behind an icon without a word, and told apart by which facts they hold, not by how they look. So the list
has **views** that differ at a glance, chosen in the list itself: the button beside the filter says "View: Card" (only "Card" under 320 px),
and its menu has each view with a picture and a line about it (`components/ViewMenu.tsx`, `components/agentFaces.tsx`).

- **Line:** the most agents on one screen. The mark with its state, the name, unread messages, and "Needs you" or the time. The rest is in the
  row's tooltip and on its back.
- **Card**, what a person has who chose nothing: the name; the state in words and since when; what the agent asks or does; model, effort,
  context and what it uses. An idle agent keeps two lines. Card says everything Classic says at the same width.
- **Detailed:** all of Card, then the board task in hand, the plan's steps, the last processor readings while it works, context and processor
  as bars with their figures (memory beside the processor's), the machine where the list does not name it already, the branch and the changed
  files. What an agent does not say has no line. The bars do not move by themselves; a context of 80 % or more has its figure
  in amber, never its bar, as in Tiles and the Table. In a narrow row the bars go and the figures stay.
- **Tiles:** side by side, for a look over all: the mark, the name, the state in words, since when and the context with its bar. One, two or
  three stand beside each other as the list is wide; a finger's screen has fewer, so ⋯ has its room.
- **Table:** no groups, one agent a line, in columns as far as the width goes: agent, state, time, context, task, model, machine, processor,
  files. A press on a head sorts by it, the highest, the newest or who needs you first (names from A), with the arrow down; a second press
  turns it, with the arrow up. What an agent does not say stands last both ways. While the
  pointer or the keyboard is in the rows the order stays, so no reading puts another agent under a press; it is made anew when they leave. Above it stand the number of agents and the counts of the
  group heads. The tabs that group the list are not shown.
  In a narrow list the state stands at the end and takes what its word needs, so the name keeps the rest; the plan limit is its percentage
  alone, with its words in the tooltip.
- **Working agents in detail:** an on/off of its own in the menu, for Line and Card: agents at work are drawn as in Detailed, the others as
  the view has them. It is not offered with a card design, which is never drawn over.
- **A design of its own**, given to one agent, project or machine, is drawn inside Card and Detailed; the list stays in the view it has. Line,
  Tiles and Table keep one shape for all. A design for all agents, or by state, shows the whole list in the designs.
- **Classic, or the person's own design by its name:** the list as the card designs draw it. **Card designs…** opens the gallery.

A view changes what a row says, never what it does: a press opens the agent, and the menu, Rename, More, the sign of an agent that runs
without asking, the plan limit and who started it stay in every view. No view has an answer to a request in it: a press opens the agent, where
the request is read before it is answered.

Helpers stand below their starter, joined by a line, within the same group. A helper in another state, project, kind or machine folder
stays under its own heading and names its starter. Tiles give each joined family a full-width block, with ordinary tiles after it.
The table keeps families together only when sorted by Agent, in either direction. Every other column keeps its strict column order:
rows are flat, name their starter, and ignore family folds. No indentation, branch or fold summary is drawn in those orders. While its pointer
or keyboard order is held, a newly arrived helper stands at the end naming its starter if joining would move an existing target; it
joins when the reading leaves. A family fold never hides a descendant that needs the person. The same row controls, personal marks,
card designs and keyboard actions remain available. Regrouping keeps focus, the open phone sheet, and pending rename text and selection.
When the old frame's waiting copy goes away as an agent resumes work, focus in its More returns to that agent's ordinary row.
`scripts/e2e-helper-families.mjs` checks the real list and captures Turkish project, machine and tile views at desktop and phone widths
in both themes; `helperFamilies.test.tsx` covers every grouping and view, filters, counts, folds and window boundaries.
`scripts/e2e-helper-group-truth.mjs` checks state/project membership and captures Turkish 1440/390 screenshots in both themes, including folds that leave helpers in other groups visible.

The choice is kept on this device under `fleet.listView.v1`, `{ v: 1, view, working, sort }` (`net/listView.ts`), a key of its own because an older window
that saves the designs drops fields it does not know. Without one, a person who chose a design, or set one for a state, an agent, a project or
a machine, keeps the list they had; all others have Card. Choosing a design shows it, choosing a view leaves the designs as they are.
