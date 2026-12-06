# Settings, header and status bar: inventory and regroup (t-3703)

Date: 2026-12-07. Author: blackview/agent-199, for agent-191 and the maintainer. Status: **approved by agent-191 (2026-12-07)**, in
[ADR-0024 Amendment A](../adr/0024-simplicity-and-visual-quality.md), accepted by the maintainer. Docs only: nothing here changes the
product, and nothing is built before the 0.3.58 tag. Part of the [UI polish audit](2026-12-07-ui-polish-audit.md) and its [shell
mockup](../ux/mockups/2026-12-shell/index.html).

The maintainer's example of what is wrong: Settings is endless. Its side menu looks like navigation, but every entry scrolls one long
page (`pages/DevicePage.tsx`: 14 cards in two groups, one under the other). In the new shell, Settings is a place: its second area
lists short sections, and the main area shows one section at a time. The rule for each section: at most about 6–8 setting rows, the
common ones first, the rare ones in a section of their own, and every setting justified ("settings are a failure of defaults",
[visual-language.md](../ux/visual-language.md)).

Read from `main` at b744b5faa: `pages/DevicePage.tsx` and the cards it draws, `App.tsx:1261` (what it passes in),
`components/Console.tsx` (title bar and status line), `HeaderLinks.tsx`, `terminal/TerminalSettings.tsx`, `plugins/PluginsDialog.tsx`,
the stores under `net/`, `terminal/prefs.ts` and `themes/`, the English words in `locales/en/web.ftl`, and ADR-0114 C3 (the status
line's plugin segments).

## 1. Inventory

Kinds: **S** a setting (one value), **L** a managed list (add, change, remove), **I** information, **A** an action. Kept: **B** this
browser, **H** your Agora (the hub), **M** the machine. "Fate" is what agent-191 approved; no security row is removed.

### On the Settings page today (`#/device/<section>`)

| Today's card (anchor) | Row | Kind | Kept | Default (code) | Shown when | New section | Fate |
| --- | --- | --- | --- | --- | --- | --- | --- |
| Name and fingerprint (`device`), `DevicePage.tsx:197` | Device name, fingerprint | I | B | | a device key | Devices and trust | keep |
| | Ask another device to approve; the `agora node trust` command | A | | | a machine does not trust it | Devices and trust | keep |
| | Start again with a new key | A | | | the browser was removed | Devices and trust | keep |
| Appearance (`appearance`), `:236` | Theme: System / Dark / Light; Edit theme; Open the gallery | S, A | B | System (`themes/store.ts:113`) | always | Appearance | keep |
| | Language | S | B | Browser default | always | Appearance | keep |
| | Keep my themes the same on my devices, your packs (`themes/SyncPanels.tsx:24`) | S, L | B, H | off until turned on | always | Appearance; packs in Advanced | keep |
| Keyboard (`keyboard`), `keys/KeyboardSettings.tsx:106` | Every command and its keys; Import…, Export, Reset all; keys that stay | L | B | the default keys | always | Keyboard | keep as a searchable list |
| Needs you (`notifications`), `components/AttentionSettings.tsx:33` | When an agent needs you: Card / Banner / Nothing extra | S | B | Card (`net/attention.ts:18`) | always | Notifications | keep |
| | Notifications in the background (`:39`) and Include the agent and machine name (`:43`) | S | B | off (`net/attention.ts:19`: off, generic, named) | always | Notifications | merge into one row: Off / Without names / With names |
| Sounds (`sounds`), `components/SoundSettings.tsx:31` | Play sounds | S | B | off (`net/sounds.ts:22`) | always | Notifications | keep |
| | When an agent finishes; When an agent needs you (each with Play) | S | B | both on | sounds on | Notifications | merge with the app's two kinds into one "Tell me when" row |
| | Volume: Quiet / Medium / Loud | S | B | Medium | sounds on | Notifications | **remove**: the system's volume does it |
| | Also while this window is in front | S | B | off | sounds on | Notifications | **remove**: the default is right for almost everyone |
| App notifications (`app-notifications`), `components/AppNotifySettings.tsx:25` | Show notifications; when an agent finishes, needs you | S | B | off, both kinds on (`net/desktopNotify.ts:17`) | in the desktop app | Notifications | merge: in the app, "Notifications in the background" uses the app's |
| Passkey (`passkeys`), `DevicePage.tsx:253` | Add a passkey (with the password where needed) | A | H | none | passkeys supported | Sign-in and lock | keep |
| Screen password (`lock`), `components/Locks.tsx` | Current, new, again; Set or Change password | A | H | none | signed in to a hub | Sign-in and lock | keep; the three fields move into a dialog behind **Set password…** / **Change password…** |
| | Lock this window when idle: Never / 5 / 10 / 30 / 60 min (`:70`) | S | B | Never (`net/idle.ts:2`) | signed in to a hub | Sign-in and lock | keep (security) |
| Where you're signed in (`sessions`), `components/SignedIn.tsx:73` | Each browser, Sign out; reachable from the internet | L, I | H | | signed in to a hub | Sign-in and lock | keep (security) |
| Your other devices (`devices`), `DevicePage.tsx:269` | Each device, its trust, Remove | L | H | | another device exists | Devices and trust | keep |
| Machines (`machines`), `DevicePage.tsx:304` | Each machine, online, build, trusts this browser | I | | | always | Devices and trust (only "which machines trust this browser") | **move**: the list is the Machines place |
| Agents (`agents`), `components/AgentsSettings.tsx` | Per machine: the agents it can start, Add an agent, Install from its list | L | M | | a machine lists its kinds | Agents | keep as its own section |
| Helper (`helper`), `components/ReadyAgentSettings.tsx:148` | Ready agents: Add, Edit, Copy, Remove, Use for Helper | L | B | the built-in Helper | always | Helpers | keep as its own section |
| Shared with agents (`shared`), `components/SharedSettings.tsx:187` | MCP servers and skills: Add, Change, Stop sharing; the Agora guide | L | H (signed) | | owner | Shared with agents | keep as its own section |

### Preferences set somewhere else today

| Preference | Where today | Kept | Default | New home |
| --- | --- | --- | --- | --- |
| Row height, lines of history, readable colours, copy on select, sharper drawing (`terminal/TerminalSettings.tsx`) | a terminal pane's `…` only | B (`agora.terminal.prefs`) | 1.0, 5000, off, off, off (`terminal/prefs.ts:32`) | **Settings → Terminal** (the pane's `…` keeps a link to it); sharper drawing in Advanced |
| Group by (`agora.fleet.group`) | the agent list and Home | B | Project | the Agents place's tabs: a view, not a setting |
| Project filter, the rail's tab (`agora.rail.tab`) | the agent list, the right rail | B | | gone with the shell (second area) |
| Layout and presets (`agora.layout`, `agora.layouts.v1`, `agora.workspace.v1`) | Layout ▾ in the title bar | B | | the Agents place's main area header (where the panes are) |
| Changes layout, Office labels, map view | their own views | B | | stay in their views |
| An agent's name, a muted agent | the agent's menu | B, H | | stay on the agent |
| Machine and project colours | the machine, the project | B | | stay on the machine and the project |
| Plugins: shown, grants, status order, notice mutes, development plugins (`plugins/PluginsDialog.tsx`) | the **Plugins** dialog, palette only | B, H | none shown | **Settings → Plugins** (a list); the palette entry stays |
| Activity (`#/audit`) | palette only | H | | **Settings → Sign-in and lock → Activity** (approvals and sign-ins), a link to the page; the palette entry stays |
| Remembered start choices, Helper's last start, dismissed notes, terminal size, hub token | internal | B | | not settings: no row |

