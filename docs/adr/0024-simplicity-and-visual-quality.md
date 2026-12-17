# 0024. Simplicity and visual quality are requirements
Status: Accepted
Date: 2026-11-07

## Context
The product must be visually striking and must never feel complicated, even though it manages many machines,
projects, agents, and clients. Without explicit rules, every feature adds a panel, a setting, and a term.

## Decision
- Progressive disclosure in three layers (Glance, Focus, Deep) as defined in `ux/visual-language.md`.
- A user-facing vocabulary separate from engineering terms; internal terms never appear in the UI.
- A complexity budget (one primary action per screen, two side panels, two navigation levels, justified settings).
- A token-based design system shared by web, desktop, and TUI, with a component gallery and visual regression tests.
- Measurable goals: time to first agent ≤ 60 s, first-glance test ≤ 5 s, usability sessions per phase.

## Consequences
- Features that cannot fit the budget must be redesigned or placed in the Deep layer.
- UI work starts from tokens and components, not from individual screens.
- Brand identity is commissioned from a human designer.

## Amendment A (2026-12-07, t-3703): one shell of places

Status: Accepted (the maintainer, 2026-12-07, through agent-191: "ADR-0024 A evet"). Drafted by agent-199. The build pushes after the
0.3.58 tag, one place per slice.

**Why.** The maintainer (2026-12-07): even an experienced developer spends too long finding where things are, so findability comes
first. The [UI polish audit](../reviews/2026-12-07-ui-polish-audit.md) and agent-192's [navigation
map](../reviews/2026-12-07-ui-navigation-map.md) found a request shown in up to six places at once, Usage and plan limits in two
places under two names, the board three steps away behind an icon, and Settings as one endless page. The maintainer chose the layout:
an icon bar of places, a second area, and a main area ([mockup](../ux/mockups/2026-12-shell/index.html)).

**What changes** (in `ux/visual-language.md` and the window, once accepted):

1. **Glance and the frame.** Today Glance is "Home: attention strip + fleet of agent tiles. Nothing else." Every place now has the
   same frame: an icon bar of places with labels and counts (Home, Needs you, Agents, Board, Team chat, Changes, Usage, Machines,
   Office, and Settings at the foot), a second area whose content depends on the place, and the main area showing what is chosen
   there. Home's main area is still the first request and the agents; the icon bar and the second area sit beside it.
2. **One home for a request.** Today the attention strip lists everything that needs you, and the same request also shows in the right
   rail, the agent list's group, the status line and Home's tile. Now the Needs you place holds the requests (the one that runs out
   first on top); Home shows the first one as a card with "N more in Needs you"; every other surface shows a count or a dot only. The
   phone keeps its dock.
