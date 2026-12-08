# UI round 4, close: the gap audit again, on main after the round (t-4408)

Date: 2026-12-08. By mac/agent-67 for agent-191. Same method as the round 3 audits
([opening](2026-12-08-ui-round3-gaps.md), t-4232; [close](2026-12-08-ui-round3-close.md), t-4352):
- **Window:** the web app's demo window (`#/demo`), served by its Vite dev server, which keeps the demo data at every address.
- **Frames:** [index.html](../ux/mockups/2026-12-shell/index.html) and
  [notes-199.md](../ux/mockups/2026-12-shell/notes-199.md), rendered in the same browser.
- **Code:** `main` at 08bfc10a2. It holds every round 4 card:
  - t-4357 (the Board's head and width) and t-4358 (Home's grid);
  - t-4359 (the pane's head card) and t-4360 (Team chat's rooms and room head, both slices);
  - t-4361 (the phone's Board and Agents) and t-4362 (the leftovers, with its follow-up 08bfc10a2: the phone draws an edit's lines);
  - t-4403 (the typing grant out of the pane's head).
- **Shots:**
  - Chromium at 1440 and 1280 px in both themes.
  - WebKit (Playwright's, the desktop app's engine on macOS) at 1440 px in both themes and at 1280 px dark.
  - The phone at 390 × 844 in both engines and both themes.
- **Files:** a chosen set is in [`docs/screenshots/ui-round4-close-2026-12-08/`](../screenshots/ui-round4-close-2026-12-08/), named
  `now-<engine>-<place>-<width>-<theme>.png` or `now-<engine>-phone-<tab>-<theme>.png`, next to `frame-<frame>-dark.png`.

The demo has no hub, so these are not in the shots: Lock, Settings' Security group, Team chat's composer, Board's Add task, and the
pane head's Restart and Stop (the head draws them only with a way to close the agent, `Workspace.tsx` `paneHead`).

**WebKit and Chromium:** the two engines draw the same layout at every place, width and theme. They differ in text rendering and in
the native look of Home's "Every model" select, which are not gaps.

## What now matches the frames

- **Board** (t-4357):
  - The second area is the frame's: rows say "N tasks · M doing", and Sort and Group sit in the folded Show group.
  - The columns share the width, and a card's title shows whole.
- **Home** (t-4358):
  - The head says "Home · 7 agents on 3 machines · 1 needs you".
  - The agents are one grid of short cards, each with the agent, its state pill, one line and two tags (two cards a row while the
    right sidebar is open).
- **Agents list** (t-4362):
  - Projects with running agents come first, and stopped projects fold to the end with Start again and Resume.
  - "Agents on 2 machines have changes" is a mark in the project's head (`⧉ ×2`), no longer three lines of text.
- **Agent pane** (t-4359, t-4403):
  - Terminal, Files and Changes are named buttons in a head card under the tabs.
  - The typing grant left the head.
- **Team chat** (t-4360):
  - The second area lists a room per project ("Everyone in login-fix") and the conversations between two agents, each with its time
    or unread count.
  - The main area frames the messages in one card.
- **Needs you** (t-4362): a file edit is drawn as the lines it removes and adds. Each row carries the agent's avatar, how long it
  waited, and the needs dot.
- **Office** (t-4362, t-4340): at 1280 px with both sidebars, the building tags do not lie over each other, and "Just now" never
  cuts an agent's colour word.
- **Phone** (t-4361, 08bfc10a2):
  - Board is a project's tasks with its columns as tabs and their counts ("Backlog 2 · Doing 2 · Review 1 · Done 1").
  - Agents is the window's list with its filter and the Machine, Project, Agent and State groupings; Search is in the top bar.
  - The request card draws an edit's lines instead of the raw input.
- **Unchanged and still right:** Settings' sections, the status bar's facts, the right sidebar ("Nothing else waits." when the main
  area shows the request).

## What is still off, ranked

Ranked by what a person notices first. Size: S ≤ 1 h, M 1–2 h, L more (split it).

1. **Needs you: the request is a card in the middle, not the main area's page** (M). Shots: `now-*-needs-1440-*`,
   `frame-needs-dark`.
   - **Frame:**
     - The ask is the main area's title ("claude · amber wants to change a file"), with "laptop · shop-api · asked 8 min ago" beside
       it.
     - Under it, one full-width card: the file's name and counts, then the diff with its context lines.
     - Deny and Allow sit at the card's foot.
   - **Today:**
     - A framed request card about 680 px wide is centred in the main area.
     - Inside it: the ask as the card's head; "8 min" alone on its own line; the kind and file a second time (`Edit · src/auth.rs`);
       the diff without context lines; Full request; then Deny and Allow.
   - **Card:** draw the chosen request as the page: the ask as the title with who, where and "asked N min ago", then the diff card
     across the width, with the kind and file said once.
2. **Home's request card has one button where the frame has three** (S). Shots: `now-*-home-1440-*`, `frame-home-dark`.
   - **Frame:** Review, Deny and Allow on the card, then one line "2 more requests wait in Needs you".
   - **Today:**
     - The card has only "Review and decide".
     - Above the card sit a "Needs you 1" heading and the "N Jump to the next agent that needs you" hint (the frame has neither; the
       key stays in the palette and Keyboard).
     - Between the card and the grid sit a "1 agent ended with an error" chip and an "Every model" select (the frame has neither; the
       failed agent's card already says Failed).
3. **The phone's request card is a page of diff, without Review or its time** (S). Shots: `now-*-phone-home-*`,
   `now-*-phone-needs-*`, `frame-phone-dark`, `frame-phoneNeeds-dark`.
   - **Frame:**
     - The card is short: the ask, "laptop · asked 8 min ago", and one line `Edit src/auth.rs · +12 −3`.
     - Under it: Review, Deny and Allow on Needs you; Deny and Allow on Home.
   - **Today:**
     - Since 08bfc10a2, the card draws the whole diff. A three-line edit takes half of Home's first screen, and a long edit would push
       the agents below it.
     - Needs you has no Review and no time.
     - Needs you says its title twice: "Needs you" in the top bar, then a "Needs you 1" heading.
   - **Card:** on the phone, keep the ask line with the counts, and let Review open the diff.
4. **The agent pane's head card does not name the agent, and the tabs stay above it** (M). Shots: `now-*-agents-1440-*`,
   `frame-agents-dark`.
   - **Frame:** one head card holds the agent's avatar, name, "laptop · shop-api" and its state pill, then the named buttons, with the
     terminal framed below it. There is no tab strip.
   - **Today (t-4359):**
     - The tab strip is still on top.
     - The head card holds only the three view buttons.
     - The state, machine, project and branch are a separate facts row under it.
     - The terminal is not framed.
   - Restart and Stop are not in the demo (no hub). Recheck them with a hub.
   - **Card:** move the identity and state into the head card, fold the facts row into it, and frame the terminal. The tab strip is a
     layout decision (frames with several panes need it): keep it, but hide it when a frame holds one pane.
5. **The phone's More is a sheet of other rows** (S). Shots: `now-*-phone-more-*`, `frame-phoneMore-dark`.
   - **Frame:** a page, not a sheet, with Team chat (8 new), Changes (14 files), Usage (team-max 84 %), Machines (3 of 4 online),
     Office, Settings and Lock, each place with its live fact.
   - **Today:**
     - A sheet over the last tab: Search, Start, Machines (with its fact), Settings, Team chat, Usage, Preview and 3D Office.
     - There is no Changes, and only Machines has a fact.
     - Search is there a second time (the top bar has it since t-4361).
   - **Card:** the frame's rows and order, each with its fact; Start and Preview stay last if they must stay.
6. **Team chat opens on All messages, not a room** (S). Shots: `now-*-chat-1440-*`, `frame-chat-dark`.
   - **Frame:** it opens on the first room with new messages: its head ("Everyone · shop-api · 5 agents and you") and the messages
     split by thin rules.
   - **Today:** it opens on All messages. The messages in the card have no rules between them, and each repeats its machine as a tag.
   - **Card:** open the last room, else the first with unread; rules between messages; the machine only where a room spans machines.
7. **Usage at 1440 px with the right sidebar squeezes its plan table** (S). Shot: `now-webkit-usage-1440-light` (no frame for
   Usage). In a 700 px main area:
   - "97 %" and "12 %" break after the number.
   - "Windows PC" breaks onto two lines.
   - Each reset is three lines ("Resets in 5 d 0 h (Sun, Dec 13 at 03:58 PM GMT+2)").
   - **Card:** keep a percentage with its sign, and say the reset short ("Sun 15:58") with the long form in its tooltip.
8. **Changes and Machines have no head** (S). Shots: `now-chromium-changes-1440-dark`, `now-chromium-machines-1280-dark`.
   - Every other place's main area now starts with a title and a fact ("Home · …", "All plans · What the tools last reported", "All
     messages"). Changes starts with its first agent row and Machines with its first machine card.
   - **Card:** a head like the others: "Changes · 2 agents · 5 files" and "Machines · 2 of 3 online".

Not counted as gaps (decided or out of the demo's reach):
- **Right sidebar:** the frame has none, but it stays open by default at the maintainer's ask (t-3974). It never repeats the
  request the main area shows (t-4267).
- **Top bar:** Tools, the theme, More and the sidebar switch stay (t-3974, t-4268); the frame has only Lock.
- **"Allow always for this file":** the frame's third button. Today "Allow always" shows only when the agent offers a remembered
  answer (ADR-0101, `ApprovalRequest.tsx`); the demo's request does not.
- **Room names:** "Everyone in login-fix" where the frame says "Everyone · shop-api". Both read well; no card.

## Better than the frame (keep)

- **Needs you:** the diff card counts what the edit removes and adds (`+2 −1`) in its head, and Full request opens the raw input.
- **Home's cards:** a plan near its limit shows on the agent's card ("Limit 97 %"), next to its machine and project.
- **Agents list:** stopped projects fold to the end, each with Start again or Resume beside the agent.
- **Status bar:** machines online, working, needs you, unread, and the plan near its limit with its reset. It draws more than the
  frame, and each fact opens its place.
- **Phone Board:** the column tabs carry their counts, and the filter takes a title, an agent or a machine.

## Proposed cards for round 5

| # | Card | Size | From |
| --- | --- | --- | --- |
| 1 | Needs you: the chosen request as the page: the ask as the title with who, where and "asked N min ago"; the diff card across the width; the kind and file said once | M | gap 1 |
| 2 | Home: Review, Deny and Allow on the request; no "Needs you" heading or jump hint above it; no error chip or model select above the grid | S | gap 2 |
| 3 | Phone request card: the ask line with counts, the time, Review (which opens the diff) beside Deny and Allow; Needs you's title once | S | gap 3 |
| 4 | Agent pane: the head card names the agent with its machine, project and state, takes the facts row, frames the terminal; the tab strip hides for a frame of one pane | M | gap 4 |
| 5 | Phone More: the frame's rows and order (Team chat, Changes, Usage, Machines, Office, Settings, Lock) with their live facts; no second Search | S | gap 5 |
| 6 | Team chat: open the last room or the first with unread; rules between messages; the machine tag only in a room across machines | S | gap 6 |
| 7 | Usage at 1440 px with the sidebar: a percentage never breaks from its sign, resets said short with the long form in a tooltip | S | gap 7 |
| 8 | Changes and Machines: a head with the place and its count, as the other places have | S | gap 8 |
