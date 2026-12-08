# UI round 6, close: the gap audit again, on main after the round

Date: 2026-12-08. By mac/agent-67 for agent-191. Same method as the round 5 close ([2026-12-08-ui-round5-close.md](2026-12-08-ui-round5-close.md),
t-4468):
- **Window:** the web app's demo window (`#/demo`), served by its Vite dev server.
- **Frames:** [index.html](../ux/mockups/2026-12-shell/index.html) and [notes-199.md](../ux/mockups/2026-12-shell/notes-199.md),
  rendered in the same browser.
- **Code:** `main` at ff84a8974. It holds every round 6 card:
  - t-4475 (the side panel's request card follows Home's rule, afc7a1499);
  - t-4476 (Team chat's unread and room names, 4f5126f30);
  - t-4477 (Board holder chips keep a name, a161aa9cb);
  - t-4478 (Needs you's change in one card, and Office's side column, 1302bb4c1 and a75d822fe);
  - t-4479 (time words, the phone's Home heading, the status bar's reset, the demo's holder states, ff84a8974).
- **Shots:**
  - Chromium at 1440 and 1280 px in both themes.
  - WebKit (Playwright's, the desktop app's engine on macOS) at 1440 px in both themes and at 1280 px dark.
  - The phone at 390 × 844 in both engines and both themes.
- **Files:** a chosen set is in [`docs/screenshots/ui-round6-close-2026-12-08/`](../screenshots/ui-round6-close-2026-12-08/), named
  as in round 5.

The demo has no hub, so Lock, Team chat's composer, Board's Add task and the pane head's Restart and Stop are not in the shots; they
are driven on a live hub by `scripts/e2e-live-controls.mjs` under both frames. WebKit and Chromium draw the same layout at every place,
width and theme; they differ only in text rendering.

## What now matches the frames

- **Needs you** (t-4478): the change is one card across the main area's width: `src/auth.rs` with `+2 −1` in its head, the lines in
  one box, then Deny and Allow, with Full request under them. Shots: `now-*-needs-1440-*`, `frame-needs-dark`.
- **Home** (t-4479): the request reads "Laptop · login-fix · asked 8 min ago", and its ask line `Edit · src/auth.rs +2 −1`, with
  Review and Deny. Shots: `now-chromium-home-1440-*`.
- **The side panel's request card** (t-4475): an edit gets Review and Deny, as on Home and the phone; "asked 8 min ago" is its time.
  Shots: `now-*-agents-1440-*`, `now-*-board-1440-dark`.
- **Phone** (t-4479): Home starts with the request card, with no "Needs you" heading over it; the card says "Laptop · asked 8 min
  ago" and `Edit · src/auth.rs +2 −1`. Shots: `now-*-phone-home-*`, `now-chromium-phone-needs-light`.
- **Team chat** (t-4476): it opens on the conversation that holds the 2 unread messages ("claude · amber and wrongstack · rose"),
  with its two messages and a rule between them. No room says unread while it is empty. Shots: `now-chromium-chat-1440-*`.
- **Office** (t-4478): with the sidebar open, the side column's Needs you says "1 in the sidebar" instead of a second request;
  Working is blue in Just now and on the building tags. Shot: `now-chromium-office-1280-dark`.
- **Status bar** (t-4479): "Build server 97 % · resets 10:01 PM +1", the short form.
- **Demo** (t-4479): each held task shows its agent's own state (claude · amber Needs you, claude-code · sky Working).
- **Unchanged and still right:** Changes and Machines with their heads, Usage beside the sidebar, Settings, the Agents list.

## What is still off, ranked

Ranked by what a person notices first. Size: S ≤ 1 h, M 1–2 h, L more (split it).

1. **The Board at 1440 px beside the sidebar still cuts both Doing holders to the same few letters** (S). Shots:
   `now-*-board-1440-dark`, `now-chromium-board-1280-light`, `frame-board-dark`.
   - **Today:**
     - Since t-4477 the chip keeps at least 48 px of the name (the state is its mark there).
     - The four columns are about 160 px each, so the two Doing cards read "claude · …" and "claude-c…". They can't be told apart
       without hovering.
     - Titles wrap to three lines.
     - At 1280 px with the sidebar closed the names show whole.
   - **Card:** below about 180 px a column, the Board wraps two by two (t-4304's rule moves from 44rem to about 46rem of board), so a
     holder is named whole. e2e-board-fit's check 3 then asks for the whole name, not 48 px.
2. **Team chat says time two more ways** (S). Shots: `now-chromium-chat-1440-*`.
   - **Today:**
     - A message says "6 min. ago" (`ago(…, 'short')`, Intl's short style, with its full stop).
     - The room list says "4 minutes ago" (`ago(…)`, the long style).
     - Needs you, Home, the side card and the phone say "asked 8 min ago" since t-4479.
   - **Card:** Team chat takes the same "8 min ago" form in both places (one helper beside `ago`, without the full stop), the exact
     time in each one's tooltip.
3. **The phone's Board has its own top bar** (S). Shots: `now-*-phone-board-*`, `frame-phoneBoard-dark`.
   - **Frame:** the Board's top bar is the same as the other tabs': the mark, "Board", and Search.
   - **Today:**
     - The Board tab is drawn by the details page (`App.tsx` `PhoneDetails`), whose bar is shorter, with "Board" alone: no Search,
       no theme button.
     - Home, Needs you, Agents and More have both.
     - In WebKit the project picker is the small native select.
   - **Card:** the Board tab uses `PhoneShell`'s top bar with Search and the theme button, as the other four tabs do.
4. **Office says "idle" for two different counts** (S). Shot: `now-chromium-office-1280-dark`.
   - **Today:**
     - The Laptop's tag says "1 working · 2 idle".
     - The side column's Campus says "2 working · 0 idle".
     - The tag counts every agent that neither works nor waits (`stateCounts`: idle, finished, unknown). The Laptop's two are
       Finished. The Campus counts only agents on a break (`onBreak`: idle with no task).
   - **Card:** one meaning per word. The tag says finished agents as "finished" (or leaves them out), and "idle" is `onBreak` in both
     places.

## For agent-191 to decide (not ranked)

- Nothing new. The keychain prompt after a desktop update is item 18 of [decisions.md](../backlog/decisions.md) (1364ab8bf).

Not counted as gaps (decided or out of the demo's reach):
- **Right sidebar:** open by default (t-3974); it never repeats what the main area shows (t-4267). On Home and Needs you it says
  "Nothing else waits".
- **Needs you's Allow:** offered beside the change it shows whole; Allow always only when the agent offers it (ADR-0101), which the
  demo's request does not.
- **The phone's Home lists agents by machine as rows, not the frame's cards:** unchanged since round 3, as in round 5.
- **The phone frame's "Backlog 4Doing 4…" line** runs its counts together; that is the frame's own text, not the window's.

## Better than the frame (keep)

- **Needs you:** the title's chevron opens the agent; Full request opens the raw input.
- **Office:** "1 in the sidebar" is a button that leads to the sidebar's request; the frame had no rule for a second list.

## Proposed cards for round 7

| # | Card | Size | From |
| --- | --- | --- | --- |
| 1 | Board: below ~180 px a column the columns wrap two by two, so a holder is named whole; e2e-board-fit asks for the whole name | S | gap 1 |
| 2 | Team chat: "8 min ago" in the message and the room list, as Needs you says it; exact time in the tooltip | S | gap 2 |
| 3 | Phone Board: the same top bar as the other tabs (mark, title, Search, theme) | S | gap 3 |
| 4 | Office: one meaning for "idle"; finished agents are not counted idle on a building's tag | S | gap 4 |
