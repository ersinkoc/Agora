# 2026-12 New look: the window drawn anew (t-15602)

Asked for by the maintainer on 2026-12-26: pages are hard to use, menus hard to find, the board's columns, tasks and buttons hard to
see, and Settings must become far more visual. The direction, **everything has a name**, was chosen by the project leader on 2026-12-26
from the first two pages. **The maintainer accepted it on
2026-12-28 ("üçü de evet", relayed by agent-305); ADR-0024 Amendment E holds the decisions.**

Drawn with today's tokens and made-up data (5 machines, 30 agents, 70 tasks), English and Turkish, dark and light, 1440 and 390.

## Seeing it

Copy `apps/web/src/design/tokens.css` and the two `inter-latin*.woff2` files of a web build beside `index.html`, then open
`index.html?page=<page>&theme=dark|light&lang=en|tr`. Cards and rows are told apart by tone and space, without lines (Amendment D);
`&lines=on` draws the same page with hairlines, to compare. Pages: `kit`, `settings`, `board`, `agents`, `agentsfold`, `machines`, `home`,
`homecalm`, `homenew`, `focus`, `connect`, `start`, `menus`, `chat`, `usage`. Below 700 px each shows its phone form.

The second round (2026-12-26, after the pages had been read against today's code row by row) adds: the other twelve sections of Settings
(`snotifications`, `sterminal`, `skeyboard`, `ssignin`, `sdevices`, `sagents`, `shelpers`, `sshared`, `splugins`, `sactivity`, `sabout`,
`sadvanced`), the colour editor (`stheme`), `boardreport` (filters in force, several reports, a report opened; on a phone the Show sheet),
`message` (a message with its replies; on a phone a room), `everyone`, `beside`, `menus2`, `requests` (every kind of request as a card), `request` (the four that are read whole before they can be allowed), `starts`
(what Start says before it may start), `bars` (the bar's passing lines, and the bar in the Mac and Windows windows), and for a phone `slist` (Settings' list),
`more` and `usage2` (Usage to its end).

The machines' second set, after [machines-checklist.md](machines-checklist.md): `machjobs`, `machupdates`, `machine` (a machine's own page; what a tap
opens on a phone) and `machineoff` (an offline one, which can be forgotten).

The agents list's five views (Line, Card, Detailed, Tiles, Table; t-15603) are agent-69's sheet beside it, with the same tokens and fonts:
`agents-views.html?s=220|288|420|menu|phone&t=dark|light&l=en|tr`, on a phone also `&v=card|detail|tiles`. Where it and `agents` differ (the fifth
tile, the names of the views), the sheet is the newer one.

## The hand

1. One bar at the left with names, counts and the projects. It folds to icons with tooltips and remembers it.
2. A page, not a dialog over a dimmed window. A dialog stays for one short decision (Start an agent).
3. A choice about looks is a picture of its result.
4. A card has one clear action, the one its state asks for. Everything else is in its named menu.
5. A menu button says its name, then its value ("Order Priority").
6. The page's head says the answer, not the page's name, where there is one ("Three agents need you").

## What a person allows does not change

agent-305's rule, 2026-12-26, after agent-169 read Home and Start against the code: **what a person can allow, where, after seeing what, and with
how many presses stays exactly as it is today.** The new look changes how a request looks, never that. Where a picture and today's code
disagree on this, the code is right. The list, point by point, with the decisions, is in [home-start-checklist.md](home-start-checklist.md).

- A card has Allow only for what today may be answered in a row (`decidableInline`): a plain, short ask shown whole. An edit, a start, acting
  without asking, a machine that joins and a request that only offers "always" say Review; the page they open is today's `needs/<key>`.
- The order of the buttons is today's: Deny, "Allow always for this session" where the agent offers it, Allow. Red Allow, the wait before it
  and the second press stay where they are.
- When a card is answered the others do not move under the pointer; a card that has moved starts its wait again.

## Before → now

Nothing goes. "Moves" names the new place.

