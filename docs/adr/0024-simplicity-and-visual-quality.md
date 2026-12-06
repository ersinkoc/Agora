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

## Amendment A (Proposed, 2026-12-07, t-3703): one shell of places

Status: Proposed. Drafted by agent-199 for agent-191, who takes it to the maintainer. Nothing is built on it before the maintainer's
word; the build pushes after the 0.3.58 tag.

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