### Settings of one object, kept with it

Board settings (Review, notices, pick-up), a project's GitHub, its Team and **Allow the leader**, its Workspaces: the Board place,
under the project. Plan limits per project: the Usage place (fix 2 of the audit). One machine's page (update, forget, **Allow a new
machine to join**, its colour): the Machines place. None of these comes into Settings.

## 2. The new sections

The second area lists them in four groups; a group title is a short word, not navigation:

| Group | Section (anchor) | Rows | What is in it |
| --- | --- | --- | --- |
| This window | **Appearance** (`appearance`) | 3 | Theme (System / Dark / Light, **Choose a theme…**, **Edit theme**); Language; Keep my themes the same on my devices |
| | **Notifications** (`notifications`) | 4 | When an agent needs you (Card / Banner / Nothing extra); Notifications in the background (Off / Without names / With names; in the desktop app through the app); Sounds (Off / On); Tell me when (an agent needs you, an agent finishes), with **Play** beside each when sounds are on |
| | **Terminal** (`terminal`) | 4 | Row height; Lines of history; Copy what I select; Make hard-to-read colours readable |
| | **Keyboard** (`keyboard`) | list | Find a command or a key; the commands; Import…, Export and Reset all in the section's header; "Keys that stay as they are" folded |
| Agents | **Agents** (`agents`) | list | Machine: one at a time; the agents it can start; Add an agent; Install from its list |
| | **Helpers** (`helpers`) | list | the ready agents; Add |
| | **Shared with agents** (`shared`) | list | servers and skills; Add; the Agora guide (owner only) |
| | **Plugins** (`plugins`) | list | each plugin, what it may see, Show / Stop showing, status order, Mute notices; Load from a file… |
| Security | **Sign-in and lock** (`sign-in`) | 3 + list | Screen password (**Set password…** / **Change password…**); Lock this window when idle; Passkey (**Add a passkey**); Where you're signed in (the list, Sign out); Activity → |
| | **Devices and trust** (`devices`) | 2 blocks + list | This device (name, fingerprint, **Ask another device to approve** or **Start again with a new key**); which machines trust this browser, in one line; Your other devices (the list, Remove), with a "waiting" mark in the second area while one waits |
| | **Advanced** (`advanced`) | 2 | Sharper block and line drawing (off; try it, turn it off if text looks wrong); Your packs (imported theme packs, here and on your devices) |