| Today | Now |
| --- | --- |
| Icon bar without names; "Show names" in Settings | The named bar; folding it replaces the setting. A stored "no names" opens it folded; the row in Settings stays and folds the same bar |
| The project list beside Projects | In the bar: pinned first, scrolls by itself, the rest behind All projects, "+" adds one; the project's menu (Pin, Colour, Plan limits, Remove) on its row |
| Right panel with six tabs | The panel button in the page's head opens it (`beside`); it stays open from page to page until it is closed, and then each of its six tabs is one press, as today. Closed, a tab is two presses, or its key |
| Free panes: Terminal, Changes, Files, File manager, Overview, Needs you, Projects, Team chat, Usage, Map, Theme | Not the panel's tabs: panes of the layout. The bar's ⋯, Tools; and "… pane" in the search, all eight as today |
| Bottom bar: machines online | The bar's foot |
| Bottom bar: working, needs you, unread | Counts on Agents, Needs you and Team chat in the bar |
| Bottom bar: plan warning | Home's "Worth knowing", a warning mark on Usage in the bar, and the Start dialog's agent card |
| Bottom bar: an install, an update, a task handed on, "Updated", typing permission, public link, safe mode, a plugin's items | Lines above the bar's foot, only while there is something to say. (`bars`) |
| Icon bar: the health ring and its list | The ring at the bar's foot; it opens Machines, where the figures are (`bars`) |
| Top bar: Offline, Reconnecting | The bar's foot, with the time last seen (`bars`) |
| Top bar: Search | The bar's second line, ⌘K as today |
| Top bar: ⋯ (Tools, theme, Preview, Layout), Lock | The bar's ⋯, on every page, with the same lines; Lock also at the bar's foot |
| Top bar: where you are | The chosen row in the bar and the page's head |
| Settings: "Applies to" lines | One chip at the section's title. A section with two scopes says the second one on the row it belongs to |
| Settings: rows and "More" | Pictures first; the remaining rows of a section stay under "More" on the same page |
| Settings: theme gallery, theme editor, 40 card designs | "All 27", "Change colours" (Colours, Places, Code and terminal, Shape and text), "40 designs" |
| Settings: the other twelve sections | The same choices, each beside a picture of what it does: a notice, terminal lines, the keyboard with the keys in use, the devices, the agents of a machine |
| Board: a report's Accept and Return | Only with the report open, as today; the card says "Read the report" |
| Board: Blocked | A column of its own, as today, folded at the edge and shown only while it holds a card |
| Board: Details, Give, Offer on every card | Press the card; Give is the button in To do; Offer in the card's ⋯ |
| Board: five columns, the fifth cut off | Four open, Done folded to a strip with its count; any column folds by the button in its head, its edge still sets its width |
| Board: accepting several reports, Archive, "Show more", the Flow line, find by number, messages above the columns, a board one may only read | All stay: the box on a Review card and in the column's head, with the bar at the foot; Archive in Done's head; the rest where they are |
| Board: "+" | Only where a task can start: To do |
| Board: order and grouping, two unnamed switches | "Order" (first "As on the board", so dragging works; another order says that places are kept but not changed there) and "Columns by" |
| Board: filters (roles, machines, priority) | "Anyone", "All labels", and the rest in ⋯; whatever is in force stands on the bar as a chip with ×, with "5 of 70" and Clear |
| Agents: Machine, Project, Agent, State tabs | "Group" |
| Agents: card design icon, lock icon | "View": Line, Card, Detailed, Tiles, Table (t-15603), "Working agents in detail", Card designs, Keep this order. A saved design draws as it is |
| Agents: list width by dragging, group titles and colours | The same |
| Agents: answering from the list | Only what today allows it for; everything else says Review |
| Pane: Stop, Restart, chips | Stop stays visible while the agent works; Restart moves to the ⋯; chips are one named line |
| Machines: Health, Plans, Map | All, Plans, Jobs, Updates, Map; the machine that needs a look comes first and says why |
| Home: one request large, the rest in a list | Up to three request cards side by side, what runs out first at the left; "Needs you" in the bar opens all of them (`requests`); Review and "Full request" open one, whole (`request`) |
| Home: Review, Unread, Overview, Changes, Finished | Ready for review, New messages, Working now; Finished, Changes and Stopped or idle follow below them, with their counts |
| Machines: a machine's page | On the desktop a click opens the row in place, with what uses the most, its version and its actions (**a move**: today the click opens the page); the whole page is one press further (`machine`). On the phone a tap opens the page, as today |
| Machines: a machine's jobs | The tab Jobs, over all machines, and the machine's own page; Cancel, its question and Output as today (`machjobs`) |
| Machines: updates of Agora, updates of the agents | One tab, two lists, each with its own check, scope and warnings (`machupdates`) |
| Machines: old machines | The folded line at the end of the list, with Clean up; Forget on each and on an offline machine's page |
| Machines: Hub, Standby | Badges beside the name; a version is named in the row only where it differs |
| Start: folder first, in three steps | One page. Start stays off until the machine has read the folder, and says what it waits for. "Asks for permission" or "Skips permissions" are today's words, never remembered, and skipping is confirmed each time (`starts`). Known, Browse and Clone behind "Another folder"; all other fields in "More choices" |
| Team chat: three columns | Two: rooms and people, then one conversation; a message opened stands beside it with its replies, files and task |
| Team chat: Everyone across projects | Its own row above the rooms, with projects, machines, kinds, wake and how long it is kept |
| Team chat: waiting for a reply, activity, from me, mark all read | In the open, one press as today: the first and third above the rooms, the others at the head of the conversation ([chat-usage-checklist.md](chat-usage-checklist.md)) |
| Team chat: a post that broke off | A line above the rooms: "A message broke off, not known who got it", See, dismiss |
| Usage: plans, tokens, context | The same facts; the fullest limit of a plan is a ring, the others bars |
| Phone bar: Home, Agents, Projects, Team chat, Machines | The same; More stays behind the ⋯ at the top |

