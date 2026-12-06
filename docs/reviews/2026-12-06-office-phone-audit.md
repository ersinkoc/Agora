# The Office on a phone and on touch (t-3145)

agent-197, 2026-12-06, at main 82c474cea and later. The card's questions: can a person on a phone (390 and 360 px, touch, both
themes) see who needs them, answer a request, and read what agents wrote to each other (Traffic)? The fixture is
`scripts/screenshots-office-states.mjs` (four machines, one offline; four requests; a board) plus two ACP agents that send each
other three messages. Every tap below is a real tap (Playwright `tap()` in a context with `hasTouch` and `isMobile`, at device scale
2), with no forced clicks. A target counts as tappable only when the point at its centre hits it.

## Setups

The phone never shows the Office. Below 700 px wide (`PHONE_QUERY`, `apps/web/src/phone/nav.ts`) the window is the phone layout
of ADR-0067 rung 2 ([phone.md](../ux/phone.md)), one column. `HeaderLinks` hides **Map and 3D Office** there on purpose, and
`headerLinks.test.tsx` pins it. So three setups were audited, kept apart below:

- **(a) The phone as shipped**, at 390×844 and 360×780.
- **(b) The Office's narrow layout**, at 390 and 360 px. This is the stacked layout (stage over rail) that the Office uses in any stage
  under 40rem: a narrow Map pane on a desktop, or the window if the phone layout were off. To reach it at phone widths, `matchMedia`
  was overridden for the exact `PHONE_QUERY` string only. No shipped phone path shows this; a narrow desktop pane does.
- **(c) A touch tablet in portrait**, 768×1024. The full window shows here, so the Office is reachable today.

## (a) The phone as shipped

- **Who needs me:** yes. Home leads with the stat tiles and **Needs you 4**, each request whole
  ([home](../ux/screens/office-audit/2026-12-06-t3145-phone-home-dark.png)). The dock at the bottom keeps one request in reach. There
  is no horizontal overflow, and no target is under 44 px at either width.
- **Answer:** yes. After the dwell, a tap on the dock's **Allow** answered the request: the list went from 5 to 4, in about 2.6 s with
  the dwell, at both widths.
- **Traffic:** the phone's stand-in is **Tools → Team chat**: what agents wrote to each other, newest first, with sender, recipient,
  age and text ([team chat](../ux/screens/office-audit/2026-12-06-t3145-phone-teamchat-dark.png)). It has no Office-style "where it
  went" (machine → machine), and no count of what is new.

Nothing here needed a fix. An Office on the phone is a product decision, so it is on the
[decisions page](../backlog/decisions.md), not built (see "For the maintainer").

## (c) Touch tablet, 768×1024

Found and fixed:

1. **"Just now" ran past the rail.** In a rail of 231 px, a message row's one-line route set the width of `.office-list`'s implicit
   grid column (my own t-3114 change). Fixed in cdffc4f9e (`minmax(0, 1fr)`)
   ([before](../ux/screens/office-audit/2026-12-06-t3145-tablet-campus-before-dark.png)).
2. **Mouse words on a touch screen.** The hint said "Click to inspect · … Scroll or pinch to zoom". A coarse pointer now reads "Tap to
   inspect · Drag to orbit · Pinch to zoom", in en and tr (cdffc4f9e).
3. **Small targets.** These were under 44 px on touch: the legend's summary (18 px tall), the Labels select (32 px; its base rule came
   later and won), and the "+N" tag (32 px wide). All are 44 px now (cdffc4f9e). No target in the Office is under 44 px on campus,
   Traffic, a floor or a close-up.
4. **Names folded over three lines** in Needs you beside Answer. Below 16rem the rail now puts Answer under the row, full width;
   rows are 46 px (13d2a267b) ([after](../ux/screens/office-audit/2026-12-06-t3145-tablet-campus-after-dark.png),
   [light](../ux/screens/office-audit/2026-12-06-t3145-tablet-campus-after-light.png)).
5. **The window's "N things need you" banner covered the rail's last rows.** It is fixed over the rail's corner. While it shows, the
   rail now has room under its last row; scrolled to the end, that row is tappable (13d2a267b).

Checked and fine: Campus's Answer opens the card, and Allow is in view and tappable. A one-finger drag on the canvas orbits and
never scrolls the page.

## (b) The narrow layout, 390 and 360 px

Found and fixed:

6. **Campus tags piled up at the top of the stage**, over each other and under the title card; the laptop tag was under its own
   "2 agents need you" chip and could not be tapped
   ([before](../ux/screens/office-audit/2026-12-06-t3145-narrow-campus-before-light.png)). Below a 28rem stage, campus tags now draw
   compact: a building's name and counts; "need you" as its mark and count, with the words kept as its name. The campus fit also keeps
   96 px above the roofs on a short canvas (5990378eb)
   ([after](../ux/screens/office-audit/2026-12-06-t3145-narrow-campus-after-dark.png),
   [light](../ux/screens/office-audit/2026-12-06-t3145-narrow-campus-after-light.png)).
   Seven tags, pairs that overlap and whether laptop is tappable: 390×490 went from 10/no to 1/yes; 360×451 from 11/no to 1/no.
   The tablet stage (536×971) and the desktop (1136×847) stayed at 0/yes.

