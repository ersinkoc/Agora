# Keybindings and commands (ADR-0068 rung 4)

![Settings > Keyboard, dark](screens/keybindings-settings-dark.png)
![Settings > Keyboard, light](screens/keybindings-settings-light.png)
![The command palette with commands and their keys, dark](screens/keybindings-palette-dark.png)
![The command palette with commands and their keys, light](screens/keybindings-palette-light.png)

Keys and commands are data (ADR-0068 decision 6). Every action of the web window is a **command** with a stable id, a name and,
optionally, keys. The command palette (Ctrl K) lists every command with the key it has now, and **Settings > Keyboard** changes the
keys. The person's changes are one small JSON file, the **keybindings file**, kept in this browser and exported or imported as a file.
This page is the file's specification and the web window's behaviour. The terminal client's commands and how it reads the same file are
in "The terminal client" below; its layout keys (rung 5) are in [layout.md](layout.md), "The terminal client".

## Commands

A command is data (`apps/web/src/keys/commands.ts`):

- **id:** dotted lower-case words (`layout.preset-2x2`). An id is never renamed or reused, since a keybindings file names it.
- **name:** a Fluent key (the palette's and Settings' words).
- **context:** where it acts, which is also when it is offered:
  - `anywhere`: on every page;
  - `window`: the window with its panes (not a phone, not Settings);
  - `pane`: the pane in focus;
  - `tabs`: a tab of the pane group in focus;
  - `side`: the side panel's rail;
  - `list`: the project row in focus in the left list ([`sidebar-projects.md`](sidebar-projects.md)).
- **group and icon:** the palette's heading and icon.
- **default keys:** none, one, or several alternatives (Ctrl+K and ⌘K).
- **fixed:** its keys are not the person's to change (only safe mode).
- **moves focus:** its handler moves the keyboard (`notice.focus`, `typing.focus-bar`). Chosen in the palette it runs as the palette
  closes. Any other choice, and Esc, give the keyboard back to what had it when the palette opened (a terminal, a list row), unless
  the choice put it somewhere else, such as a dialog it opened (t-6414).

The **handler** is not in the list. The part of the window that can run a command registers it while it is on screen
(`keys/registry.ts`), with whether it can act now (a tab that exists, a connected hub). The app registers the palette, Home, the pages,
the language, the theme editor, plugins, safe mode, the desktop app's zoom and sounds. The window registers the agent list, the tabs, the layout and the focused agent's mute. The side panel
registers its rail. On Settings or on a phone, the window's commands are not on screen, so their keys do nothing there, as before.