Before a page is built, its rows of `scripts/reachable.json` are walked one by one against the drawing; this table is by subject, not
by row.

### Machines: the places the pictures leave out

In words, for whoever builds slice 7; from agent-12's reading of [machines-checklist.md](machines-checklist.md) on 2026-12-28. Names are
today's words unless marked as new. Nothing here changes who may do a thing, or with how many presses.

| Today | Place in the new page |
| --- | --- |
| All agents of a machine, sorted by agent, CPU or memory | Under the three that use the most stands one line with the whole count, "All agents (9)" (new words). It opens the machine's own page at that list, with today's three sort buttons, the totals, the rest of the machine, and what could not be measured named apart |
| Health's four sets: Needs a look, Fine, no figures, Offline | On All, in this order. Each set has a head with its name and count and folds by itself, as today; a set with nothing in it is not drawn. With one set only, its head is left out |
| A machine with no figures | The row keeps its name, agents and jobs; where the three bars stand it says that there are no figures yet, in words. No empty bar and no zero |
| Not connected, last known figures | The bars stay with the figures in the muted colour, and the line under them says how old they are, as today |
| Add a machine: command, code, "Allow a new machine to join" | The button in the page's head opens today's dialog, unchanged: the code, the window that is open for 10 minutes with its time left, and Close. While it is open, a line above the first set says so and can close it, so it is not forgotten behind the dialog |
| A machine that waits to join | A card above the first set on All, before "Needs a look": its name, its number, the trust choice, Deny and Review; Allow is the second press, on the page that Review opens. Only for who may answer it today; it counts in the bar's Machines and Needs you |
| The door "Permissions and settings" | It opens the machine's own page. Its four parts and their addresses stay: Overview, Updates, Permissions, Settings. The door goes to Permissions; Settings is the tab beside it. In Permissions each of today's forms stands under its own title with its own button and question: taking over, helpers, starting agents, flows, typing. In Settings: Rename, Copy machine ID, Agent settings, the colour |
| The row's faces and "+4" | A face opens its agent, its name in the tooltip and read out. "+4" opens the line "All agents" above. Never a dead number |
| The row's projects and "+2" | A project opens the project. "+2" opens the row in place, where all of them are listed |
| Update everything | In the head of the Updates tab, over both lists, since it covers both. Its question, its order and its result per machine as today. "Update all agents" and "Update machines" stay in the head of their own list |
| Old machines | The folded line opens in place, on All, with one row for each: name, last seen, Manage, Forget. Clean up stays on the line. Forget asks each time and keeps the choice about its return; the result stands on the row |
| An offline machine | Its row and its page keep Rename and Copy machine ID beside Forget; what needs the machine itself says why it is off |