Each section's header line says where its choices are kept where that is not the hub: "Kept in this browser" under Notifications,
Terminal, Keyboard and Helpers, as the cards say today. Sections and rows that do not apply stay out (App notifications outside the
app, Passkey where the browser has none, Sign-in and lock without a hub), as today's `show` flags do.

What goes:

- **Volume** and **Also while this window is in front**: the defaults (Medium, off) serve nearly everyone, and the system's volume
  covers the rest. A person who had changed them keeps their value until the stores are merged.
- **Include the agent and machine name** as its own row: it becomes the third choice of the background notifications row. Its warning
  (names come from agents and machines, and may show on a locked screen) stays as that choice's hint.
- **App notifications** as its own card, and the two per-kind lists (sounds, app): one **Tell me when** row for both. This merges
  `agora.sounds.v1`'s and `agora.desktop-notify.v1`'s `finished` and `needsYou`; the build keeps each store readable and writes both.
- **Machines** as a card: the list is the Machines place; Settings keeps only which machines trust this browser.
- The title bar's theme buttons: Settings → Appearance and the palette ("Theme: …") hold them.

### Old anchors and words that name a place

| Old anchor | New anchor | Linked from today |
| --- | --- | --- |
| `#/device/device`, `#/device/devices`, `#/device/machines` | `#/device/devices` (`machines` goes to `#/machines`) | the Settings menu only |
| `#/device/appearance`, `#/device/shared` | the same | the Settings menu only |
| `#/device/keyboard` | the same | the palette's **Keyboard settings** (`App.tsx:1125`) |
| `#/device/agents` | the same | Start's **Add an agent** (`App.tsx:1185`), a machine's menu (`NetworkView.tsx:235`), Give task (`GiveTask.tsx:300`) |
| `#/device/notifications`, `#/device/sounds`, `#/device/app-notifications` | `#/device/notifications` | the Settings menu only |
| `#/device/passkeys`, `#/device/lock`, `#/device/sessions` | `#/device/sign-in` | the public-reach sign links `sessions` (`SignedIn.tsx:127`, `:132`) |
| `#/device/helper` | `#/device/helpers` | the Settings menu only |

