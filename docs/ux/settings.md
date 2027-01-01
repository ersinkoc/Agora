# Settings

**Settings** groups its sections by who or what a change affects. A line at the start of each section names its scope.

- **This window** holds Appearance, Notifications, Terminal and Keyboard.
- **You** holds Sign-in and lock and Devices and trust.
- **Your Agora** holds Agents, Helpers, Shared with agents, Plugins, Activity log (owner only), About and updates and Advanced.

The window keeps the list beside the chosen section. On a phone, `#/settings` lists the groups under **Find a setting**.
A section opens on its own screen. **Settings** goes back to the list. Older links such as `#/device/passkeys` and
`#/device/sounds` still open their sections. The theme gallery (`#/catalog`) opens inside Appearance, the plugin catalog
(`#/catalog/plugins`) inside Plugins and `#/audit` in Activity log. The old phone link `#/theme` opens Appearance. **Edit theme** opens the editor inside Appearance on both layouts.

The gallery's `#/gallery/settings` draws every section on demo data, in its groups, on one sheet (the visual baseline). The right sidebar starts folded there.
If you open it in Settings, the window remembers that choice for Settings.

In **Sign-in and lock**, use **Set password…** or **Change password…** to open the form. Cancel clears its fields.
In **Keyboard**, the command's tooltip contains its identifier for the keybindings file. Turn on **Show command names** in
**Advanced** to show these identifiers in the rows too. The choice is kept on this device.

A dot beside a setting means its value differs from the default. Hover over the row or move keyboard focus to it to find the Reset
button and the name of the default. On touch screens the button is visible on the row. **Reset this section** lists the available
changed settings for confirmation. In Appearance, turning theme sync back on reconnects this window to the themes and packs kept
on the hub. In Sign-in and lock, Reset applies to the idle timer. Keyboard still offers **Reset all** for keybindings.

Each section keeps its common rows open and folds its rare ones under **More** at its end: Terminal's lines of history and readable
colours, Appearance's theme sync, and Keyboard's keys that stay as they are. **More** opens by itself while
a row inside differs from its default, and when **Find a setting** marks a row inside it.

Use **Find a setting** above the section links to search names and descriptions in the window’s language. Choosing a result opens
its section and briefly marks the matching row. Press **Ctrl+F** or **⌘F** in Settings to focus the field. The command palette uses
the same entries when you search from elsewhere in the window. Search for **account** to see plans in Usage,
**update** for Machines, or **flow** for the selected project's Flow. The same links are available in Turkish.

- **This device, removed.** The hub refuses to register the removed browser with its old key. The owner can still trust that key
  by hand on an individual machine. **Start again with a new key** lets the browser ask for approval again. Other open tabs of the
  same browser keep the old key until they are reloaded. Screens are in `screens/settings-device-removed-{dark,light}.png`.
- **Another device, removed.** Machines stop accepting its answers. When the hub reports how many sign-ins it will end,
  the question gives that number and names the other devices sharing those sign-ins. A zero before or after removal
  points to **Sign-in and lock** because a device that has not connected since the update may still be signed in. The window asking
  stays signed in. After removal the device row shows the number actually ended when the hub returns it. Older hubs
  give no count. The question then keeps the directions to **Sign-in and lock**, “Where you're signed in” (ADR-0203).
- **Account:** profile, passkeys, devices (revoke), language, time format.
- **Machines:** nodes, health, version, update channel, local policy (view; changes require signed approval),
  resource limits, agent accounts per kind. In the web window today the owner's machine card also says where agents may start agents
  without asking (ADR-0170, t-5861 step 4): a line per project ("Agents start agents in {project} · until … · n running"), and in its ⋯
  "Let agents start agents…" (a dialog this device signs: the project, its leader or any of its agents, the agents they may start, the
  folders, whether those agents may act without asking, the limits and 1 to 30 days), "Stop letting agents start agents in {project}"
  and "Stop the agents started by agents in {project}", each with a confirm; only for a machine that keeps such permissions. Team ›
  "What the leader may do" lists those machines, each a link to its card. Screens: `screens/start-grant-*.png`.
  The node policy file also accepts `mesh.stop_progress = agent-1, agent-3` for selected local agent IDs.
  It defaults to `off` and takes effect at node startup. See [task reminders](../manual/mesh.md).
  The machine that runs the hub also reads `remote.from_window = on | off` (ADR-0067 Amendment A3): it defaults to on; the owner turns it off
  in the policy file, and then the window's Tailscale on/off button is not offered for that machine.