### Team chat and Usage: the places the pictures leave out

| Today | Where it stays | Presses |
| --- | --- | --- |
| Show all in a panel filtered to one agent | Beside the agent's name. Show all messages in the same panel. | 1 → 1 |
| Close the full message in the side panel | At the end of the reader's heading. Close or Escape leaves the panel open and returns focus to the same row, or the first row if that one is gone. | 1 → 1 |
| Cancel a reply | A labelled × at the end of the reply line above the composer. Clear the reply target and keep the draft. | 1 → 1 |

### Every line of today's menus

Read in the code of 0.3.104. "Same" means the same menu, with an icon and its name.

| Menu today | Lines | Now |
| --- | --- | --- |
| An agent's row (`agentMenu.tsx`, `CloseAgent.tsx`, the card's back) | Open, Open in new pane | Press the card; "Open beside" |
| | Stop it, Resume, Start again | A button in the pane's head while it applies, and the same menu |
| | Rename, Copy last reply, Mute this agent's sounds, Close agent | Same |
| | History, Send an image | Same, under "Send a message" |
| | Choose card design, the agent's colour | "Card and colour" |
| | Show in Projects, Show machine | Same, last group "Go to" |
| A pane (`Workspace.tsx`) | Terminal, Conversation, Files, Changes | The four named views in the pane's head |
| | Split right, Split down, Move to…, Swap with…, Maximize, Restore, Take out of the tabs, Show… | "Split" beside the tabs, one named menu |
| | Copy last reply, Copy agent name, Copy agent address, mute, Restart…, Close agent, Close pane, Reopen closed tab, Open in safe mode | The pane's ⋯ |
| | Text size, Row height, Lines of history kept, Readable colours, Copy what I select, Sharper drawing | The pane's ⋯, group "Terminal"; also Settings, Terminal |
| | Close other tabs, Close tabs to the right, Close all tabs here | A tab's own menu, same |
| | What needs you next, The agent selected in the list | The empty pane's choices, same |
| Layout (`LayoutMenu.tsx`) | The six shapes, Maximize, Save layout as…, Saved layouts…, Export, Import…, Reset layout | One place on every page: the bar's ⋯, Layout. "Split" only splits |
| A task (`BoardView.tsx`) | Details, Open its agent, Give to an agent, Move to, Move up, Move down, Copy task id | Same; "Offer to an idle agent" joins them |
| A project (`SidebarProjects.tsx`) | Pin or Unpin, Colour, Plan limits…, Remove from list, its start and pause lines | Same, on its row in the bar |
| A machine (`NetworkView.tsx`) | Start an agent here, New terminal, Agent settings, Clean up workspaces, Update to…, Pause all agents…, Restart Agora…, Rename…, Copy machine ID | The common ones as buttons in the opened row, all of them in its ⋯, with "Forget this machine…" when it is offline |
| A message (`TeamChat.tsx`) | Copy text, Show its agent, Show all | Same |
| Clipboard (`ClipboardPanel.tsx`) | Paste into…, Copy to this device, Send to my other devices | Same, in "Beside" |
| A path, a text (`pathMenu.ts`, `editMenus.ts`) | Reveal in the tree, Copy path; Cut, Copy, Paste, Select all, Open link, Copy link | Same |
| Office (`Office.tsx`) | Its own menus | With t-15606, by [office-checklist.md](office-checklist.md) |

Keys are drawn as on a Mac; elsewhere ⌘ reads Ctrl and ⌥ reads Alt, as today.

### An agent on its own page, and the desktop app's first window (`focus`, `connect`)