Old anchors keep working: the build makes `settingsSectionOf` (`net/paletteExtras.ts`) map each to its new section, so a saved link or
a bookmark still lands. Words that name a path: `cli.ftl:401` ("remove an endorsed browser under Settings → Your other devices")
becomes "Settings → Devices and trust" in en and tr; `cli.ftl:317` and `web.ftl:3651` ("Settings → Agents") stay true. No crate links
to `#/device`.

## 3. The header

One row, 40 px, on every place. The desktop app keeps the system's own title bar (`tauri.conf.json` turns no decorations off), so the
header needs no drag area.

- **Start:** the product mark (opens Home), then the **breadcrumb**: the place, what is chosen in the second area, and the item in the
  main area, for example `Agents › shop-api › claude · sky` or `Settings › Notifications`. Each part but the last is a link to that
  level; the middle part is shortened first when the row is narrow. It replaces today's "Home" title.
- **Middle:** the search and command field, as today ("Search agents, tasks, files, or run a command", Ctrl K).
- **End:** the connection, only when it is not live ("Connecting…", or "Offline" with **Retry**), as today; then **Lock**, only with a
  screen password.

What leaves the header, and where it goes: the agent list's show button (clicking the place's icon again folds the second area, and
Ctrl B does), **Preview** (the agent's pane, and the palette), **Tools ▾** (the icon bar's places and the palette), **Layout ▾** (the
Agents place's main area, where the panes are), the theme buttons (Settings → Appearance and the palette), and the Office, Settings
and Machines icons (the icon bar, where Machines is now a place of its own).

The phone keeps its own header: the place's name and the search button; **Lock** is under **More**.

## 4. The status bar

One line, 24 px, at the bottom of a desktop or wide window; the phone has none (a lost connection shows in its header). It shows
**live facts only**: each one is something happening now, each one opens its place, and none repeats a count the icon bar already
shows (agents, Needs you, unread messages, changed files, tasks in progress).

Start of the line, the window's own items, never cut:

1. **Machines:** "3 of 4 machines online" with a dot ("4 machines online" when all are), → the Machines place. The icon bar counts no
   machines.
2. **A plan near its limit**, only while an account is at 80 % or more: "team-max 84 % · resets 12:08", → Usage with that account
   chosen. The icon bar shows only a mark there.
3. **Work in progress the person started**, one at a time with "+N" for more: installing an agent, a machine updating, a hand-on
   waiting for the other machine's check ("Handing on 'Port the parser'… checking studio-mac"), → where it was started.
4. What it shows today and keeps: the failed **Forget** (an alert), the **public-reach** sign, the **safe mode** note.

End of the line: the plugins' segments after a separator, at most three, cut first when the line is short (ADR-0114 C3, unchanged),
and the plugin notice strip above the line at the start edge (unchanged).

Leaves the line: "N agents" and "N need you" (the icon bar shows both). ADR-0114 C3 names them among the window's items that keep
their place; the rule it makes (the window's items first, the plugins cut first) stays, so the ADR-0024 amendment notes the shorter
list and changes nothing for plugins.

## 5. Next

1. Redraw the mockup's Settings frames from section 2 (its **Text size** row is wrong: there is no such setting) and add the header
   and status bar to every frame, in the next browser slot after the 0.3.58 gates.
2. Agree the file split with agent-192, who builds the shell: Settings's second area and sections can be built in files of their own
   after the tag, one section per slice.
3. agent-191 approved the regroup, the removals and the merges (2026-12-07); the build waits for the maintainer's word on ADR-0024
   Amendment A and for the 0.3.58 tag.
