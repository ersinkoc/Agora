# The window on a phone

ADR-0067 rung 2 (builds on ADR-0046: the phone is the web client, installed as a PWA). The same window, reviewed for a phone: one
column, what needs you first, and controls a finger can press.

## When it applies

A window narrower than 700 px, or one shorter than 500 px on a touch screen (a phone held sideways), is a phone. A tablet (768 px
and wider) and every desktop window keep the full window ([main-window.md](main-window.md), [layout.md](layout.md)) unchanged; its
terminals get the key bar when the screen is a touch screen.

The page itself never moves: only lists scroll, so a finger on the top or the bottom bar does not pull the whole screen and let it spring
back. Text fields are 16 px or more on a touch screen, because iOS zooms the page in on a smaller one and leaves it there; the page's own
pinch zoom stays on.

Short window notices (copy or paste refused, saved files, an update and release news) share one scrollable area at the bottom of the
visible frame, above its bar or dock. A conversation reserves it above its composer. The area uses at most 35% of the visible frame;
it reduces the content's space at its bottom and leaves the title, tabs and first actions in place. The notice stays above a touch
keyboard and clear of the bottom safe area even on a page without a bar. Its DOM stays at the window root, so selected copy text and
the keyboard focus survive page and frame changes. A screen whose lazy part has not provided a frame keeps the visible window notice
until a frame attaches. Notice arrival, removal, resizing and dock changes restart the request buttons' 600 ms dwell before the reserved
space changes; answers already going keep their holds. A chat at its newest message keeps following it through these changes; a reader
who scrolled up stays there. Standalone phone pages use the same fixed frame and scroll their main content, keeping their header on screen.
Their last 32 page positions stay in this window's phone-frame UI state, so Back returns to the previous reading position; nothing is written to storage.

Each phone page shows the initial connection state below its title. Like the desktop window, it waits for the
first snapshot before reporting counts, missing agents, clean folders or empty lists of requests, projects,
machines and messages. Local clipboard history and settings stay available. After the first snapshot, a lost connection
shows a warning there after two seconds, with a retry button while offline. Retries share the same two seconds.
Machines hides the online count and status badges immediately. The warning clears as soon as the connection returns.

The phone's own **Back** closes what is open over the page (a dialog, a sheet, a menu, an agent's Files or Changes) and stays on the page,
the top one first, by the rules Escape has there: a dialog that is busy stays. Only with nothing open does it leave the page
(`net/backCloses.ts`, t-11990, t-13424). If a second tap opens a page while the browser is still closing a sheet,
that page stays open. One Back returns to the page underneath the sheet (t-13876).

## The flow