| id | name | default keys |
| --- | --- | --- |
| `palette.open` | Command palette (not listed in itself) | Ctrl+K, ⌘K, Ctrl+Shift+K |
| `attention.next` | Next that needs me | N |
| `go.home`, `go.machines`, `go.settings`, `go.keyboard`, `go.audit` | Go to Home, my machines, Settings, Settings > Keyboard, Activity | none |
| `agent.start`, `terminal.new` | Start an agent, start a new terminal | none |
| `clipboard.open` | Open the private clipboard from a signed-in window. Shared items require a secure connection to a hub offering this capability (ADR-0164). | none |
| `project.start-here` | On a focused project row in the left list: start its usual agent, as its + does (not in the palette, which lists "Start an agent in <project>" for each project instead; [`sidebar-projects.md`](sidebar-projects.md)) | A |
| `helper.start` | Start Helper (ADR-0096; in the palette with the default ready agent's name, and one more entry per other ready agent; not offered to a viewer or without a usable preset) | none |
| `tool.terminal`, `tool.changes`, `tool.files`, `tool.manager` | Open the tool beside | none |
| `panel.fleet`, `panel.approvals`, `panel.tasks`, `panel.messages`, `panel.usage`, `panel.preview`, `panel.map`, `panel.theme` | Open the panel as a pane in Agents, beside, or bring it forward ("Overview pane", "Needs you pane", … "Theme pane": each also has its place, t-11609). On a phone, `panel.tasks`, `panel.messages` and `panel.usage` open its Projects, Team chat and Usage screens | none |
| `machines.allow`, `window.lock`, `link.reconnect` | Allow a new machine to join, Lock, Reconnect | none |
| `language.system`, `language.en`, `language.tr` | Language | none |
| `theme.editor`, `plugins.open` | Edit theme, Plugins | none |
| `window.safe-mode` | Open in safe mode (**fixed**) | Ctrl+Alt+Shift+S, ⌘⌥⇧S |
| `window.zoom-in`, `window.zoom-out`, `window.zoom-reset` | Zoom in, Zoom out, Actual size: the whole page, 50–300 % in steps of 10 % (t-3985; offered only in the desktop app, which has no View menu on Windows and Linux, and listed in the Layout menu there: the title bar's, or the top bar's More under the window shell). In the app the zoom keys are heard before this list ([`apps/desktop/README.md`](../../apps/desktop/README.md)): Ctrl+=, Ctrl+- and Ctrl+0 outside a terminal, which keeps them, and on macOS the native menu's ⌘=, ⌘- and ⌘0; so these defaults show those keys and never add a second step. In a browser the commands cannot act, and the browser zooms. | Ctrl+=, ⌘=; Ctrl+-, ⌘-; Ctrl+0, ⌘0 |
| `sounds.toggle` | Turn sounds on or off (in the palette: "Turn sounds on" or "Turn sounds off"; not offered where the browser makes no sound or in safe mode) | none |
| `window.agents` | Show or hide the agent list | Ctrl+B, ⌘B, Ctrl+Shift+B |
| `pane.tab-1` … `pane.tab-9` | Go to tab 1 … 9 | Alt+1 … Alt+9 |
| `side.place-1` … `side.place-6` | Side panel, place 1 … 6 (in the palette: "Side panel: Needs you"). The right sidebar's order: 1 Needs you, 2 Changes, 3 Projects, 4 Team chat, 5 Clipboard, 6 Usage (ADR-0024 Amendment C, t-11613). On Home, where the sidebar is a quiet column, the key opens that subject with its tabs (ADR-0024 Amendment D, move 2) | Alt+Shift+1 … Alt+Shift+6 |
| `layout.preset-1x1` … `layout.preset-focus` | Layout: one of the six presets | none |
| `layout.maximize`, `layout.split-right`, `layout.split-down`, `layout.move-out`, `layout.reset` | the pane in focus (Take out of the tabs); Reset layout | none |
| `layout.close-pane` | Close the pane or tab in focus (its agent keeps running; a terminal keeps Ctrl+W, and a browser may keep it for itself: the desktop app does not). In the macOS desktop app, File → Close Pane, ⌘W, runs it, a terminal in focus too (t-3844) | Ctrl+W |
| `tabs.close-others`, `tabs.close-after`, `tabs.close-group`, `layout.close-all` | Close other tabs, Close tabs to the right, Close all tabs here (the group in focus), Close all (t-3729; views only, the agents keep running) | none |
| `layout.reopen` | Reopen closed tab: the newest pane closed in this visit, as a tab beside the pane in focus (one whose agent is gone is skipped). In the macOS desktop app, File → Reopen Closed Tab, ⇧⌘T, runs it | Ctrl+Shift+T |
| `notice.focus` | Go to the notice (t-6414): move the keyboard to the window's notice, **Agora was updated**, onto its Reload (then Tab reaches Close), or without that one **Agora X is available**, onto its Open (then Tab reaches Later; t-18591). The notice sits after the panes, and a terminal keeps Tab for its program, so Tab alone never reaches it past a terminal; the palette, which Ctrl+Shift+K opens from a terminal too, offers this while a notice is shown | none |
| `typing.focus-bar` | Go to the typing OK bar (t-4565): when a machine asks for the owner's OK before it takes typing into a terminal, move the keyboard from that terminal to its bar, the bar itself and never Allow, so a key typed right after it answers nothing. There Tab and Shift+Tab go round the bar's choices, Not now and Allow, and stay inside it; Esc gives the keyboard back to the terminal with the keys still waiting (Not now drops them); no other key goes on to the terminal or the window, except one that reaches past a terminal (a ⌘ key, Ctrl+Shift+letter). A terminal program never receives these keys. With no bar on screen it does nothing and its key goes on | Ctrl+Shift+X, ⇧⌘X |
| `agent.copy-name` | Copy the focused pane's agent's name | none |
| `agent.mute-sounds` | Mute or unmute the sounds of the focused pane's agent (while sounds are on) | none |

The defaults are the shortcuts the window had before this rung. The side panel's keys stay by **place** (the third subject of the rail,
whichever it is), because Board and Usage come and go.

**What changed from before this rung**, with the defaults:

