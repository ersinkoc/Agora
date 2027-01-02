# Visual language and simplicity

Two requirements that pull against each other: the product must look striking, and it must never feel
complicated. The answer is the same for both: a small number of strong visual ideas, applied consistently,
with everything else hidden until it is needed (ADR-0024).

## 1. Simplicity

### Three layers of depth (progressive disclosure)
| Layer | Question it answers | What is visible |
| --- | --- | --- |
| **Glance** | "Does anything need me?" | Home: attention strip + fleet of agent tiles. Nothing else. |
| **Focus** | "What is this agent doing?" | One agent full-size, its terminal or chat, one context panel. |
| **Deep** | "Let me inspect or change details" | Files, review, mesh, task board, usage, settings; opened on demand. |

A new user should be able to live entirely in Glance and Focus. Deep is never required to get value.

### UI vocabulary is not engineering vocabulary
Users see plain words; internal terms stay in code and docs (`glossary.md` lists both).

| Internal | In the UI |
| --- | --- |
| Node | Machine |
| Hub | "Your Agora" for the whole; **Hub** only as the role of the machine that runs it, in Machines (ADR-0024 Amendment A) |
| Worktree / branch | Workspace (branch shown on hover) |
| Integration level L0–L3 | Never shown; only "Terminal" and "Chat" views |
| Approval | Needs your OK |
| Lease | Locked by ⟨agent⟩ |
| Mesh | Team chat |
| Agent state `blocked` | Needs you |
| Agent state `done` | Finished |

### Turkish voice

Use formal **siz** forms in instructions, explanations, questions, hints, prompts, errors and confirmations across clients.
Write “Girin”, “Seçin” and “Yapabilirsiniz”. Keep the same form of address throughout a sentence.

Compact control names follow the neutral convention for Turkish interfaces. Keep short action labels such as “Kaydet”,
“Kapat”, “Göster”, “Aç” and “Vazgeç”, including menu items and key names. A button can say “Seç” while its hint
says “Bir klasör seçin.”