- **Agents:** installed kinds, integration level per kind, default mode (terminal or chat), registry sources. In the web window today:
  This device → Agents (`#/device/agents`) shows, for one machine at a time, the agents it can start as a grid of cards (installed first,
  under "On this machine" with their count; the public list's agents it can start but nobody tried in Agora, folded under "Not tried in
  Agora yet" with their count; then not installed, dashed, folded under "Add an agent" with their count; **Find an agent** filters
  every group by name and shows a folded group's matches open; one column at 1024 px and below), how each runs (terminal, chat, chat through an adapter) and the settings and options each takes (opening a
  card shows the values), read only: they are chosen when an agent starts, an option that skips permission questions is marked with the
  red bolt, labelled and never a default, and an offline machine shows what it reported last, marked older. The agents a machine cannot find are listed under "Add an
  agent" (ADR-0092), Helper's suggested ones first and marked "Suggested for Helper" (ADR-0096 decision 7). On a machine that installs
  from a signed list its owner kept there (`agora agent source add`; it offers `agents.install`), **Install on this machine** comes first
  (owner only, ADR-0142): each entry of that list with how it stands there (not installed, a version installed, installed, not for this
  machine) and **Install** or **Update** where it helps. A personal installation is marked **Installed by you**. **Read version**
  asks for a local updater plan without running the update. Opening **Install** asks again before confirmation. It compares the
  detected version with the offered one and warns when the offer is older. If either version is unknown or cannot be compared,
  the window warns that the offered copy may be older. New agents use the offered copy after installation.
  **Install** or **Update** opens the machine's own plan (agent, publisher, version, from where, where
  it goes, how the download is checked) with **Not now** focused; the window signs only a plan whose hash it computed itself from the
  fields shown, and says how the install ended (`settings-agent-install-*.png`). Where the list names a version below the one installed
  (the publisher withdrew a release), **Go back to X** opens the same plan marked as going back (`settings-agent-go-back-*.png`). Where the
  list's entry allows a range, **Go back to X** also offers the newest version the machine keeps from an earlier install, switched back
  to with no download (`settings-agent-go-back-kept-*.png`; ADR-0142 Amendment A). An agent under "Add an agent" whose kind that list
  offers for this machine says so on its card ("On this machine's list") and, opened, offers **Install** too: the same plan and the same
  signature as the list's own button (M2.9, `settings-agent-card-install-*.png`). An agent's own updater (ADR-0166) is run where its
  machine is, from that machine's page (`#/machines/<id>`, docs/ux/main-window.md); on a machine that runs them, Agents says so in one line with the link
  (`settings-agent-self-update-link-*.png`). Not built yet: saved defaults per agent.