- Modifiers match exactly. Before, Shift+N also went to the next agent, and K with Ctrl or ⌘ opened the palette whatever else was held
  (Ctrl+Alt+K, ⌘⇧K). Ctrl+Shift+K and Ctrl+Shift+B are kept as default keys, since they acted before and are the ones that reach the
  window from a terminal.
- A key that ran a command no longer does what the browser would do with it (N included), and a key a part of the page already handled
  (`preventDefault`) is not a command.
- N is not taken from any text field: before, only inputs, text areas and selects kept it; now also an editable element and a text box role.
- Digits are matched by their place, so on a Mac Option+1 picks a tab outside a text field (it typed `¡` and did nothing before), and
  inside one it stays a character (Option+Shift+1 used to open the side panel from a text field).
- On a Mac the side panel's tooltips show the Mac's symbols (`⌥⇧1`).

**Not commands:** the palette's searchable objects (an agent, a machine, a project, a theme, a task to give, closing a named agent) stay
rows of the palette, not commands with keys: they come and go with the fleet. **No command answers a request.** Allow, Deny and Allow
always are pressed on the request's own card, after the card has been on screen long enough to read (T44, `approvals.md`). A file that
names `request.*`, `approval.*`, `approve`, `allow` or `deny` is refused, so a shared keybindings file cannot pose as one that answers
for you.

## Keys

A key string is one stroke, or a chord of two strokes separated by one space:

```
Stroke   = { Modifier "+" } Key
Modifier = "ctrl" | "alt" | "shift" | "meta"          (also "control", "option", "cmd", "command")
Key      = "a"…"z" | "0"…"9" | "-" "=" "[" "]" "\" ";" "'" "," "." "/" "`"
         | "f1"…"f12" | "enter" | "escape" | "tab" | "space" | "backspace" | "delete" | "insert"
         | "home" | "end" | "pageup" | "pagedown" | "up" | "down" | "left" | "right"