1. **The list screens** (t-4269, UI round 3, the frame in `docs/ux/mockups/2026-12-shell/notes-199.md`):
   - **Home** (`#/`) starts with everything that needs you, each as its card with the wide **Allow**, so Needs you is one tap on the
     bar away, as the desktop Home's queue is since S5c (t-11613, agent-272's decision). Past three cards the rest fold to **Show N
     more**, which unfolds them in place, never on another screen. There's no "Needs you" heading over the cards (t-4479: the bottom bar
     has the count).
   - Then every machine (online first) with its agents, most urgent first and closed ones last.
   - A disk running low is one quiet line under them (each machine a link to its card).
   - There are no stat tiles, and no second copy of the request in a bar at the bottom.
   - **Needs you** (`#/needs`) stays an address: it lands on Home with every card unfolded, and says "All calm" when nothing waits.
   - **Agents** (`#/agents`) is the window's agent list (t-4361): its filter, the four groupings (Machine, Project, Agent, State) and its
     short rows, without the rows' hover actions (an agent's own screen has them). The **+** in its top bar opens Start an agent, for a
     device that may start one ([main-window.md](main-window.md#start-an-agent-adr-0052) says what that window is on a phone).
   - **Search** is in the top bar of every list screen.
   - Screens: `screens/phone-frame-{home,needs,agents,more}-{dark,light}.png` (`scripts/e2e-phone-frame.mjs`). Agents are kit rows: the agent's avatar, its name and folder, its state as a pill;
   a working agent without a claimed task says first on its second line what it is doing now ("Editing …/src/main.rs", ADR-0161).
   A request is the one request component ([approvals.md](approvals.md#one-request-three-sizes)) in its row size, stacked: the icon
   chip, the avatar and the ask as the title ("claude · teal wants to change a file"), the machine, the action as one chip and its whole
   detail (any hidden character written out, as on a start request), then **Deny** and **Allow** under it, each as wide as it can be.
   An edit whose input reads whole as one edit tool's known shape is drawn as Needs you's frame draws it (t-4362 (a)'s follow-up): the
   file, how many lines it adds and removes, then the removed lines (red, "−") and the added ones (green, "+"), read from the request's
   own input only, with the input as it came one tap away under **Full request**; any other input, a cut one included, is shown as it
   came (screens `docs/ux/screens/phone-edit-lines-{dark,light}.png`).
   On Home a request that is not plain (the fleet console's rule, `decidableInline`; a start or a switch keeps its own
   card) starts **short** (t-4419, round 5): the title, the machine and how long it has waited on one line ("laptop · asked 8 min ago", as Needs you says it
   since t-4479, with no "·" when either is missing), the ask as one line with an edit's counts ("Edit · src/auth.rs +2 −1"), then **Review** and **Deny**. Review unfolds the card whole in place, and only
   then is **Allow** beside it; the unfold restarts the dwell, so a second tap where Review was never lands on Allow. Deny needs no
   reading. The requests have no heading of their own under the top bar's title (screens `docs/ux/screens/home-request-review/`).
   When the agent offers an answer it remembers (ADR-0101), **Allow always** sits between them, with the note and the agent's own words;
   a request that offers only that shows it in Allow's place. The arrow at the end of the title, or an agent row, opens the agent. An
   agent that waits with no request open is its row on the needs tint.
2. **An agent** (`#/agent/<id>`): **Back** (to the list),
   its state ring, name, conversation search, usage and ⋯ in one row. The context ring or gauge opens usage. A context at 80% or
   above is also spelled out. The menu offers **About this agent** for the machine, folder and other details, and **Search this
   conversation**, **Your questions** and **History** for a conversation. A working or waiting agent keeps room for activity under
   the name between updates (ADR-0161). Over the terminal of a coding agent this is one line of a fixed height, there from the start, so a
   turn that begins or ends never resizes the terminal; words too long for it end in an ellipsis, and a tap shows them whole over the
   terminal (a second tap or Esc closes them). Below 360 px with **Next** present, search moves to the start of the tools row.
   In that layout Changes and Files become icons with their names in tooltips and accessibility labels. Otherwise chat agents keep both labels. Then come any requests with Allow and Deny, and the terminal or conversation for a
   chat agent. A terminal agent whose machine reads its conversation file
   (ADR-0168) has **Terminal | Conversation** first in the row above it, each half a whole touch target, with changes and files beside it as
   icon buttons a finger wide (the changes' count kept, their words in the label) so the row stays one row; with those beside it, the view
   not shown is its icon alone, its word kept as its name, so the row fits 390 px in every language; it starts on its terminal, and
   on its conversation the top bar keeps the state (screens `docs/ux/screens/terminal-chat-phone-{dark,light}.png`).
   **Tasks**, in the same row, opens the agent's cards from the board over its screen, as the wide window's Tasks view shows them (t-15999).
   **Next · N** in the top bar opens the next thing that
   needs you; on a phone narrower than 360 px it is an arrow and the count (its words its name and tooltip, still a finger wide), so the
   agent's name keeps its room at 320 (t-12184). The terminal's **Runs inside** is in **About this agent**. Permission and confinement warnings
   keep their words and wrap below the name. Above the terminal, **N files changed** opens the review screen ([review.md](review.md)) and **Files** the file
   browser, each full-screen with Close; a closed agent's summary offers **Review the changes** and **Files** the same way.
   A closed chat agent's summary also offers **Conversation**, to read, with its search and History; Back leads to the summary. When the
   agent ends while the person has words in the box, the conversation stays on the screen with them, to read (t-17828).
   **What needs you stays in reach of the thumb**: on an agent's screen a bar at the bottom shows the first thing that needs you there
   and how many there are (the list screens show each request once, as its card, with the bottom bar's count on Home; t-4269, t-11613). A plain yes or no that can be read whole there (the fleet console's rule, `decidableInline`: one
   short line each of action and detail, no hidden character, never a request to start an agent, never one that offers only an answer the
   agent remembers, ADR-0101) is drawn as the same request component in its row size (who, where, the ask as one chip) with **Deny**
   and **Allow** (the primary, last, as on every request) as 52 px buttons inside the safe area, and nothing above repeats it. Everything else (a request to start an agent, long or
   structured text, an agent that waits, a machine asking to join, which keeps its two-press card, ADR-0065) has one **Review and
   decide** button, under what is asked, that opens the agent or the full card; nothing is answered from the bar on text that was cut.
   On an agent's screen each request stands once: the first in the bar, any other above as one line (the kind's icon, the ask's title and
   a chevron, on the needs tint), so the terminal or the conversation keeps its room (visual pass 2026-11, finding 16). The line answers
   nothing: a tap on it opens the card in place, whose Deny and Allow wait for a fresh dwell (the fold is part of what the guard
   watches), and the open card can be folded again. **Review and decide** opens the bar's own request the same way, and the bar goes
   while it is open, so the card has its room. The conversation's record of a request
   that is listed on this screen says **Asked for permission** without the ask a second time; the record of one that is not listed (its
   answer never came) keeps what was asked. The request is never hidden.
   The list's cards and the bar keep T44 as every other surface does, with the shared guard (`useAnswerGuard`, #1048,
   [approvals.md](approvals.md)): Allow and Deny do nothing for 600 ms after anything the card or the bar shows changed (a request that
   has just replaced another, a card that came in above, the trust notice, the link row), after the person came back to the window and
   after the link came back. A request is answered once for the whole window, also from one phone screen to the next: held while its
   answer goes, **Answer sent** once it went (Allow and Deny stay off while it is listed), answerable again after a fresh dwell when it
   failed. The bar also answers one request at a time: while its answer goes, the next request it shows waits. It is announced politely
   (a status, not an alert), in words without the time left, which would read the bar again at every tick; a focus that was on its button,
   or on an open card that was answered, moves to the bar. It uses the fleet console's order (a request with no expiry never takes the bar from one about to lapse),
   and a tab, no-break or wide space makes a request not plain.
   A phone has no card over the window (that is the desktop's, [main-window.md](main-window.md#needs-you-loudly)); this bar is its way of keeping Needs you in reach.
   While the link is down Allow and Deny are disabled everywhere on the phone and say why. The state of the link has a row of its own
   under the title bar (it no longer pushes the buttons off a 390 px screen); that row is the one banner for the link, and the bar adds only the reason next to its disabled buttons.
3. The bottom bar (t-4269; ADR-0024 Amendment C, S7a, t-11055) holds five of the six places, the one shown marked. The sixth,
   Settings, is the gear in Home's header. Every place of the bar has no Back: the bar is its way back.
   The same five links stay mounted when the page changes, so keyboard focus stays on the link you chose.
   - **Home** (`#/`), with the Needs you count. This is the bar's one count, its attention badge; the other places carry none, so the
     amber number is the only one there (ADR-0024 Amendment C principle 4, agent-272's read). Needs you is Home's own list. More,
     opened from any place's ⋯, marks no place of the bar and goes **Back to Home**, or from a project's page **Back to the project** (t-16326).
   - **Agents** (`#/agents`).
   - **Projects** (`#/board`, which keeps the bar and the other tabs' Search and ⋯ at the top, t-4501; screens
     `screens/phone-frame-board-{dark,light}.png`). It shows a project's
     tasks as the window's Board draws them (t-4361).
     - The top bar is the project's own head (t-16326): an arrow to the list of projects, the project's name, which opens the choice of
       another in one press, and **+** (Add task) where the board can be written, from any of its tabs: it goes to Tasks, address and all. The theme
       button is not in this bar, so that the name has room: it is one press on, in ⋯.
     - The arrow's list (`#/projects/*`) has every project with its tasks and how many wait for you; a press opens its Tasks. The ones
       taken off the list stand last, each with **Put back**.
     - The project is a choice: the last one chosen on this device, else the first. Of a project with several boards (the
       shared one, a machine's own) it is the board chosen last here, also after a reload and with Back (t-16326).
       A project the person took off their list, on any device, is not opened on while another is left; it stands last in the choice under Removed. Opened by a link, or as the only
       one, it says that it was taken off the list and has **Put back** (F518664).
     - Under the bar are the window's project tabs (ADR-0024 Amendment C, S7b): Overview, Tasks, Flow, Team, Workspaces, Changes,
       GitHub and Project settings last, each where the project has it. They are one row that scrolls sideways with a fade at the edge
       that has more; no tab is in a menu, each takes a finger, and the current one is scrolled into view. The screen opens on
       Tasks (the window opens on Overview: on a phone a project is opened to act on it). Changes lists this project's folders only.
     - Each tab is the window's address (`#/projects/<id>/<tab>`, `#/projects/<id>` for Overview), so a link from the window opens
       the same tab on the phone, and Back steps through the tabs chosen. `#/projects` is this place, as `#/board` is.
     - The columns are tabs with their counts, drawn as chips (the chosen one filled) so they read apart from the project's tab row
       above them (t-11858). A card opens the agent that holds it, and **Review** opens the request it waits on, as in the window (t-16326).
     - **Show**, beside the search, opens a sheet with what the window has above its columns: the order, the grouping, and the agent,
       machine, role, label and priority filters, each named and where the board has it. The button says how many filters are on, and
       **Clear the filter** in the sheet takes them off; the words in the search stay. Tap outside, swipe down or go Back to close it.
     - On a short screen, scroll the project controls and filter out of view to read the cards. Each column scrolls independently.
     - When a project has multiple boards, the machine name identifies each local board.
     - **Team** opens the window's Team page with the same permissions, and **Tasks** takes you back to the columns (t-9589).
   - **Team chat** (`#/messages`). Its list of folders is the
     place itself. A folder or a message goes back to it. An empty list explains where messages will appear.
   - **Machines** (`#/machines`), the window's Machines page with the bar under it in place of Back. A machine opened there
     (`#/machines/<id>`) has the window's tabs (ADR-0024 Amendment C, S7c): Overview, Updates, Permissions and Settings last, one row
     that scrolls sideways, each a finger and the window's address (`#/machines/<id>/<part>`), so a link from the window opens the
     same part. Over the tabs it says its system, Hub or Standby, and online or not; its name is the page's title, and Back is All
     machines. If a link names a machine that is no longer listed, the page says so once connected and offers **All machines**.
     On All, each machine's agent group keeps the person's open or closed choice through tab and page visits and changes of width.
     The choice belongs to this window visit only: a reload starts the groups closed.
   - No count shows at 0.

   **More** (`#/more`, t-4421, the frame `phoneMore`) is no longer a tab. It is the ⋯ in the header of every place of the bar (Home,
   Agents, Projects, Team chat, Machines), so it stays one tap away (t-11613), and is a page, not a sheet over the bar. It keeps
   everything it listed before S7a except the two places now in the bar, each with its live fact while there is one:
   - **Changes** (`#/changes`): the files changed in every folder, a shared folder once.
   - **Clipboard** (`#/clipboard`).
   - **Usage** (`#/usage`): the fullest plan with its percentage, leaving out a plan whose machines are all offline.
   - **3D Office**.
   - **Settings** (`#/device`).
   - **Start an agent**, **Preview** (with "New suggestion" while it has one) and **Lock**, where this window offers them.
   - An agent not on screen that asked to open an address (ADR-0196 (C), t-11886), as the window's More ⋯ lists it, in a list of
     its own under "Asked to open an address" after the places, with Lock still last: the agent's name with the host under it,
     newest first, three and then a row counting the rest that opens Agents. A row brings the agent,
     whose line has Open; More never opens an address. The ⋯ has the window's dot and name ("More, an agent wants to open an
     address", "More, a new preview suggestion", "More, 2 new") until More is seen; the phone counts what its own More listed.

   Search is not there a second time. Changes, Clipboard, Usage and the 3D Office go **Back to More**. Team chat and Machines left More
   for the bar. Some rows also have a second place, closer to where they're used:
   - Settings is the gear in Home's header.
   - Start an agent is the + in Agents' header.
   - **Clipboard** and **Preview** are buttons on an agent's screen. The Clipboard opened from there goes back to that agent.

   **Team chat** is the window's mailbox (t-5993) as a stack (t-6063): `#/messages` lists All messages with its count, then its rooms and
   its direct threads, none marked as open (t-11057: To me, From me and Needs a reply are the mailbox's chips, Activity its switch). Tapping one
   opens `#/messages/<folder>`: its messages under the folder's name in the bar, with search and Mark all read, and **Back to Team
   chat** (the phone's own back goes there too). Tapping a message opens it at `#/messages/<folder>/<message>`, over the list, under
   its sender's name with the folder in a small line beneath: who
   sent it to whom and from which machine, its subject with task, file and commit chips, Reply, Mark unread and Archive, its text and
   attachment cards, and up to four messages of its thread. Opening it marks it read. **Back to messages** returns to the list, as do
   the phone's back and Archive; a message the folder no longer holds shows the list. All messages and a project's room list an accepted task's notice and a flow's message to the person among the
   messages, and To me the flow's messages, as the window does (t-6613). Under the message, the composer is one line,
   **Reply to <sender>**, until it or Reply is tapped: then it opens addressed to the sender with the text box focused, and folds again
   on another message or the list unless it holds a draft. The message scrolls as one screen with the composer pinned at its bottom, so
   with the keyboard up (the window follows the visible part of the screen) the header scrolls away and Send stays in sight; below
   420px of height the composer is three short rows (the recipient beside Send, the text, the hint).
   The board and Changes draw the same content as the side panel; Usage draws the window's All plans page (t-10263 S6, ADR-0024
   Amendment B): the plans as cards under a Plans head, then tokens by project, the fullest contexts and each machine's subscription accounts
   (ADR-0149); a machine's figures are Machines'. A project's board shows one column at a time behind tabs that say each
   column's count (Backlog 2, Doing 1, …; t-4141): it opens on the first column that holds a task, a tab stays chosen while a filter
   empties it, the tab row scrolls when the names do not fit and brings the chosen tab whole into view, and grouping by agent or
   machine keeps its lanes one under another. **Preview** (`#/preview`) lets an owner choose an app
   or enter a port. Each opens full-screen with Back. The other pages (machines, settings, this device, activity) keep their own page under the phone's
   bar: Back is an icon named where it leads, then the title and the theme, as on every other phone screen. **Edit theme** (palette or This
   device) opens the theme editor ([themes.md](themes.md)) as a screen of its own (`#/theme`) with Back.
   **3D Office** (`#/office`, the maintainer's option (b), 2026-12-06) opens the Office as a screen of its own with Back, in its narrow
   layout (the stage over Campus, Places and Traffic): where agents work, who needs you, what they wrote to each other. Under the scene
   are the touch hint and two buttons, **Time and labels** (the two choices, each one field, shown over the buttons while open) and
   **Camera views**, so the buildings' tags keep the stage's room; the opened **?** legend takes the whole stage and scrolls (t-10688). It answers
   nothing itself: its **Answer** (a Needs you row on Campus, or an agent's close-up) opens that agent's own screen, whose cards and bar
   answer with the phone's guard. A close-up keeps its Answer, with how long the request has waited, in a bar at the bottom of the screen
   while the agent asks, as the agent screen's own Allow and Deny bar is (t-3326,
   [close-up](screens/office-audit/2026-12-06-t3326-phone-closeup-dark.png)). The Office is no second place to say yes
   ([phone audit](../reviews/2026-12-06-office-phone-audit.md); screens
   [Office](screens/office-audit/2026-12-06-phone-office-dark.png), [Tools](screens/office-audit/2026-12-06-phone-office-tools-light.png),
   [after Answer](screens/office-audit/2026-12-06-phone-office-answer-light.png)).
   The switch at the top changes between the campus (**3D**) and the flat **Map**, with the window's names. The window's address of the
   flat map (`#/machines/map`) opens this screen on the flat map for that visit; no choice of view is saved, and Back goes where the
   person came from, or to Machines when the visit began there (t-12473).
   With more than three machines its campus tags only the two that matter most (someone waiting first, then the busiest), and leaves
   out the hub's and GitHub's tags (GitHub stays in the list below); the hint says how many more machines there are, with **Show in
   Places**, and a machine without a tag is still a tap on the map (t-6313 O3).

A notice's link to an approval (`#/approvals/<node>%2F<id>`, ADR-0046) opens the agent that asks once the window knows the request;
one already answered opens the list. A notice about an agent that waits or finished links to that agent (`#/agent/<node>%2F<id>`),
when the hub's `public-url` is set ([notifications.md](../design/notifications.md)).

## Approvals stay exactly as safe

Allow and Deny call the same signing as everywhere else: the browser's device key signs the answer and the machine checks it
(ADR-0020, ADR-0028, ADR-0061). A second tap sends nothing (the request is held until the first settles). When a machine that asks has
reported whom it trusts and this device is not among them, it would refuse Allow and Deny alike, so its requests show neither: the way to
be trusted stands there first (**Ask another device to approve** when one can, else the command for that machine, and **Settings**). In
the bar it takes the answers' place; over open cards and on the lists one notice names every such machine. The request stays readable,
and its answers come once the machine reports that it trusts this device. A machine that has not reported is not called untrusted, and
nothing is skipped or softened on a phone. A phone is trusted like any device: a card on another trusted device, or `agora node trust` on the machine.

## The terminal key bar

On a touch screen (`pointer: coarse`, a phone or a tablet) every terminal has one row of keys under it: **Esc**, **Tab**, **Ctrl**,
the four arrows and **Paste**. Paste is as wide as its word, so a longer word ("Yapıştır") is never cut (t-6579). When one row of
44 px keys does not fit (a 320 px phone, or 360 px with "Yapıştır"), they take two rows: Esc, Tab, Ctrl and Paste over the four arrows
(t-11071; before, the row scrolled and hid Paste past the edge).

| Key | Sends |
| --- | --- |
| Esc | `ESC` |
| Tab | `TAB` |
| Arrows | `ESC [ A/B/C/D`, or `ESC O A/B/C/D` when the program asked for application cursor keys (vim, less) |
| Ctrl, then an arrow | `ESC [ 1 ; 5 A/B/C/D` |
| Ctrl, then a typed character | its control code (`c` is `0x03`, `[` is `ESC`, space is `NUL`, `?` is `DEL`); one without a control form is sent as typed |
| Paste | the clipboard as the program expects a paste (bracketed when it asked for that) |

Ctrl applies to the next key only and shows that it is on. Pressing a key never takes the focus from the terminal, so the touch
keyboard stays open. Paste reads the clipboard only when pressed (the browser may ask); where it cannot, the button is not shown and
the keyboard's own paste works in the terminal. The mapping lives in `apps/web/src/terminal/keys.ts`.

## Size, safe area, landscape

- Every control in the phone window, the key bar and a page's title bar is at least 44 × 44 px (the widget kit's controls too, on
  any phone-sized window, touch or not); agent rows are 56 px tall (60 in the Nightfall look); the bar's answers are 52 px.
- In an agent's chat on a touch screen, every control in an entry takes a 44 × 44 px finger too. Rows (a group of steps, a step, a
  thought, a change), a code block's header and the "Show all" buttons grow to 44 px. The small ones keep their drawn size and grow an invisible target instead:
  the file chips (`.tap-target`, with their rows set wider apart so two targets never overlap), "Show the request", and a link in a
  sentence (`.tap-inline`: padding above and below each piece, which never moves a line; where it meets the words of a link on the
  next line, the words win). A reply's Copy sits under the reply, in its own row beside its time (t-11614 F13). A message's time-and-Copy row keeps its
  text's height, 4 px under the bubble, Copy its drawn size, and its 44 px target reaches into the gap below (a reply's row stays the
  button's height: a group of steps can sit right under it). A
  narrow window with a mouse keeps the dense sizes. `scripts/e2e-chat-touch.mjs` measures the targets in Chromium (#1073).
- Text uses the type scale only (the screen title is the 16 px title step); no phone file has a pixel font size.
- In the Nightfall look (ADR-0024 Amendment D, slice N7a) the screen is the canvas with the brand's glow at its top. The top bar
  stands on it with no rule, and the bottom bar on the deeper ground. Lists, cards and requests are raised on `surface-1` with a soft
  shadow, with no border and no line between rows (they come back when more contrast is asked
  for, a request's in its amber). A request keeps its warm tint, and the bar's current place is the brand's tile
  around its icon. On an agent's screen (N7b) the chat is the window's (no line on its boxes or your bubble,
  round chips, the gradient Send), and the tool buttons, notices, a folded request and the needs bar keep no line either, the bar
  on the ground. Order, chips and buttons are the same in every look. Classic and High
  contrast keep the framed look (`apps/web/src/phone/phone.css`).
- The page uses `viewport-fit=cover`; the bars keep out of the notch and the home indicator (`env(safe-area-inset-*)`), and pages
  keep out of a notch held sideways.
- With the touch keyboard open the window follows the visible part of the page (`visualViewport`; `interactive-widget=resizes-content`
  where the browser supports it), so the key bar sits above the keyboard.
- Held sideways the bars are slimmer and the bottom bar lays its labels beside the icons, or under them where five do not fit; the terminal takes
  the full width. With large text the labels grow only as far as all five stay whole in one row (t-19369).
- A phone watching a terminal that a bigger window also shows makes it phone-sized for both while it is open (the smallest
  window wins, so the phone is never cut off); the bigger window gets its size back when the phone leaves the terminal. Opening the
  keyboard shrinks the phone's view, and with it the shared terminal, until it closes.

## Install

The hub serves `/manifest.webmanifest` (standalone, the mark as SVG plus 192 and 512 px PNGs and a maskable 512 px one); the page
links an `apple-touch-icon` for iOS. There is still no service worker (ADR-0046): the installed window needs the network, as
approvals do.

## Checked by

`scripts/e2e-phone-frame.mjs` also checks the key bar at 320 × 640 and 360 × 740 (every key on the screen and a finger wide), a
board card's task number at 44 px on a touch screen, and that the file browser shows no key hints there (t-11071).
`scripts/e2e-phone.mjs` at 360 × 740, 390 × 844, 844 × 390 and 768 × 1024 on an emulated touch screen, and with the High
contrast and Large text themes at 360 and 390 px (44 px targets, the key bar fits); screenshots in both themes
in `docs/screenshots/phone/`; the needs-you bar in `docs/screenshots/phone-needs-bar/` (390 × 844, both themes; 360 px and Turkish too). `scripts/e2e-phone-changes.mjs` opens the review screen and the file browser at 390 × 844 and the
review screen again at 360 × 740 (fits, no sideways scroll). Unit tests: `apps/web/src/terminal/keys.test.ts`, `apps/web/src/phone/nav.test.ts`, `apps/web/src/phone/PhoneDock.test.tsx` (presses the real buttons: never Allow for a start request or a pairing request, disabled while the link is down, one answer at a time), `apps/web/src/phone/phoneGuard.test.tsx` (the cards' and the bar's dwell, once-only answer and window holds, across screens; the row density; the trust notice; no pixel font size in a phone file). Redesign screenshots of every phone screen at 390 × 844 with touch, both themes: `docs/ux/screens/phone-redesign-*.png`.

## Not in this rung

- No swipe gestures; Back is a button (and the browser's own back).
- A run on real phones (iOS Safari, Android Chrome), including installing to the home screen, is still to do.