- **Shared with agents** (ADR-0122, owner only): MCP servers and skills every agent gets at its start, on every machine that trusts
  the device that published them. In the web window today: Settings → Shared with agents (`#/device/shared`) lists each item (a
  server's program or address, or a skill; every project or one) with what each machine refused, in words; **Add** and **Change** open
  a form that this device signs: a program with its arguments and environment, an address with its headers, or a skill (its name, when
  to use it, and its instructions, written as its `SKILL.md`, and files the person adds beside it, listed with a remove button). An
  **Agents** row limits an item to chosen kinds of agent (none chosen: every kind that can use it), and the list says "Only Claude Code,
  Codex" on a limited item. Removing one is asked first.
  If a publish or removal fails after the person leaves Settings, a notice names the item and explains what happened.
  When the answer was lost, check the list before trying again. The item name opens Shared with agents and closes the notice. Neither action resends the change.
  An address warns that agents may send what they read there; a server that names a secret has it filled in on each machine when the
  server starts, where that machine's policy allows it (ADR-0122 Amendment A, ADR-0133). A
  skill reaches the kinds whose manifest has `[skills]` (Claude Code, Codex, opencode and WrongStack today), and the form says so. Agora's own onboarding
  skill is `docs/skills/agora-mesh/SKILL.md` ([guide](../guides/share-the-agora-skill.md)): while it is not shared, or shared with
  another release's text, the card offers **Share the Agora guide** (**Update the Agora guide**), which signs and shares this
  release's text for every project (an update keeps the projects it was shared for); a project's Team tab offers the same (ADR-0155
  point 11, t-2126). Not built yet: limiting an item to some agent kinds.
  ![Shared with agents offering the Agora guide, dark](screens/shared-guide-dark.png)
  ![Shared with agents offering the Agora guide, light](screens/shared-guide-light.png)
  ![Shared with agents offering the Agora guide on a phone, light](screens/shared-guide-light-narrow.png)
- **Helper** (ADR-0096, `#/device/helper`): the ready agents this browser knows. The built-in **Helper** (from
  `manifests/agents/presets/helper.json`) is read only and can be copied; a person adds, edits and removes their own: a name, its agents
  in order of preference (chosen from the kinds the machines list; installed ones, the chosen ones and Helper's suggestions first, every
  other kind under "More agents"), where it works (the project folder or a separate workspace), a model and an effort (used only where the
  agent takes that setting and value), and its first message (at most 2000 characters, sent to agents with a chat view; "never put a
  password or key here"). One is **Used for Helper**: the palette's **Start Helper** and the task picker's first entry. Kept in this
  browser (localStorage, validated on every read, at most 16) and kept the same on the person's devices through the hub's `ready_presets` value
  (ADR-0096, t-6771); a hub that does not keep it leaves them in the browser.
  An unfinished first message stays only in this window. Return to the same Edit, Copy or Add form to continue.
  If the Helper changed while you were away, copy your words before choosing Undo to return to the latest settings.
  Cancel, Lock, sign-out and reload discard the unsaved message.
  Nothing here can choose an option that skips permission questions. Screens: `docs/ux/screens/helper-settings-{dark,light}.png`,
  `helper-settings-editor-{dark,light}.png` and `helper-phone-settings-{dark,light}.png`.
- **Projects:** default base branch, merge policy, approval policy, retention.
- **Notifications:** per trigger and channel, quiet hours. In the web window today: This device → **Needs you** (a card, a banner or
  nothing extra, and system notifications) and This device → **Sounds** (off by default; a volume, each sound on or off, also while the
  window is in front; a muted agent from its menu), both kept in this browser only ([main-window.md](main-window.md#sounds-and-a-finished-mark-that-lasts-until-seen)).
  Settings → Notifications also has **Remind me about waiting requests** (Off / 5 / 10 / 15 / 30 min, default 10; t-5810,
  [main-window.md](main-window.md#needs-you-loudly)).
  In the terminal client: `tui-settings` in the Agora folder, `sound` (the bell, on by default; also the palette's **Turn the bell
  off**) and `desktop_notify` (a notification through the terminal, off by default) (same section of main-window.md).
- **Appearance:** theme (`themes.md`: a theme for light and one for dark, the theme editor), density, terminal font. In
  the web window today: the title bar's scheme buttons, This device → Appearance, and **Edit theme** in the command palette.
- **Keyboard:** every command and its keys (`keybindings.md`): change, clear, reset, import and export the keybindings file. In the
  web window today: Settings → Keyboard (`#/device/keyboard`), and **Keyboard settings** in the command palette.
- **About and updates** (`#/device/about`, last before Advanced; t-5516 step 8): Agora's version in this window, in your Agora (the
  build of the machine Machines marks **Hub**; left out when no machine of this window runs it) and on each machine, by name, with
  "Offline" or "Version not known". A machine's row opens it in Machines, which offers its update (ADR-0019 Amendment A).
  In the desktop app (ADR-0048 Amendment H), **Desktop app** shows the installed version. For the hub owner, it links to a newer
  compatible release when one is known. Preview releases are offered to preview apps.
  Other update controls are for the owner of the whole hub (ADR-0019 Amendment C; `hub.releases.check.v1`):
  - **Check now** at the card's end lists again, which wakes the hub's check (at most once in 10 minutes); "Checking…" for 20 s, then
    the new list, or "Nothing newer is known yet" with the 10-minute rule in words (a press inside the 10 minutes starts no check, so it never says that one found nothing).
  - **"Agora X is available."** with **Get it** for the newest release the hub knows of: the hub downloads it with every check
    (`ReleaseKeep`), "Downloading…" until it is kept; a refusal in words under the row (the check turned off in `hub-policy.toml`,
    a download already running, the release site out of reach, the release not passing its checks).
    A hub whose `hub-policy.toml` says `hub.releases.fetch = auto` downloads and keeps the newest release itself, as soon as its
    check finds it, so "Get it" is already done when the owner looks (nothing is updated by it; that is still "Update everything").
  - **"Agora X is ready on your Agora."** for a kept release newer than the hub, with the next step: no machine is offered a release
    newer than your Agora (decision 9), so it says to run `agora update` on the machine your Agora runs on first (named when known).
    In Machines, a hub that can restart into the update (ADR-0019 Amendment C, C3c) shows **Update everything** there instead of
    this step and of Get it: one dialog that says the steps in order (download it to your Agora, its machine, your Agora's restart,
    then the other machines one at a time), Cancel focused, each step's state as it goes, and the first failure says why and stops. Screens:
    `screens/everything-{line,ready,available,running}-{dark,light}.png` (`?demo-update&demo-everything`).
  - The same line in Machines' notice area, and a toast once per available version on this device, never over Machines or this
    section, which show the line themselves (**Open** goes here; **Later** keeps it closed for that version on this device). It stays until one of
    the two is pressed, so on a computer it stands in the status line, where it covers no button; a phone keeps a row for it.
    With little room the words of the line give way, never Open and Later; over the Office filling the window it stands in the upper corner, and
    "Agora was updated" comes before it. **Go to the notice** in the command palette moves the keyboard to its Open. `?demo-release=available|ready|keeping|off|none` shows each for screenshots.
- **Advanced:** diagnostics (`agora doctor` download), backups, telemetry opt-in. In the web window today it also has the **Settings
  file** (t-5516 step 8): **Export settings** saves this browser's choices in Settings to `agora-settings.json`
  (`{"kind": "agora-settings", "version": 1, "settings": {<row id>: <value>}}`, every row of the register this browser keeps;
  rows kept in your Agora, such as theme sync, are left out, so it holds no key and no secret), and **Import settings** applies a chosen
  file (at most 64 KiB): each row it holds with a value this version knows, the rest left out and counted; the browser's notifications
  only where the browser already allowed them. A status line says what it came to (`settings/transfer.ts`).

## Interface language

The sign-in screen (a quiet select in the sign-in card's footer) and Settings (Appearance) offer **Language**: **Browser default**, **English**, **Türkçe**;
the command palette has the same three choices ("Language: …"). The window's title bar has no language menu (visual pass 2026-11, finding 13).
The default follows the browser language, falling back to English for unsupported languages. An explicit selection takes effect
immediately and is remembered in this browser for this hub; it also updates other tabs. Returning to **Browser default** removes
the override. This setting is independent of machine/agent languages and is available before signing in.

Changing language preserves open terminals, the hub connection, navigation and unfinished forms. If browser storage is unavailable,
the choice still applies for the current visit and a localized notice explains that it could not be saved.