```

- Case and the order of the modifiers do not matter; the window writes them in one spelling (`ctrl+alt+shift+meta+key`).
- Letters, digits and punctuation are matched by their **place** on the keyboard (the event's `code`), so Shift or a keyboard layout
  does not change which key it is. `Alt+Shift+1` is the same key whether the layout types `!` or `+` there.
- The modifiers must match exactly: `ctrl+k` is not Ctrl+Alt+K.
- `meta` is ⌘ on a Mac and the Windows or Super key elsewhere. A command that should be Ctrl elsewhere and ⌘ on a Mac lists both.
- A chord waits **1.5 s** for its second key. A key that does not complete it drops the chord and is taken as a key of its own; Esc
  drops it too.
- The window shows keys as keyboards print them: `Ctrl+Shift+K`, and on a Mac its symbols (`⌘K`, `⌥⇧1`). The title bar's hint keeps
  its old spelling (`Ctrl K`, `⌘ K`). `aria-keyshortcuts` is spelled as WAI-ARIA says (`Control+B`).

## Where a key acts

The window has one key listener (`keys/registry.ts`), on the window, **after** the page's own handlers. A dialog that keeps a key to
itself (a letter typed in it) keeps it from the window, as before. A key press is looked up in this order:

1. A second key while a chord waits completes it; in a terminal only a key that reaches past it (rule 3) does, so a chord started
   elsewhere never takes the program's key.
2. A **fixed key** (below) is never a command here.
3. **A terminal keeps its keys.** While a terminal has the keyboard, its program gets the key, and the window hears only keys the
   program can never receive in this window: any ⌘ (Meta) key, and Ctrl+Shift with a letter. So Ctrl+K, Ctrl+B, Alt+1, Alt+Shift+1 and
   N go to the program. **Ctrl+Shift+K** opens the command palette from a terminal, and ⌘K on a Mac. No chord starts in a terminal,
   because its second key would be the program's.
4. **A text field keeps what types text:** a letter, a digit, a symbol or Space, alone or with Shift, and on a Mac with Option too
   (Option+1 types `¡` there), and AltGr on any system (Windows reports AltGr as Ctrl+Alt: AltGr+Q types `@` on a German keyboard,
   never runs a Ctrl+Alt+Q binding there). So N is typed into a prompt; Ctrl, Alt and ⌘ keys still act there, as before.
5. A chord bound to this key waits for its second key. Otherwise the first command bound to it that can act now runs. The person's
   own keys come first (in the file's order), then the defaults. A command that cannot act lets the key go on, to the next command or
   to the page.

The safe-mode key is heard before all of this, by the window itself in the capture phase (ADR-0114, `plugins.md`).

## Fixed keys

No list of fixed keys existed before this rung; this is it. No binding may use these as any stroke of a chord, because something the
person relies on needs them (`FIXED_KEYS`):

| why | keys |
| --- | --- |
| Safe mode (ADR-0114) | Ctrl+Alt+Shift+S and ⌘⌥⇧S |
| Moving around the window by keyboard: focus, dialogs, lists, menus | Tab, Shift+Tab, Esc, Enter, Space, the arrows |
| A terminal's copy, find and paste (`terminal-fidelity.md`) | Ctrl+Shift+C, Ctrl+Insert, Ctrl+Shift+F, Ctrl+Shift+V, Shift+Insert, ⌘C, ⌘F, ⌘V |
| Editing text | Ctrl or ⌘ with A, X, Z, and Ctrl+C, Ctrl+V, Ctrl+Y, Ctrl+Shift+Z, ⌘⇧Z |

`window.safe-mode` is the one fixed command: a file that names it is refused, and its keys are always the defaults.

## Plugins' commands (ADR-0114 Amendment B, B6)

A plugin the person allowed `commands.add` lists its manifest's commands as `plugin.<plugin id>.<command id>` (no built-in id starts with
`plugin.`, so one can never stand in for the window's), under **Plugins** in the palette and in Settings > Keyboard, named "⟨plugin
name⟩: ⟨command name⟩" in the plugin's own words beside the Plugin marker.

- **No default keys.** The person gives them keys here or in the keybindings file, like any command.
- **Keys a plugin command may not take:** the fixed keys above, the keys `palette.open` and `attention.next` have in force (by default
  Ctrl+K, ⌘K, Ctrl+Shift+K and N; the ones the file gives them otherwise), so the palette and what needs you can always be reached, and a
  single key without Ctrl, Alt or ⌘ (Shift alone is not enough; a two-key chord may be plain): after a plugin's action the keyboard is on a
  pane, where a plain key types nothing, so keys still on their way would otherwise run the command again.
  The file reader refuses such a binding (`keys-error-plugin-key`), the recorder refuses it (`keys-refused-plugin-key`), and a stored
  binding that collides with them later is not in force.
- **Only while its panel is drawn.** The plugin's frame registers the handler while it is drawn; with no pane showing it, the command is
  not offered and its key does nothing and goes on. With two panes showing it, the frame the person used last takes it.
- **A held key runs it once** (`repeat` is ignored), and a command reaches one frame at most four times a second.
- **When the plugin goes** (removed, held, not allowed `commands.add`, or safe mode), its bindings stay in the file as commands this window
  does not have, binding nothing, listed in Settings > Keyboard as "plugin not loaded" with **Clear**. **Remove** in the Plugins dialog
  takes them out of the file.

## The keybindings file, version 1

```json
{
  "version": 1,
  "bindings": [
    { "command": "palette.open", "keys": ["ctrl+p", "meta+p"] },
    { "command": "layout.preset-2x2", "keys": ["ctrl+k 2"] },
    { "command": "attention.next", "keys": [] }
  ]
}
```

- An entry **replaces** that command's keys; `[]` takes them all away. A command the file does not name keeps its defaults.
- The file holds only the person's changes. Export writes it as it is, and Import reads it back the same.
- A [theme pack](themes.md#theme-packs) can carry a keybindings file. Importing one merges it over yours after a confirmation that
  shows which of your keys it replaces and which keys would do two things; the rules here (fixed keys, no command that answers a
  request) hold for it unchanged.

### Reading a file (validation)

Like a theme file (`themes.md`), the file is data and is never run: it is read with `JSON.parse` only, and its values are only ever
strings compared with the list. One function (`keys/file.ts` `readKeys`) reads every file from outside (this browser's storage, an
imported file). It never throws and reports every problem at once (at most 50, then how many more):

1. Larger than **64 KiB**: refused before it is read (`keys-error-too-big`). An imported file over the cap is never loaded into the page.
2. Not JSON (`keys-error-json`). Not an object with an integer `version` ≥ 1 and a `bindings` list of `{ command, keys }` objects
   (`keys-error-shape`). A `version` above 1: "made by a newer version" (`keys-error-newer`).
3. **A closed set of fields:** any other field, at the top or in an entry, is refused (`keys-error-field`).
4. `command` must look like an id (`keys-error-command`); a command that answers a request is refused (`keys-error-request`); a fixed
   command is refused (`keys-error-fixed-command`); a command listed twice is refused (`keys-error-twice`).
5. Each key string must parse (`keys-error-key`). A fixed key is refused with its reason (`keys-error-fixed-key`). At most 4 keys per
   command (`keys-error-too-many-keys`) and 200 entries (`keys-error-too-many`).
6. **Unknown commands are kept and marked:** a well-formed id this window does not have (a newer window's command) is kept in the
   file, written back on export, listed in Settings > Keyboard, and binds nothing here.

Any problem refuses the whole file: an import changes nothing and shows the problems; a stored file that cannot be read leaves the
defaults in force, and Settings says so.

### Conflicts

Two commands **conflict** when they have the same keys, or when one's key is the first stroke of the other's chord (Ctrl+K and
Ctrl+K Ctrl+S: the chord waits for its second key, so the shorter one cannot act). A conflicting file is still accepted, since the
person may be halfway through a change. Settings > Keyboard shows the conflict on both rows. At a key press, the person's own keys win
over a default, and a chord waits.

## Settings > Keyboard

Settings has a **Keyboard** card (`#/device/keyboard`; also **Keyboard settings** in the palette):