Then fixed (t-3145, three items that had been left open):

7. **At 360 the furthest building's tag was still under the title card.** The Office now measures what covers the canvas on a narrow
   stage (the title card with the breadcrumb at the top, the hint and controls at the bottom) and gives it to the scene as insets
   (`OfficeScene.setInsets`). The campus fit keeps that room free, and `placeLabels` holds a tag below the top inset. A tag held there
   goes beside the one it would cover, or under it, never over it. The title card is one line on a narrow stage, and its legend is a
   44 px "?". Seven tags, overlapping pairs, tags under the title and whether laptop is tappable: 390×490 went from 1/3/yes to 0/0/yes;
   360×451 from 1/4/no to 0/0/yes. The tablet stage (536×971) and the desktop (1136×847) stayed at 0/0/yes. Insets are 0 there, so
   nothing moves
   ([dark](../ux/screens/office-audit/2026-12-06-t3145-narrow-campus-inset-dark.png),
   [light](../ux/screens/office-audit/2026-12-06-t3145-narrow-campus-inset-light.png)).
8. **The narrow stage's bottom was all controls.** Below a 28rem stage the four camera buttons are one View menu (Reset camera, Top
   view or Perspective, Full screen, Pause or Play motion). A tap on an item runs it and closes the menu
   ([menu](../ux/screens/office-audit/2026-12-06-t3145-narrow-view-menu-light.png)).
9. **The floor's breadcrumb on touch.** The title card and the breadcrumb are now one bar at the top. Below a 36rem stage the breadcrumb
   is its own row under the card, not over its edge
   ([tablet](../ux/screens/office-audit/2026-12-06-t3145-tablet-floor-light.png),
   [narrow](../ux/screens/office-audit/2026-12-06-t3145-narrow-floor-dark.png),
   [light](../ux/screens/office-audit/2026-12-06-t3145-narrow-floor-light.png)).
10. **A full floor's lowest tags reached over the narrow stage's controls.** At 360 only 222 px are left between the bars, too little
    for four names, the "+N" and the board's tag. A narrow stage now labels the busiest two (the Labels control says "Busiest 2"), and
    keeps every tag above the controls. "+N" goes under the lowest name where that is free, else beside it. Tags, overlapping pairs and
    tags over the controls: 360×451 went from 6/1/3 to 4/0/0 in perspective and from 6/0/2 to 4/0/0 in Top view; 390×490 from 6/0/1
    to 4/0/0. The tablet (536×971) and the desktop (1136×847) keep six tags, with no overlap, in both themes.

11. **The window's "N things need you" banner covered the first Answer** on a 360 × 780 window as the Office opened. The stacked list
    starts at the fold, and so does the banner (at 640 px tall the whole list starts below it). The banner was a third copy of what that
    list shows. The window already hides it while a Needs you list is on screen; the Office's list now counts as one. It names what it
    draws (each row's agent and the requests drawn for it, not the rows past "Show more"), and only while it is in view
    (`needsPanel.show(keys)`). Anything no list shows keeps the banner: another project's request while one project is chosen, or a
    machine asking to join. At 780, 740 and 640 px tall, Campus shows no banner and the first Answer is free; Traffic and a chosen
    project bring it back
    ([after](../ux/screens/office-audit/2026-12-06-t3145-narrow-needs-no-banner-dark.png)).

## For the maintainer

Should the phone get the Office? The phone layout leaves it out by design today. If it should come, the choices are:

- (a) **read-only**: the campus, the floors and Traffic, with no Answer;
- (b) **Answer hands off** to the phone's own agent screen and its dock, which already answer with the phone's guard;
- (c) **the full request card** in the Office.

(c) adds a second answer surface beside the phone dock, so it is a risky change (T44, an independent review, a threat-model line).
Recommendation: (b). The phone already answers well (above), and the Office would add "where" and "who works", not a second way to say
yes.

Decided (the maintainer, 2026-12-06, 5e4663ed5): (b). Built: Tools → **3D Office** (`#/office`) opens the Office's narrow layout as a
phone screen, and its Answer opens the agent's own screen ([phone.md](../ux/phone.md)). At 390 × 844 and 360 × 780, in both themes,
real taps: nothing runs past the screen's width, every target is at least 44 px, a Needs you row's Answer and a close-up's Answer each
open `#/agent/<id>` with the bar's Allow and Deny, and Back returns to the Office. A close-up's Answer sits below the fold, under
Places, at 360 × 780: Office round 4 looks at it.
