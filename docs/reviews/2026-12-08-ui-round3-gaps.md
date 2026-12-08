# UI round 3, step 1: gap audit of the built shell against the t-3703 frames (t-4232)

Date: 2026-12-08. By mac/agent-67 for agent-191. Today's shell is `main` at f08257c06, which includes t-4238 3bd37fd4d (the Agents list).
It ran on the web app's demo page (`#/demo`, built `dist`) in WebKit at 1440 and 1280 px and on the phone at 390 px, in both themes.
The frames are [index.html](../ux/mockups/2026-12-shell/index.html) with [notes-199.md](../ux/mockups/2026-12-shell/notes-199.md),
rendered in the same WebKit. Shot pairs are in [`docs/screenshots/ui-round3-2026-12-08/`](../screenshots/ui-round3-2026-12-08/):
`today-<place>-<theme>.png` (1440 px) next to `frame-<place>-dark.png`. The frames' light theme renders from the mockup page itself
(`index.html?theme=light`).

The demo page has no hub, so Settings' Security group and Team chat's composer stay out of today's shots. Those are checked in the
code (`shownSection`), not counted as gaps.

Ranked by what a person notices first. Size: S ≤ 1 h, M 1–2 h, L more (split it). Cards already on the board are marked.

## The ranked gaps

1. **The right sidebar is open on every place and repeats the request** (M). Frame: no right sidebar. A request has one home: Needs you,
   with Home's first card (notes-199 "Needs you"). Today: the sidebar opens by default with Needs you, Changes, Projects, Team chat and
   Usage. Its request card repeats the main area's card (Home, Needs you) and the status bar's "1 needs you", so the same request shows
   three times at 1440 px. It also takes 320 px from every place: Board's columns, Agents' pane and Office's map are all narrower than
   framed. Card: closed by default for a new window (keep the person's choice once they open it). The Needs you tab is left out while
   Needs you or Home is the place. Shots: `today-needs-*`, `frame-needs-dark`.
2. **The top bar's right side holds seven controls the frame does not have** (M). Frame: search, then Offline with **Retry** only while
   the link is down, then Lock. Today: Preview, Tools ▾, Layout, theme, Map, Settings and Machines, then the sidebar switch and Lock. The
   Map, Settings and Machines buttons repeat the icon bar (Office, Settings, Machines). Preview, Tools and Layout only apply to Agents'
   panes. Card: keep Lock and the link chip in the bar. Move Preview, Tools and Layout into Agents' pane head or its ⋯, and drop Map,
   Settings and Machines from the bar (the icon bar has them). The More fold (topFit.ts) then mostly goes away. Shots: every `today-*`.
3. **The phone's bottom bar is the old one** (L, split in two). Frame: Home, Needs you (count), Agents, Board, More (with the live facts,
   then Lock); Home starts with the first request and its wide **Allow**, then "2 more in Needs you" and the agents as cards. Today:
   Search, Start, Machines, Settings and Tools. Home starts with the disk warning, then five stat tiles, then the request. The same
   request also shows a second time in a dock over the list (`today-phone-*`, `frame-phone-dark`). Cards: (a) the bottom bar and More;
   (b) Home's order on the phone (the request first, one dock or one card, not both). R3-4 (t-4241) covers the desktop Home only.
4. **Board opens on a list of projects, not on the columns** (M). Frame: the second area lists the projects (12 tasks · 4 doing) with
   Show filters (agent, machine, labels) and the project's Team and Workspaces; the main area is the chosen project's columns.
   **Add task** is the one primary action. Today: the second area lists All projects and each project; the main area repeats them as
   rows with "6 tasks ›". The columns come one click later, and there is no Add task button or Show filter in the second area. Card: open
   the first project's columns (or the last chosen), and add Add task, the Show filters and Team/Workspaces to the second area. Shots:
   `today-board-*`, `frame-board-dark`.
5. **Needs you's main area is a summary card, not the request** (M). Frame: the list rows say what each wants and how long it waited.
   The main area shows the request itself (the diff, the command or the address) with **Deny**, **Allow always for this file** and
   **Allow**, and the breadcrumb names it. Today: the main area shows the same small card as Home and the sidebar (Edit src/auth.rs ·
   +12 −3, Deny, Allow). The list rows have no waited time, and the breadcrumb stops at "Needs you". Card: draw the chosen request in
   full (the request dialog's body, which exists, in place), with the waited time in each row (t-4156's timer). Shots:
   `today-needs-*`, `frame-needs-dark`.