One Turkish word names one thing. **Pano** is the clipboard (the shared one is **Paylaşılan pano**; the right sidebar's tab is **Kopyalar**),
and the place of the projects and their tasks is **Projeler** (ADR-0024 Amendment C), never Pano. A shared board is
**ortak görev listesi** and a machine's own board is **makinenin kendi görev listesi**.
Use **görev tahtası** for a physical board drawn as an icon or visited in the Office.
An agent's effort is **Efor** wherever it is shown.

### Complexity budget
- At most **one primary action** per screen.
- At most **two visible side panels** at once; others are reached through tabs or the command palette.
- Navigation is at most **two levels** deep (project → agent). Machines are a filter, not a level.
- **Every setting must justify itself.** A setting exists only when no default works for most users;
  "settings are a failure of defaults".
- **Zero-config start.** Agent kinds are detected, names generated, colors assigned.
  The user chooses machine, project/folder and agent; creating a separate working copy is optional (ADR-0052).

### Measurable goals
- **Time to first agent:** from install to a running agent in the window ≤ 60 seconds.
- **First-glance test:** a new user identifies which agent needs them within 5 seconds of opening the window.
- **Usability sessions:** at least five users per phase exit from Phase 3 onward, findings filed as issues.

## 2. Visual identity

### Principles
- **Dark-first, light-equal.** Developers live in dark themes; light theme gets the same care.
- **Calm surfaces, vivid state.** Neutral, low-contrast chrome; color is reserved for agent state and the
  single brand accent. When everything is calm, the one agent that needs you is impossible to miss.
  Code (the file browser and the review screen) is content, not chrome: it gets muted syntax colours, derived from the
  theme's own colours mixed toward its text colour (`--syntax-*` in `parts/base.css`), never as loud as a state colour. A format-2 theme
  may set its own syntax colours ([themes.md](themes.md), ADR-0113); they are checked for readability on the code blocks.
  The review screen's changed lines are content too, and they are the one content colour that is not derived from the theme:
  `--diff-removed` (red, `#f87171` on dark and `#a82117` on light, in `tokens.css`) is fixed and not a theme token, so a theme file
  cannot set it. A deleted line is red, an added line is green (the Finished green), amber stays "needs you" and is never used
  for a deletion. A changed line says so by shape as well as colour: a `-` or `+` glyph and a 2 px bar on its left edge. The red
  reads at 4.5:1 or better on every built-in surface and on its own tinted row; the web tests check it. The changed words inside a changed line
  are the role's soft tint (`--tint-finished`, `--tint-danger`) with a 2 px underline in the role's colour, so the code's ink, the muted
  one too, keeps 4.5:1 on them. This documents a
  content-colour exception to "colour is reserved for state"; it does not change the state-colour rule.
  The same fixed red also names a chrome role, **risk** (`--color-risk` in `parts/base.css`, the same colour as `--danger` below), for the sign of an agent that acts without asking
  (ADR-0059, ADR-0090 Amendment A), a lightning bolt with no words whose meaning is its tooltip and accessible name. It is never amber, so
  it cannot be read as "needs you" or as the quota chip (an amber warning sign that always shows its percentage); shape (bolt against
  triangle) and the words in the tooltip carry the difference too, never the colour alone.
  A second exception, scoped to one card (ADR-0138): in a chat agent's log a **tool step** starts with a thin bar in the colour of its **kind**
  (read and fetch blue, search violet, edit, delete and move amber, run green, think and other grey; a failed call red), and its
  work line has the same bars in a row, one per step (Amendment A). These are the fixed `--kind-*` tokens (`tokens.css`, never a
  theme colour, checked for 3:1 on every built-in surface); they name a kind, not a state, always sit beside the
  step's verb, and are used nowhere else, so outside those lines amber still means only "needs you" and blue and green still
  mean working and finished.
- **State is color + shape + motion + text.** Never color alone (color-blind safe, WCAG 2.2 AA).
- **Colour is a surface, never a stripe** (ADR-0102). State and identity show as soft tinted backgrounds, hairline borders, pills and
  avatars, never as a thick bar on one side of a card, row or tile. The only edge bars are content conventions: the diff's 2 px line bar
  above (in a chat, a quote stands on its own ground, and what a failed tool call printed on the danger tint, ADR-0138 Amendment A). A soft tint of a state colour is allowed as the background of the thing in that state,
  and a soft tint of a project's colour as the background of the head card in project-first view (ADR-0113).
- **One meaning per colour** (ADR-0102). Amber means only "needs you", and a limit that is
  nearly used up (from 80 %): the quota warning sign with its triangle and percentage, a plan's ring and its state. A limit that is used up is red.
  Only a button answering “Needs you” and a count of what waits for the person use the fixed `--needs-fill` (#fbbf24) and `--on-needs` (#1c1300), with an edge in `--state-needs-you` (ADR-0024 E).
  Red is the one **danger** role (`--danger`, the fixed `--diff-removed`, never a theme colour): a failed agent, errors shown to the
  person, deleted files and lines, destructive actions (Forget, Remove, Delete, a destructive dialog's primary button) and acting without
  asking (the risk sign, an Allow that lets an agent act without asking, a switch that turns it on). The accent is the brand: selection,
  primary actions, links. Green is finished and online; blue is working. Neutral facts (an OS, a version, a branch, a count of changed
  files) are grey tags, never a state colour.
  On the screens (redesign PR 3): errors and refused actions are `text-danger`, and so are a failed tool group in the chat, the options
  and notes of a start that would not ask, and the confirm box of a destructive or acts-freely choice (close a working agent, drop a
  queued message, turn asking off); a deleted file's mark is red; change counts are grey tags or chips; an offline machine's dot is the
  idle grey; a "run" step in the chat is the working blue; a list cut short or out of date is a neutral accent-tinted notice; a hint (two
  machines change one project, a device that does not trust this browser) is plain text. The terminal's search matches are the theme's
  accent mixed toward the terminal background (opaque, as xterm needs; recomputed on a theme change), the current one stronger with a
  full accent border, and the terminal's text stays at 4.5:1 on both. Besides "needs you" and the quota sign, amber stays in two places: a
  usage or context meter at 80 % or more (the quota sign's family) and the muted syntax colours mixed from it. A web test lists every
  file that uses the amber token or its classes, with a count and a reason, so a new use has to be one of these.

### Agent state language
| State | Color role | Shape | Motion |
| --- | --- | --- | --- |
| Working | cool accent | filled dot | slow, subtle breathing pulse (respects reduced motion) |
| Needs you | warm amber | ring with notch | gentle attention pulse, sorts to the top |
| Finished | green | check | single settle animation, then still |
| Idle | neutral | hollow dot | none |
| Unknown | muted | dashed ring | none |
| Failed | danger red (ADR-0102) | cross in a ring | none |

**As a ring** (`StateAvatar`, which draws `StateRing` round the agent's logo; t-13513): wherever an agent of now is listed, in the
Agents list, on tabs, in pane heads, on tiles, Home, the phone, the board, the team page and the open message of Team chat. The rows of
a conversation or of Team chat say who wrote, so their logos have no ring. The logo is round inside a ring, and a row or a tab with a
ring has no second state mark at its end. The same colours, each with its own shape, so a state is told without colour and without motion:
working an arc that turns and fades out at its tail (it says "at work", never a share of it), needs you a ring with its notch at the top right, round the amber dot, with a gentle
fade, finished a whole ring, failed a heavy one, idle the lower half, unknown a dashed one, an unreachable machine's agent the same dashed
one, its logo pale. No ring may turn that the window cannot vouch for: while its own connection is lost, every running agent's ring is that
dashed one too, and the words stay what they last were. In a tile's or a card's head the mark is in the agent's own colour. The state's
word is written beside it or, where there is no room, in its tooltip and for a screen reader.

**Busy in the background** (t-19505). An agent whose turn is over while programs it started still compute says "Idle · busy in the
background" ("Idle · background" where that is too long, "In background" on a row of one line beside the name), in Idle's own mark and
colour: it can take a prompt, and nothing that goes by the state changes. Read from the figure of what it uses (`net/agentLife.ts`): over
0.15 of one processor core, the line under which a program only waits, for two readings in turn; under it for two, and the word goes. A
figure that stands 25 s counts as two, since a machine says at once what crossed the line. A program that waits (a download, a sleep, a
server at rest) uses nothing and reads as plain Idle; so does an agent without a figure, one on a machine that says nothing for two
minutes, and every agent in a window just opened, until its next figure. It is not told of as finished and idle while it lasts, for
ten minutes at most. In the Office it is not stalled and not on a break: it stays at its desk, and the counts keep it under idle. A board
card too narrow for the longer word and the machine's name says "In background".

**Quiet.** A working ring turns only while the agent gives signs of it: an answer, a change of its activity line or its state, or its
programs use the processor. After two minutes without one the ring stands still in six pieces; the state stays Working. Where its machine
names the tool that runs, the row says it from then on ("Waiting for inbox_wait, 6 min"); otherwise a chat agent says "Quiet 4 min", and a
terminal agent, whose waiting tool is not named, says so in its row only after 30 minutes and in the tooltip before. An agent that
reports neither, or whose processor use is not heard of, is never called quiet. A time in which
the window heard nothing (the machine away, this computer asleep) does not count. The rule is
`apps/web/src/net/agentLife.ts`.

Only `transform` and `opacity` move, and nothing moves with reduced motion. Where the ring is
drawn, a filled pill is kept only for **Needs you** and **Failed**; Working, Finished, Idle and Stopped show the ring and their coloured
word without a fill (Amendment B, K4).

**Finished, not seen yet** (an agent that finished while the person was not looking at it) is the Finished green and its check, in a
tinted disc on a row or a tab and a **New** pill on a tile, never amber, a dot on the avatar or a bar; it is not a state of its own and goes
once the agent is seen ([main-window.md](main-window.md#sounds-and-a-finished-mark-that-lasts-until-seen)).

An agent that ended with an error or could not start is **Failed**; one stopped on purpose is not, and stays neutral. The widget kit's
status pill draws Failed in red, and so do Home's tiles and counts (redesign PR 2) and the phone's lists (PR 13); the screens that still
draw it in neutral ink (the agent list) switch over as they adopt the kit.

### Agent identity
- Each agent kind shows its brand mark (provider logos used per their trademark guidelines; models.dev provides
  provider logos for model providers).
- Each agent *instance* gets a stable generated accent and short name ("claude · amber", "codex · teal") so
  several agents of the same kind are distinguishable at a glance. Two agents whose generated names read the same get their number
  after it ("shell · rose 2"), in the window and the terminal client alike. The accent is drawn as the agent's avatar (a soft square with a ring
  and the kind's mark, or its first letter when the window has no mark for it) beside its name, never as a coloured edge of a tile or row.
  In Settings › Appearance, **Agent look** can switch that mark for this window from the default **Logo** to **Character** (a lazy-loaded
  silhouette mask per kind family) or **Emoji**, keeping the same state ring, needs-you dot, and leader crown.
  The marks are the tools' own one-colour icons from the ACP registry (vendored with it, ADR-0092), drawn in the text colour so they
  follow the theme; `manifests/agents/icons.json` names the icon of each kind that is not a registry kind (Claude Code, Codex, opencode,
  Antigravity, WrongStack): a registry icon, or one of `manifests/agents/icons/`, a tool's own one-colour mark that is not in the
  registry (WrongStack's five blocks, from its own repository; the table's `sources` says where each came from).
- **Team roles** (ADR-0155, t-11062): each role has one mark, a line icon of the window's set: the leader a crown, a developer a file
  of code, a reviewer a shield with a check, communications a megaphone, the board keeper a board; a specialist (ADR-0185) its own
  icon; a helper another agent started a corner arrow before "started by". The role is a quiet outlined chip (`RoleBadge`) after the
  agent's name wherever it is named (the Agents list, the pane's head, a Home card's first tag, Team chat, the map, the phone's rows
  and its agent screen); on a narrow screen a chip shows its icon and keeps its word for a screen reader. **The leader is never in
  doubt:** its chip's crown is in the accent colour and its word stays at every width but the narrowest rows; its avatar wears an
  accent crown on the corner opposite the needs-you dot at the middle and large sizes (Home cards, the map; the small row avatar
  would be too busy, its chip carries it there), and an avatar standing alone says "Leader" in its name; it comes first in Home's
  groups and the Agents list's groups. The chip is not filled: a filled chip reads as a button and would outshout the screen's one
  primary action. The terminal client (`agora tui`, t-11227) has no icons: it writes the role in brackets after the agent's name, in
  its lists and so in a pane's title, "[★ Leader]" for the leader and the role's word for the others, the same with NO_COLOR; the
  team's running leader, with its helpers, comes first in its group, as in the window.

### Signature visuals
- **Live tiles:** fleet tiles show a miniature live preview of the agent's terminal or latest chat line,
  rendered from cell snapshots at a low frame rate (performance budget applies).
- **Activity sparklines** per agent and project from output and token rates.
- **Attention strip:** one horizontal strip at the top listing everything that needs the user, oldest first.
- **Smooth focus transition:** a tile expands into the Focus view (shared-element transition ≤ 250 ms).

### Foundations
- **Typography:** one sans family for UI, Inter Variable, shipped with the window (Latin and Latin Extended woff2, no network;
  ADR-0024 Amendment B), and one monospace for terminals and code; a short type scale (12/13/14/16/20/28). Weights: a name 500, a
  title 600, the page title 600 with slightly tight tracking. Figures are tabular everywhere, and only the figures: the shipped font's
  tabular forms are cut to the digits, so a hyphen, a space and a comma keep their own widths ("login-fix", never "login - fix").
  A language that writes Latin Extended letters (Turkish) fetches that face as it is chosen, before its first letter is drawn.
- **Spacing:** 4 px base grid.
- **Type roles:** caption 12 (meta, tags, counts), body 13 (rows, text), strong 14 (card and section titles), title 16 (panel, dialog
  and group titles), page 20 (page titles, stat numbers), display 28 (the pairing number). Section titles are sentence case.
  A window drawn as a canvas (Nightfall; ADR-0024 Amendment D decision 5) sets its heads larger: a page head 34 at weight 750 and
  tracking −0.03em, with its facts line under it; a list's head (the list beside the bar, Team chat's message list) 22 at 700; a
  section head (a group's name and count in the main area, "Working 3") 15 at 650 in the text's colour. Each is a step of the
  theme's base text, and the canvas gives a page 32 px of room. Classic and High contrast are drawn flat and keep the sizes above.
- **Radius and depth:** small corners (xs 4, s 6, m 8, l 10 since t-15766; 8, 12, 14, 20 before it). Full round is for avatars, dots,
  counts, meters and switches only; a chip, a segment and the search field take `--pill` (s) and `--pill-in` (xs). Depth from surface tone.
  **One elevation** (ADR-0102): overlays (dialogs, menus, the palette, toasts, tooltips) use the raised surface (`--surface-raised`)
  and the overlay shadow (`--shadow-pop`). Cards, tiles, Settings groups and stat tiles carry the theme's one soft shadow (`--shadow`,
  Amendment D decision 3), which a theme's `shadow: none` turns off; pages, panels and rows carry none.
  **Colour, not lines** (Amendment D decision 3, the kit's slice N3a): a card, a group, a chip, the segmented track and the rows have no
  border, and are told apart by tone. Their 1 px box stays, in `--edge`: transparent by default, the theme's border where the window
  is drawn with lines (Classic and High contrast, `data-layout="flat"`), with more contrast asked for and in forced colours, so nothing
  moves when the lines show. A theme's own `cards-line` still draws on cards. Counts are round; pills, chips and
  segmented controls have small corners.
  The chosen row is brand-tinted (`--tint-chosen`: the accent at 16 % over a card in Dark, 10 % in Light). A window drawn with lines
  keeps today's look whole (Classic is "today's values", decision 1): its cards stay flat,
  its chosen row keeps `--tint-accent`, and a hovered card only strengthens its line. Selection keeps its mark:
  a selected card's and a pressed count's accent ring, the segmented thumb's neutral edge, a chosen tab's underline. In Nightfall the
  chosen segment sinks into the canvas tone (`surface-0`) inside its track and keeps its ring, and a setting's select and plain button
  are soft chips in the inset tone whose line is `--edge` (a theme's own inputs or buttons line still draws; slice N2e-4,
  `design/nightfallPlaces.test.ts`). An agent pane's views are the mockup's pill (move 5, slice N2e-5): 2rem high, the chosen view
  sunk into the canvas tone in its word at 650, its ring the edge. The Agents place's panes are one
  frame, not three (t-15766; slice N2e-6 before it): bar and body in the card tone fill the page, set apart by `space-2` with no line
  between them, and the agent's screen fills its pane in the theme's terminal colour, with no margin or corners of its own; a theme's own pane spacing, lines or bottom
  bars win, and more contrast and forced colours outline each card (`shell/nightfallPanes.test.ts`). **Tone, not lines**
  (Amendment B, K3; t-15766): a quiet button or chip stands on `--fill`, a field on `--field` (the text colour at 8 and 6 % over what lies
  under it), and the lines of buttons, fields, badges, heads and cards are `--edge`: none on a canvas. What floats (menus, dialogs, tips),
  the request card and an empty place to drop on keep a line. The neutrals lean toward the accent's hue, borders are faint hairlines of that hue, and no card sits inside a card;
  rows and groups inside a surface separate by tone and spacing (High contrast keeps solid borders). A raised dark surface may carry a
  1 px inner top highlight, part of the surface and not a second elevation. **The framed look** (Amendment B, the makeover mockup): the
  window's frame (top bar, icon bar, status bar) is `surface-0` with no lines of its own; the panes it holds (the second area, the main
  area, the right sidebar) are `surface-1`, and the main area's cards and tiles sit back in `surface-0` unless a theme gives cards their
  own colour: one token (`--color-card`, fed by `--card-base` on the main area) for every kind of card, Needs you's request card in the
  same tone on the base tokens (ADR-0113's floor); `design/cardTone.test.ts` holds it. On a canvas (Nightfall, ADR-0024 Amendment D
  decision 3) every request card is warm instead: the "needs you" hue at 7 % over `surface-0`, still the base tokens, with no outline
  (it comes back with more contrast asked for) and its change in the darker `inset`; its primary button, as every primary button
  there, carries the brand gradient (decision 2). `design/nightfallRequest.test.ts` holds it. The phone has no frame (one surface edge to edge, the Phone
  mockup): its page is `surface-0` and its cards and groups are raised in `surface-1`, so a card stands one step off its page there too
  (t-10263 S6). The frame's lines come back with more contrast asked for, and forced colours draw them.
- **Where main is today:** the widget kit follows the no-stripe, one-meaning, one-elevation and sentence-case rules above. The screens
  reach them as they adopt the kit (the redesign plan's PRs 2–13). Home has (PR 2): its tiles are flat cards with an avatar and a status
  pill, its counts are stat tiles and what needs you is request cards, with no stripe, glow or moving foot line. Settings has (PR 8), and
  My machines and its forget dialog have (PR 9), their animated links gone. The Agents list, the pane tabs and bars, the rail and the file
  rows carry the avatar and a tinted selection with no bar (PR 7). The chat view, the board and the Usage panel are on the kit
  (PR 12; `docs/ux/screens/polish-redesign-*`): one status pill, the agent avatar in each turn, the acts-freely sign as a red-tinted tag
  beside Mode, board columns with a mark and hue, Usage stat tiles. Until the rest follow, existing overlays (except the command
  palette) use the older `--shadow` and other screens keep their selection bars. No section title is an uppercase label any more: the
  global `h2`, the theme editor's sections, the Agents list's title and Settings' group titles are sentence case at the strong step
  (visual pass 2026-11, finding 12). Amber
  means only "needs you" everywhere (PR 3).
- **Motion** (ADR-0024 Amendment B, K2, replacing t-3703's tokens): one token set, durations 120/200/320 ms and an enter of 420 ms,
  easings standard `(.2,0,0,1)`, out `(.16,1,.3,1)` and spring `(.34,1.4,.5,1)` (the spring only for a press and a selection). Nine
  named motions, each with a purpose: **enter** (8 px rise and fade, 30 ms stagger for at most 8 items), **press** (scale .96 and back),
  **selection slide** (the chosen mark of the rail, tabs and segmented controls moves to its new place), **switch**, **arrival** (a new
  request rises in once, with an amber tint that fades), **count tick**, **finished settle** (the ring fills and the check draws, once),
  **state rings** and **toast**. Only `transform` and `opacity` animate, except the finished ring's fill and check (at most 40 px,
  once); a hover's colour change (≤ 120 ms) is not motion. Loops only for a live state: working (its arc, or its dot's breathing) and needs you (its ring's or dot's pulse), and a
  loading placeholder's slow pulse. Never in
  the terminal or a hot path, never in the way of input; all of it off under reduced motion (the durations become 0). Main reaches
  this vocabulary through the slices S1–S7 of t-10263; until then the older tokens still exist.
- **One page frame (t-19487):** the page's own scroll area (`.shell-scroll`) alone decides its edges. Every page and every tab fills it from
  edge to edge; none centres, caps or pads itself again. Title rows are equally high, with one gap under them. Wide room goes to columns of
  cards (Settings' from 72rem in two, read across; rows in a wide card end at 50rem); long prose keeps about 70 characters inside its card. Only
  the agents' panes, the Office, the Map and the chat's lines use the whole area. A part that holds its own column elsewhere (the phone, a
  dialog) is a `.page-part`.
- **Icons:** one outline icon set, one stroke width: Lucide (ISC), vendored into `components/iconSet.ts` by `scripts/vendor-icons.mjs`
  with no runtime package, on its 24-unit grid. The marks of the systems a machine runs (Windows, macOS, Linux) are our own, on a
  16-unit grid (t-3703).

## 3. Design system in code

The Windows desktop window uses the current work screen's header as its title bar. The three window buttons stay at the end of the bar
across navigation and narrow layouts, and the empty parts of the bar can move the window. Sign-in and standalone demos use the system frame.
- **Tokens first:** colors, type, spacing, radius, motion, and state colors defined once in `design/tokens`
  and generated for the web client (CSS variables), desktop, and TUI (truecolor/256-color mapping).
- **Themes are token files** (ADR-0068, `themes.md`): built-in Dark, Light, High contrast, Large text, Slate and Sand, plus
  the person's own, checked for WCAG AA contrast before they are shown (the derived colours below too, as a warning). Text and spacing sizes are rem-based so a theme's
  text size (and the browser's) scales them; components never use pixel font sizes.
- **Large text.** At twice the default browser text size, long actions wrap and tall prompts scroll. In the machine removal
  dialog the list scrolls in its row when height permits. With little room the whole dialog scrolls together so every checkbox
  remains reachable above the refusal option.
- **Widget kit** (`apps/web/src/components/kit/`): one widget per job, and every new or changed screen reuses them instead of setting
  its own padding, border or colour:
  Button (primary, secondary, ghost, danger, danger-ghost; sm and md), StatusPill and Pill, Tag, AgentAvatar (the agent's colour and
  the first letter of its kind: identity lives here, not on a tile's edge), Card, ListRow (the current row is an accent tint, no bar),
  SettingRow, SegmentedControl (a radio group: arrows move and choose; red when its chosen item lets an agent act without asking), Toggle (a switch; red when it lets an agent act without asking),
  FilterField (the one filter field of every list and page: the search icon inside it, 32 px, the inset surface; S4),
  StatTile (only Needs you is tinted, and only above zero), Callout (a tinted box with an icon chip, never a side bar; in a dialog narrower than 17rem of content, such as on a 300 px phone, the chip shares the title's line and the body takes the whole width), EmptyState
  (the subject's icon on its colour, green for "all clear", then a title, one line, at most one action; Home's first run, the one
  page-sized empty state, has a primary and a secondary action),
  CopyChip (a command or id in mono with Copy; where the clipboard is missing or refuses, it selects the text and says to copy it with
  the keyboard), Tooltip, KeyValue and ConfirmDialog (a question before something destructive: an overlay with a red icon chip, the safe
  answer first and focused, the destructive answer as a red button). They use tokens only and logical properties, grow to the 44 px
  touch target on a touch screen, and respect reduced motion.
  A place's list and a thing's detail (ADR-0024 Amendment C) are drawn with the same kit:
  - **List side:** SegmentedControl `chips` (the filter chips above a list); ListRow `overview` (the list's first row, for all of its
    things: bolder, a hairline under it) and `sub` (a muted second line); ListGroup (a group's head and its count, in the needs-you
    colour only for the group that is what needs you); and BulkBar with `useRowChoice` (the toolbar of what can be done to the chosen
    rows: their count, the place's buttons and Clear, drawn only while some are chosen; its count is said through a status line that is
    there from the start).
  - **Detail side:** MainHead with `lead` and `state` (one header: the avatar or icon, the name with its state, the facts under it, one
    primary action at the end); DetailTabs (the sections as a row of links, the current one `aria-current="page"` with the accent
    underline, Overview first and Settings at the row's end; a row that does not fit scrolls sideways with a fade and never folds a tab
    into a More, with a focused or selected tab scrolled clear of the fade); and AppliesTo (the line above settings that says which things they change, and where the same setting is for more).
- **Derived colours** (`parts/base.css`, not theme tokens, so every theme, a user's too, gets them): a soft tint (`--tint-*`) and a hairline
  (`--line-*`) per role (accent, working, needs you, finished, danger, idle), `--danger` and its label colour `--on-danger` (both fixed
  per scheme in `tokens.css`, never the theme's on-accent, so a theme cannot make a filled danger button unreadable), `--surface-raised`,
  `--border-strong`. The chosen segment of a segmented control has a neutral edge, a risky one a red one. A count of what waits for the person is one amber with dark ink in every theme (`--needs-fill`, `--on-needs`), edged in the theme's own amber. Text on any tint, the red on every surface and an agent's initial on its badge reach 4.5:1 in every built-in
  theme, and control indicators (a switch's track and thumb, a filled button, a selected ring, the focus ring, a role's icon on its chip)
  reach 3:1; a test computes both from the real tokens. The theme editor computes the same pairs from one shared table
  (`themes/tints.ts`) for a person's own theme and warns about any below its minimum (`themes.md`); the test holds that table equal to
  the kit's rules. The `--line-*` hairlines are
  decoration around a tinted surface whose icon and words carry the meaning, never the only sign of a control or a state, so they are
  only held visible (about 1.5–2:1), not to 3:1.
- **Scrollbars:** fine-pointer screens share a thin bar with a transparent track, a visible quiet thumb, and stronger hover/drag
  colours derived from the theme. Native bars are 8 px where the browser supports an exact width (Firefox uses its `thin` width).
  Existing hidden tab bars stay hidden. Touch-only devices keep system bars; a hybrid device with a mouse uses the same thin bars
  as other fine-pointer screens. Forced colours keep a clear system-colour bar.
  Terminals paint a 6 px stripe inside xterm's unchanged 14 px hit rail: fitting, columns and automatic hiding stay the same.
  There is no reserved gutter and no scroll listener. The quiet resting thumb reaches 1.8:1 on every shipped theme's surfaces and its
  terminal background, including both sides of starter themes; hover and drag reach 3:1. A person asking for more contrast gets
  3:1 at rest too. `design/scrollbars.test.ts` checks the real palette tokens.
  In a narrow Agents panel a group's heading keeps the name's twelve-character floor and shortens its middle, and a machine's has smaller gaps;
  counts, icons, offline words and row height stay in place. The complete name and offline context remain in the tooltip.
- **Component gallery:** every component rendered in all states, both themes, and an RTL locale; this is the
  review surface for UI pull requests. The widget kit is its first section.
- **Visual regression tests:** screenshot tests for components and key screens in CI.
- **UI pull requests** include before/after screenshots or a short recording in both themes.

## 4. Brand
Logo, name, and identity (open question Q1) deserve a human designer. Coding agents implement the design
system; they should not invent the brand.
