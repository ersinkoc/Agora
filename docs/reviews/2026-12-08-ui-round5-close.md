# UI round 5, close: the gap audit again, on main after the round (t-4468)

Date: 2026-12-08. By mac/agent-67 for agent-191. Same method as the round 4 close ([2026-12-08-ui-round4-close.md](2026-12-08-ui-round4-close.md),
t-4408):
- **Window:** the web app's demo window (`#/demo`), served by its Vite dev server, which keeps the demo data at every address.
- **Frames:** [index.html](../ux/mockups/2026-12-shell/index.html) and
  [notes-199.md](../ux/mockups/2026-12-shell/notes-199.md), rendered in the same browser.
- **Code:** `main` at 7f4187bea. It holds every round 5 card:
  - t-4418 (Needs you's chosen request as the page);
  - t-4419 (Home's request with Review and Deny; the phone's short card);
  - t-4420 (the pane's head card names the agent, both slices: the card frames the screen, and a lone agent pane's bar folds into it);
  - t-4421 (the phone's More as a page; Team chat opens on a room, with rules between messages);
  - t-4422 (Usage beside the sidebar; Changes and Machines get a head).
- **Shots:**
  - Chromium at 1440 and 1280 px in both themes.
  - WebKit (Playwright's, the desktop app's engine on macOS) at 1440 px in both themes and at 1280 px dark.
  - The phone at 390 × 844 in both engines and both themes.
- **Files:** a chosen set is in [`docs/screenshots/ui-round5-close-2026-12-08/`](../screenshots/ui-round5-close-2026-12-08/), named as
  in round 4: `now-<engine>-<place>-<width>-<theme>.png`, `now-<engine>-phone-<tab>-<theme>.png`, and `frame-<frame>-dark.png`.

The demo has no hub, so these are not in the shots: Lock, Team chat's composer, Board's Add task, and the pane head's Restart and
Stop. Since t-4441 they are driven on a live hub by `scripts/e2e-live-controls.mjs` under both frames, which CI now runs (t-4448).

**WebKit and Chromium:** the two engines draw the same layout at every place, width and theme. They differ only in text rendering.

## What now matches the frames

- **Needs you** (t-4418): the ask is the main area's title ("claude · amber wants to change a file"), with "Laptop · login-fix ·
  asked 8 min ago" beside it. The change follows in one card: the file and its counts, then the lines, then Deny and Allow.
- **Home** (t-4419):
  - The request card says the ask, where and when, the kind and file, with Review and Deny.
  - Nothing sits between the head and the card, or between the card and the grid.
- **Agent pane** (t-4420):
  - The head card names the agent: avatar, "claude · teal", "Windows PC · login-fix", and the state pill.
  - The branch, chips and changed files close the same card, and the terminal is framed under it.
  - A frame holding one agent pane has no bar: the card is the bar (the demo opens a tab group, so its strip stays). Shot:
    `docs/ux/screens/pane-head-card/lone-pane-card-narrow-*`.
- **Phone** (t-4419, t-4421):
  - The request card is short: the ask, `Edit · src/auth.rs +2 −1`, Review and Deny.
  - More is a page of places with their facts: Team chat "2 unread", Changes "5 files changed", Usage "Build server 97 %", Machines
    "2 of 3 machines online", then 3D Office, Settings, Start and Preview. There is no second Search.
- **Usage** (t-4422): at 1440 px beside the sidebar, "97 %" keeps its sign, "Windows PC" stays on one line, and each reset is one
  short line ("Resets 8:14 PM").
- **Changes and Machines** (t-4422): each starts with a head: "Changes · 2 agents · 5 files", "Machines · 2 of 3 online".
- **Unchanged and still right:** the Board's head and columns (t-4357), Settings' sections, and the Agents list with stopped projects
  folded to the end.

## What is still off, ranked

Ranked by what a person notices first. Size: S ≤ 1 h, M 1–2 h, L more (split it).

1. **Team chat opens on a room that says "2 unread" and shows "No messages yet"** (S). Shots: `now-chromium-chat-1440-*`,
   `frame-chat-dark`.
   - **Today:**
     - With nothing chosen before, Team chat opens on the first room with unread messages: "Everyone in ui-polish · 2 unread".
     - Its page says "No messages yet. When agents write to each other, you can follow it here."
     - A room's count is its agents' own unread count (`ChatPlace.tsx`, `teamUnread` of the room's agents). wrongstack · rose's two
       unread messages are in the conversation "claude · amber and wrongstack · rose", not in the room.
     - The rules between messages (t-4421 part 2) are not in the first shot, since the room it opens on is empty.
   - **Card:** count a room's unread from the messages the room shows, and open on the room or conversation that holds them.
2. **The Board at 1440 px beside the sidebar drops the holder's name** (S). Shots: `now-*-board-1440-dark`,
   `now-chromium-board-1280-light`, `frame-board-dark`.
   - **Frame:** each held card names its holder ("claude · sky") with its terminal button.
   - **Today:**
     - At 1440 px the four columns share a 700 px area, about 160 px each.
     - In Doing, the holder chip is the avatar and "Working" with no name. In Review it reads "claude · amb…".
     - Titles wrap to three lines.
     - At 1280 px the columns wrap two by two and the names show whole, so the narrower window reads better than the wider one.
   - **Card:** a holder keeps its name before its state (the pill gives way to the state's mark first), or the columns wrap two by
     two below about 180 px each.
3. **Needs you's change is a card inside a card, capped at about 660 px** (S). Shots: `now-*-needs-1440-*`, `frame-needs-dark`.
   - **Frame:** one card across the main area's width (the file and its counts, the lines with their context, Deny and Allow).
   - **Today:**
     - The lines are a framed box inside a second framed card, both about 660 px wide in a 760 px area.
     - Full request sits between the lines and the buttons.
     - The demo's edit has no context lines, so whether they show is not in the shot.
   - **Card:** one card across the width; Full request in the card's foot beside the buttons, or under them.
4. **Office repeats the request the sidebar shows, and draws Working grey** (S). Shot: `now-chromium-office-1280-dark`.
   - **Today:**
     - The Office's side column has its own "Needs you" list with the same request and an Answer button, while the right sidebar
       shows that request too. Since t-4267 the window never shows one request twice.
     - In "Just now" and on the Laptop's building tag, a working agent has a grey dot ("claude · teal · Working"). Working is blue
       everywhere else (ADR-0102).
   - **Card:** with the right sidebar open, the Office's column leaves out Needs you (or says "In the sidebar"); Working takes the
     state's colour.
5. **Home and the phone say a request's time and counts differently from Needs you** (S). Shots: `now-chromium-home-1440-*`,
   `now-chromium-phone-home-*`, `now-chromium-phone-needs-dark`, `frame-phone-dark`.
   - **Today:**
     - Needs you: "asked 8 min ago", and `+2 −1` in the change's head.
     - Home's card: "Asked 8 minutes ago", and the ask line `Edit · src/auth.rs` without the counts.
     - The phone's card: "Laptop · 8 min", with the counts.
     - The phone's Home also keeps a "Needs you 1" heading over the card. The frame starts with the card and puts "N more in Needs
       you" under it.
   - **Card:** one way to say it on all three: "asked 8 min ago" and the counts on the ask line. No heading over the phone's card.
6. **The status bar still says a plan's reset the long way** (S). Shots: any 1440 px shot's status bar.
   - **Today:** "Build server 97 % · resets 08:14 PM GMT+2", while Usage says "Resets 8:14 PM" since t-4422.
   - **Card:** the status bar takes Usage's short form, with the long form in its tooltip.

## For agent-191 to decide (not ranked)

- **The sidebar's request card offers Allow beside an edit it does not show.** Shots: `now-*-agents-1440-*`, `now-*-board-1440-*`.
  - **Today:**
    - The right sidebar draws the request as the full card (`ApprovalCard.tsx` `PlainRequest`): "8 min", `Edit · src/auth.rs`, Full
      request (folded), then Deny and Allow.
    - Home's card and the phone's short card send the same edit to Review first. They offer Allow only beside an ask that can be read
      whole (`decidableInline`, t-4419).
    - So one window offers Allow for one request in one place and asks for Review in another.
  - This is how the full card was designed (the ask whole as one chip, the agent's text one click away), so it is not a bug. It
    touches approvals, so it is not a card I would write without your call.
  - **Options:**
    - (a) The side card draws an edit's lines, as Needs you does.
    - (b) The side card uses Home's rule: Review and Deny until the change is open.
    - (c) Keep it as it is.
- **Demo only:** every task held in the demo shows its holder as Working (`fixtures.ts`, `ownerState: 'working'`). So the Board says
  claude · amber is Working while it waits for you; the real view takes the owner's state (`net/view.ts`). This is a one-line demo fix
  that keeps the shots honest (S).

Not counted as gaps (decided or out of the demo's reach):
- **Right sidebar:** stays open by default at the maintainer's ask (t-3974); it never repeats what the main area shows (t-4267).
- **Top bar:** Tools, the theme, More and the sidebar switch stay (t-3974, t-4268).
- **Tab strip over the agent pane:** the demo opens every watched agent as a tab of one group (ADR-0068's default), so the strip
  stays. A lone agent pane has none since t-4420.
- **Allow on Home and the phone:** an edit gets Review there until it is read, by the guard (t-4419).
- **"Allow always for this file":** offered only when the agent offers a remembered answer (ADR-0101); the demo's request does not.
- **The phone's Home lists agents by machine as rows, not the frame's cards:** a dense list on a small screen, unchanged since
  round 3; no card.

## Better than the frame (keep)

- **Needs you:** the title's chevron opens the agent, and Full request opens the raw input.
- **The agent pane's info line:** the branch, "Not confined · restart to apply" and "2 files changed" sit under the names, in the same
  card.
- **Usage:** each plan's row says who is on it and where it is signed in; Tokens by project gives each project's share since its
  agents started.
- **Phone More:** Start and Preview stay at the end, under the frame's places.

## Proposed cards for round 6

| # | Card | Size | From |
| --- | --- | --- | --- |
| 1 | Team chat: a room's unread counts the room's own messages; it opens on the room or conversation that holds them, never on an empty room that says "2 unread" | S | gap 1 |
| 2 | Board beside the sidebar: a holder keeps its name before its state (the pill gives way to a mark), or the columns wrap two by two below ~180 px | S | gap 2 |
| 3 | Needs you: the change in one card across the width (no card in a card); Full request in its foot | S | gap 3 |
| 4 | Office with the sidebar open: no second Needs you list; Working in the state's blue in Just now and on the building tags | S | gap 4 |
| 5 | One way to say a request's time and size: "asked 8 min ago" and the +/− counts on Home, Needs you and the phone; no "Needs you" heading over the phone's card | S | gap 5 |
| 6 | Status bar: a plan's reset in Usage's short form, the long form in its tooltip | S | gap 6 |
| 7 | Demo: a held task's holder state from the demo agent's own state (shots only) | S | demo |
| — | The sidebar's request card and Allow beside an unread edit: options (a)–(c) above | decision | agent-191 |