`focus`: the same head, facts and views as the agent's pane, with "Agents" as the way back. Every line that may stand above the terminal
today (a request, an ended agent's actions, a preview, an address to open, a browser, a permission for helpers, the grant to type) keeps
its place as one row with an icon and its button. On a phone it opens as the chat.

`connect`: one form becomes three named steps, in the same window and with the same rules. The whole fingerprint is shown, all 32 pairs
as `agora hub fingerprint` prints them; the box starts empty and Connect waits for it. Pasting a certificate is "I have a certificate
file". The warnings stay: a certificate that changed, an address `agora desktop` filled in, another Agora asked for, the busy local
address, and the ways back. This page decides whom the app trusts, so its slice is reviewed before it lands.

## Three jobs on each page

Presses counted on the drawings, from the page itself; typing not counted.

| Page | Jobs |
| --- | --- |
| Settings | Change the theme 1 · change the language 1 · change the card design 1 |
| Board | Accept a report 1 · give a task to an agent 2 · see only one label 2 |
| Agents | See only who needs you 1 · open an agent 1 · stop an agent 1 (when open) |
| Machines | See which one needs a look 0 · start an agent there 2 · free up disk space 2 |
| Home | Allow a short request 1, an edit 2 (Review, then Allow) · answer a question 1 · open a report 1 |
| Start | Start with the first choices 1 · another agent 2 · another machine 2 |
| Team chat | Answer in the open room 1 · open another room 1 · open the task named in a message 1 |
| Usage | See which plan is nearly used 0 · one project's tokens 0, its detail 1 · open the agent with the fullest context 1 |

The Start page's first values are today's: the last choice for the project, else the machine's defaults. The permission is never among them:
it is "Asks for permission" each time. "Work in its own copy" starts off each time. A machine without the project's folder says so on its row. "Start here" opens the page with that machine, or project,
chosen.

## Departures from the rules, accepted with the drawing

- `visual-language.md`: small tinted tiles for sections; a 224 px bar; each other one in ADR-0024 Amendment E.
- `visual-language.md`: in light, an amber **fill** is the bright amber with dark ink; amber text stays the dark one.
- ADR-0024 Amendment C, "at most six places": Usage and Office are places today and stay so here, and Needs you is a row again. It is
  a way into Home's queue with its count, not a second list.

## New in the drawing, not in today's window

Each may be left out without losing anything: "Start with one colour" in the colour editor; the keyboard picture (a key pressed shows what
it does); "Show me one" for a notice.

## What the data does not hold

Read in `schema/`: a task has no count of changed lines and no day it was added; a machine has no history of its load. None of them is
drawn. The answers of a question reach the
window as words, and Allow takes one of them (`AskChoices`), so they are drawn as a list, not as buttons. Contrast is measured (`contrast.md`), and
the order of building is in `plan.md`. Not checked yet: keyboard order and the Turkish words, which are the drawer's and not yet the locale file's.

## The audit of 2026-12-19, finding by finding

Marked from the commit history and today's pictures; "this" means the drawing answers it and it is open until built.

| Finding | State |
| --- | --- |
| Manage leaves the window | Mended, e10be59ae |
| Health is half a place | Mended, e10be59ae |
| Board's views are a faint strip | Mended (a project's tabs, Amendment C); the drawing adds icons and counts |
| The right sidebar crowds the main area | Open: beside a project it still takes a quarter of the width. This: closed by default |
| A request in up to nine places | Partly, b2eb572a3 (Home is the queue). This: the bar's count and Home |
| An agent's link opens a page without the bar | Open: the full page still exists (`pages/Focus.tsx`). This: drawn (`focus`) |
| Panes and places for the same subject | Kept on purpose, 3507b1a8b |
| The phone's More is a second menu | Partly, 4b663b3e9 |
| Two frames on the phone | Partly, a5f4d777e; Settings not checked |
| Counts disagree | Partly, 703509e34 and 59857f818 (away agents). This needs one rule per number when it is built |
| Desktop app's Connect and Flow permission windows | Open. This: Connect (`connect`); the Flow permission window is not drawn |
| Starting takes five presses | Open. This: one, with the first choices |
| Three kinds of row look the same in Team chat | Open. This: rooms and people apart, filters above |
| Usage's list changes kind with the data | Open. This: no list, plans as cards |
| "Limit 97 %" reads as a cap | Open. This: "97% of five hours used" |
| Settings' search does not find "account" or "update" | Not checked today |
| Office: seven controls, its own words | With t-15606 |