6. **Home's stat tiles, disk warning and Group by** (M, **on the board: R3-4, t-4241**, agent-113). Five tiles repeat the status bar. The
   disk warning is a full-width card above the request; the frame has it as a line in the status bar or on Machines. The
   Machine/Project/Agent/State tabs sit on Home too. Shots: `today-home-*`, `frame-home-dark`. Add the disk warning to that card, or
   make it its own S card: one line, its words on Machines.
7. **The agent pane's head** (M, **on the board: R3-2, t-4239**, white/agent-85). Frame: one header (the agent, its machine, project and
   state; then Terminal, Conversation, Files and Changes as tabs; then Restart and Stop). Today: an editor tab strip, a place row, an
   "Agent address" row and a state row, with Terminal, Files and Changes as three icon buttons. Shots: `today-agents-*`,
   `frame-agents-dark`.
8. **3D Office at 1200–1280 px draws text over itself** (S, **on the board: R3-5, t-4242**, mine). It reproduces on the demo page at
   1280 px. Laptop's chip row prints "login-fix 1" over "2 working". A "Just now" row's title prints "c… · amber wr… · rose" with the
   arrow over the names. The building tag "One agent needs you" sits over the card's top edge. Shots: `today-office-1280-*`.

## Smaller gaps

9. **Team chat** (**R3-3, t-4240**, agent-197). Frame: rooms per project (Everyone · shop-api, 8 new), then each agent or task
   conversation; the main area has a header (the room, "5 agents and you") and the composer with To ▾ and Send. Today: All messages
   plus one row per agent, and no header. Shots: `today-chat-*`, `frame-chat-dark`.
10. **The second area's title repeats the place** (S). notes-199: "the second area has no title that repeats the place". Today every
    place has a heading of its own name in the second area ("Needs you", "Board", "Settings"…) under a breadcrumb that already says it.
    With the sidebar open, Needs you's name shows three times. Card: drop the heading and keep the fold button.
11. **The breadcrumb stops at the place** (S). Frame: place › choice › item (Needs you › claude · amber wants to change a file; Board ›
    shop-api › Port the parser; Settings › Notifications). Today: Agents has all three, but the other places show the place alone.
12. **Machines has no second area** (S). Frame (notes-199 "Home"): Home's second area lists the projects with their requests and the
    machines with their agents. Machines itself is not framed. Today Machines is one column of full cards (CPU, memory and disk bars)
    at 1440 px. Low priority; note it for the place list's consistency.

## Better than the frame (keep)

- The status bar's facts each open their place: machines online, working, needs you, unread, and the plan near its limit with its
  reset time. That is more than the frame draws, and every item is a working link.
- The Agents list after t-4238: one fact per card, a request listed once, and a project's name never cut to two letters.
- Loading (t-4149) and Offline (t-4151) match their frames: the grey shape after 300 ms, and the calm card saying since when the view
  is old.
- Settings' sections and their order match the regroup: Window, Agents, Security (with a hub) and Advanced, one section at a time.
- The top bar's fold (0.3.60) keeps every control reachable at any width. Gap 2 makes it mostly unneeded, but its fit logic should stay
  for the link chip and the Windows window buttons.

## Top 8 for cards

| # | Gap | Size | Card |
| --- | --- | --- | --- |
| 1 | Right sidebar open by default, repeating the request | M | new |
| 2 | Top bar: seven controls the frame does not have | M | new |
| 3 | Phone: the old bottom bar; Home's order and the double request | L (2 cards) | new |
| 4 | Board opens on a project list, not the columns; no Add task | M | new |
| 5 | Needs you shows a summary, not the request | M | new |
| 6 | Home's tiles, disk warning, Group by | M | t-4241 (R3-4) |
| 7 | The agent pane's head | M | t-4239 (R3-2) |
| 8 | 3D Office overlaps at 1200–1280 px | S | t-4242 (R3-5) |