- A search over the commands' names, ids and keys; **Import…**, **Export** (downloads `keybindings.json`) and **Reset all** (asks first).
- Every command as a row: its name, its id, where it acts, **Changed** when the file names it, its keys, and **Change**, **Clear** and
  **Reset**. **Change** listens for the new keys: press them (two presses in a row make a chord), Esc stops, Tab leaves. A fixed key is
  refused there with its reason. Keys pressed while listening go to the recorder only, not to the window or a command.
- A conflict is a line under the row, in the danger colour, naming the other command.
- The safe-mode row is marked **Fixed**, with no buttons.
- **Keys that stay as they are:** the fixed keys, grouped by why, and how a terminal keeps its keys.
- The commands a file names that this window does not have, kept and listed.

**Import…** opens a one-column dialog: paste the file, or choose one, then **Import**.

![The import dialog, dark](screens/keybindings-import-dark.png)
![The import dialog, light](screens/keybindings-import-light.png)

## Storage and safe mode

This browser's `localStorage` key `agora.keybindings.v1` holds the file's text (removed when there are no changes). Reads and writes
are guarded: unavailable or full storage keeps a change for the visit. Another tab's change applies at once. Syncing through the hub per
person (ADR-0113 decision 6) and keybindings in theme packs (ADR-0113 decision 5) are later.

In **safe mode** (ADR-0114), the defaults only: the stored file is neither read nor written, so a file that took a key the person needs
cannot follow them there. A change made in safe mode holds for that visit only.

## The terminal client

The terminal client's keys are commands too (`crates/agora-tui/src/keys/`), and it reads **the same file**: a `keybindings.json` exported
from the web window, put in the Agora folder (`$AGORA_HOME`, else `~/.agora`), is the terminal client's. The console reads it when it starts; a file
changed later is used after the next start. When there is none, the defaults below are in force; when it has a problem, the defaults
are in force and the footer (a box when it is long) says why; keys of it the terminal client keeps, and commands it does not have, are
said the same way.

- **Reading the file** follows "Reading a file" above exactly (the same limits, the same closed fields, the same refusals, the web's fixed
  keys and fixed command; a byte-order mark is dropped and a byte that is not UTF-8 is replaced, as the web reads a chosen file), so a file
  is valid in one client exactly when it is valid in the other. It is read only when it is at most
  64 KiB (asked of the file system first). Each problem is a stable code, said from `locales/<lang>/tui.ftl` (`tui-keys-error-*`); any
  problem leaves the defaults in force.
- **A command the terminal client does not have** (a web window's: `go.settings`, `side.place-1`, …) is kept and binds nothing here.
- **Keys the terminal client keeps:** y, n, Shift+A, Alt+Y, Alt+N and Alt+A (and these three with Shift) answer a request, and Ctrl+], F12, j, k, Home and End move
  around the window. A file may bind them (the web window has other uses for them); here such a key is left out of the binding and said.
