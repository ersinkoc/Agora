# UI round 8, opening: the gap audit on today's main

Date: 2026-12-09. By agent-197 for agent-204 (t-4646). Same method as the round 6 close ([2026-12-08-ui-round6-close.md](2026-12-08-ui-round6-close.md)):
- **Window:** the web app's demo window (`#/demo` on the desktop, `#/` on the phone), served by its Vite dev server.
- **Frames:** [index.html](../ux/mockups/2026-12-shell/index.html), rendered in the same browser.
- **Code:** `main` at eb332a292. Round 7's four cards were already there (t-4499 to t-4502: the Board's two-by-two columns, Team chat's
  "6 min ago", the phone Board's top bar, the Office's one meaning of idle), and so were t-4565 (the typing OK bar's keys) and t-4585
  (a narrow pane head keeps its views whole).
- **Shots:** every place (Home, Needs you, Agents with a pane and its head, Board, Team chat, Changes, Usage, Machines, Office,
  Settings) at 1440 and 1280 px with the right sidebar open, in both themes, in Chromium and in WebKit (Playwright's webkit-2388, the
  desktop app's engine on macOS and Linux); the phone at 390 × 844 (Home, Needs you, Agents, Board, More, Team chat) in both engines
  and both themes. 104 shots, each also scanned for text cut with an ellipsis and for anything past the window's edge.
- **Files:** a chosen set is in [`docs/screenshots/ui-round8-gaps-2026-12-09/`](../screenshots/ui-round8-gaps-2026-12-09/): crops of
  the places named below, the engine and theme in each name, and three frames.

The demo has no hub, so Lock, Team chat's composer, Board's Add task, the pane head's Restart and Stop and Settings' hub pages are not
in the shots, as in rounds 5 and 6. WebKit and Chromium draw the same layout at every place, width and theme except where marked
**WebKit differs**; elsewhere they differ only in text rendering (under 2.5 % of the pixels of any pair).

## What still matches the frames

- **Home:** the request card first, then the agents as cards; "asked 8 min ago"; the status bar's short reset.
- **Needs you:** the change as one card, Deny and Allow, Full request.
- **Board:** two by two beside the sidebar, each holder named whole (t-4499).
- **Team chat:** "6 min ago" on each message and in the room rows, the exact time in the tooltip (t-4500).
- **Phone:** the bottom bar, the request card on Home, the Board's own top bar (t-4501), More's places.
- **Office:** the tags count idle as Campus does; finished agents carry their own mark (t-4502).
- **Settings, Machines, Changes:** unchanged and still right.

## What is still off, ranked

Ranked by what a person notices first. Size: S ≤ 1 h, M 1–2 h, L more (split it).

1. **The pane tabs drop the agent's kind while the tab has room, and the engines disagree** (M). **WebKit differs.** Shots:
   `tabs-chromium-1440-dark`, `tabs-chromium-1440-light`, `tabs-webkit-1440-dark`, `frame-agents-dark`.
   - **Today:** Agents at 1440 px beside the sidebar, four agent tabs.
     - Chromium keeps all four. The second reads "cla… · sky", the third and fourth only "teal" and "amber", each with about 70 px of
       its own tab empty. "teal" (codex · teal) and the front tab "claude · teal" read as the same agent.
     - WebKit keeps three whole names, "claude-co… · sky" among them, and puts the fourth behind "+1".
     - At 1280 px both keep two tabs and "+2".
   - **Card:** a tab shows its whole name while its own width allows it, and gives the kind way only in the tab that lacks the room
     (`PaneName` in `layout/Workspace.tsx`); the strip moves a tab behind "+N" before it would cut a name to its colour word, at the
     same widths in both engines. A check in an e2e (both engines) asks for whole names at 1440 px with four tabs.
   - **Fixed (t-4664):** the tabs never shrink for each other. Each keeps its whole name, up to 13rem, which now also holds "claude-code ·
     sky", and the ones that do not fit go behind "+N". The "+N" button counts its own width, so it goes again when the window widens.
     At 1440 px beside the sidebar both engines show three whole names and "+1"; at 1280 px, two and "+2"; with the sidebar closed, all
     four. `scripts/e2e-tab-names.mjs` checks this from 1100 to 1920 px and over a sweep in both directions, in both engines (CI runs
     it); it went red first on the "teal"/"amber" names and on a "+1" that stayed after the window grew. After shots:
     `tab-names-{chromium,webkit}-{1440,1280}-{dark,light}`.
2. **Usage's token bars shrink to a dot at 1280 px** (S). Shots: `usage-chromium-1280-dark`, `usage-webkit-1280-light`,
   `usage-chromium-1440-dark`.
   - **Today:** with the sidebar open at 1280 px, "Tokens by project" sits beside "Fullest context" and its bar column is a few
     pixels wide in both engines: login-fix's 48.2K reads as a red dot. The plans table above wraps "Build server", "Windows PC" (in
     Chromium "Windows / PC Codex"), "Agents on it" and "Signed in on" to two lines. At 1440 px the bars are whole.
   - **Card:** below the width that leaves the bars room, "Fullest context" goes under "Tokens by project", so the bars keep at
     least a third of the card; the plan's name and its tool chip stay on their lines
     (`shell/places/usage/index.tsx`).
3. **An agent's card shows the raw last line of its terminal** (M). Shots: `home-preview-chromium-1440-dark`,
   `home-preview-webkit-1280-light`, `frame-home-dark`.
   - **Today:** with no activity line reported (ADR-0161) and no task, Home's agent card shows `preview`, the terminal's last line
     as it is (the Agents list and the phone show the task or what the agent runs in instead): "* Reading src/auth.rs… (esc to interrupt)" carries the agent's own key hint, and wrongstack · rose (Idle)
     says only "$", its shell's prompt. The frame says what the agent does ("Running 128 tests…", "Waiting for a task").
   - **Card:** a line that is only a prompt is not shown (the state's word stands alone, as for an agent with no line), and an
     agent's key hint at the line's end comes off where the agent's manifest names it (agents are data: the hint pattern goes in the
     manifest, not in the window). `components/AgentTile.tsx` (`lastLine`).
   - **Decided (t-5158, the maintainer's option B):** the live window never shows a terminal's last line on Home (`net/view.ts` sets
     `preview` empty), so only the demo had these lines. Its two lines are fixed in `fixtures.ts` (wrongstack · rose has no line;
     claude-code · sky says "Reading src/auth.rs…"), and the manifest hints that t-4666 added (ee93ae5ff) are taken out again.
4. **Team chat names agents by a letter** (S). Shots: `chat-chromium-1440-dark`, `chat-webkit-1440-light`, `frame-chat-dark`.
   - **Today:** each message starts with a "C" in a box; Home, Agents, the Board and the pane head show the same agent with its
     kind's icon (claude's asterisk, codex's mark). The room row "claude · amber and wrongstack · rose" is cut by 11 px ("… · r…")
     in a 270 px list, in both engines. Two rooms with no messages yet ("Everyone in docs", "Everyone in ui-polish") have no second
     line, where the others say when.
   - **Card:** a message's avatar is the agent's own (its kind's icon on its colour, as elsewhere; a person keeps the letter); a
     room's name takes a second line before it is cut; an empty room says "No messages yet".
5. **The Office's offline building's tag is see-through and touches its neighbour's** (S). Shots:
   `office-tags-chromium-1440-dark`, `office-tags-webkit-1280-light`.
   - **Today:** Windows PC is offline, so its tag is drawn faded: the 3D model (trees, a wall) shows through its words, and its top
     edge sits under the Build server tag, in both engines and both themes.
   - **Card:** an offline building's tag is opaque, its words in the muted colour with "Offline" as the state; tags keep a gap from
     each other (moved apart, or the farther one drawn under with its own edge whole).
6. **The phone's request card puts the agent's icon on the title's second line** (S). Shots: `phone-request-chromium-dark`,
   `phone-request-webkit-light`.
   - **Today:** at 390 px "claude · amber wants to change a file" wraps after "a", and the agent's icon starts the second line,
     beside "file", under the pencil. On the desktop the icon sits before the name.
   - **Card:** the icon goes before the name on the first line (or with the pencil), so the title wraps as text alone.

## Not counted (minor, or out of the demo's reach)

- **Machines:** Laptop's role badge says "Machine" on the Machines page. A badge for the plain role says nothing; Build server's
  "Standby" stays.
- **Home at 1280 px:** "claude-code · sky" wraps after its "·" beside the Working pill; the name keeps its two parts whole.
- **The dev server:** one WebKit page load (Board, 1280 px, light) logged "Importing a module script failed" from Vite's module
  graph; the page drew whole. Not seen in Chromium, and not a built bundle's.

## Proposed cards for round 8

| # | Card | Size | From |
| --- | --- | --- | --- |
| 1 | Pane tabs: a whole name while the tab has room; a tab moves behind "+N" before its name is cut to the colour; the same in WebKit | M | gap 1 |
| 2 | Usage: "Fullest context" goes under "Tokens by project" before the bars lose their width; plan names stay on one line | S | gap 2 |
| 3 | Cards: no bare prompt as an agent's line; an agent's key hint comes off as its manifest names it | M | gap 3 |
| 4 | Team chat: agents' own avatars, room names wrap before they are cut, an empty room says so | S | gap 4 |
| 5 | Office: an offline building's tag is opaque and keeps its gap from the next tag | S | gap 5 |
| 6 | Phone request card: the agent's icon on the title's first line | S | gap 6 |

Order: 1 and 2 first (a person reads the wrong agent, or no number); 3 next (it shows on every card, and needs a manifest field, so
agent-204 rules whether a manifest change belongs in it or in its own card); then 4, 5 and 6, which are independent and small.