3. **The right rail and the right-side panels go.** What they held becomes places: Needs you, Changes, Board (today's Projects), Team
   chat (today's Messages) and Usage. The icon bar is a bar, not a panel; the second area is the one side area; the main area may
   still split into panes (Agents).
4. **Hub and Standby are visible** (the maintainer's wish). Today the vocabulary hides the hub ("(invisible; 'Your Agora')"). The
   Machines place now gives each machine a role: **Hub** on the machine that runs it (listed first, with its record and its standby's
   state), **Standby** ("takes over if the hub stops"), and **Machine** on the others. "Your Agora" stays the name of the whole; "Hub"
   and "Standby" appear as these role words only, and the glossary and the vocabulary table get them.
5. **Machines is a place.** Today "Machines are a filter, not a level". Machines becomes a place of the icon bar: one row per machine
   with its details and what runs there. Navigation stays two levels (place → machine); elsewhere a machine stays a filter and one of
   the Agents place's groupings.
6. **The header and the status bar** ([spec](../reviews/2026-12-07-settings-regroup.md), sections 3 and 4). The header holds the
   product mark, a breadcrumb (place › choice › item), search and commands, the connection only while it is not live, and Lock. The
   status bar shows live facts only, each opening its place, and no count the icon bar shows. "N agents" and "N need you" leave it.
   [ADR-0114](0114-community-plugins-run-sandboxed-and-ask-for-what-they-see.md) C3 names them among the window's own items; its rule
   is unchanged: the window's items come first, and the plugin segments (at most three) are cut first.

**What it keeps:**

- Glance, Focus and Deep: the icon bar and Home are Glance, a place's main area is Focus, and Settings sections and dialogs are Deep.
- Two levels of navigation (place → item) and one primary action per screen.
- At most two side areas, the UI vocabulary (with the two role words added), the token design system and one kit, and the measurable
  goals. The first-glance test now reads the Needs you count and Home's card.
- "Every setting must justify itself". Settings becomes short sections, and two settings go because their defaults work
  ([regroup](../reviews/2026-12-07-settings-regroup.md), approved by agent-191).

**Decided with it** (agent-191, 2026-12-07, on the maintainer's "use SVG, animation and icon sets"):

- One line icon set, Lucide (ISC), vendored as path data for the icons used.
- Motion tokens (120, 200 and 320 ms, one standard and one emphasis easing), used only with a purpose, and off under reduced motion.
  Never in the terminal or a hot path, and nothing delays input ([ADR-0022](0022-performance-budgets.md)).
- Theme-aware SVG illustrations for the empty, first-run and offline states.

**Consequences once accepted:**

- `ux/visual-language.md` changes its Glance row, the Hub row of the vocabulary, and the budget's side-panel and machines lines.
- `ux/main-window.md` describes the shell, the visual baselines move, and the old `#/device/<section>` addresses keep landing.
- The phone keeps its bottom bar: Home, Needs you, Agents, Board, More.
- Build order, after the tag, one place per slice: the shell, the icon swap and the motion tokens (agent-192), then Usage and Settings
  (agent-199), Machines and the other pages and dialogs (agent-197).

## Amendment B (2026-12-17, t-10263): one visual language, calmer surfaces and purposeful motion

Status: Accepted (the maintainer, 2026-12-17: "onaylıyorum devam et", on the direction canvas with decisions K1–K6). Drafted by
agent-272. Mockup shots: [mockups/2026-12-makeover](../ux/mockups/2026-12-makeover/README.md).

**Why.** The maintainer finds the whole window rough and inconsistent, and asked for the visual polish and motion other agent
workspaces have. The audit of 2026-12-17 found the causes in the system, not in single screens:

- **No UI font is shipped.** The tokens name Inter Variable, but no `@font-face` and no font file is in the web bundle, so the window
  falls back to the system font and looks different on every OS (Noto Sans on Linux, Segoe UI on Windows, SF on macOS).
- **Boxes in boxes.** Surfaces are plain neutrals with no relation to the accent, so separation is done with solid borders: a group card
  holds row cards, a board column box holds card boxes, a settings box holds ruled rows.
- **A coloured state pill on every tile.** On Home all ten tiles carry one, so the agent that needs the person does not stand out.
- **Motion has no shared vocabulary.** Two token sets (`--motion-*`, `--duration-*`), 43 hard-coded Tailwind `duration-*` classes
  against 12 uses of a token, and no shared press, enter, selection or arrival motion.

**Decisions.**

1. **The window ships its font (K1).** Inter Variable (SIL OFL 1.1), roman, Latin and Latin Extended subsets, as woff2 in the web
   bundle; no network fetch. The monospace stack and the terminal's own font settings do not change. The bundle budgets in
   `docs/design/performance.md` rise by the font's size in the commit that adds it.
2. **Neutrals lean toward the accent; borders become hairlines (K3).** Dark and Light take a surface ramp tinted toward the accent's
   hue (dark `#0b0b10`, `#13131b`, `#1a1a24`, border `#242432`; light `#f6f6f9`, `#ffffff`, `#f0f0f5`, border `#e1e1ea`, 1.2:1 on
   its surface as the terminal client's pane lines need; the raised surface stays derived from them), and borders become faint
   hairlines of that hue (a theme's `border` stays one colour, so a theme file and the contrast table read it as before). No card
   sits inside a card: rows and groups inside a surface separate by tone and spacing.
   High contrast keeps solid borders. The contrast thresholds and their tests do not change.
3. **One motion vocabulary (K2), replacing Amendment A's motion tokens.** Durations 120, 200 and 320 ms and an enter duration of
   420 ms; easings standard `cubic-bezier(.2,0,0,1)`, out `cubic-bezier(.16,1,.3,1)` and spring `cubic-bezier(.34,1.4,.5,1)`, the spring
   only for a press and a selection. Nine named motions: **enter** (an 8 px rise with a fade, staggered 30 ms for at most 8 items),
   **press** (scale .96 and back on the spring), **selection slide** (the chosen mark of the rail, tabs and segmented controls moves to
   its new place), **switch** (the thumb on the spring), **arrival** (a new request rises in once with an amber tint that fades),
   **count tick** (a changed number settles in from above), **finished settle** (the ring fills and the check draws, once),
   **state rings** (below) and **toast** (rises from its corner). Only `transform` and `opacity` animate; the one exception is the
   finished ring's fill and the check's stroke, at most 40 px and once. Colour changes on hover (≤ 120 ms) are not motion. Only today's
   loops stay, one per state that is live: working (its turning arc, or its dot's breathing where no ring is drawn) and needs you (its
   ring's or dot's gentle pulse), and a loading placeholder's slow pulse. Never in the terminal or a hot path, nothing delays input
   (ADR-0022), and everything is still under reduced motion.
4. **State lives on the avatar ring (K4).** The `StateRing` of the pane's head card goes on every agent avatar 24 px or larger (tiles,
   rows, the sidebar's request cards). A filled pill is kept only for **Needs you** and **Failed**; Working, Finished, Idle and Stopped
   show their ring and their coloured word without a fill. Colour + shape + motion + text stays the rule.
5. **The right sidebar starts as its rail when it has nothing new (K5).** It keeps its tabs (t-3974). Only the default changes: on a
   place where it would only say "Nothing else waits" (Home with one request) it starts closed, as its 44 px rail with the counts. A
   person's choice per place (t-4267) always wins; below 1280 px nothing changes.
6. **Home groups its agents by state (K6).** Requests stay cards at the top; the tiles follow under three headings in the UI
   vocabulary: **Working**, **Finished or failed**, **Stopped or idle**. The phone's Home uses the same groups.

**What it keeps.** ADR-0102 whole: one danger red, no stripes, amber only for "needs you" (and the quota sign), and one elevation
(a raised dark surface may carry a 1 px inner top highlight, part of that surface, not a second elevation). The UI vocabulary, the
tokens-only rule, the kit, the complexity budget and Amendment A's shell.

**Consequences.**

- `ux/visual-language.md` changes its state language, typography, radius and depth, and motion lines; `ux/main-window.md` and
  `ux/shell-chrome.md` change with the slices that build Home's groups and the sidebar default.
- Every visual baseline moves; `themes/tokens.ts` stays equal to `tokens.css`; the theme editor's contrast table follows.
- Build order, each slice pushed with shots of both themes at 1440, 1024 and phone width: S1 the font, the ramp, the hairlines and the
  one motion token set; S2 the kit (press, card, row, avatar with its ring, segmented slide, switch, pill dose, the gallery); S3 the
  shell (rail slide, top bar, status bar, sidebar default); S4 one page skeleton (one page header, one filter field, no uppercase
  labels); S5 the places, one per push (Home's groups first); S6 the phone; S7 the desktop shells checked in WebView2 and WebKit.