- **What a terminal can report:** the terminal client hears characters, not key places. A letter with Shift is its capital (`shift+n` is
  N); Shift with a digit or a sign, Ctrl with Shift, and Meta (⌘) never arrive, so such a binding never acts here. `<` and `>` (the
  list's width) are not in the key grammar and stay as they are.
- **Where a key acts:** a command acts in the agent list, in the list and the details, or anywhere. Inside an agent's tab every key is the
  agent's except a one-stroke **Alt** key of a command that acts anywhere (the palette, the mouse, the tabs); no chord starts there, and a
  default Alt key the file took from its command goes to the agent again. Outside a tab, a default key the file took from its command
  does nothing. A chord waits 1.5 s for its second key; Esc drops it.

The terminal client's commands, with their default keys (the keys it had before):

| id | does | default keys | acts |
| --- | --- | --- | --- |
| `palette.open` | the commands (palette) | Ctrl+K, Alt+K, Alt+Shift+K | anywhere |
| `attention.next` | the next agent that needs you | Shift+N | the list |
| `pane.tab-1` … `pane.tab-9` | tab 1 … 9 | Alt+1 … Alt+9 | anywhere |
| `layout.preset-1x1`, `-2x1`, `-1x2`, `-2x2`, `-focus`, `-3x2` | the layout presets | 1, 2, 3, 4, 5, 6 | list, details |
| `layout.maximize`, `layout.pane-previous`, `layout.pane-next` | maximize or restore; the pane before or after | z, h, l | list, details |
| `layout.split-right`, `layout.split-down`, `layout.close-pane`, `layout.swap-next`, `layout.move-next`, `layout.take-out`, `layout.wider`, `layout.narrower`, `layout.taller`, `layout.shorter`, `layout.save-as`, `layout.reset` | the pane in focus; the layout | none | list, details |
| `window.mouse`, `window.details` | take or release the mouse; show or hide the details | m, Alt+M and Alt+Shift+M; i | anywhere (the Alt keys); list, details |
| `tab.close` | close the tab or pane | w | the list |
| `machines.clean-up`, `machines.rename`, `machines.workspaces`, `agent.remove-workspace`, `app.quit` | clean up old machines; name the selected agent's machine (the owner's; an empty name clears it); clean up a machine's workspaces; remove the selected closed agent's workspace (t-617); quit | none; none; none; none; q | list, details |
| `agent.start`, `agent.start-in-folder`, `agent.stop`, `agent.resume`, `agent.start-again`, `agent.review`, `agent.files`, `board.open`, `agent.helpers`, `agent.remove`, `device.ask`, `devices.approve`, `typing.grant`, `machines.pair`, `theme.choose`, `agent.last-reply`, `open-url.open`, `panes.read-files` | the console's letters for the selected agent (`agent.helpers`: what it may start without asking, M8.9; `agent.last-reply`: its last reply, read whole and copied only on c, ADR-0150; `open-url.open`: the address the footer last said an agent asked to open, opened on this computer, ADR-0196; `panes.read-files`: the Changes, Files and File manager panels on screen ask their machines again) | s, f, x, u, Shift+U, r, o, b, e, d, a, v, g, p, t, Shift+R, Shift+O, Shift+F | list, details |

No command answers a request; Ctrl+C still quits from the list (it is a fixed key, so no file can take it). Known gaps: the palette's and
the footer's words still name the default keys, and the palette does not show a changed key.

## Tests

`crates/agora-tui/src/keys/`: the key grammar and what a typed key is (`strokes.rs`), every command's id and defaults (`commands.rs`),
reading and refusing files as the web does (`file.rs`), and the keys in force, chords, Alt keys inside a tab, a default the file took
(`map.rs`); `app.rs` tests a file moving keys in the shell and inside a tab.

`apps/web/src/keys/`:

- `strokes.test.ts`: parsing, one spelling, refusals, a key pressed by its place, where a key may act, and the words keys are shown with.
- `file.test.ts`: reading and validating files, unknown commands kept, fixed keys and request commands refused, the keys in force, conflicts.
- `commands.test.ts`: ids, defaults that parse and are not fixed, the safe-mode key matching `plugins/safe.ts`, words in both languages.
- `registry.test.ts`: handlers, the matcher, chords, a terminal keeping its keys (in a page too), text fields, the bubble phase.
- `palette.test.tsx`: the whole window, where every command is in the palette with its key, and a changed key is used everywhere.
- `KeyboardSettings.test.tsx`: recording, chords, refusals, conflicts, clear and reset, import, search, storage and safe mode.
