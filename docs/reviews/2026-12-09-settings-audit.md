# Settings: audit and plan (t-5516, with t-5503)

Date: 2026-12-09. By mac/agent-67 for agent-204 and the maintainer. Status: **OK'd by agent-204 (2026-12-09)**, its open questions decided as proposed; built in the order below, one push a step.
It builds on [the regroup](2026-12-07-settings-regroup.md) (t-3703, approved), which gave Settings its place, its eleven sections and
four groups, and on [round 10's sweep](2026-12-09-ui-round10-sweep.md) findings 4, 5, 7, 10 and 11.

## How it was looked at

- A real window: the browser harness's throw-away hub and node (`scripts/browser-harness.mjs`, fake agents), so the hub's sections
  (Sign-in and lock, Devices and trust, Shared with agents) show too. Built from `main` at 6bb0b278b.
- Every section in both themes at 1440 × 900, 1024 × 768 and the phone at 390 × 844 in Chrome, and at 1440 in WebKit (the desktop
  app's engine on macOS). Beside each shot: the section's text, targets under 24 px (44 on the phone), cut text, a page wider than the
  window. About 140 shots; the ones that show a finding are in `docs/screenshots/settings-audit-2026-12-09/`:
  - `settings-appearance-chromium-390-light.png`: the phone's old page and its tabs (1);
  - `settings-appearance-chromium-1440-dark.png`: Agents lit in the icon bar, the right panel beside Settings (6);
  - `settings-agents-chromium-1440-dark.png`, `settings-agents-chromium-1024-light.png`: the wall of cards, "(structured)", the cut
    name (4, 5);
  - `settings-keyboard-chromium-1440-dark.png`: command ids (4); `settings-terminal-chromium-1440-light.png`: "1.0 = standard" (4);
  - `settings-devices-chromium-1440-light.png`: the device named by its id (4);
  - `settings-helpers-chromium-1440-dark.png`: "Helper" under "Helpers" (7); `settings-advanced-chromium-1440-dark.png`: one switch (7);
  - `settings-sign-in-chromium-1440-dark.png`: open password fields, the stray line (7); `settings-sign-in-webkit-1440-light.png`:
    the 21 px drop-down in WebKit (7).

## What is already right

- One section at a time on the desktop, short sections (at most 4–6 rows except Agents and Keyboard), grouped as approved.
- No page wider than the window, no page error, no text below contrast in either theme.
- The regroup's merges are built: one "Notifications in the background" row (Off / Without names / With names), sounds folded to one
  switch, the terminal's preferences in Settings, Machines out of Settings.

## Each section: what it is for, and what to keep

"Changed" says which rows people actually change (from what the rows are for and their defaults; there is no usage count to read).

| Section | What a person comes for (its one line) | Changed | Fold under More, or go | Said twice / wrong place |
| --- | --- | --- | --- | --- |
| Appearance | "How the window looks: colours and language." | colour scheme, language | Edit theme, the gallery, theme sync (fold) | the phone repeats it inside its long page |
| Notifications | "How the window tells you an agent needs you or is done." | background notifications, sounds | nothing | Needs you and Sounds are two cards on the phone |
| Terminal | "How terminal panes draw text." | line spacing, copy on select | lines of history, readable colours (fold) | the pane's `…` keeps its link here: right |
| Keyboard | "The keys for each command." | a few commands' keys | keys that stay as they are (fold); command ids (Advanced) | none |
| Agents | "What each machine can start, and adding one." | nothing (it is read only), Add an agent | the 23 not-tried cards (fold) | agents' updates (t-5518) belong to Machines, linked from here |
| Helpers | "Agents you start in one click for chores." | Add, which one Helper uses | nothing | header "Helper" vs section "Helpers" |
| Shared with agents | "Servers and skills every agent gets when it starts." | Add, the Agora guide | nothing | none |
| Plugins | "Panes others wrote, and what they may see." | Manage plugins | nothing | in the "Agents" group, but plugins are panes of this window: move to "This window" |
| Sign-in and lock | "How you sign in and when this window locks." | passkey, screen password, idle lock | the password's three fields (behind Set/Change password…) | "1 session" and "You're signed in only here." |
| Devices and trust | "This device's name, and the devices and machines that trust it." | the device's name | the fingerprint (fold: needed only when a machine asks) | the request card names a device by its browser, this page by its id |
| Advanced | "Choices most people never need." | rarely | its one switch; it grows with command ids and export/import | holds one row today |

## What is missing, and where it goes

| Missing | Where | Note |
| --- | --- | --- |
| Agora's own version and updates | a new section **About and updates**, last before Advanced: the window's, the hub's and each machine's version, and "Up to date" / "An update is ready" | ADR-0019 Amendment C accepted 2026-12-09 (t-5509); until it is built, versions only |
| Reach from anywhere (t-5517) | a new section under Security, owner only: **Reach from anywhere** | the place t-5517's plan asks for; its own card builds it |
| Agents' own updates (t-5518) | Machines → a machine → Agents; Settings → Agents links there | per machine by nature; not copied into Settings |
| Agents' accounts (signed in, plan limits) | Usage has them (Subscription accounts, Plan limits); Settings → Agents links there | link out, don't copy |
| Which machines trust this device | Devices and trust: "Trusted on 1 machine" names the machines when opened | today only the count |
| The project list (remove, order) | Home and the places' lists (t-5494's Remove from list) | link out from Advanced is enough |
| Export and import of settings | Advanced: **Export settings** / **Import settings** of everything in the register (B), as Keyboard does for keys | new; the file holds no secret (nothing kept on the hub is exported) |

## What is wrong, ranked

1. **The phone still shows the old Settings (L).** At 390 px the window draws `pages/DevicePage.tsx`: one page of 614 lines, every
   card one under the other, with the old cards (Needs you and Sounds apart, a Machines card, "Helper") and without Terminal, Plugins
   and Advanced. Its tabs are the old cards and run off the screen (round 10, 4). Two Settings to keep the same, and the phone's is
   the one the regroup retired. (This run had no touch pointer, so its count of phone targets under 44 px is not one: on a touch
   screen the window's `pointer: coarse` rule grows buttons, fields and switches to 44 px. Step 6 measures the phone with touch, as
   `scripts/e2e-phone-frame.mjs` does.)
2. **No way to find a setting (M).** Eleven sections and about 45 rows; nothing searches them. The command palette finds commands,
   not settings. Keyboard has its own search for its list only.
3. **No defaults to go back to (M).** Only Keyboard has Reset all. Nothing shows which rows differ from the default, and no row or
   section can be put back.
4. **Internal words (S).**
   - Agents: "Untested" with "From the ACP registry" (`agents-untested-desc`) and "Listed by: ACP registry" (`agents-source-registry`)
     (t-5503), on 23 of the 30 cards.
   - Agents and Helpers: "opencode (structured)", "Antigravity (structured)", "WrongStack (structured)": the manifests' display names
     (`manifests/agents/*-acp.toml`). Beside them "Codex" twice and "GitHub Copilot" twice (a terminal kind and a chat kind of the same
     program, told apart only by "Terminal" or "Chat" under the name).
   - Keyboard: each command shows its id (`palette.open`, `attention.next`) under its name.
   - Terminal: "Row height 1.0 = standard" with 1.0 / 1.1 / 1.2.
   - Devices and trust: the device's name is its id, "web-5128b22e31470a95" (round 10, 10; t-5503); the device request card
     already names a device by its browser (`deviceLabel`).
   - Sign-in and lock: the session row shows "127.0.0.1".
5. **The Agents section is a wall (M).** 30 cards in two columns, the 7 that are installed first, then 23 untested ones from the
   public list, with no search and no fold. At 1024 "Antigravity (structur…" is cut. Each card's links (licence, home page) are 16 px
   tall when opened.
6. **The window around Settings (S).**
   - The icon bar highlighted Agents as well as Settings while Settings was open, in this run's shots; a later run on 132944551 did
     not show it. Step 2 checks it again before changing anything.
   - The right panel (Needs you) stays open beside Settings and takes 320 px from a place that needs none of it.
7. **Small things (S).**
   - (Measured, not counted: every switch is drawn 36 × 20 and, in WebKit, the drop-downs 20–21 px tall. Each stands alone in its
     row, so WCAG 2.2's 24 px rule holds by its spacing exception, and on a touch screen they grow to 44 px.)
   - Sign-in and lock: the password fields are always open (the regroup put them behind **Set password…** / **Change password…**, not
     built); "You're signed in only here." sits outside the card's padding, and says what "1 session" beside it says.
   - Helpers' header says "Helper", its section "Helpers".
   - Advanced holds one switch.

t-5503's two items outside Settings, in the same plan:

8. **Machines' "Hub" pill (S):** the machine that runs the hub carries `shell-machine-hub = Hub`. Not a fault: ADR-0024 Amendment
   A (Accepted) makes Hub and Standby visible as machine roles; only visual-language.md's vocabulary row still said "invisible", which
   is why the sweep counted it. Step 1 corrects that row and keeps the pill.
9. **Usage's bare numbers (S):** a project row reads "3 agents · 0" and "Tokens by project" shows "0 —" with an empty bar.

## The plan

### The order

- **This window:** Appearance, Notifications, Keyboard, Terminal, Plugins (Plugins moves here: they are panes of this window).
- **Agents:** Agents, Helpers, Shared with agents.
- **Security:** Sign-in and lock, Devices and trust, Reach from anywhere (t-5517, owner only).
- After a gap: About and updates, then Advanced.

Each section's head carries its one line from the table above; the list shows names only.

### A. One Settings, desktop and phone (finding 1)

The phone uses the same sections and groups (`shell/places/settings/sections.ts`): its Settings page lists the groups and sections
(the second area's list, full width, 48 px rows), and a section opens as its own screen with a way back to the list. `DevicePage` is
kept only behind its old anchors until nothing links there, then removed. Every control on the phone screens at 44 px.

### B. Every setting in one register (the base for C, D and search in the palette)

A small typed list in `apps/web/src/settings/register.ts`, one entry per setting row:
`{ id, section, labelKey, descKey?, keywords?, default, read(), write(v), advanced? }`. The rows the sections draw read their
label, value and default from it. Lists (Keyboard's commands, Agents, Helpers, Shared, Plugins, sessions, devices) are not
settings and stay as they are; their section is in the register as a whole, so search can find it.

### C. Search (finding 2)

A **Find a setting** field at the top of Settings' list (desktop second area, phone list). It matches labels, descriptions and
keywords from the register in the window's language, and shows the matching rows under their section names; choosing one opens the
section and marks the row for a moment. The command palette gets the same rows ("Settings: Colour scheme"), from the same register.
No new store: the register is the index.

### D. Defaults and Reset (finding 3)

A row whose value differs from its default shows a small dot by its label and, on hover or focus (always on the phone), **Reset**
with the default's name ("Reset to System"). Each section's head gets **Reset this section** when any of its rows differs, with a
confirm that lists what changes. Settings kept on the hub (theme sync) say so in the confirm. Keyboard keeps its Reset all.

### E. Plain words (finding 4)

| Today | Proposed |
| --- | --- |
| "Untested" · "From the ACP registry" · "Listed by: ACP registry" | "Not tried in Agora yet" · "From the public list of agents. It may not start, or may lack features." · "Listed by: the public agent list" |
| "opencode (structured)" etc. | the manifests say what a person chooses between: "OpenCode · chat" beside "OpenCode · terminal" (a manifest wording change, three files) |
| `palette.open` under a command | hidden; shown in the row's tooltip and in Advanced → "Show command names" for people who script keys |
| "Row height 1.0 = standard", 1.0 / 1.1 / 1.2 | "Line spacing": Standard / Roomy / Roomier |
| device name "web-5128b22e31470a95" | the browser's label, as the request card has it ("Chrome · macOS"), editable; the id stays in the fingerprint row |
| "127.0.0.1" in a session row | kept for another machine (it tells where), dropped for this window's own row |
| Helpers' header "Helper" | "Helpers" |

### F. Agents, foldable (finding 5)

A search field and two groups: **On this machine** (installed, open) and **Not tried in Agora yet** (folded, with its count). One
column of rows at 1024 and below, so names are not cut. Links in an opened card at 24 px.

### G. Advanced, folded per section (the brief's "advanced settings folded")

Each section keeps its common rows open and folds its rare ones under **More** at its end (Terminal: lines of history, readable
colours; Appearance: Edit theme, the gallery; Keyboard: keys that stay as they are). The Advanced section stays for rows that
belong to no section (sharper drawing, "Show command names"), and moves to the end of the list under a gap, as now.

### H. The frame and small things (findings 6, 7)

If it still happens, the icon bar marks only Settings. The right panel starts closed in Settings (a person's own choice to open it is kept); the password fields go behind Set / Change password…; the stray
session line goes; Advanced gets "Show command names".

### H2. Saved, Undo, Ctrl+F, links out (the card's points 2, 4, 6)

- Changes still take effect at once. A setting kept on the hub (theme sync) says a quiet "Saved" by its row when the hub has it; a
  change that is hard to see come back (Reset this section, a removed device, a cleared key) offers **Undo** for a few seconds.
- Ctrl+F (⌘F) inside Settings moves to Find a setting; the palette's entries come from the same register.
- A row that belongs elsewhere links there instead of copying it: agents' updates and accounts (Machines, Usage), the project list.

### I. t-5503 outside Settings (findings 8, 9)

- Machines: the "Hub" pill stays (ADR-0024 Amendment A); visual-language.md's vocabulary row says so.
- Usage: "3 agents · 0" becomes "3 agents · no tokens yet" (or the count with its unit); an empty "Tokens by project" says "No usage
  yet" instead of a 0 and an empty bar.

## Order, size and what each touches

| Step | What | Size | Touches |
| --- | --- | --- | --- |
| 1 | t-5503: words (E's first, fifth, seventh rows), the Hub pill, Usage's numbers | S | web, `locales/` |
| 2 | H: the frame and small things | S | web |
| 3 | B + D: the register, defaults and Reset | M | web |
| 4 | C: search, in Settings and the palette | M | web |
| 5 | F + G: Agents folded, rare rows under More | M | web |
| 6 | A: the phone on the same sections; DevicePage behind old anchors | L | web |
| 7 | E's manifest names ("· chat" / "· terminal") | S | `manifests/agents/` (three display names) |
| 8 | About and updates (versions now; updates after ADR-0019 C), export and import | M | web |

No schema, protocol or node change. `docs/ux/settings.md` (today the old one-page description) is rewritten with step 1 and kept
with each step. Each step: vitest, tsc, build, check-docs on the Mac; shots of what changed in both themes at
1440, 1024 and phone with the polish read (the maintainer's rule); the Linux docker visual in a browser slot of the Linux machine before its push.
Steps 1 and 2 can go first and alone; 3 is the base for 4 and for the phone's Reset in 6.

## Decided (agent-204, 2026-12-09)

1. The phone: one list, then one screen per section.
2. Reset this section: confirm first.
3. The command ids in Keyboard: hidden, shown by Advanced → "Show command names".
4. A new **About and updates** section before Advanced, versions only until ADR-0019 Amendment C is built.
